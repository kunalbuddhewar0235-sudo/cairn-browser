//! JavaScript bindings for:
//! - Pure-Rust WebGL 1/2 GLSL ES 1.00/3.00 VM (`cairn_gfx::webgl`), incl. textures, structs & derivatives
//! - Real host-backed WebGPU runtime (`cairn_gfx::webgpu`) powered by `naga` WGSL validation + optional `wgpu` Vulkan
//! - Honest W3C EME `org.w3.clearkey` access (rejecting proprietary DRM CDMs)

use boa_engine::object::ObjectInitializer;
use boa_engine::object::builtins::JsArray;
use boa_engine::property::Attribute;
use boa_engine::{Context, JsArgs, JsResult, JsValue, NativeFunction, Source, js_string};
use cairn_gfx::webgl::WebGlContext;
use cairn_gfx::webgpu::{WebGpuDevice, probe_webgpu_adapter};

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

fn read_js_bytes(val: &JsValue, ctx: &mut Context, cap: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let Some(obj) = val.as_object() else {
        return out;
    };
    let len = obj
        .get(js_string!("length"), ctx)
        .ok()
        .and_then(|v| v.to_number(ctx).ok())
        .unwrap_or(0.0) as usize;
    let n = len.min(cap);
    out.reserve(n);
    for i in 0..n {
        let b = obj
            .get(i as u32, ctx)
            .ok()
            .and_then(|v| v.to_number(ctx).ok())
            .unwrap_or(0.0) as u8;
        out.push(b);
    }
    out
}

// --- WebGL host functions ---

fn host_gl_init(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let is_gl2 = args.get_or_undefined(1).to_boolean();
    let w = uarg(args, 2, ctx).clamp(1, 2048);
    let h_px = uarg(args, 3, ctx).clamp(1, 2048);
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
    let (id, x, y, w, h_px) = (
        narg(args, 0, ctx),
        farg(args, 1, ctx) as i32,
        farg(args, 2, ctx) as i32,
        farg(args, 3, ctx) as i32,
        farg(args, 4, ctx) as i32,
    );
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
    let (id, mask) = (narg(args, 0, ctx), uarg(args, 1, ctx));
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.clear(mask);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_enable(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, cap, on) = (
        narg(args, 0, ctx),
        uarg(args, 1, ctx),
        args.get_or_undefined(2).to_boolean(),
    );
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
    let (id, target, bid) = (narg(args, 0, ctx), uarg(args, 1, ctx), uarg(args, 2, ctx));
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.bind_buffer(target, bid);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_buffer_data(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, target) = (narg(args, 0, ctx), uarg(args, 1, ctx));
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

fn host_gl_create_tex(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx);
    let tid = with_host(|h| h.gl_contexts.get_mut(&id).map(WebGlContext::create_texture))
        .flatten()
        .unwrap_or(0);
    Ok(JsValue::from(tid as i32))
}

fn host_gl_active_tex(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, unit) = (narg(args, 0, ctx), uarg(args, 1, ctx));
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.active_texture(unit);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_bind_tex(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, tid) = (narg(args, 0, ctx), uarg(args, 1, ctx));
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.bind_texture(tid);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_tex_image_2d(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, w, h_px) = (narg(args, 0, ctx), uarg(args, 1, ctx), uarg(args, 2, ctx));
    let rgba = read_js_bytes(args.get_or_undefined(3), ctx, 1024 * 1024 * 4);
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.tex_image_2d_rgba(w, h_px, rgba);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_tex_parami(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, pname, param) = (narg(args, 0, ctx), uarg(args, 1, ctx), uarg(args, 2, ctx));
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.tex_parameteri(pname, param);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_create_shader(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, kind) = (narg(args, 0, ctx), uarg(args, 1, ctx));
    let sid = with_host(|h| h.gl_contexts.get_mut(&id).map(|g| g.create_shader(kind)))
        .flatten()
        .unwrap_or(0);
    Ok(JsValue::from(sid as i32))
}

