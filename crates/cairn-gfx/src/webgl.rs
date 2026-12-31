//! Pure-Rust software WebGL 1/2 rasterizer powered by `crate::glsl`
//! (GLSL ES 1.00 / 3.00 shader compiler and vertex/fragment VM).
//!
//! Supports buffers, real compiled GLSL vertex & fragment shaders, programs,
//! typed uniforms (`1f`/`2f`/`3f`/`4f`/`1i`/`mat3`/`mat4`), vertex attributes
//! (honoring `layout(location = N)`), perspective-correct varying interpolation,
//! `gl_FragCoord`, `discard`, viewport, `clearColor`/`clear`, depth buffer,
//! `drawArrays` (`TRIANGLES`, `TRIANGLE_STRIP`, `LINES`, `POINTS`), `drawElements`,
//! `readPixels`, and honest `getParameter` / `getExtension` queries.
//!
//! Note: Does not claim full Khronos ES 3.00 conformance (e.g. texture cube/shadow
//! samplers, user structs, derivatives `dFdx`/`dFdy`, and hardware rasterization
//! remain outside this pure-Rust software VM).

#![forbid(unsafe_code)]

use std::collections::HashMap;

use crate::glsl::{self, CompiledShader, GlTexture, GlslType, ShaderEnv, ShaderStage, Value};

pub const GL_POINTS: u32 = 0x0000;
pub const GL_LINES: u32 = 0x0001;
pub const GL_TRIANGLES: u32 = 0x0004;
pub const GL_TRIANGLE_STRIP: u32 = 0x0005;
pub const GL_DEPTH_BUFFER_BIT: u32 = 0x0100;
pub const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
pub const GL_DEPTH_TEST: u32 = 0x0B71;
pub const GL_VERTEX_SHADER: u32 = 0x8B31;
pub const GL_FRAGMENT_SHADER: u32 = 0x8B30;
pub const GL_COMPILE_STATUS: u32 = 0x8B81;
pub const GL_LINK_STATUS: u32 = 0x8B82;
pub const GL_VENDOR: u32 = 0x1F00;
pub const GL_RENDERER: u32 = 0x1F01;
pub const GL_VERSION: u32 = 0x1F02;

#[derive(Debug, Clone)]
pub struct GlShader {
    pub kind: u32,
    pub source: String,
    pub compiled: bool,
    pub info_log: String,
    pub ast: Option<CompiledShader>,
}

#[derive(Debug, Clone, Default)]
pub struct GlProgram {
    pub vert: Option<u32>,
    pub frag: Option<u32>,
    pub linked: bool,
    pub info_log: String,
    pub uniforms: HashMap<String, Value>,
    pub attribs: HashMap<String, u32>,
}

#[derive(Debug, Clone, Default)]
pub struct VertexAttrib {
    pub enabled: bool,
    pub buffer_id: u32,
    pub size: usize,
    pub stride_bytes: usize,
    pub offset_bytes: usize,
}

struct ShadeVert {
    sx: f32,
    sy: f32,
    sz: f32,
    inv_w: f32,
    varyings: HashMap<String, [f32; 4]>,
}

pub struct WebGlContext {
    pub width: u32,
    pub height: u32,
    pub is_webgl2: bool,
    rgba: Vec<u8>,
    depth: Vec<f32>,
    clear_color: [f32; 4],
    viewport: (i32, i32, i32, i32),
    depth_test: bool,
    next_id: u32,
    buffers: HashMap<u32, Vec<u8>>,
    bound_array_buf: u32,
    bound_elem_buf: u32,
    textures: HashMap<u32, GlTexture>,
    tex_units: [u32; 8],
    active_tex_unit: usize,
    shaders: HashMap<u32, GlShader>,
    programs: HashMap<u32, GlProgram>,
    active_program: u32,
    attribs: HashMap<u32, VertexAttrib>,
    uniform_names: HashMap<u32, String>,
}

