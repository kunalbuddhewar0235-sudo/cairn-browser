//! JavaScript bindings for pure-Rust software WebGL 1/2 subset (`cairn_gfx::webgl`)
//! and honest `navigator.gpu` WebGPU adapter probe (`cairn_gfx::vulkan_backend_status`).

use boa_engine::object::builtins::JsArray;
use boa_engine::{Context, JsArgs, JsResult, JsValue, NativeFunction, Source, js_string};
use cairn_gfx::vulkan_backend_status;
use cairn_gfx::webgl::WebGlContext;

use crate::{narg, sarg, with_host};

fn farg(args: &[JsValue], idx: usize, ctx: &mut Context) -> f32 {
    args.get_or_undefined(idx).to_number(ctx).unwrap_or(0.0) as f32
}

fn uarg(args: &[JsValue], idx: usize, ctx: &mut Context) -> u32 {
    args.get_or_undefined(idx)
        .to_number(ctx)
        .unwrap_or(0.0)
        .max(0.0) as u32
}

fn host_gl_init(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let is_gl2 = args.get_or_undefined(1).to_boolean();
    let w = (uarg(args, 2, ctx)).clamp(1, 2048);
    let h_px = (uarg(args, 3, ctx)).clamp(1, 2048);
    with_host(|h| {
        let cw = h
            .dom
            .element(cairn_dom::NodeId(id))
            .and_then(|e| e.get_attr("width"))
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(w)
            .clamp(1, 2048);
        let ch = h
            .dom
            .element(cairn_dom::NodeId(id))
            .and_then(|e| e.get_attr("height"))
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(h_px)
            .clamp(1, 2048);
        h.gl_contexts
            .entry(id)
            .or_insert_with(|| WebGlContext::new(cw, ch, is_gl2));
    });
    Ok(JsValue::from(id as i32))
}