fn host_gl_shader_src(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, sid, src) = (narg(args, 0, ctx), uarg(args, 1, ctx), sarg(args, 2, ctx));
    with_host(|h| {
        if let Some(gl) = h.gl_contexts.get_mut(&id) {
            gl.shader_source(sid, src);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gl_compile_shader(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, sid) = (narg(args, 0, ctx), uarg(args, 1, ctx));
    let ok = with_host(|h| {
        h.gl_contexts
            .get_mut(&id)
            .is_some_and(|g| g.compile_shader(sid))
    })
    .unwrap_or(false);
    Ok(JsValue::from(ok))
}

fn host_gl_shader_param(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, sid, p) = (narg(args, 0, ctx), uarg(args, 1, ctx), uarg(args, 2, ctx));
    let ok = with_host(|h| {
        h.gl_contexts
            .get(&id)
            .is_some_and(|g| g.get_shader_parameter(sid, p))
    })
    .unwrap_or(false);
    Ok(JsValue::from(ok))
}

fn host_gl_shader_log(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (id, sid) = (narg(args, 0, ctx), uarg(args, 1, ctx));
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
    let (id, loc) = (narg(args, 0, ctx), uarg(args, 1, ctx));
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
    let (id, loc) = (narg(args, 0, ctx), uarg(args, 1, ctx));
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
    let (id, loc) = (narg(args, 0, ctx), uarg(args, 1, ctx));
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
    let (id, idx, size, stride, offset) = (
        narg(args, 0, ctx),
        uarg(args, 1, ctx),
        narg(args, 2, ctx),
        narg(args, 3, ctx),
        narg(args, 4, ctx),
    );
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
    let (id, x, y) = (narg(args, 0, ctx), narg(args, 1, ctx), narg(args, 2, ctx));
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

// --- Real host-backed WebGPU functions (`naga` WGSL + `wgpu` Vulkan) ---

fn host_gpu_probe(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let force_fb = args.get_or_undefined(0).to_boolean();
    let Some(info) = probe_webgpu_adapter(force_fb) else {
        return Ok(JsValue::null());
    };
    let obj = ObjectInitializer::new(ctx)
        .property(js_string!("name"), js_string!(info.name), Attribute::all())
        .property(
            js_string!("vendor"),
            JsValue::from(info.vendor as i32),
            Attribute::all(),
        )
        .property(
            js_string!("deviceType"),
            js_string!(info.device_type),
            Attribute::all(),
        )
        .property(
            js_string!("backend"),
            js_string!(info.backend),
            Attribute::all(),
        )
        .property(
            js_string!("isFallbackAdapter"),
            JsValue::from(info.is_fallback),
            Attribute::all(),
        )
        .property(
            js_string!("hasVulkanCompute"),
            JsValue::from(info.has_vulkan_compute),
            Attribute::all(),
        )
        .property(
            js_string!("maxTextureDimension2D"),
            JsValue::from(info.max_texture_dim_2d as i32),
            Attribute::all(),
        )
        .build();
    Ok(obj.into())
}

fn host_gpu_create_device(_: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let force_fb = args.get_or_undefined(0).to_boolean();
    let Ok(dev) = WebGpuDevice::new(force_fb) else {
        return Ok(JsValue::from(0));
    };
    let did = with_host(|h| {
        let id = h.next_gpu_device_id;
        h.next_gpu_device_id = h.next_gpu_device_id.wrapping_add(1).max(1);
        h.gpu_devices.insert(id, dev);
        id
    })
    .unwrap_or(0);
    Ok(JsValue::from(did as i32))
}

fn host_gpu_buf_create(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, sz) = (uarg(args, 0, ctx), narg(args, 1, ctx));
    let bid = with_host(|h| h.gpu_devices.get_mut(&did).map(|d| d.create_buffer(sz)))
        .flatten()
        .unwrap_or(0);
    Ok(JsValue::from(bid as i32))
}

fn host_gpu_buf_write(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, bid, off) = (uarg(args, 0, ctx), uarg(args, 1, ctx), narg(args, 2, ctx));
    let bytes = read_js_bytes(args.get_or_undefined(3), ctx, 1024 * 1024);
    with_host(|h| {
        if let Some(d) = h.gpu_devices.get_mut(&did) {
            d.write_buffer(bid, off, &bytes);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gpu_buf_copy(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, s, so, dst, dof, sz) = (
        uarg(args, 0, ctx),
        uarg(args, 1, ctx),
        narg(args, 2, ctx),
        uarg(args, 3, ctx),
        narg(args, 4, ctx),
        narg(args, 5, ctx),
    );
    with_host(|h| {
        if let Some(d) = h.gpu_devices.get_mut(&did) {
            d.copy_buffer_to_buffer(s, so, dst, dof, sz);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gpu_buf_clear(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, bid, off, sz) = (
        uarg(args, 0, ctx),
        uarg(args, 1, ctx),
        narg(args, 2, ctx),
        narg(args, 3, ctx),
    );
    with_host(|h| {
        if let Some(d) = h.gpu_devices.get_mut(&did) {
            d.clear_buffer(bid, off, sz);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gpu_buf_read(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, bid) = (uarg(args, 0, ctx), uarg(args, 1, ctx));
    let bytes = with_host(|h| h.gpu_devices.get(&did).map(|d| d.read_buffer(bid)))
        .flatten()
        .unwrap_or_default();
    let arr = JsArray::from_iter(bytes.into_iter().map(|b| JsValue::from(b as i32)), ctx);
    Ok(arr.into())
}

fn host_gpu_shader_create(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, code) = (uarg(args, 0, ctx), sarg(args, 1, ctx));
    let sid = with_host(|h| {
        h.gpu_devices
            .get_mut(&did)
            .map(|d| d.create_shader_module(code).0)
    })
    .flatten()
    .unwrap_or(0);
    Ok(JsValue::from(sid as i32))
}

fn host_gpu_shader_diags(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, sid) = (uarg(args, 0, ctx), uarg(args, 1, ctx));
    let diags = with_host(|h| h.gpu_devices.get(&did).map(|d| d.shader_diagnostics(sid)))
        .flatten()
        .unwrap_or_default();
    let mut vals = Vec::with_capacity(diags.len());
    for d in diags {
        vals.push(JsValue::from(js_string!(d.message)));
    }
    Ok(JsArray::from_iter(vals, ctx).into())
}

fn host_gpu_pipe_compute(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, sid, entry) = (uarg(args, 0, ctx), uarg(args, 1, ctx), sarg(args, 2, ctx));
    let pid = with_host(|h| {
        h.gpu_devices
            .get_mut(&did)
            .map(|d| d.create_compute_pipeline(sid, entry))
    })
    .flatten()
    .unwrap_or(0);
    Ok(JsValue::from(pid as i32))
}

fn host_gpu_pipe_render(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, sid, vs, fs) = (
        uarg(args, 0, ctx),
        uarg(args, 1, ctx),
        sarg(args, 2, ctx),
        sarg(args, 3, ctx),
    );
    let pid = with_host(|h| {
        h.gpu_devices
            .get_mut(&did)
            .map(|d| d.create_render_pipeline(sid, vs, fs))
    })
    .flatten()
    .unwrap_or(0);
    Ok(JsValue::from(pid as i32))
}

fn host_gpu_tex_create(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, w, h_px) = (uarg(args, 0, ctx), uarg(args, 1, ctx), uarg(args, 2, ctx));
    let tid = with_host(|h| {
        h.gpu_devices
            .get_mut(&did)
            .map(|d| d.create_texture(w, h_px))
    })
    .flatten()
    .unwrap_or(0);
    Ok(JsValue::from(tid as i32))
}

fn host_gpu_tex_read(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, tid) = (uarg(args, 0, ctx), uarg(args, 1, ctx));
    let px = with_host(|h| {
        h.gpu_devices
            .get(&did)
            .and_then(|d| d.read_texture(tid).map(|(_, _, b)| b.to_vec()))
    })
    .flatten()
    .unwrap_or_default();
    let arr = JsArray::from_iter(px.into_iter().map(|b| JsValue::from(b as i32)), ctx);
    Ok(arr.into())
}

fn host_gpu_bind_canvas(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (canvas_id, did, tid) = (narg(args, 0, ctx), uarg(args, 1, ctx), uarg(args, 2, ctx));
    with_host(|h| {
        if let Some(d) = h.gpu_devices.get_mut(&did) {
            d.set_canvas_texture(tid);
        }
        h.gpu_canvas_map.insert(canvas_id, (did, tid));
    });
    Ok(JsValue::undefined())
}

fn host_gpu_buf_destroy(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, bid) = (uarg(args, 0, ctx), uarg(args, 1, ctx));
    with_host(|h| {
        if let Some(d) = h.gpu_devices.get_mut(&did) {
            d.destroy_buffer(bid);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gpu_tex_destroy(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, tid) = (uarg(args, 0, ctx), uarg(args, 1, ctx));
    with_host(|h| {
        if let Some(d) = h.gpu_devices.get_mut(&did) {
            d.destroy_texture(tid);
        }
    });
    Ok(JsValue::undefined())
}

fn host_gpu_bind_group(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, binding, res_id) = (uarg(args, 0, ctx), uarg(args, 1, ctx), uarg(args, 2, ctx));
    let bg_id = with_host(|h| {
        h.gpu_devices
            .get_mut(&did)
            .map(|d| d.create_bind_group(vec![(binding, res_id)]))
    })
    .flatten()
    .unwrap_or(0);
    Ok(JsValue::from(bg_id as i32))
}

fn host_gpu_device_destroy(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let did = uarg(args, 0, ctx);
    with_host(|h| {
        if let Some(d) = h.gpu_devices.get_mut(&did) {
            d.destroy();
        }
    });
    Ok(JsValue::undefined())
}

fn host_gpu_dispatch(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, pid, bid, wx, wy, wz) = (
        uarg(args, 0, ctx),
        uarg(args, 1, ctx),
        uarg(args, 2, ctx),
        uarg(args, 3, ctx),
        uarg(args, 4, ctx),
        uarg(args, 5, ctx),
    );
    let res = with_host(|h| {
        h.gpu_devices
            .get_mut(&did)
            .map(|d| d.dispatch_compute(pid, bid, (wx, wy, wz)))
    })
    .flatten()
    .unwrap_or_else(|| Err("invalid device id".into()));
    match res {
        Ok(ran) => Ok(JsValue::from(ran)),
        Err(e) => Ok(JsValue::from(js_string!(format!("ERR:{e}")))),
    }
}

fn host_gpu_render_pass(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (did, pid, tid) = (uarg(args, 0, ctx), uarg(args, 1, ctx), uarg(args, 2, ctx));
    let clear = [
        farg(args, 3, ctx) as f64,
        farg(args, 4, ctx) as f64,
        farg(args, 5, ctx) as f64,
        farg(args, 6, ctx) as f64,
    ];
    let verts = uarg(args, 7, ctx);
    let res = with_host(|h| {
        h.gpu_devices
            .get_mut(&did)
            .map(|d| d.render_pass(pid, tid, clear, verts))
    })
    .flatten()
    .unwrap_or_else(|| Err("invalid device id".into()));
    match res {
        Ok(ran_vulkan) => Ok(JsValue::from(ran_vulkan)),
        Err(e) => Ok(JsValue::from(js_string!(format!("ERR:{e}")))),
    }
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
      FLOAT: 0x1406, UNSIGNED_SHORT: 0x1403, UNSIGNED_INT: 0x1405, UNSIGNED_BYTE: 0x1401,
      VERTEX_SHADER: 0x8B31, FRAGMENT_SHADER: 0x8B30,
      COMPILE_STATUS: 0x8B81, LINK_STATUS: 0x8B82,
      VENDOR: 0x1F00, RENDERER: 0x1F01, VERSION: 0x1F02,
      TEXTURE_2D: 0x0DE1, TEXTURE0: 0x84C0, RGBA: 0x1908,
      NEAREST: 0x2600, LINEAR: 0x2601, REPEAT: 0x2901, CLAMP_TO_EDGE: 0x812F,
      TEXTURE_MAG_FILTER: 0x2800, TEXTURE_MIN_FILTER: 0x2801,
      TEXTURE_WRAP_S: 0x2802, TEXTURE_WRAP_T: 0x2803,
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
      createTexture() { return __cairn_gl_create_tex(id); },
      activeTexture(unit) { __cairn_gl_active_tex(id, unit|0); },
      bindTexture(_target, tex) { __cairn_gl_bind_tex(id, tex|0); },
      texImage2D(_t, _lvl, _ifmt, w, h, _b, _fmt, _ty, pixels) {
        __cairn_gl_tex_image_2d(id, w|0, h|0, pixels || []);
      },
      texParameteri(_t, pname, param) { __cairn_gl_tex_parami(id, pname|0, param|0); },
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
function __cairn_gpu_mk_buf(did, desc) {
  const size = Math.max(0, (desc && desc.size) | 0);
  const bid = __cairn_gpu_buf_create(did, size);
  return {
    _id: bid, size, usage: (desc && desc.usage) | 0,
    getMappedRange() { return new Uint8Array(__cairn_gpu_buf_read(did, bid)).buffer; },
    mapAsync() { return Promise.resolve(); },
    unmap() {},
    destroy() { __cairn_gpu_buf_destroy(did, bid); },
  };
}
function __cairn_gpu_mk_tex(did, desc) {
  const sz = (desc && desc.size) || [1, 1];
  const w = (sz.width || sz[0] || 1) | 0;
  const h = (sz.height || sz[1] || 1) | 0;
  const tid = __cairn_gpu_tex_create(did, w, h);
  return {
    _id: tid, width: w, height: h,
    createView() { return { _texId: tid }; },
    readPixels() { return __cairn_gpu_tex_read(did, tid); },
    destroy() { __cairn_gpu_tex_destroy(did, tid); },
  };
}
function __cairn_gpu_mk_device(did, info) {
  let resolveLost = null;
  const lost = new Promise(res => { resolveLost = res; });
  return {
    _id: did,
    label: info.hasVulkanCompute ? 'cairn-wgpu-vulkan-device' : 'cairn-software-fallback-device',
    features: new Set(),
    limits: { maxTextureDimension2D: info.maxTextureDimension2D || 2048 },
    lost,
    onuncapturederror: null,
    queue: {
      writeBuffer(buf, off, data) {
        const u8 = data && data.buffer ? new Uint8Array(data.buffer, data.byteOffset || 0, data.byteLength) : new Uint8Array(data || 0);
        __cairn_gpu_buf_write(did, buf._id, off | 0, u8);
      },
      submit() {},
      onSubmittedWorkDone() { return Promise.resolve(); },
    },
    createBuffer(desc) { return __cairn_gpu_mk_buf(did, desc); },
    createTexture(desc) { return __cairn_gpu_mk_tex(did, desc); },
    createBindGroupLayout(desc) { return { _entries: (desc && desc.entries) || [] }; },
    createPipelineLayout(desc) { return { _layouts: (desc && desc.bindGroupLayouts) || [] }; },
    createBindGroup(desc) {
      const entries = (desc && desc.entries) || [];
      const first = entries[0] || {};
      const res = first.resource || {};
      const rid = (res.buffer && res.buffer._id) || res._texId || 0;
      const bgId = __cairn_gpu_bind_group(did, first.binding | 0, rid | 0);
      return { _id: bgId, _firstBufId: (res.buffer && res.buffer._id) || 0 };
    },
    createShaderModule(desc) {
      const code = String((desc && desc.code) || '');
      const sid = __cairn_gpu_shader_create(did, code);
      return {
        _id: sid, code,
        compilationInfo() {
          const errs = __cairn_gpu_shader_diags(did, sid);
          return Promise.resolve({ messages: errs.map(m => ({ type: 'error', message: m })) });
        },
      };
    },
    createComputePipeline(desc) {
      const comp = desc && desc.compute;
      const sid = comp && comp.module ? comp.module._id : 0;
      const entry = (comp && comp.entryPoint) || 'main';
      return { _id: __cairn_gpu_pipe_compute(did, sid, String(entry)) };
    },
    createRenderPipeline(desc) {
      const vs = desc && desc.vertex;
      const fs = desc && desc.fragment;
      const sid = vs && vs.module ? vs.module._id : 0;
      return { _id: __cairn_gpu_pipe_render(did, sid, String((vs && vs.entryPoint) || 'vs_main'), String((fs && fs.entryPoint) || 'fs_main')) };
    },
    dispatchCompute(pipe, storageBuf, x, y, z) {
      return __cairn_gpu_dispatch(did, pipe._id, storageBuf._id, x || 1, y || 1, z || 1);
    },
    createCommandEncoder() {
      let curPipe = 0;
      let curTex = 0;
      let curBuf = 0;
      let curClear = [0, 0, 0, 1];
      return {
        copyBufferToBuffer(src, so, dst, dof, sz) { __cairn_gpu_buf_copy(did, src._id, so | 0, dst._id, dof | 0, sz | 0); },
        clearBuffer(buf, off, sz) { __cairn_gpu_buf_clear(did, buf._id, off | 0, (sz === undefined ? buf.size : sz) | 0); },
        beginComputePass() {
          return {
            setPipeline(p) { curPipe = p._id; },
            setBindGroup(_idx, bg) { if (bg && bg._firstBufId) curBuf = bg._firstBufId; },
            dispatchWorkgroups(x, y, z) { if (curPipe && curBuf) __cairn_gpu_dispatch(did, curPipe, curBuf, x || 1, y || 1, z || 1); },
            end() {},
          };
        },
        beginRenderPass(rpDesc) {
          const ca = rpDesc && rpDesc.colorAttachments && rpDesc.colorAttachments[0];
          curTex = (ca && ca.view && ca.view._texId) || 0;
          const cv = ca && ca.clearValue;
          if (cv) curClear = [cv.r || 0, cv.g || 0, cv.b || 0, cv.a === undefined ? 1 : cv.a];
          return {
            setPipeline(p) { curPipe = p._id; },
            setBindGroup() {},
            draw(vc) { if (curPipe && curTex) __cairn_gpu_render_pass(did, curPipe, curTex, curClear[0], curClear[1], curClear[2], curClear[3], vc | 0); },
            end() {},
          };
        },
        finish() { return {}; },
      };
    },
    destroy() {
      __cairn_gpu_device_destroy(did);
      if (resolveLost) {
        const fn = resolveLost;
        resolveLost = null;
        fn({ reason: 'destroyed', message: 'GPUDevice.destroy() called' });
      }
    },
  };
}
globalThis.__cairn_make_webgpu_ctx = function(canvasId) {
  let boundDev = null;
  let boundTex = null;
  return {
    configure(cfg) {
      boundDev = cfg && cfg.device;
      if (boundDev) {
        boundTex = boundDev.createTexture({ size: [300, 150] });
        __cairn_gpu_bind_canvas(canvasId, boundDev._id, boundTex._id);
      }
    },
    getCurrentTexture() { return boundTex; },
  };
};
globalThis.navigator.gpu = {
  getPreferredCanvasFormat() { return 'rgba8unorm'; },
  requestAdapter(opts) {
    const force = Boolean(opts && opts.forceFallbackAdapter);
    const info = __cairn_gpu_probe(force);
    if (!info) return Promise.resolve(null);
    return Promise.resolve({
      name: info.name,
      isFallbackAdapter: info.isFallbackAdapter,
      hasVulkanCompute: info.hasVulkanCompute,
      features: new Set(),
      limits: { maxTextureDimension2D: info.maxTextureDimension2D },
      requestDevice() {
        const did = __cairn_gpu_create_device(force);
        return Promise.resolve(__cairn_gpu_mk_device(did, info));
      },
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

fn register_gl_hosts(ctx: &mut Context) -> JsResult<()> {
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
    reg(ctx, "__cairn_gl_create_tex", host_gl_create_tex, 1)?;
    reg(ctx, "__cairn_gl_active_tex", host_gl_active_tex, 2)?;
    reg(ctx, "__cairn_gl_bind_tex", host_gl_bind_tex, 2)?;
    reg(ctx, "__cairn_gl_tex_image_2d", host_gl_tex_image_2d, 4)?;
    reg(ctx, "__cairn_gl_tex_parami", host_gl_tex_parami, 3)?;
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
    Ok(())
}

fn register_gpu_hosts(ctx: &mut Context) -> JsResult<()> {
    let reg = |ctx: &mut Context,
               n: &str,
               f: fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>,
               l: usize|
     -> JsResult<()> {
        ctx.register_global_builtin_callable(js_string!(n), l, NativeFunction::from_fn_ptr(f))?;
        Ok(())
    };
    reg(ctx, "__cairn_gpu_probe", host_gpu_probe, 1)?;
    reg(ctx, "__cairn_gpu_create_device", host_gpu_create_device, 1)?;
    reg(ctx, "__cairn_gpu_buf_create", host_gpu_buf_create, 2)?;
    reg(ctx, "__cairn_gpu_buf_write", host_gpu_buf_write, 4)?;
    reg(ctx, "__cairn_gpu_buf_copy", host_gpu_buf_copy, 6)?;
    reg(ctx, "__cairn_gpu_buf_clear", host_gpu_buf_clear, 4)?;
    reg(ctx, "__cairn_gpu_buf_read", host_gpu_buf_read, 2)?;
    reg(ctx, "__cairn_gpu_buf_destroy", host_gpu_buf_destroy, 2)?;
    reg(ctx, "__cairn_gpu_shader_create", host_gpu_shader_create, 2)?;
    reg(ctx, "__cairn_gpu_shader_diags", host_gpu_shader_diags, 2)?;
    reg(ctx, "__cairn_gpu_pipe_compute", host_gpu_pipe_compute, 3)?;
    reg(ctx, "__cairn_gpu_pipe_render", host_gpu_pipe_render, 4)?;
    reg(ctx, "__cairn_gpu_tex_create", host_gpu_tex_create, 3)?;
    reg(ctx, "__cairn_gpu_tex_read", host_gpu_tex_read, 2)?;
    reg(ctx, "__cairn_gpu_tex_destroy", host_gpu_tex_destroy, 2)?;
    reg(ctx, "__cairn_gpu_bind_group", host_gpu_bind_group, 3)?;
    reg(ctx, "__cairn_gpu_bind_canvas", host_gpu_bind_canvas, 3)?;
    reg(
        ctx,
        "__cairn_gpu_device_destroy",
        host_gpu_device_destroy,
        1,
    )?;
    reg(ctx, "__cairn_gpu_dispatch", host_gpu_dispatch, 6)?;
    reg(ctx, "__cairn_gpu_render_pass", host_gpu_render_pass, 8)?;
    Ok(())
}

fn host_ensure_webgl(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    register_gl_hosts(ctx)?;
    ctx.eval(Source::from_bytes(WEBGL_JS))?;
    Ok(JsValue::undefined())
}

fn host_ensure_webgpu(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    register_gpu_hosts(ctx)?;
    ctx.eval(Source::from_bytes(WEBGPU_JS))?;
    Ok(JsValue::undefined())
}

fn host_ensure_eme(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    ctx.eval(Source::from_bytes(EME_JS))?;
    Ok(JsValue::undefined())
}

const LAZY_SHIM_JS: &str = r#"
(function(g) {
  g.__cairn_make_webgl = function(id, isGl2) {
    __cairn_ensure_webgl();
    return g.__cairn_make_webgl(id, isGl2);
  };
  g.__cairn_make_webgpu_ctx = function(id) {
    __cairn_ensure_webgpu();
    return g.__cairn_make_webgpu_ctx(id);
  };
  Object.defineProperty(g.navigator, 'gpu', {
    configurable: true, enumerable: true,
    get() {
      delete g.navigator.gpu;
      __cairn_ensure_webgpu();
      return g.navigator.gpu;
    },
  });
  Object.defineProperty(g.navigator, 'requestMediaKeySystemAccess', {
    configurable: true, enumerable: true,
    get() {
      delete g.navigator.requestMediaKeySystemAccess;
      __cairn_ensure_eme();
      return g.navigator.requestMediaKeySystemAccess;
    },
  });
})(globalThis);
"#;

pub fn install_webgl_and_gpu(ctx: &mut Context) -> JsResult<()> {
    ctx.register_global_builtin_callable(
        js_string!("__cairn_ensure_webgl"),
        0,
        NativeFunction::from_fn_ptr(host_ensure_webgl),
    )?;
    ctx.register_global_builtin_callable(
        js_string!("__cairn_ensure_webgpu"),
        0,
        NativeFunction::from_fn_ptr(host_ensure_webgpu),
    )?;
    ctx.register_global_builtin_callable(
        js_string!("__cairn_ensure_eme"),
        0,
        NativeFunction::from_fn_ptr(host_ensure_eme),
    )?;
    ctx.eval(Source::from_bytes(LAZY_SHIM_JS))?;
    Ok(())
}