impl WebGlContext {
    pub fn new(width: u32, height: u32, is_webgl2: bool) -> Self {
        let w = width.clamp(1, 2048);
        let h = height.clamp(1, 2048);
        let n = (w as usize) * (h as usize);
        Self {
            width: w,
            height: h,
            is_webgl2,
            rgba: vec![0u8; n * 4],
            depth: vec![1.0_f32; n],
            clear_color: [0.0, 0.0, 0.0, 1.0],
            viewport: (0, 0, w as i32, h as i32),
            depth_test: false,
            next_id: 1,
            buffers: HashMap::new(),
            bound_array_buf: 0,
            bound_elem_buf: 0,
            textures: HashMap::new(),
            tex_units: [0; 8],
            active_tex_unit: 0,
            shaders: HashMap::new(),
            programs: HashMap::new(),
            active_program: 0,
            attribs: HashMap::new(),
            uniform_names: HashMap::new(),
        }
    }

    pub fn create_texture(&mut self) -> u32 {
        let id = self.alloc_id();
        self.textures.insert(
            id,
            GlTexture {
                width: 1,
                height: 1,
                rgba: vec![0, 0, 0, 255],
                linear: false,
                repeat: false,
            },
        );
        id
    }

    pub fn active_texture(&mut self, unit_enum: u32) {
        let idx = unit_enum.saturating_sub(0x84C0) as usize;
        self.active_tex_unit = idx.min(7);
    }

    pub fn bind_texture(&mut self, id: u32) {
        self.tex_units[self.active_tex_unit] = id;
    }

    pub fn tex_image_2d_rgba(&mut self, width: u32, height: u32, rgba: Vec<u8>) {
        let tid = self.tex_units[self.active_tex_unit];
        if let Some(t) = self.textures.get_mut(&tid) {
            t.width = width.clamp(1, 1024);
            t.height = height.clamp(1, 1024);
            t.rgba = rgba;
        }
    }

    pub fn tex_parameteri(&mut self, pname: u32, param: u32) {
        let tid = self.tex_units[self.active_tex_unit];
        if let Some(t) = self.textures.get_mut(&tid) {
            if matches!(pname, 0x2800 | 0x2801) {
                t.linear = matches!(param, 0x2601 | 0x2703 | 0x2701);
            } else if matches!(pname, 0x2802 | 0x2803) {
                t.repeat = param == 0x2901;
            }
        }
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    pub fn viewport(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.viewport = (x, y, w.max(1), h.max(1));
    }

    pub fn clear_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.clear_color = [
            r.clamp(0.0, 1.0),
            g.clamp(0.0, 1.0),
            b.clamp(0.0, 1.0),
            a.clamp(0.0, 1.0),
        ];
    }

    pub fn clear(&mut self, mask: u32) {
        if (mask & GL_COLOR_BUFFER_BIT) != 0 {
            let [r, g, b, a] = self.clear_color.map(|v| (v * 255.0).round() as u8);
            for px in self.rgba.as_chunks_mut::<4>().0 {
                *px = [r, g, b, a];
            }
        }
        if (mask & GL_DEPTH_BUFFER_BIT) != 0 {
            self.depth.fill(1.0);
        }
    }

    pub fn set_depth_test(&mut self, enabled: bool) {
        self.depth_test = enabled;
    }

    pub fn create_buffer(&mut self) -> u32 {
        let id = self.alloc_id();
        self.buffers.insert(id, Vec::new());
        id
    }

    pub fn bind_buffer(&mut self, target: u32, id: u32) {
        if target == 0x8893 {
            // ELEMENT_ARRAY_BUFFER
            self.bound_elem_buf = id;
        } else {
            self.bound_array_buf = id;
        }
    }

    pub fn buffer_data_bytes(&mut self, target: u32, bytes: Vec<u8>) {
        let id = if target == 0x8893 {
            self.bound_elem_buf
        } else {
            self.bound_array_buf
        };
        if let Some(slot) = self.buffers.get_mut(&id) {
            *slot = bytes;
        }
    }

