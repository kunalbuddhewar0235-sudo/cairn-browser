//! Pure-Rust host-backed WebGPU runtime powered by `naga` (WGSL parser & validator)
//! and optional `wgpu` Vulkan (`gpu-vulkan` feature) for real compute shaders,
//! render passes, buffers, textures, and `<canvas>.getContext('webgpu')` compositing.
//!
//! Honest behavior:
//! - `create_shader_module` runs real `naga` WGSL parsing & validation on ALL platforms.
//! - Compute dispatch and WGSL render passes execute on real `wgpu` Vulkan whenever an
//!   adapter is active (hardware GPU or Mesa `lavapipe`/`llvmpipe` software ICD).
//! - When no Vulkan ICD is present, buffer/texture operations and `clear` run in Rust
//!   while `dispatch_compute` honestly returns an error instead of faking shader math.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use naga::front::wgsl;
use naga::valid::{Capabilities, ValidationFlags, Validator};

fn hash_wgsl(code: &str) -> u64 {
    let mut h = DefaultHasher::new();
    code.hash(&mut h);
    h.finish()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgslDiagnostic {
    pub is_error: bool,
    pub message: String,
}

/// Real `naga` WGSL parse + type/semantic validation (pure Rust, zero C/C++).
pub fn validate_wgsl(code: &str) -> Vec<WgslDiagnostic> {
    let module = match wgsl::parse_str(code) {
        Ok(m) => m,
        Err(e) => {
            return vec![WgslDiagnostic {
                is_error: true,
                message: e.emit_to_string(code),
            }];
        }
    };
    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::default());
    if let Err(e) = validator.validate(&module) {
        return vec![WgslDiagnostic {
            is_error: true,
            message: format!("WGSL validation failed: {e}"),
        }];
    }
    Vec::new()
}

#[derive(Debug, Clone)]
pub struct GpuAdapterInfo {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub device_type: String,
    pub backend: String,
    pub is_fallback: bool,
    pub max_texture_dim_2d: u32,
    pub max_buffer_size: u64,
    pub has_vulkan_compute: bool,
}

#[cfg(feature = "gpu-vulkan")]
fn poll_sync<F: std::future::Future>(fut: F) -> Option<F::Output> {
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut pinned = std::pin::Pin::from(Box::new(fut));
    match pinned.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => Some(v),
        std::task::Poll::Pending => None,
    }
}

#[cfg(feature = "gpu-vulkan")]
fn request_vulkan_adapter() -> Option<wgpu::Adapter> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::VULKAN;
    let inst = wgpu::Instance::new(desc);
    let res = poll_sync(inst.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        apply_limit_buckets: false,
    }))?;
    res.ok()
}

/// Enumerate real Vulkan adapter info when `gpu-vulkan` is enabled, or return software
/// fallback metadata only when explicitly requested via `force_fallback`.
pub fn probe_webgpu_adapter(force_fallback: bool) -> Option<GpuAdapterInfo> {
    #[cfg(feature = "gpu-vulkan")]
    if let Some(adapter) = request_vulkan_adapter() {
        let info = adapter.get_info();
        let limits = adapter.limits();
        return Some(GpuAdapterInfo {
            name: info.name,
            vendor: info.vendor,
            device: info.device,
            device_type: format!("{:?}", info.device_type),
            backend: format!("{:?}", info.backend),
            is_fallback: info.device_type == wgpu::DeviceType::Cpu,
            max_texture_dim_2d: limits.max_texture_dimension_2d,
            max_buffer_size: limits.max_buffer_size,
            has_vulkan_compute: true,
        });
    }
    if force_fallback {
        return Some(GpuAdapterInfo {
            name: "cairn-webgpu-software-fallback".to_string(),
            vendor: 0,
            device: 0,
            device_type: "Cpu".to_string(),
            backend: "Software".to_string(),
            is_fallback: true,
            max_texture_dim_2d: 2048,
            max_buffer_size: 64 * 1024 * 1024,
            has_vulkan_compute: false,
        });
    }
    None
}