fn host_gl_viewport(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let x = farg(args, 1, ctx) as i32;
    let y = farg(args, 2, ctx) as i32;
    let w = farg(args, 3, ctx) as i32;
    let h_px = farg(args, 4, ctx) as i32;
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.viewport(x, y, w, h_px);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_clear_color(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let (r, g, b, a) = (
        farg(args, 1, ctx),
        farg(args, 2, ctx),
        farg(args, 3, ctx),
        farg(args, 4, ctx),
    );
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.clear_color(r, g, b, a);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_clear(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let mask = uarg(args, 1, ctx);
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.clear(mask);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_enable(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let cap = uarg(args, 1, ctx);
    let on = args.get_or_undefined(2).to_boolean();
    if cap == cairn_gfx::webgl::GL_DEPTH_TEST {
        with_host(|h| {
            if let Some(gl) = h.gl_contexts.get_mut(&id) {
                gl.set_depth_test(on);
            }
        });
    }
    Ok(JsValue::undefined())
}

fn host_gl_create_buffer(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let bid = with_host(|h| h.gl_contexts.get_mut(&id).map(WebGlContext::create_buffer))
        .flatten()
        .unwrap_or(0);
    Ok(JsValue::from(bid as i32))
}

fn host_gl_bind_buffer(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let target = uarg(args, 1, ctx);
    let bid = uarg(args, 2, ctx);
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.bind_buffer(target, bid);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_buffer_data(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let target = uarg(args, 1, ctx);
    let is_u16 = args.get_or_undefined(3).to_boolean();
    let mut bytes = Vec::new();
    if let Some(obj) = args.get_or_undefined(2).as_object() {
        let len = obj
            .get(js_string!("length"), ctx)?
            .to_number(ctx)
            .unwrap_or(0.0) as usize;
        let cap = len.min(256 * 1024);
        bytes.reserve(cap * if is_u16 { 2 } else { 4 });
        for i in 0..cap {
            let n = obj.get(i as u32, ctx)?.to_number(ctx).unwrap_or(0.0);
            if is_u16 {
                bytes.extend_from_slice(&(n as u16).to_le_bytes());
            } else {
                bytes.extend_from_slice(&(n as f32).to_le_bytes());
            }
        }
    }
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.buffer_data_bytes(target, bytes);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_create_shader(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let kind = uarg(args, 1, ctx);
    let sid = with_host(|h| h.gl_contexts.get_mut(&id).map(|g| g.create_shader(kind)))
        .flatten()
        .unwrap_or(0);
    Ok(JsValue::from(sid as i32))
}

fn host_gl_shader_src(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let sid = uarg(args, 1, ctx);
    let src = sarg(args, 2, ctx);
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.shader_source(sid, src);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_compile_shader(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let sid = uarg(args, 1, ctx);
    let ok = with_host(|h| {
        h.gl_contexts
            .get_mut(&id)
            .is_some_and(|g| g.compile_shader(sid))
    })
    .unwrap_or(false);
    Ok(JsValue::from(ok))
}

fn host_gl_shader_param(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let sid = uarg(args, 1, ctx);
    let p = uarg(args, 2, ctx);
    let ok = with_host(|h| {
        h.gl_contexts
            .get(&id)
            .is_some_and(|g| g.get_shader_parameter(sid, p))
    })
    .unwrap_or(false);
    Ok(JsValue::from(ok))
}

fn host_gl_shader_log(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let sid = uarg(args, 1, ctx);
    let s = with_host(|h| {
        h.gl_contexts
            .get(&id)
            .map(|g| g.get_shader_info_log(sid))
            .unwrap_or_default()
    })
    .unwrap_or_default();
    Ok(JsValue::from(js_string!(s)))
}

fn host_gl_create_prog(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let pid = with_host(|h| h.gl_contexts.get_mut(&id).map(WebGlContext::create_program))
        .flatten()
        .unwrap_or(0);
    Ok(JsValue::from(pid as i32))
}

fn host_gl_attach(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, pid, sid) = (narg(args, 0, ctx), uarg(args, 1, ctx), uarg(args, 2, ctx));
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.attach_shader(pid, sid);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_link(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, pid) = (narg(args, 0, ctx), uarg(args, 1, ctx));
    let ok = with_host(|h| {
        h.gl_contexts
            .get_mut(&id)
            .is_some_and(|g| g.link_program(pid))
    })
    .unwrap_or(false);
    Ok(JsValue::from(ok))
}

fn host_gl_prog_param(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, pid, p) = (narg(args, 0, ctx), uarg(args, 1, ctx), uarg(args, 2, ctx));
    let ok = with_host(|h| {
        h.gl_contexts
            .get(&id)
            .is_some_and(|g| g.get_program_parameter(pid, p))
    })
    .unwrap_or(false);
    Ok(JsValue::from(ok))
}

fn host_gl_use_prog(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, pid) = (narg(args, 0, ctx), uarg(args, 1, ctx));
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.use_program(pid);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_attrib_loc(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, pid, name) = (narg(args, 0, ctx), uarg(args, 1, ctx), sarg(args, 2, ctx));
    let loc = with_host(|h| {
        h.gl_contexts
            .get_mut(&id)
            .map(|g| g.get_attrib_location(pid, &name))
    })
    .flatten()
    .unwrap_or(-1);
    Ok(JsValue::from(loc))
}

fn host_gl_uniform_loc(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, name) = (narg(args, 0, ctx), sarg(args, 1, ctx));
    let loc = with_host(|h| {
        h.gl_contexts
            .get_mut(&id)
            .map(|g| g.get_uniform_location(&name))
    })
    .flatten()
    .unwrap_or(0);
    Ok(JsValue::from(loc as i32))
}

fn host_gl_uniform_1f(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, loc, x) = (narg(args, 0, ctx), uarg(args, 1, ctx), farg(args, 2, ctx));
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.uniform_1f(loc, x);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_uniform_1i(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, loc, x) = (
        narg(args, 0, ctx),
        uarg(args, 1, ctx),
        farg(args, 2, ctx) as i32,
    );
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.uniform_1i(loc, x);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_uniform_2f(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, loc, x, y) = (
        narg(args, 0, ctx),
        uarg(args, 1, ctx),
        farg(args, 2, ctx),
        farg(args, 3, ctx),
    );
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.uniform_2f(loc, x, y);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_uniform_3f(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, loc, x, y, z) = (
        narg(args, 0, ctx),
        uarg(args, 1, ctx),
        farg(args, 2, ctx),
        farg(args, 3, ctx),
        farg(args, 4, ctx),
    );
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.uniform_3f(loc, x, y, z);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_uniform_4f(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let loc = uarg(args, 1, ctx);
    let (x, y, z, w) = (
        farg(args, 2, ctx),
        farg(args, 3, ctx),
        farg(args, 4, ctx),
        farg(args, 5, ctx),
    );
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.uniform_4f(loc, x, y, z, w);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_uniform_mat3(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let loc = uarg(args, 1, ctx);
    let mut mat = [0.0f32; 9];
    if let Some(obj) = args.get_or_undefined(2).as_object() {
        for (i, slot) in mat.iter_mut().enumerate() {
            *slot = obj.get(i as u32, ctx)?.to_number(ctx).unwrap_or(0.0) as f32;
        }
    }
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.uniform_mat3(loc, mat);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_uniform_mat4(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let loc = uarg(args, 1, ctx);
    let mut mat = [0.0f32; 16];
    if let Some(obj) = args.get_or_undefined(2).as_object() {
        for (i, slot) in mat.iter_mut().enumerate() {
            *slot = obj.get(i as u32, ctx)?.to_number(ctx).unwrap_or(0.0) as f32;
        }
    }
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.uniform_mat4(loc, mat);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_enable_attrib(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, idx) = (narg(args, 0, ctx), uarg(args, 1, ctx));
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.enable_vertex_attrib_array(idx);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_attrib_ptr(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let idx = uarg(args, 1, ctx);
    let size = narg(args, 2, ctx);
    let stride = narg(args, 3, ctx);
    let offset = narg(args, 4, ctx);
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.vertex_attrib_pointer(idx, size, stride, offset);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_draw_arrays(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, mode, first, count) = (
        narg(args, 0, ctx),
        uarg(args, 1, ctx),
        narg(args, 2, ctx),
        narg(args, 3, ctx),
    );
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.draw_arrays(mode, first, count);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_draw_elements(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, mode, count, ty) = (
        narg(args, 0, ctx),
        uarg(args, 1, ctx),
        narg(args, 2, ctx),
        uarg(args, 3, ctx),
    );
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.draw_elements(mode, count, ty);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_param_str(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, p) = (narg(args, 0, ctx), uarg(args, 1, ctx));
    let s = with_host(|h| {
        h.gl_contexts
            .get(&id)
            .map(|g| g.get_parameter_string(p))
            .unwrap_or("")
    })
    .unwrap_or("");
    Ok(JsValue::from(js_string!(s)))
}

fn host_gl_read_pixels(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let x = narg(args, 1, ctx);
    let y = narg(args, 2, ctx);
    let w = narg(args, 3, ctx).min(256);
    let h_px = narg(args, 4, ctx).min(256);
    let mut out = vec![0u8; w * h_px * 4];
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get(&id) {
            let src = gl.rgba_bytes();
            let gw = gl.width as usize;
            let gh = gl.height as usize;
            for r in 0..h_px {
                if y + r >= gh {
                    break;
                }
                for c in 0..w {
                    if x + c >= gw {
                        break;
                    }
                    let si = ((y + r) * gw + (x + c)) * 4;
                    let di = (r * w + c) * 4;
                    out[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
        }
    });
    let arr = JsArray::from_iter(out.into_iter().map(|b| JsValue::from(b as i32)), ctx);
    Ok(arr.into())
}

fn host_gpu_status(_: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    Ok(JsValue::from(js_string!(vulkan_backend_status())))
}

const WEBGL_JS: &str = r#"
(function(g) {
  g.__cairn_make_webgl = function(id, isGl2) {
    __cairn_gl_init(id, isGl2, 300, 150);
    return {
      POINTS: 0, LINES: 1, TRIANGLES: 4, TRIANGLE_STRIP: 5,
      DEPTH_BUFFER_BIT: 0x0100, COLOR_BUFFER_BIT: 0x4000, DEPTH_TEST: 0x0B71,
      ARRAY_BUFFER: 0x8892, ELEMENT_ARRAY_BUFFER: 0x8893,
      STATIC_DRAW: 0x88E4, DYNAMIC_DRAW: 0x88E8,
      FLOAT: 0x1406, UNSIGNED_SHORT: 0x1403, UNSIGNED_INT: 0x1405,
      VERTEX_SHADER: 0x8B31, FRAGMENT_SHADER: 0x8B30,
      COMPILE_STATUS: 0x8B81, LINK_STATUS: 0x8B82,
      VENDOR: 0x1F00, RENDERER: 0x1F01, VERSION: 0x1F02,
      viewport(x, y, w, h) { __cairn_gl_viewport(id, +x, +y, +w, +h); },
      clearColor(r, gg, b, a) { __cairn_gl_clear_color(id, +r, +gg, +b, +a); },
      clear(mask) { __cairn_gl_clear(id, mask|0); },
      enable(cap) { __cairn_gl_enable(id, cap|0, true); },
      disable(cap) { __cairn_gl_enable(id, cap|0, false); },
      blendFunc() {},
      createBuffer() { return __cairn_gl_create_buffer(id); },
      bindBuffer(target, buf) { __cairn_gl_bind_buffer(id, target|0, buf|0); },
      bufferData(target, data, _usage) {
        const isU16 = (data && data.BYTES_PER_ELEMENT === 2);
        __cairn_gl_buffer_data(id, target|0, data, isU16);
      },
      createShader(t) { return __cairn_gl_create_shader(id, t|0); },
      shaderSource(s, src) { __cairn_gl_shader_src(id, s|0, String(src)); },
      compileShader(s) { return __cairn_gl_compile_shader(id, s|0); },
      getShaderParameter(s, p) { return __cairn_gl_shader_param(id, s|0, p|0); },
      getShaderInfoLog(s) { return __cairn_gl_shader_log(id, s|0); },
      createProgram() { return __cairn_gl_create_prog(id); },
      attachShader(p, s) { __cairn_gl_attach(id, p|0, s|0); },
      linkProgram(p) { return __cairn_gl_link(id, p|0); },
      getProgramParameter(p, pm) { return __cairn_gl_prog_param(id, p|0, pm|0); },
      useProgram(p) { __cairn_gl_use_prog(id, p|0); },
      getAttribLocation(p, name) { return __cairn_gl_attrib_loc(id, p|0, String(name)); },
      getUniformLocation(_p, name) { return __cairn_gl_uniform_loc(id, String(name)); },
      uniform1f(loc, x) { __cairn_gl_uniform_1f(id, loc|0, +x); },
      uniform1i(loc, x) { __cairn_gl_uniform_1i(id, loc|0, x|0); },
      uniform2f(loc, x, y) { __cairn_gl_uniform_2f(id, loc|0, +x, +y); },
      uniform3f(loc, x, y, z) { __cairn_gl_uniform_3f(id, loc|0, +x, +y, +z); },
      uniform4f(loc, x, y, z, w) { __cairn_gl_uniform_4f(id, loc|0, +x, +y, +z, +w); },
      uniformMatrix3fv(loc, _t, val) { __cairn_gl_uniform_mat3(id, loc|0, val); },
      uniformMatrix4fv(loc, _t, val) { __cairn_gl_uniform_mat4(id, loc|0, val); },
      enableVertexAttribArray(idx) { __cairn_gl_enable_attrib(id, idx|0); },
      vertexAttribPointer(idx, sz, _ty, _norm, stride, off) { __cairn_gl_attrib_ptr(id, idx|0, sz|0, stride|0, off|0); },
      drawArrays(mode, first, count) { __cairn_gl_draw_arrays(id, mode|0, first|0, count|0); },
      drawElements(mode, count, ty, _off) { __cairn_gl_draw_elements(id, mode|0, count|0, ty|0); },
      readPixels(x, y, w, h, _fmt, _ty, dest) {
        const px = __cairn_gl_read_pixels(id, x|0, y|0, w|0, h|0);
        if (dest) { for (let i = 0; i < Math.min(dest.length, px.length); i++) dest[i] = px[i]; }
        return px;
      },
      getParameter(p) { return __cairn_gl_param_str(id, p|0); },
      getExtension() { return null; },
    };
  };
})(globalThis);
"#;

const WEBGPU_JS: &str = r#"
function __cairn_mk_gpu_buf(desc) {
  const size = Math.max(0, (desc && desc.size) | 0);
  const bytes = new Uint8Array(size);
  return {
    size, usage: (desc && desc.usage) | 0, _bytes: bytes,
    getMappedRange() { return bytes.buffer; },
    mapAsync() { return Promise.resolve(); },
    unmap() {},
    destroy() {},
  };
}
function __cairn_mk_gpu_shader(desc) {
  const code = String((desc && desc.code) || '');
  const ok = code.includes('@vertex') || code.includes('@fragment') || code.includes('@compute');
  return {
    code,
    compilationInfo() {
      const msgs = ok ? [] : [{ type: 'error', message: 'WGSL missing entry point' }];
      return Promise.resolve({ messages: msgs });
    },
  };
}
function __cairn_mk_gpu_enc() {
  const recorded = [];
  return {
    copyBufferToBuffer(src, so, dst, doff, sz) {
      recorded.push({ kind: 'copy', so, doff, sz });
      dst._bytes.set(src._bytes.subarray(so | 0, (so | 0) + (sz | 0)), doff | 0);
    },
    beginRenderPass() { return { setPipeline() {}, setVertexBuffer() {}, draw() {}, end() {} }; },
    beginComputePass() { return { setPipeline() {}, dispatchWorkgroups() {}, end() {} }; },
    finish() { return { recorded }; },
  };
}
function __cairn_mk_gpu_device(ready) {
  const ops = [];
  return {
    label: ready ? 'cairn-wgpu-device' : 'cairn-software-fallback-device',
    queue: {
      writeBuffer(buf, off, data) {
        const src = data && data.buffer ? new Uint8Array(data.buffer, data.byteOffset || 0, data.byteLength) : new Uint8Array(data || 0);
        buf._bytes.set(src.subarray(0, Math.max(0, buf.size - (off | 0))), off | 0);
      },
      submit(cmds) { ops.push(...(cmds || [])); },
    },
    createBuffer: __cairn_mk_gpu_buf,
    createShaderModule: __cairn_mk_gpu_shader,
    createRenderPipeline(desc) { return { _desc: desc }; },
    createComputePipeline(desc) { return { _desc: desc }; },
    createCommandEncoder: __cairn_mk_gpu_enc,
    destroy() {},
  };
}
globalThis.navigator.gpu = {
  getPreferredCanvasFormat() { return 'rgba8unorm'; },
  requestAdapter(opts) {
    const status = __cairn_gpu_status();
    const ready = status.startsWith('wgpu_vulkan_ready:');
    const isCpu = status.includes(':Cpu');
    if (!ready && !(opts && opts.forceFallbackAdapter)) {
      return Promise.resolve(null);
    }
    return Promise.resolve({
      name: ready ? status : 'cairn-webgpu-software-fallback',
      isFallbackAdapter: !ready || isCpu,
      features: new Set(),
      limits: { maxTextureDimension2D: ready ? 8192 : 2048 },
      requestDevice() { return Promise.resolve(__cairn_mk_gpu_device(ready)); },
    });
  },
};
"#;

const EME_JS: &str = r#"
globalThis.navigator.requestMediaKeySystemAccess = function(keySystem, _configs) {
  const ks = String(keySystem || '').toLowerCase().trim();
  if (ks === 'org.w3.clearkey') {
    return Promise.resolve({
      keySystem: 'org.w3.clearkey',
      createMediaKeys() {
        return Promise.resolve({
          createSession() {
            return {
              generateRequest() { return Promise.resolve(); },
              update() { return Promise.resolve(); },
              close() { return Promise.resolve(); },
            };
          },
        });
      },
    });
  }
  return Promise.reject(new Error('NotSupportedError: proprietary DRM key system unavailable without licensed CDM'));
};
"#;

pub fn install_webgl_and_gpu(ctx: &mut Context) -> JsResult<()> {
    let reg = |ctx: &mut Context,
               n: &str,
               f: fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>,
               l: usize|
     -> JsResult<()> {
        ctx.register_global_builtin_callable(js_string!(n), l, NativeFunction::from_fn_ptr(f))?;
        Ok(())
    };
    reg(ctx, "__cairn_gl_init", host_gl_init, 4)?;
    reg(ctx, "__cairn_gl_viewport", host_gl_viewport, 5)?;
    reg(ctx, "__cairn_gl_clear_color", host_gl_clear_color, 5)?;
    reg(ctx, "__cairn_gl_clear", host_gl_clear, 2)?;
    reg(ctx, "__cairn_gl_enable", host_gl_enable, 3)?;
    reg(ctx, "__cairn_gl_create_buffer", host_gl_create_buffer, 1)?;
    reg(ctx, "__cairn_gl_bind_buffer", host_gl_bind_buffer, 3)?;
    reg(ctx, "__cairn_gl_buffer_data", host_gl_buffer_data, 4)?;
    reg(ctx, "__cairn_gl_create_shader", host_gl_create_shader, 2)?;
    reg(ctx, "__cairn_gl_shader_src", host_gl_shader_src, 3)?;
    reg(ctx, "__cairn_gl_compile_shader", host_gl_compile_shader, 2)?;
    reg(ctx, "__cairn_gl_shader_param", host_gl_shader_param, 3)?;
    reg(ctx, "__cairn_gl_shader_log", host_gl_shader_log, 2)?;
    reg(ctx, "__cairn_gl_create_prog", host_gl_create_prog, 1)?;
    reg(ctx, "__cairn_gl_attach", host_gl_attach, 3)?;
    reg(ctx, "__cairn_gl_link", host_gl_link, 2)?;
    reg(ctx, "__cairn_gl_prog_param", host_gl_prog_param, 3)?;
    reg(ctx, "__cairn_gl_use_prog", host_gl_use_prog, 2)?;
    reg(ctx, "__cairn_gl_attrib_loc", host_gl_attrib_loc, 3)?;
    reg(ctx, "__cairn_gl_uniform_loc", host_gl_uniform_loc, 2)?;
    reg(ctx, "__cairn_gl_uniform_1f", host_gl_uniform_1f, 3)?;
    reg(ctx, "__cairn_gl_uniform_1i", host_gl_uniform_1i, 3)?;
    reg(ctx, "__cairn_gl_uniform_2f", host_gl_uniform_2f, 4)?;
    reg(ctx, "__cairn_gl_uniform_3f", host_gl_uniform_3f, 5)?;
    reg(ctx, "__cairn_gl_uniform_4f", host_gl_uniform_4f, 6)?;
    reg(ctx, "__cairn_gl_uniform_mat3", host_gl_uniform_mat3, 3)?;
    reg(ctx, "__cairn_gl_uniform_mat4", host_gl_uniform_mat4, 3)?;
    reg(ctx, "__cairn_gl_enable_attrib", host_gl_enable_attrib, 2)?;
    reg(ctx, "__cairn_gl_attrib_ptr", host_gl_attrib_ptr, 5)?;
    reg(ctx, "__cairn_gl_draw_arrays", host_gl_draw_arrays, 4)?;
    reg(ctx, "__cairn_gl_draw_elements", host_gl_draw_elements, 4)?;
    reg(ctx, "__cairn_gl_param_str", host_gl_param_str, 2)?;
    reg(ctx, "__cairn_gl_read_pixels", host_gl_read_pixels, 5)?;
    reg(ctx, "__cairn_gpu_status", host_gpu_status, 0)?;
    ctx.eval(Source::from_bytes(WEBGL_JS))?;
    ctx.eval(Source::from_bytes(WEBGPU_JS))?;
    ctx.eval(Source::from_bytes(EME_JS))?;
    Ok(())
}