    pub fn create_shader(&mut self, kind: u32) -> u32 {
        let id = self.alloc_id();
        self.shaders.insert(
            id,
            GlShader {
                kind,
                source: String::new(),
                compiled: false,
                info_log: String::new(),
                ast: None,
            },
        );
        id
    }

    pub fn shader_source(&mut self, id: u32, src: String) {
        if let Some(s) = self.shaders.get_mut(&id) {
            s.source = src;
        }
    }

    pub fn compile_shader(&mut self, id: u32) -> bool {
        let Some(s) = self.shaders.get_mut(&id) else {
            return false;
        };
        let stage = if s.kind == GL_FRAGMENT_SHADER {
            ShaderStage::Fragment
        } else {
            ShaderStage::Vertex
        };
        match glsl::compile_shader(&s.source, stage) {
            Ok(ast) => {
                s.compiled = true;
                s.info_log.clear();
                s.ast = Some(ast);
            }
            Err(err) => {
                s.compiled = false;
                s.info_log = err;
                s.ast = None;
            }
        }
        s.compiled
    }

    pub fn get_shader_parameter(&self, id: u32, pname: u32) -> bool {
        if pname == GL_COMPILE_STATUS {
            self.shaders.get(&id).is_some_and(|s| s.compiled)
        } else {
            false
        }
    }

    pub fn get_shader_info_log(&self, id: u32) -> String {
        self.shaders
            .get(&id)
            .map(|s| s.info_log.clone())
            .unwrap_or_default()
    }

    pub fn create_program(&mut self) -> u32 {
        let id = self.alloc_id();
        self.programs.insert(id, GlProgram::default());
        id
    }

    pub fn attach_shader(&mut self, prog_id: u32, shader_id: u32) {
        let Some(kind) = self.shaders.get(&shader_id).map(|s| s.kind) else {
            return;
        };
        if let Some(p) = self.programs.get_mut(&prog_id) {
            if kind == GL_VERTEX_SHADER {
                p.vert = Some(shader_id);
            } else if kind == GL_FRAGMENT_SHADER {
                p.frag = Some(shader_id);
            }
        }
    }

    pub fn link_program(&mut self, prog_id: u32) -> bool {
        let Some(p) = self.programs.get(&prog_id) else {
            return false;
        };
        let v_ast = p
            .vert
            .and_then(|v| self.shaders.get(&v))
            .filter(|s| s.compiled)
            .and_then(|s| s.ast.clone());
        let f_ok = p
            .frag
            .and_then(|f| self.shaders.get(&f))
            .is_some_and(|s| s.compiled && s.ast.is_some());
        let ok = v_ast.is_some() && f_ok;
        if let Some(pm) = self.programs.get_mut(&prog_id) {
            pm.linked = ok;
            if ok {
                pm.info_log.clear();
                if let Some(vs) = v_ast {
                    for decl in &vs.inputs {
                        if let Some(loc) = decl.layout_location {
                            pm.attribs.entry(decl.name.clone()).or_insert(loc);
                        }
                    }
                    let mut next = 0u32;
                    for decl in &vs.inputs {
                        if !pm.attribs.contains_key(&decl.name) {
                            while pm.attribs.values().any(|&v| v == next) {
                                next += 1;
                            }
                            pm.attribs.insert(decl.name.clone(), next);
                            next += 1;
                        }
                    }
                }
            } else {
                pm.info_log = "vertex or fragment shader missing/failed compilation".to_string();
            }
        }
        ok
    }

    pub fn get_program_parameter(&self, prog_id: u32, pname: u32) -> bool {
        if pname == GL_LINK_STATUS {
            self.programs.get(&prog_id).is_some_and(|p| p.linked)
        } else {
            false
        }
    }

    pub fn use_program(&mut self, prog_id: u32) {
        self.active_program = prog_id;
    }

    pub fn get_attrib_location(&mut self, prog_id: u32, name: &str) -> i32 {
        let p = self.programs.entry(prog_id).or_default();
        if let Some(&loc) = p.attribs.get(name) {
            return loc as i32;
        }
        let loc = p.attribs.len() as u32;
        p.attribs.insert(name.to_string(), loc);
        loc as i32
    }