#[derive(Debug, Clone)]
pub struct GpuTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Real Rust-backed WebGPU device holding buffers, textures, bind groups, cached WGSL shaders & pipelines.
pub struct WebGpuDevice {
    pub adapter: GpuAdapterInfo,
    next_id: u32,
    buffers: HashMap<u32, Vec<u8>>,
    textures: HashMap<u32, GpuTexture>,
    shaders: HashMap<u32, (String, Vec<WgslDiagnostic>)>,
    shader_hash_index: HashMap<u64, u32>,
    pub compute_pipelines: HashMap<u32, (u32, String)>,
    compute_pipe_index: HashMap<(u32, String), u32>,
    pub render_pipelines: HashMap<u32, (u32, String, String)>,
    render_pipe_index: HashMap<(u32, String, String), u32>,
    pub bind_groups: HashMap<u32, Vec<(u32, u32)>>,
    pub shader_cache_hits: usize,
    pub pipeline_cache_hits: usize,
    pub lost_reason: Option<String>,
    pub destroyed: bool,
    canvas_texture: Option<u32>,
    pub submitted_commands: usize,
    #[cfg(feature = "gpu-vulkan")]
    wgpu_ctx: Option<(wgpu::Device, wgpu::Queue)>,
    #[cfg(feature = "gpu-vulkan")]
    wgpu_compute_cache: HashMap<u32, (wgpu::BindGroupLayout, wgpu::ComputePipeline)>,
    #[cfg(feature = "gpu-vulkan")]
    wgpu_render_cache: HashMap<u32, wgpu::RenderPipeline>,
}

const MAX_SINGLE_BUFFER_BYTES: usize = 64 * 1024 * 1024;
const MAX_TOTAL_BUFFER_BYTES: usize = 128 * 1024 * 1024;
const MAX_TOTAL_TEXTURE_BYTES: usize = 128 * 1024 * 1024;
const MAX_WGSL_SOURCE_BYTES: usize = 256 * 1024;
const MAX_BUFFERS: usize = 256;
const MAX_TEXTURES: usize = 128;
const MAX_SHADERS: usize = 64;
const MAX_PIPELINES: usize = 64;
const MAX_BIND_GROUPS: usize = 128;
const MAX_WORKGROUPS_PER_AXIS: u32 = 65_535;
const MAX_TOTAL_WORKGROUPS: u64 = 262_144;
const MAX_VERTEX_COUNT: u32 = 1_000_000;

