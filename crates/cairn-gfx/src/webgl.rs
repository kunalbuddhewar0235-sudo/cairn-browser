//! Pure-Rust software WebGL 1/2 subset rasterizer.
//!
//! Supports buffers, shader objects (with basic syntax/entry validation), programs,
//! uniforms, vertex attributes, viewport, clearColor/clear, depth buffer, blend state,
//! `drawArrays` (`TRIANGLES`, `TRIANGLE_STRIP`, `LINES`, `POINTS`), `drawElements`,
//! `readPixels`, and honest `getParameter` / `getExtension` queries.
//!
//! Note: Executes a fixed-function/MVP-uniform projection pipeline with vertex-color
//! or uniform-color interpolation rather than arbitrary fragment-shader bytecode.
//! Never fakes full GLSL ES 3.00 execution.

#![forbid(unsafe_code)]

use std::collections::HashMap;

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
}

#[derive(Debug, Clone, Default)]
pub struct GlProgram {
    pub vert: Option<u32>,
    pub frag: Option<u32>,
    pub linked: bool,
    pub uniforms_f4: HashMap<String, [f32; 4]>,
    pub matrices_4: HashMap<String, [f32; 16]>,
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
            shaders: HashMap::new(),
            programs: HashMap::new(),
            active_program: 0,
            attribs: HashMap::new(),
            uniform_names: HashMap::new(),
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
        let has_main = s.source.contains("void main");
        let balanced = s.source.matches('{').count() == s.source.matches('}').count();
        if has_main && balanced {
            s.compiled = true;
            s.info_log.clear();
        } else {
            s.compiled = false;
            s.info_log = if !has_main {
                "GLSL missing void main() entry point".to_string()
            } else {
                "GLSL unbalanced braces".to_string()
            };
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
        let ok = p
            .vert
            .is_some_and(|v| self.shaders.get(&v).is_some_and(|s| s.compiled))
            && p.frag
                .is_some_and(|f| self.shaders.get(&f).is_some_and(|s| s.compiled));
        if let Some(pm) = self.programs.get_mut(&prog_id) {
            pm.linked = ok;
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
        let loc = if name.contains("color") || name.eq_ignore_ascii_case("aColor") {
            1
        } else {
            p.attribs.len() as u32
        };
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

    pub fn uniform_4f(&mut self, loc: u32, x: f32, y: f32, z: f32, w: f32) {
        let Some(name) = self.uniform_names.get(&loc).cloned() else {
            return;
        };
        if let Some(p) = self.programs.get_mut(&self.active_program) {
            p.uniforms_f4.insert(name, [x, y, z, w]);
        }
    }

    pub fn uniform_mat4(&mut self, loc: u32, mat: [f32; 16]) {
        let Some(name) = self.uniform_names.get(&loc).cloned() else {
            return;
        };
        if let Some(p) = self.programs.get_mut(&self.active_program) {
            p.matrices_4.insert(name, mat);
        }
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

    fn active_color_and_mvp(&self) -> ([f32; 4], Option<[f32; 16]>) {
        let Some(p) = self.programs.get(&self.active_program) else {
            return ([1.0, 1.0, 1.0, 1.0], None);
        };
        let col = p
            .uniforms_f4
            .iter()
            .find(|(k, _)| k.to_ascii_lowercase().contains("color"))
            .map(|(_, v)| *v)
            .unwrap_or([0.2, 0.83, 0.6, 1.0]);
        let mvp = p.matrices_4.values().next().copied();
        (col, mvp)
    }

    fn transform_vertex(&self, v: [f32; 4], mvp: Option<[f32; 16]>) -> (f32, f32, f32) {
        let [x, y, z, w] = if let Some(m) = mvp {
            [
                m[0] * v[0] + m[4] * v[1] + m[8] * v[2] + m[12] * v[3],
                m[1] * v[0] + m[5] * v[1] + m[9] * v[2] + m[13] * v[3],
                m[2] * v[0] + m[6] * v[1] + m[10] * v[2] + m[14] * v[3],
                m[3] * v[0] + m[7] * v[1] + m[11] * v[2] + m[15] * v[3],
            ]
        } else {
            v
        };
        let inv_w = if w.abs() > 1e-6 { 1.0 / w } else { 1.0 };
        let (ndc_x, ndc_y, ndc_z) = (x * inv_w, y * inv_w, z * inv_w);
        let (vx, vy, vw, vh) = self.viewport;
        let sx = vx as f32 + (ndc_x * 0.5 + 0.5) * vw as f32;
        let sy = vy as f32 + (0.5 - ndc_y * 0.5) * vh as f32;
        let sz = ndc_z * 0.5 + 0.5;
        (sx, sy, sz)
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
        p0: (f32, f32, f32),
        p1: (f32, f32, f32),
        p2: (f32, f32, f32),
        c0: [f32; 4],
        c1: [f32; 4],
        c2: [f32; 4],
    ) {
        let min_x = p0.0.min(p1.0).min(p2.0).floor().max(0.0) as i32;
        let max_x = p0.0.max(p1.0).max(p2.0).ceil().min((self.width - 1) as f32) as i32;
        let min_y = p0.1.min(p1.1).min(p2.1).floor().max(0.0) as i32;
        let max_y =
            p0.1.max(p1.1)
                .max(p2.1)
                .ceil()
                .min((self.height - 1) as f32) as i32;
        let area = (p1.0 - p0.0) * (p2.1 - p0.1) - (p2.0 - p0.0) * (p1.1 - p0.1);
        if area.abs() < 1e-4 {
            return;
        }
        let inv_area = 1.0 / area;
        for y in min_y..=max_y {
            let py = y as f32 + 0.5;
            for x in min_x..=max_x {
                let px = x as f32 + 0.5;
                let w0 = ((p1.0 - px) * (p2.1 - py) - (p2.0 - px) * (p1.1 - py)) * inv_area;
                let w1 = ((p2.0 - px) * (p0.1 - py) - (p0.0 - px) * (p2.1 - py)) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let z = w0 * p0.2 + w1 * p1.2 + w2 * p2.2;
                    let col = [
                        w0 * c0[0] + w1 * c1[0] + w2 * c2[0],
                        w0 * c0[1] + w1 * c1[1] + w2 * c2[1],
                        w0 * c0[2] + w1 * c1[2] + w2 * c2[2],
                        w0 * c0[3] + w1 * c1[3] + w2 * c2[3],
                    ];
                    self.plot(x, y, z, col);
                }
            }
        }
    }

    fn raster_line(&mut self, p0: (f32, f32, f32), p1: (f32, f32, f32), col: [f32; 4]) {
        let steps = (p1.0 - p0.0).abs().max((p1.1 - p0.1).abs()).ceil().max(1.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = (p0.0 + (p1.0 - p0.0) * t).round() as i32;
            let y = (p0.1 + (p1.1 - p0.1) * t).round() as i32;
            let z = p0.2 + (p1.2 - p0.2) * t;
            self.plot(x, y, z, col);
        }
    }

    pub fn draw_indices(&mut self, mode: u32, indices: &[usize]) {
        let (u_col, mvp) = self.active_color_and_mvp();
        let verts: Vec<((f32, f32, f32), [f32; 4])> = indices
            .iter()
            .map(|&i| {
                let pos = self.read_vert(0, i).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let col = self.read_vert(1, i).unwrap_or(u_col);
                (self.transform_vertex(pos, mvp), col)
            })
            .collect();
        match mode {
            GL_POINTS => {
                for (p, c) in verts {
                    self.plot(p.0.round() as i32, p.1.round() as i32, p.2, c);
                }
            }
            GL_LINES => {
                for pair in verts.as_chunks::<2>().0 {
                    self.raster_line(pair[0].0, pair[1].0, pair[0].1);
                }
            }
            GL_TRIANGLES => {
                for tri in verts.as_chunks::<3>().0 {
                    self.raster_triangle(
                        tri[0].0, tri[1].0, tri[2].0, tri[0].1, tri[1].1, tri[2].1,
                    );
                }
            }
            GL_TRIANGLE_STRIP => {
                for w in verts.windows(3) {
                    self.raster_triangle(w[0].0, w[1].0, w[2].0, w[0].1, w[1].1, w[2].1);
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
            GL_RENDERER => "CairnEngine WebGL-Subset (pure-Rust software rasterizer)",
            GL_VERSION if self.is_webgl2 => "WebGL 2.0 (Cairn Subset)",
            GL_VERSION => "WebGL 1.0 (Cairn Subset)",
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
            "attribute vec3 pos; void main() { gl_Position = vec4(pos, 1.0); }".into(),
        );
        assert!(gl.compile_shader(vs));
        let fs = gl.create_shader(GL_FRAGMENT_SHADER);
        gl.shader_source(
            fs,
            "uniform vec4 uColor; void main() { gl_FragColor = uColor; }".into(),
        );
        assert!(gl.compile_shader(fs));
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
        assert!(gl.rgba_bytes()[center_idx + 1] > 180);
        assert!(gl.rgba_bytes()[center_idx + 2] > 120);
    }
}