    pub fn get_uniform_location(&mut self, name: &str) -> u32 {
        if let Some((&id, _)) = self.uniform_names.iter().find(|(_, v)| v.as_str() == name) {
            return id;
        }
        let id = self.alloc_id();
        self.uniform_names.insert(id, name.to_string());
        id
    }

    fn set_uniform_val(&mut self, loc: u32, val: Value) {
        let Some(name) = self.uniform_names.get(&loc).cloned() else {
            return;
        };
        if let Some(p) = self.programs.get_mut(&self.active_program) {
            p.uniforms.insert(name, val);
        }
    }

    pub fn uniform_1f(&mut self, loc: u32, x: f32) {
        self.set_uniform_val(loc, Value::Float(x));
    }

    pub fn uniform_1i(&mut self, loc: u32, x: i32) {
        self.set_uniform_val(loc, Value::Int(x));
    }

    pub fn uniform_2f(&mut self, loc: u32, x: f32, y: f32) {
        self.set_uniform_val(loc, Value::Vec2([x, y]));
    }

    pub fn uniform_3f(&mut self, loc: u32, x: f32, y: f32, z: f32) {
        self.set_uniform_val(loc, Value::Vec3([x, y, z]));
    }

    pub fn uniform_4f(&mut self, loc: u32, x: f32, y: f32, z: f32, w: f32) {
        self.set_uniform_val(loc, Value::Vec4([x, y, z, w]));
    }

    pub fn uniform_mat3(&mut self, loc: u32, mat: [f32; 9]) {
        self.set_uniform_val(loc, Value::Mat3(mat));
    }

    pub fn uniform_mat4(&mut self, loc: u32, mat: [f32; 16]) {
        self.set_uniform_val(loc, Value::Mat4(mat));
    }

    pub fn enable_vertex_attrib_array(&mut self, idx: u32) {
        self.attribs.entry(idx).or_default().enabled = true;
    }

    pub fn vertex_attrib_pointer(
        &mut self,
        idx: u32,
        size: usize,
        stride_bytes: usize,
        offset_bytes: usize,
    ) {
        let slot = self.attribs.entry(idx).or_default();
        slot.buffer_id = self.bound_array_buf;
        slot.size = size.clamp(1, 4);
        slot.stride_bytes = stride_bytes;
        slot.offset_bytes = offset_bytes;
    }