impl WebGpuDevice {
    pub fn new(force_fallback: bool) -> Result<Self, String> {
        #[cfg(feature = "gpu-vulkan")]
        if let Some(adapter_obj) = request_vulkan_adapter() {
            let info = adapter_obj.get_info();
            let limits = adapter_obj.limits();
            let adapter = GpuAdapterInfo {
                name: info.name,
                vendor: info.vendor,
                device: info.device,
                device_type: format!("{:?}", info.device_type),
                backend: format!("{:?}", info.backend),
                is_fallback: info.device_type == wgpu::DeviceType::Cpu,
                max_texture_dim_2d: limits.max_texture_dimension_2d,
                max_buffer_size: limits.max_buffer_size,
                has_vulkan_compute: true,
            };
            let wgpu_ctx = poll_sync(adapter_obj.request_device(&wgpu::DeviceDescriptor {
                label: Some("cairn-webgpu-device"),
                ..Default::default()
            }))
            .and_then(Result::ok);
            return Ok(Self {
                adapter,
                next_id: 1,
                buffers: HashMap::new(),
                textures: HashMap::new(),
                shaders: HashMap::new(),
                shader_hash_index: HashMap::new(),
                compute_pipelines: HashMap::new(),
                compute_pipe_index: HashMap::new(),
                render_pipelines: HashMap::new(),
                render_pipe_index: HashMap::new(),
                bind_groups: HashMap::new(),
                shader_cache_hits: 0,
                pipeline_cache_hits: 0,
                lost_reason: None,
                destroyed: false,
                canvas_texture: None,
                submitted_commands: 0,
                wgpu_ctx,
                wgpu_compute_cache: HashMap::new(),
                wgpu_render_cache: HashMap::new(),
            });
        }

        let adapter = probe_webgpu_adapter(force_fallback).ok_or_else(|| {
            "no WebGPU adapter available (pass forceFallbackAdapter: true)".to_string()
        })?;
        Ok(Self {
            adapter,
            next_id: 1,
            buffers: HashMap::new(),
            textures: HashMap::new(),
            shaders: HashMap::new(),
            shader_hash_index: HashMap::new(),
            compute_pipelines: HashMap::new(),
            compute_pipe_index: HashMap::new(),
            render_pipelines: HashMap::new(),
            render_pipe_index: HashMap::new(),
            bind_groups: HashMap::new(),
            shader_cache_hits: 0,
            pipeline_cache_hits: 0,
            lost_reason: None,
            destroyed: false,
            canvas_texture: None,
            submitted_commands: 0,
            #[cfg(feature = "gpu-vulkan")]
            wgpu_ctx: None,
            #[cfg(feature = "gpu-vulkan")]
            wgpu_compute_cache: HashMap::new(),
            #[cfg(feature = "gpu-vulkan")]
            wgpu_render_cache: HashMap::new(),
        })
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    pub fn total_buffer_bytes(&self) -> usize {
        self.buffers.values().map(Vec::len).sum()
    }

    pub fn total_texture_bytes(&self) -> usize {
        self.textures.values().map(|t| t.rgba.len()).sum()
    }

    pub fn create_buffer(&mut self, size: usize) -> u32 {
        if self.destroyed || self.lost_reason.is_some() || self.buffers.len() >= MAX_BUFFERS {
            return 0;
        }
        if size > MAX_SINGLE_BUFFER_BYTES {
            return 0;
        }
        if self.total_buffer_bytes().saturating_add(size) > MAX_TOTAL_BUFFER_BYTES {
            return 0;
        }
        let id = self.alloc_id();
        self.buffers.insert(id, vec![0u8; size]);
        id
    }

    pub fn write_buffer(&mut self, id: u32, offset: usize, data: &[u8]) {
        if self.destroyed || self.lost_reason.is_some() {
            return;
        }
        if let Some(buf) = self.buffers.get_mut(&id)
            && let Some(end) = offset.checked_add(data.len())
            && end <= buf.len()
        {
            buf[offset..end].copy_from_slice(data);
        }
    }

    pub fn copy_buffer_to_buffer(
        &mut self,
        src_id: u32,
        src_off: usize,
        dst_id: u32,
        dst_off: usize,
        size: usize,
    ) {
        if self.destroyed || self.lost_reason.is_some() {
            return;
        }
        let chunk = self
            .buffers
            .get(&src_id)
            .and_then(|s| {
                src_off
                    .checked_add(size)
                    .and_then(|end| s.get(src_off..end))
            })
            .map(|s| s.to_vec());
        if let Some(bytes) = chunk {
            self.write_buffer(dst_id, dst_off, &bytes);
        }
    }

    pub fn clear_buffer(&mut self, id: u32, offset: usize, size: usize) {
        if let Some(buf) = self.buffers.get_mut(&id)
            && let Some(end) = offset.checked_add(size)
            && end <= buf.len()
        {
            buf[offset..end].fill(0);
        }
    }

    pub fn read_buffer(&self, id: u32) -> Vec<u8> {
        self.buffers.get(&id).cloned().unwrap_or_default()
    }

    pub fn destroy_buffer(&mut self, id: u32) {
        self.buffers.remove(&id);
    }

    pub fn destroy_texture(&mut self, id: u32) {
        self.textures.remove(&id);
        if self.canvas_texture == Some(id) {
            self.canvas_texture = None;
        }
    }

    pub fn create_bind_group(&mut self, entries: Vec<(u32, u32)>) -> u32 {
        if self.destroyed
            || self.lost_reason.is_some()
            || self.bind_groups.len() >= MAX_BIND_GROUPS
            || entries.len() > 16
        {
            return 0;
        }
        let id = self.alloc_id();
        self.bind_groups.insert(id, entries);
        id
    }

    pub fn simulate_device_loss(&mut self, reason: &str) {
        self.lost_reason = Some(reason.to_string());
        self.destroy();
    }

    pub fn destroy(&mut self) {
        self.destroyed = true;
        self.buffers.clear();
        self.textures.clear();
        self.bind_groups.clear();
        self.canvas_texture = None;
        #[cfg(feature = "gpu-vulkan")]
        {
            self.wgpu_compute_cache.clear();
            self.wgpu_render_cache.clear();
            self.wgpu_ctx = None;
        }
    }

    pub fn create_texture(&mut self, width: u32, height: u32) -> u32 {
        if self.destroyed || self.lost_reason.is_some() || self.textures.len() >= MAX_TEXTURES {
            return 0;
        }
        let w = width.clamp(1, 2048);
        let h = height.clamp(1, 2048);
        let bytes = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        if self.total_texture_bytes().saturating_add(bytes) > MAX_TOTAL_TEXTURE_BYTES {
            return 0;
        }
        let id = self.alloc_id();
        self.textures.insert(
            id,
            GpuTexture {
                width: w,
                height: h,
                rgba: vec![0u8; bytes],
            },
        );
        id
    }

    pub fn set_canvas_texture(&mut self, tex_id: u32) {
        if self.textures.contains_key(&tex_id) {
            self.canvas_texture = Some(tex_id);
        }
    }

    pub fn write_texture(&mut self, id: u32, rgba: &[u8]) {
        if let Some(t) = self.textures.get_mut(&id) {
            let n = rgba.len().min(t.rgba.len());
            t.rgba[..n].copy_from_slice(&rgba[..n]);
        }
    }

    pub fn clear_texture(&mut self, id: u32, clear: [f64; 4]) {
        if let Some(t) = self.textures.get_mut(&id) {
            let px = [
                (clear[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (clear[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (clear[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                (clear[3].clamp(0.0, 1.0) * 255.0).round() as u8,
            ];
            for slot in t.rgba.as_chunks_mut::<4>().0 {
                *slot = px;
            }
        }
    }

    pub fn read_texture(&self, id: u32) -> Option<(u32, u32, &[u8])> {
        self.textures
            .get(&id)
            .map(|t| (t.width, t.height, t.rgba.as_slice()))
    }

    pub fn canvas_decoded_image(&self) -> Option<crate::DecodedImage> {
        let tid = self.canvas_texture?;
        let t = self.textures.get(&tid)?;
        Some(crate::DecodedImage {
            width: t.width,
            height: t.height,
            rgba: t.rgba.clone(),
        })
    }

    pub fn create_shader_module(&mut self, wgsl_code: String) -> (u32, Vec<WgslDiagnostic>) {
        if self.destroyed || self.lost_reason.is_some() {
            return (
                0,
                vec![WgslDiagnostic {
                    is_error: true,
                    message: "WebGPU device is lost or destroyed".into(),
                }],
            );
        }
        if wgsl_code.len() > MAX_WGSL_SOURCE_BYTES {
            return (
                0,
                vec![WgslDiagnostic {
                    is_error: true,
                    message: "WGSL source exceeds 256 KiB safety limit".into(),
                }],
            );
        }
        let h = hash_wgsl(&wgsl_code);
        if let Some(&existing) = self.shader_hash_index.get(&h)
            && let Some((src, diags)) = self.shaders.get(&existing)
            && src == &wgsl_code
        {
            self.shader_cache_hits = self.shader_cache_hits.saturating_add(1);
            return (existing, diags.clone());
        }
        if self.shaders.len() >= MAX_SHADERS {
            return (
                0,
                vec![WgslDiagnostic {
                    is_error: true,
                    message: "shader module budget exceeded".into(),
                }],
            );
        }
        let diags = validate_wgsl(&wgsl_code);
        let id = self.alloc_id();
        self.shaders.insert(id, (wgsl_code, diags.clone()));
        self.shader_hash_index.insert(h, id);
        (id, diags)
    }

    pub fn shader_diagnostics(&self, id: u32) -> Vec<WgslDiagnostic> {
        self.shaders
            .get(&id)
            .map(|(_, d)| d.clone())
            .unwrap_or_default()
    }

    pub fn create_compute_pipeline(&mut self, shader_id: u32, entry: String) -> u32 {
        if self.destroyed || self.lost_reason.is_some() || !self.shaders.contains_key(&shader_id) {
            return 0;
        }
        let key = (shader_id, entry.clone());
        if let Some(&existing) = self.compute_pipe_index.get(&key) {
            self.pipeline_cache_hits = self.pipeline_cache_hits.saturating_add(1);
            return existing;
        }
        if self.compute_pipelines.len() >= MAX_PIPELINES {
            return 0;
        }
        let id = self.alloc_id();
        self.compute_pipelines.insert(id, (shader_id, entry));
        self.compute_pipe_index.insert(key, id);
        id
    }

    pub fn create_render_pipeline(
        &mut self,
        shader_id: u32,
        vs_entry: String,
        fs_entry: String,
    ) -> u32 {
        if self.destroyed || self.lost_reason.is_some() || !self.shaders.contains_key(&shader_id) {
            return 0;
        }
        let key = (shader_id, vs_entry.clone(), fs_entry.clone());
        if let Some(&existing) = self.render_pipe_index.get(&key) {
            self.pipeline_cache_hits = self.pipeline_cache_hits.saturating_add(1);
            return existing;
        }
        if self.render_pipelines.len() >= MAX_PIPELINES {
            return 0;
        }
        let id = self.alloc_id();
        self.render_pipelines
            .insert(id, (shader_id, vs_entry, fs_entry));
        self.render_pipe_index.insert(key, id);
        id
    }

    /// Execute a real WGSL `@compute` shader bound at `@group(0) @binding(0)` (`read_write`
    /// storage buffer) on `wgpu` Vulkan (reusing compiled pipelines) and read results back.
    pub fn dispatch_compute(
        &mut self,
        pipeline_id: u32,
        storage_buf_id: u32,
        workgroups: (u32, u32, u32),
    ) -> Result<bool, String> {
        if self.destroyed || self.lost_reason.is_some() {
            return Err("WebGPU device is lost or destroyed".into());
        }
        let (wx, wy, wz) = (
            workgroups.0.max(1),
            workgroups.1.max(1),
            workgroups.2.max(1),
        );
        if wx > MAX_WORKGROUPS_PER_AXIS
            || wy > MAX_WORKGROUPS_PER_AXIS
            || wz > MAX_WORKGROUPS_PER_AXIS
            || (wx as u64)
                .saturating_mul(wy as u64)
                .saturating_mul(wz as u64)
                > MAX_TOTAL_WORKGROUPS
        {
            return Err("compute dispatch workgroups exceed safety limit".into());
        }
        let Some((shader_id, entry)) = self.compute_pipelines.get(&pipeline_id).cloned() else {
            return Err("invalid compute pipeline id".into());
        };
        let Some((wgsl_code, diags)) = self.shaders.get(&shader_id).cloned() else {
            return Err("invalid shader module id".into());
        };
        if let Some(err) = diags.iter().find(|d| d.is_error) {
            return Err(format!("WGSL compile error: {}", err.message));
        }
        let input = self
            .buffers
            .get(&storage_buf_id)
            .cloned()
            .ok_or_else(|| "invalid storage buffer id".to_string())?;
        if input.is_empty() {
            return Err("storage buffer is empty".into());
        }
        self.submitted_commands = self.submitted_commands.saturating_add(1);

        #[cfg(feature = "gpu-vulkan")]
        if let Some((device, queue)) = self.wgpu_ctx.as_ref() {
            let (bgl, pipeline) = self
                .wgpu_compute_cache
                .entry(pipeline_id)
                .or_insert_with(|| {
                    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("cairn-webgpu-compute"),
                        source: wgpu::ShaderSource::Wgsl(wgsl_code.into()),
                    });
                    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("cairn-compute-bgl"),
                        entries: &[wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::COMPUTE,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Storage { read_only: false },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        }],
                    });
                    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("cairn-compute-pl"),
                        bind_group_layouts: &[Some(&bgl)],
                        immediate_size: 0,
                    });
                    let pipeline =
                        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                            label: Some("cairn-compute-pipe"),
                            layout: Some(&pl),
                            module: &shader,
                            entry_point: Some(&entry),
                            compilation_options: Default::default(),
                            cache: None,
                        });
                    (bgl, pipeline)
                });
            let storage = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("cairn-storage"),
                size: input.len() as u64,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            queue.write_buffer(&storage, 0, &input);
            let staging = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("cairn-staging"),
                size: input.len() as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cairn-compute-bg"),
                layout: bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: storage.as_entire_binding(),
                }],
            });
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("cairn-compute-enc"),
            });
            {
                let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("cairn-compute-pass"),
                    timestamp_writes: None,
                });
                cpass.set_pipeline(pipeline);
                cpass.set_bind_group(0, &bg, &[]);
                cpass.dispatch_workgroups(wx, wy, wz);
            }
            enc.copy_buffer_to_buffer(&storage, 0, &staging, 0, input.len() as u64);
            queue.submit(Some(enc.finish()));
            let slice = staging.slice(..);
            slice.map_async(wgpu::MapMode::Read, |_| {});
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let mapped = slice
                .get_mapped_range()
                .map_err(|e| format!("compute readback failed: {e}"))?;
            let out = mapped.to_vec();
            drop(mapped);
            staging.unmap();
            self.buffers.insert(storage_buf_id, out);
            return Ok(true);
        }

        let _ = (wgsl_code, entry, workgroups);
        Err("no Vulkan compute device active on this host".into())
    }

    /// Execute a real WGSL `@vertex` + `@fragment` render pass into `tex_id` (reusing cached pipelines).
    pub fn render_pass(
        &mut self,
        pipeline_id: u32,
        tex_id: u32,
        clear: [f64; 4],
        vertex_count: u32,
    ) -> Result<bool, String> {
        if self.destroyed || self.lost_reason.is_some() {
            return Err("WebGPU device is lost or destroyed".into());
        }
        if vertex_count > MAX_VERTEX_COUNT {
            return Err("render pass vertex_count exceeds safety limit".into());
        }
        let Some((shader_id, vs_entry, fs_entry)) =
            self.render_pipelines.get(&pipeline_id).cloned()
        else {
            return Err("invalid render pipeline id".into());
        };
        let Some((wgsl_code, diags)) = self.shaders.get(&shader_id).cloned() else {
            return Err("invalid shader module id".into());
        };
        if let Some(err) = diags.iter().find(|d| d.is_error) {
            return Err(format!("WGSL compile error: {}", err.message));
        }
        let Some((w, h)) = self.textures.get(&tex_id).map(|t| (t.width, t.height)) else {
            return Err("invalid texture id".into());
        };
        self.submitted_commands = self.submitted_commands.saturating_add(1);

        #[cfg(feature = "gpu-vulkan")]
        if let Some((device, queue)) = self.wgpu_ctx.as_ref() {
            let pipeline = self
                .wgpu_render_cache
                .entry(pipeline_id)
                .or_insert_with(|| {
                    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("cairn-webgpu-render"),
                        source: wgpu::ShaderSource::Wgsl(wgsl_code.into()),
                    });
                    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("cairn-render-pl"),
                        bind_group_layouts: &[],
                        immediate_size: 0,
                    });
                    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("cairn-render-pipe"),
                        layout: Some(&pl),
                        vertex: wgpu::VertexState {
                            module: &shader,
                            entry_point: Some(&vs_entry),
                            buffers: &[],
                            compilation_options: Default::default(),
                        },
                        fragment: Some(wgpu::FragmentState {
                            module: &shader,
                            entry_point: Some(&fs_entry),
                            targets: &[Some(wgpu::ColorTargetState {
                                format: wgpu::TextureFormat::Rgba8Unorm,
                                blend: None,
                                write_mask: wgpu::ColorWrites::ALL,
                            })],
                            compilation_options: Default::default(),
                        }),
                        primitive: wgpu::PrimitiveState::default(),
                        depth_stencil: None,
                        multisample: wgpu::MultisampleState::default(),
                        multiview_mask: None,
                        cache: None,
                    })
                });
            let size = wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            };
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("cairn-render-dst"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let aligned = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
                * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            let read_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("cairn-render-read"),
                size: (aligned as u64) * (h as u64),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("cairn-render-enc"),
            });
            {
                let mut rpass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("cairn-render-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: clear[0],
                                g: clear[1],
                                b: clear[2],
                                a: clear[3],
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                rpass.set_pipeline(pipeline);
                rpass.draw(0..vertex_count, 0..1);
            }
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &read_buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(aligned),
                        rows_per_image: Some(h),
                    },
                },
                size,
            );
            queue.submit(Some(enc.finish()));
            let slice = read_buf.slice(..);
            slice.map_async(wgpu::MapMode::Read, |_| {});
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let mapped = slice
                .get_mapped_range()
                .map_err(|e| format!("render readback failed: {e}"))?;
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                let off = y * aligned as usize;
                out.extend_from_slice(&mapped[off..off + (w * 4) as usize]);
            }
            drop(mapped);
            read_buf.unmap();
            self.write_texture(tex_id, &out);
            return Ok(true);
        }

        let _ = (w, h, wgsl_code, vs_entry, fs_entry, vertex_count);
        self.clear_texture(tex_id, clear);
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn naga_validates_valid_and_rejects_broken_wgsl() {
        let good = "@compute @workgroup_size(1) fn main() {}";
        assert!(validate_wgsl(good).is_empty());

        let bad = "@compute @workgroup_size(1) fn main() { let x: u32 = true; }";
        let diags = validate_wgsl(bad);
        assert!(!diags.is_empty() && diags[0].is_error);
    }

    #[test]
    fn webgpu_software_buffer_and_texture_ops_work_without_vulkan() {
        let mut dev = WebGpuDevice::new(true).unwrap();
        let b1 = dev.create_buffer(16);
        let b2 = dev.create_buffer(16);
        dev.write_buffer(b1, 0, &[10, 20, 30, 40]);
        dev.copy_buffer_to_buffer(b1, 0, b2, 4, 4);
        assert_eq!(&dev.read_buffer(b2)[4..8], &[10, 20, 30, 40]);
        dev.clear_buffer(b2, 4, 2);
        assert_eq!(&dev.read_buffer(b2)[4..8], &[0, 0, 30, 40]);

        let t = dev.create_texture(4, 4);
        dev.clear_texture(t, [0.2, 0.8, 0.6, 1.0]);
        dev.set_canvas_texture(t);
        let img = dev.canvas_decoded_image().unwrap();
        assert_eq!(img.width, 4);
        assert!(img.rgba[1] > 180);

        // Shader/pipeline cache deduplication + bind group + destroy + device-loss recovery check.
        let wgsl = "@compute @workgroup_size(1) fn main() {}";
        let (s1, _) = dev.create_shader_module(wgsl.into());
        let (s2, _) = dev.create_shader_module(wgsl.into());
        assert_eq!(s1, s2);
        assert_eq!(dev.shader_cache_hits, 1);
        let p1 = dev.create_compute_pipeline(s1, "main".into());
        let p2 = dev.create_compute_pipeline(s1, "main".into());
        assert_eq!(p1, p2);
        assert_eq!(dev.pipeline_cache_hits, 1);
        let bg = dev.create_bind_group(vec![(0, b1)]);
        assert!(dev.bind_groups.contains_key(&bg));
        dev.destroy_buffer(b1);
        assert!(dev.read_buffer(b1).is_empty());
        dev.destroy_texture(t);
        assert!(dev.canvas_decoded_image().is_none());
        dev.simulate_device_loss("context-lost");
        assert!(dev.destroyed);
        assert_eq!(dev.lost_reason.as_deref(), Some("context-lost"));
        assert!(dev.dispatch_compute(p1, b2, (1, 1, 1)).is_err());
    }

    #[cfg(feature = "gpu-vulkan")]
    #[test]
    fn webgpu_executes_real_wgsl_compute_and_render_on_vulkan() {
        let mut dev = match WebGpuDevice::new(false) {
            Ok(d) if d.adapter.has_vulkan_compute => d,
            _ => return,
        };
        // 1. Real WGSL compute shader doubling u32 elements on Vulkan (llvmpipe / hardware GPU).
        let compute_wgsl = r#"
            @group(0) @binding(0) var<storage, read_write> data: array<u32>;
            @compute @workgroup_size(1)
            fn main(@builtin(global_invocation_id) id: vec3<u32>) {
                data[id.x] = data[id.x] * 2u + 7u;
            }
        "#;
        let (cs, diags) = dev.create_shader_module(compute_wgsl.into());
        assert!(diags.is_empty(), "{diags:?}");
        let cp = dev.create_compute_pipeline(cs, "main".into());
        let buf = dev.create_buffer(16);
        let mut init = Vec::new();
        for n in [1u32, 2, 3, 10] {
            init.extend_from_slice(&n.to_le_bytes());
        }
        dev.write_buffer(buf, 0, &init);
        assert!(dev.dispatch_compute(cp, buf, (4, 1, 1)).unwrap());
        let out_bytes = dev.read_buffer(buf);
        let out: Vec<u32> = out_bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| u32::from_le_bytes(b))
            .collect();
        assert_eq!(out, vec![9, 11, 13, 27]);

        // Second dispatch reuses cached wgpu::ComputePipeline cleanly.
        assert!(dev.dispatch_compute(cp, buf, (4, 1, 1)).unwrap());
        let out2: Vec<u32> = dev
            .read_buffer(buf)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| u32::from_le_bytes(b))
            .collect();
        assert_eq!(out2, vec![25, 29, 33, 61]);

        // 2. Real WGSL fullscreen triangle render pass into RGBA8 texture.
        let render_wgsl = r#"
            @vertex fn vs(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
                var p = array<vec2<f32>, 3>(
                    vec2<f32>(-1.0, -1.0),
                    vec2<f32>(3.0, -1.0),
                    vec2<f32>(-1.0, 3.0)
                );
                return vec4<f32>(p[idx], 0.0, 1.0);
            }
            @fragment fn fs() -> @location(0) vec4<f32> {
                return vec4<f32>(0.2, 0.9, 0.5, 1.0);
            }
        "#;
        let (rs, rdiags) = dev.create_shader_module(render_wgsl.into());
        assert!(rdiags.is_empty(), "{rdiags:?}");
        let rp = dev.create_render_pipeline(rs, "vs".into(), "fs".into());
        let tex = dev.create_texture(16, 16);
        assert!(dev.render_pass(rp, tex, [0.0, 0.0, 0.0, 1.0], 3).unwrap());
        let (_, _, rgba) = dev.read_texture(tex).unwrap();
        let mid = (8 * 16 + 8) * 4;
        assert!(rgba[mid + 1] > 200, "green channel={}", rgba[mid + 1]);
        assert!(rgba[mid + 2] > 100, "blue channel={}", rgba[mid + 2]);
    }

    #[test]
    fn webgpu_enforces_security_budgets_and_dos_limits() {
        let mut dev = WebGpuDevice::new(true).unwrap();
        // Single buffer exceeding 64 MiB rejected.
        assert_eq!(dev.create_buffer(MAX_SINGLE_BUFFER_BYTES + 1), 0);
        // Total buffer budget (128 MiB) enforced.
        let b1 = dev.create_buffer(MAX_SINGLE_BUFFER_BYTES);
        let b2 = dev.create_buffer(MAX_SINGLE_BUFFER_BYTES);
        assert!(b1 > 0 && b2 > 0);
        assert_eq!(dev.create_buffer(1024), 0);
        dev.destroy_buffer(b1);
        assert!(dev.create_buffer(1024) > 0);

        // Oversized WGSL rejected before parsing.
        let big_wgsl = " ".repeat(MAX_WGSL_SOURCE_BYTES + 1);
        let (sid, diags) = dev.create_shader_module(big_wgsl);
        assert_eq!(sid, 0);
        assert!(diags[0].is_error);

        // Workgroup DoS cap and vertex count cap enforced.
        let (s, _) = dev.create_shader_module("@compute @workgroup_size(1) fn main() {}".into());
        let cp = dev.create_compute_pipeline(s, "main".into());
        let small = dev.create_buffer(16);
        assert!(dev.dispatch_compute(cp, small, (70_000, 1, 1)).is_err());
        assert!(dev.dispatch_compute(cp, small, (1000, 1000, 1)).is_err());

        let (rs, _) = dev.create_shader_module(
            "@vertex fn vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); } @fragment fn fs() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }".into(),
        );
        let rp = dev.create_render_pipeline(rs, "vs".into(), "fs".into());
        let tex = dev.create_texture(4, 4);
        assert!(
            dev.render_pass(rp, tex, [0.0; 4], MAX_VERTEX_COUNT + 1)
                .is_err()
        );

        // Overflow offset in write_buffer must not panic or corrupt memory.
        dev.write_buffer(small, usize::MAX - 2, &[1, 2, 3, 4]);
        assert_eq!(dev.read_buffer(small), vec![0u8; 16]);
    }
}