    fn read_vert(&self, attr_idx: u32, vert_idx: usize) -> Option<[f32; 4]> {
        let a = self.attribs.get(&attr_idx)?;
        if !a.enabled {
            return None;
        }
        let buf = self.buffers.get(&a.buffer_id)?;
        let elem_stride = if a.stride_bytes == 0 {
            a.size * 4
        } else {
            a.stride_bytes
        };
        let base = a
            .offset_bytes
            .checked_add(vert_idx.checked_mul(elem_stride)?)?;
        let mut out = [0.0, 0.0, 0.0, 1.0];
        for (c, slot) in out.iter_mut().take(a.size).enumerate() {
            let off = base + c * 4;
            let bytes = buf.get(off..off + 4)?;
            *slot = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        Some(out)
    }

    fn clip_to_screen(&self, clip: [f32; 4]) -> (f32, f32, f32, f32) {
        let inv_w = if clip[3].abs() > 1e-6 {
            1.0 / clip[3]
        } else {
            1.0
        };
        let (ndc_x, ndc_y, ndc_z) = (clip[0] * inv_w, clip[1] * inv_w, clip[2] * inv_w);
        let (vx, vy, vw, vh) = self.viewport;
        let sx = vx as f32 + (ndc_x * 0.5 + 0.5) * vw as f32;
        let sy = vy as f32 + (0.5 - ndc_y * 0.5) * vh as f32;
        let sz = ndc_z * 0.5 + 0.5;
        (sx, sy, sz, inv_w)
    }

    fn plot(&mut self, x: i32, y: i32, z: f32, rgba: [f32; 4]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        if self.depth_test && z > self.depth[idx] {
            return;
        }
        self.depth[idx] = z;
        let p = idx * 4;
        let a = rgba[3].clamp(0.0, 1.0);
        let inv = 1.0 - a;
        self.rgba[p] = ((rgba[0].clamp(0.0, 1.0) * a * 255.0) + self.rgba[p] as f32 * inv) as u8;
        self.rgba[p + 1] =
            ((rgba[1].clamp(0.0, 1.0) * a * 255.0) + self.rgba[p + 1] as f32 * inv) as u8;
        self.rgba[p + 2] =
            ((rgba[2].clamp(0.0, 1.0) * a * 255.0) + self.rgba[p + 2] as f32 * inv) as u8;
        self.rgba[p + 3] = 255;
    }

    fn raster_triangle(
        &mut self,
        v0: &ShadeVert,
        v1: &ShadeVert,
        v2: &ShadeVert,
        fs: &CompiledShader,
        fenv: &mut ShaderEnv,
    ) {
        let min_x = v0.sx.min(v1.sx).min(v2.sx).floor().max(0.0) as i32;
        let max_x = v0
            .sx
            .max(v1.sx)
            .max(v2.sx)
            .ceil()
            .min((self.width - 1) as f32) as i32;
        let min_y = v0.sy.min(v1.sy).min(v2.sy).floor().max(0.0) as i32;
        let max_y = v0
            .sy
            .max(v1.sy)
            .max(v2.sy)
            .ceil()
            .min((self.height - 1) as f32) as i32;
        let area = (v1.sx - v0.sx) * (v2.sy - v0.sy) - (v2.sx - v0.sx) * (v1.sy - v0.sy);
        if area.abs() < 1e-4 {
            return;
        }
        let inv_area = 1.0 / area;
        let keys: Vec<String> = fs.inputs.iter().map(|d| d.name.clone()).collect();
        let mut interp = HashMap::with_capacity(keys.len());

        // Exact screen-space barycentric derivatives for dFdx / dFdy / fwidth.
        let dw0_dx = (v1.sy - v2.sy) * inv_area;
        let dw1_dx = (v2.sy - v0.sy) * inv_area;
        let dw2_dx = -(dw0_dx + dw1_dx);
        let dw0_dy = (v2.sx - v1.sx) * inv_area;
        let dw1_dy = (v0.sx - v2.sx) * inv_area;
        let dw2_dy = -(dw0_dy + dw1_dy);
        fenv.d_dx.clear();
        fenv.d_dy.clear();
        for k in &keys {
            let a = v0.varyings.get(k).copied().unwrap_or([0.0; 4]);
            let b = v1.varyings.get(k).copied().unwrap_or([0.0; 4]);
            let c = v2.varyings.get(k).copied().unwrap_or([0.0; 4]);
            let mut dx = [0.0f32; 4];
            let mut dy = [0.0f32; 4];
            for i in 0..4 {
                dx[i] = dw0_dx * a[i] + dw1_dx * b[i] + dw2_dx * c[i];
                dy[i] = dw0_dy * a[i] + dw1_dy * b[i] + dw2_dy * c[i];
            }
            fenv.d_dx.insert(k.clone(), dx);
            fenv.d_dy.insert(k.clone(), dy);
        }

        for y in min_y..=max_y {
            let py = y as f32 + 0.5;
            for x in min_x..=max_x {
                let px = x as f32 + 0.5;
                let w0 = ((v1.sx - px) * (v2.sy - py) - (v2.sx - px) * (v1.sy - py)) * inv_area;
                let w1 = ((v2.sx - px) * (v0.sy - py) - (v0.sx - px) * (v2.sy - py)) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * v0.sz + w1 * v1.sz + w2 * v2.sz;
                if self.depth_test {
                    let idx = (y as usize) * (self.width as usize) + (x as usize);
                    if z > self.depth[idx] {
                        continue;
                    }
                }
                let inv_w_sum = w0 * v0.inv_w + w1 * v1.inv_w + w2 * v2.inv_w;
                let (c0, c1, c2) = if inv_w_sum.abs() > 1e-8 {
                    (
                        (w0 * v0.inv_w) / inv_w_sum,
                        (w1 * v1.inv_w) / inv_w_sum,
                        (w2 * v2.inv_w) / inv_w_sum,
                    )
                } else {
                    (w0, w1, w2)
                };
                interp.clear();
                for k in &keys {
                    let a = v0.varyings.get(k).copied().unwrap_or([0.0; 4]);
                    let b = v1.varyings.get(k).copied().unwrap_or([0.0; 4]);
                    let c = v2.varyings.get(k).copied().unwrap_or([0.0; 4]);
                    interp.insert(
                        k.clone(),
                        [
                            c0 * a[0] + c1 * b[0] + c2 * c[0],
                            c0 * a[1] + c1 * b[1] + c2 * c[1],
                            c0 * a[2] + c1 * b[2] + c2 * c[2],
                            c0 * a[3] + c1 * b[3] + c2 * c[3],
                        ],
                    );
                }
                let frag_coord = [px, self.height as f32 - py, z, inv_w_sum];
                if let Some(rgba) = fenv.run_fragment(fs, &interp, frag_coord) {
                    self.plot(x, y, z, rgba);
                }
            }
        }
    }

    fn raster_line(
        &mut self,
        v0: &ShadeVert,
        v1: &ShadeVert,
        fs: &CompiledShader,
        fenv: &mut ShaderEnv,
    ) {
        let steps = (v1.sx - v0.sx)
            .abs()
            .max((v1.sy - v0.sy).abs())
            .ceil()
            .max(1.0) as i32;
        let keys: Vec<String> = fs.inputs.iter().map(|d| d.name.clone()).collect();
        let mut interp = HashMap::with_capacity(keys.len());
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = (v0.sx + (v1.sx - v0.sx) * t).round() as i32;
            let y = (v0.sy + (v1.sy - v0.sy) * t).round() as i32;
            let z = v0.sz + (v1.sz - v0.sz) * t;
            interp.clear();
            for k in &keys {
                let a = v0.varyings.get(k).copied().unwrap_or([0.0; 4]);
                let b = v1.varyings.get(k).copied().unwrap_or([0.0; 4]);
                interp.insert(
                    k.clone(),
                    [
                        a[0] + (b[0] - a[0]) * t,
                        a[1] + (b[1] - a[1]) * t,
                        a[2] + (b[2] - a[2]) * t,
                        a[3] + (b[3] - a[3]) * t,
                    ],
                );
            }
            if let Some(rgba) =
                fenv.run_fragment(fs, &interp, [x as f32 + 0.5, y as f32 + 0.5, z, 1.0])
            {
                self.plot(x, y, z, rgba);
            }
        }
    }

    pub fn draw_indices(&mut self, mode: u32, indices: &[usize]) {
        let Some(prog) = self.programs.get(&self.active_program) else {
            return;
        };
        if !prog.linked {
            return;
        }
        let (Some(vs_id), Some(fs_id)) = (prog.vert, prog.frag) else {
            return;
        };
        let (Some(vs_ast), Some(fs_ast)) = (
            self.shaders.get(&vs_id).and_then(|s| s.ast.clone()),
            self.shaders.get(&fs_id).and_then(|s| s.ast.clone()),
        ) else {
            return;
        };
        let uniforms = prog.uniforms.clone();
        let attrib_map = prog.attribs.clone();

        // Execute vertex shader per vertex in the pure-Rust GLSL VM.
        let mut venv = ShaderEnv::new(uniforms.clone());
        let mut attrs_buf: HashMap<String, Value> = HashMap::with_capacity(vs_ast.inputs.len());
        let verts: Vec<ShadeVert> = indices
            .iter()
            .map(|&i| {
                attrs_buf.clear();
                for decl in &vs_ast.inputs {
                    let loc = attrib_map
                        .get(&decl.name)
                        .copied()
                        .or(decl.layout_location)
                        .unwrap_or(0);
                    let raw = self.read_vert(loc, i).unwrap_or(match decl.ty {
                        GlslType::Vec4 => [0.0, 0.0, 0.0, 1.0],
                        _ => [0.0; 4],
                    });
                    attrs_buf.insert(decl.name.clone(), Value::from_vec4_for_type(decl.ty, raw));
                }
                let (clip, varyings) = venv.run_vertex(&vs_ast, &attrs_buf);
                let (sx, sy, sz, inv_w) = self.clip_to_screen(clip);
                ShadeVert {
                    sx,
                    sy,
                    sz,
                    inv_w,
                    varyings,
                }
            })
            .collect();

        // Execute fragment shader per rasterized pixel in the pure-Rust GLSL VM.
        let mut fenv = ShaderEnv::new(uniforms);
        for &tid in &self.tex_units {
            if let Some(t) = self.textures.get(&tid) {
                fenv.textures.push(t.clone());
            } else {
                fenv.textures.push(GlTexture {
                    width: 1,
                    height: 1,
                    rgba: vec![0, 0, 0, 255],
                    linear: false,
                    repeat: false,
                });
            }
        }
        match mode {
            GL_POINTS => {
                for v in &verts {
                    if let Some(rgba) =
                        fenv.run_fragment(&fs_ast, &v.varyings, [v.sx, v.sy, v.sz, v.inv_w])
                    {
                        self.plot(v.sx.round() as i32, v.sy.round() as i32, v.sz, rgba);
                    }
                }
            }
            GL_LINES => {
                for pair in verts.as_chunks::<2>().0 {
                    self.raster_line(&pair[0], &pair[1], &fs_ast, &mut fenv);
                }
            }
            GL_TRIANGLES => {
                for tri in verts.as_chunks::<3>().0 {
                    self.raster_triangle(&tri[0], &tri[1], &tri[2], &fs_ast, &mut fenv);
                }
            }
            GL_TRIANGLE_STRIP => {
                for w in verts.windows(3) {
                    self.raster_triangle(&w[0], &w[1], &w[2], &fs_ast, &mut fenv);
                }
            }
            _ => {}
        }
    }

    pub fn draw_arrays(&mut self, mode: u32, first: usize, count: usize) {
        let count = count.min(30_000);
        let indices: Vec<usize> = (first..first + count).collect();
        self.draw_indices(mode, &indices);
    }

    pub fn draw_elements(&mut self, mode: u32, count: usize, elem_type: u32) {
        let count = count.min(30_000);
        let Some(buf) = self.buffers.get(&self.bound_elem_buf) else {
            return;
        };
        let indices: Vec<usize> = if elem_type == 0x1405 {
            // UNSIGNED_INT
            buf.as_chunks::<4>()
                .0
                .iter()
                .take(count)
                .map(|&b| u32::from_le_bytes(b) as usize)
                .collect()
        } else {
            // UNSIGNED_SHORT
            buf.as_chunks::<2>()
                .0
                .iter()
                .take(count)
                .map(|&b| u16::from_le_bytes(b) as usize)
                .collect()
        };
        self.draw_indices(mode, &indices);
    }

    pub fn get_parameter_string(&self, pname: u32) -> &'static str {
        match pname {
            GL_VENDOR => "Cairn Browser",
            GL_RENDERER => "CairnEngine WebGL-GLSL-VM (pure-Rust software shader VM & rasterizer)",
            GL_VERSION if self.is_webgl2 => "WebGL 2.0 (Cairn GLSL-VM)",
            GL_VERSION => "WebGL 1.0 (Cairn GLSL-VM)",
            _ => "",
        }
    }

    pub fn rgba_bytes(&self) -> &[u8] {
        &self.rgba
    }

    pub fn to_decoded_image(&self) -> crate::DecodedImage {
        crate::DecodedImage {
            width: self.width,
            height: self.height,
            rgba: self.rgba.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webgl_rasterizes_depth_tested_triangle_to_rgba() {
        let mut gl = WebGlContext::new(64, 64, true);
        gl.clear_color(0.0, 0.0, 0.0, 1.0);
        gl.clear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        gl.set_depth_test(true);

        let vs = gl.create_shader(GL_VERTEX_SHADER);
        gl.shader_source(
            vs,
            "attribute vec3 pos; varying vec2 vUv; void main() { vUv = pos.xy * 0.5 + 0.5; gl_Position = vec4(pos, 1.0); }".into(),
        );
        assert!(gl.compile_shader(vs), "{}", gl.get_shader_info_log(vs));
        let fs = gl.create_shader(GL_FRAGMENT_SHADER);
        gl.shader_source(
            fs,
            "uniform vec4 uColor; varying vec2 vUv; void main() { gl_FragColor = vec4(uColor.r, uColor.g * max(vUv.y, 0.8), uColor.b, 1.0); }".into(),
        );
        assert!(gl.compile_shader(fs), "{}", gl.get_shader_info_log(fs));
        let prog = gl.create_program();
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        assert!(gl.link_program(prog));
        gl.use_program(prog);
        let ucol = gl.get_uniform_location("uColor");
        gl.uniform_4f(ucol, 0.2, 0.85, 0.6, 1.0);

        let buf = gl.create_buffer();
        gl.bind_buffer(0x8892, buf);
        let verts: [f32; 9] = [-0.8, -0.8, 0.1, 0.8, -0.8, 0.1, 0.0, 0.8, 0.1];
        let mut bytes = Vec::new();
        for v in verts {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        gl.buffer_data_bytes(0x8892, bytes);
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer(0, 3, 12, 0);
        gl.draw_arrays(GL_TRIANGLES, 0, 3);

        let center_idx = (32 * 64 + 32) * 4;
        assert!(gl.rgba_bytes()[center_idx + 1] > 150);
        assert!(gl.rgba_bytes()[center_idx + 2] > 120);
    }

    #[test]
    fn webgl_executes_real_fragment_shader_discard_and_custom_math() {
        let mut gl = WebGlContext::new(32, 32, true);
        gl.clear_color(0.0, 0.0, 0.0, 1.0);
        gl.clear(GL_COLOR_BUFFER_BIT);

        let vs = gl.create_shader(GL_VERTEX_SHADER);
        gl.shader_source(
            vs,
            "#version 300 es\nlayout(location=0) in vec2 aPos; out vec2 vP; void main() { vP = aPos; gl_Position = vec4(aPos, 0.0, 1.0); }".into(),
        );
        assert!(gl.compile_shader(vs), "{}", gl.get_shader_info_log(vs));
        let fs = gl.create_shader(GL_FRAGMENT_SHADER);
        gl.shader_source(
            fs,
            "#version 300 es\nin vec2 vP; out vec4 frag; void main() { if (vP.x < 0.0) { discard; } frag = vec4(1.0, 0.0, 0.0, 1.0); }".into(),
        );
        assert!(gl.compile_shader(fs), "{}", gl.get_shader_info_log(fs));
        let prog = gl.create_program();
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        assert!(gl.link_program(prog));
        gl.use_program(prog);

        let buf = gl.create_buffer();
        gl.bind_buffer(0x8892, buf);
        let quad: [f32; 12] = [
            -1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0,
        ];
        let mut bytes = Vec::new();
        for v in quad {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        gl.buffer_data_bytes(0x8892, bytes);
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer(0, 2, 8, 0);
        gl.draw_arrays(GL_TRIANGLES, 0, 6);

        let left_px = (16 * 32 + 4) * 4;
        let right_px = (16 * 32 + 28) * 4;
        assert_eq!(gl.rgba_bytes()[left_px], 0, "left half should be discarded");
        assert_eq!(gl.rgba_bytes()[right_px], 255, "right half should be red");
    }
}
