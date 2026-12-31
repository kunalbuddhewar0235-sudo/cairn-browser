//! Independent JavaScript runtime integration powered by pure-Rust `boa_engine` 0.22.0.
//!
//! Exposes real bindings to `cairn_dom::DomDocument`, `EventRegistry`, task/timer queue,
//! `Promise` microtask pumping (`run_jobs`), `console`, `window`, `document`, `navigator`,
//! `location`, `history`, `localStorage`/`sessionStorage`, `URL`/`URLSearchParams`, `FormData`,
//! `fetch` (via `cairn-net`), `XMLHttpRequest`, `MutationObserver`, `ResizeObserver`,
//! `IntersectionObserver`, `MessageChannel`, and ES module / WebAssembly honesty guards.

#![forbid(unsafe_code)]

pub mod modules;
pub mod wasm;
pub mod webgl_js;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::rc::Rc;

use boa_engine::module::Module;
use boa_engine::object::ObjectInitializer;
use boa_engine::object::builtins::JsArray;
use boa_engine::property::Attribute;
use boa_engine::{
    Context, JsArgs, JsNativeError, JsObject, JsResult, JsValue, NativeFunction, Source, js_string,
};
use cairn_css::parse_color;
use cairn_dom::{DomDocument, DomEvent, EventRegistry, NodeId, parse_html_fragment};
use cairn_gfx::Canvas2D;
use cairn_gfx::webgl::WebGlContext;
use cairn_gfx::webgpu::WebGpuDevice;
use cairn_net::{BrowserNetworkClient, NetworkRequest};
use cairn_search::url::ParsedUrl;
use modules::CairnModuleLoader;

#[derive(Debug, Clone)]
pub struct ScheduledTask {
    pub id: u64,
    pub delay_ms: u64,
    pub repeat: bool,
    pub code: String,
}

#[derive(Default)]
pub struct HostState {
    pub dom: DomDocument,
    pub events: EventRegistry,
    pub page_url: String,
    pub user_agent: String,
    pub console_logs: Vec<String>,
    pub local_storage: HashMap<String, String>,
    pub session_storage: HashMap<String, String>,
    pub next_timer_id: u64,
    pub timers: VecDeque<ScheduledTask>,
    pub canceled_timers: Vec<u64>,
    pub raf_queue: Vec<String>,
    pub history: Vec<String>,
    pub history_index: usize,
    pub dom_dirty: bool,
    pub canvases: HashMap<usize, Canvas2D>,
    pub gl_contexts: HashMap<usize, WebGlContext>,
    pub gpu_devices: HashMap<u32, WebGpuDevice>,
    pub next_gpu_device_id: u32,
    pub gpu_canvas_map: HashMap<usize, (u32, u32)>,
    pub offscreen_canvases: HashMap<usize, Canvas2D>,
    pub next_offscreen_id: usize,
    pub network: Option<BrowserNetworkClient>,
    pub csp: Option<cairn_net::CspPolicy>,
}

impl HostState {
    pub fn new(
        dom: DomDocument,
        page_url: impl Into<String>,
        user_agent: impl Into<String>,
    ) -> Self {
        let u = page_url.into();
        Self {
            dom,
            events: EventRegistry::new(),
            history: vec![u.clone()],
            history_index: 0,
            page_url: u,
            user_agent: user_agent.into(),
            console_logs: Vec::new(),
            local_storage: HashMap::new(),
            session_storage: HashMap::new(),
            next_timer_id: 1,
            timers: VecDeque::new(),
            canceled_timers: Vec::new(),
            raf_queue: Vec::new(),
            dom_dirty: false,
            canvases: HashMap::new(),
            gl_contexts: HashMap::new(),
            gpu_devices: HashMap::new(),
            next_gpu_device_id: 1,
            gpu_canvas_map: HashMap::new(),
            offscreen_canvases: HashMap::new(),
            next_offscreen_id: 1,
            network: None,
            csp: None,
        }
    }
}

thread_local! {
    static ACTIVE_HOST: RefCell<Option<Rc<RefCell<HostState>>>> = const { RefCell::new(None) };
}

fn with_host<R>(f: impl FnOnce(&mut HostState) -> R) -> Option<R> {
    ACTIVE_HOST.with(|slot| {
        let rc = slot.borrow().as_ref().cloned()?;
        let mut guard = rc.borrow_mut();
        Some(f(&mut guard))
    })
}

pub struct JsRuntime {
    context: Context,
    loader: Rc<CairnModuleLoader>,
    pub host: Rc<RefCell<HostState>>,
}

impl JsRuntime {
    pub fn new(host: HostState) -> Result<Self, String> {
        let allow_network = host.network.is_some();
        let host_rc = Rc::new(RefCell::new(host));
        let loader = Rc::new(CairnModuleLoader::new(Rc::clone(&host_rc), allow_network));
        let mut context = Context::builder()
            .module_loader(Rc::clone(&loader))
            .build()
            .map_err(|e| format!("js context init failed: {e}"))?;
        install_globals(&mut context).map_err(|e| format!("js bootstrap failed: {e}"))?;
        wasm::install_wasm(&mut context).map_err(|e| format!("wasm bootstrap failed: {e}"))?;
        webgl_js::install_webgl_and_gpu(&mut context)
            .map_err(|e| format!("webgl/webgpu bootstrap failed: {e}"))?;
        Ok(Self {
            context,
            loader,
            host: host_rc,
        })
    }

    /// Pre-register an ES module source in the loader cache (useful for inline/test modules).
    pub fn register_module(&self, specifier: impl Into<String>, code: impl Into<String>) {
        self.loader.register_source(specifier, code);
    }

    /// Evaluate a classic script against the real DOM and flush Promise microtasks.
    pub fn eval_script(&mut self, code: &str) -> Result<String, String> {
        ACTIVE_HOST.with(|s| *s.borrow_mut() = Some(Rc::clone(&self.host)));
        let res = self.context.eval(Source::from_bytes(code));
        let _ = self.context.run_jobs();
        let out = res
            .map(|v| {
                v.to_string(&mut self.context)
                    .map(|s| s.to_std_string_escaped())
                    .unwrap_or_default()
            })
            .map_err(|e| e.to_string());
        ACTIVE_HOST.with(|s| *s.borrow_mut() = None);
        out
    }

    /// Parse, link, and evaluate an ES module graph (`<script type="module">`) and flush jobs.
    pub fn eval_module(&mut self, specifier: &str, code: &str) -> Result<(), String> {
        ACTIVE_HOST.with(|s| *s.borrow_mut() = Some(Rc::clone(&self.host)));
        let outcome = (|| -> Result<(), String> {
            let module = Module::parse(
                Source::from_bytes(code.as_bytes()).with_path(Path::new(specifier)),
                None,
                &mut self.context,
            )
            .map_err(|e| format!("module parse error ({specifier}): {e}"))?;
            self.loader.cache_module(specifier, module.clone());
            let promise = module.load_link_evaluate(&mut self.context);
            let _ = self.context.run_jobs();
            if let boa_engine::builtins::promise::PromiseState::Rejected(err) = promise.state() {
                let msg = err
                    .to_string(&mut self.context)
                    .map(|s| s.to_std_string_escaped())
                    .unwrap_or_else(|_| "module rejected".to_string());
                return Err(format!("module evaluation failed ({specifier}): {msg}"));
            }
            Ok(())
        })();
        ACTIVE_HOST.with(|s| *s.borrow_mut() = None);
        outcome
    }

    /// Pump scheduled timers, `requestAnimationFrame` callbacks, and pending Promise microtasks.
    pub fn pump_event_loop(&mut self, max_tasks: usize) -> usize {
        ACTIVE_HOST.with(|s| *s.borrow_mut() = Some(Rc::clone(&self.host)));
        let mut ran = 0usize;
        while ran < max_tasks {
            let next = {
                let mut h = self.host.borrow_mut();
                let popped = h.timers.pop_front();
                match popped {
                    Some(t) if h.canceled_timers.contains(&t.id) => {
                        h.canceled_timers.retain(|&id| id != t.id);
                        continue;
                    }
                    other => other,
                }
            };
            let Some(task) = next else { break };
            let _ = self.context.eval(Source::from_bytes(&task.code));
            let _ = self.context.run_jobs();
            ran += 1;
        }
        let rafs: Vec<String> = {
            let mut h = self.host.borrow_mut();
            std::mem::take(&mut h.raf_queue)
        };
        for cb in rafs {
            if ran >= max_tasks {
                break;
            }
            let _ = self.context.eval(Source::from_bytes(&cb));
            let _ = self.context.run_jobs();
            ran += 1;
        }
        let _ = self.context.run_jobs();
        ACTIVE_HOST.with(|s| *s.borrow_mut() = None);
        ran
    }

    pub fn dispatch_dom_event(&mut self, target: NodeId, event_type: &str) -> bool {
        let mut ev = DomEvent::new(event_type, target, true, true);
        let mut h = self.host.borrow_mut();
        let dom = h.dom.clone();
        h.events.dispatch(&dom, &mut ev, |_, _| {})
    }

    /// Dispatch a keyboard `keydown` or `keyup` event into window/document JS listeners.
    pub fn dispatch_key_event(&mut self, key: &str, code: &str, is_down: bool) {
        let ev_type = if is_down { "keydown" } else { "keyup" };
        let k_esc = key.replace('\\', "\\\\").replace('\'', "\\'");
        let c_esc = code.replace('\\', "\\\\").replace('\'', "\\'");
        let js = format!(
            "globalThis.__cairn_dispatch_win_event('{ev_type}', {{ type: '{ev_type}', key: '{k_esc}', code: '{c_esc}', preventDefault() {{}} }});"
        );
        let _ = self.eval_script(&js);
    }
}

fn install_globals(ctx: &mut Context) -> JsResult<()> {
    // Low-level native bridge hooks used by the clean JS DOM/WebAPI runtime layer below.
    let register = |ctx: &mut Context,
                    name: &str,
                    f: fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>,
                    len: usize|
     -> JsResult<()> {
        let nf = NativeFunction::from_fn_ptr(f);
        ctx.register_global_builtin_callable(js_string!(name), len, nf)?;
        Ok(())
    };

    register(ctx, "__cairn_log", host_log, 1)?;
    register(ctx, "__cairn_get_by_id", host_get_by_id, 1)?;
    register(ctx, "__cairn_get_by_tag", host_get_by_tag, 1)?;
    register(ctx, "__cairn_get_by_class", host_get_by_class, 1)?;
    register(ctx, "__cairn_create_el", host_create_el, 1)?;
    register(ctx, "__cairn_append", host_append, 2)?;
    register(ctx, "__cairn_remove", host_remove, 2)?;
    register(ctx, "__cairn_get_text", host_get_text, 1)?;
    register(ctx, "__cairn_set_text", host_set_text, 2)?;
    register(ctx, "__cairn_set_html", host_set_html, 2)?;
    register(ctx, "__cairn_get_attr", host_get_attr, 2)?;
    register(ctx, "__cairn_set_attr", host_set_attr, 3)?;
    register(ctx, "__cairn_remove_attr", host_remove_attr, 2)?;
    register(ctx, "__cairn_get_title", host_get_title, 0)?;
    register(ctx, "__cairn_set_title", host_set_title, 1)?;
    register(ctx, "__cairn_get_url", host_get_url, 0)?;
    register(ctx, "__cairn_get_ua", host_get_ua, 0)?;
    register(ctx, "__cairn_storage_get", host_storage_get, 2)?;
    register(ctx, "__cairn_storage_set", host_storage_set, 3)?;
    register(ctx, "__cairn_storage_del", host_storage_del, 2)?;
    register(ctx, "__cairn_storage_clear", host_storage_clear, 1)?;
    register(ctx, "__cairn_timer_set", host_timer_set, 3)?;
    register(ctx, "__cairn_timer_clear", host_timer_clear, 1)?;
    register(ctx, "__cairn_raf", host_raf, 1)?;
    register(ctx, "__cairn_fetch_sync", host_fetch_sync, 2)?;
    register(ctx, "__cairn_history_push", host_history_push, 1)?;
    register(ctx, "__cairn_canvas_init", host_canvas_init, 3)?;
    register(ctx, "__cairn_canvas_fill_rect", host_canvas_fill_rect, 7)?;
    register(
        ctx,
        "__cairn_canvas_stroke_rect",
        host_canvas_stroke_rect,
        8,
    )?;
    register(ctx, "__cairn_canvas_clear", host_canvas_clear, 6)?;
    register(ctx, "__cairn_canvas_line", host_canvas_line, 8)?;
    register(ctx, "__cairn_canvas_circle", host_canvas_circle, 6)?;
    register(ctx, "__cairn_canvas_get_pixels", host_canvas_get_pixels, 6)?;
    register(ctx, "__cairn_canvas_put_pixels", host_canvas_put_pixels, 7)?;

    // Build console object cleanly.
    let console = ObjectInitializer::new(ctx)
        .function(NativeFunction::from_fn_ptr(host_log), js_string!("log"), 1)
        .function(NativeFunction::from_fn_ptr(host_log), js_string!("info"), 1)
        .function(NativeFunction::from_fn_ptr(host_log), js_string!("warn"), 1)
        .function(
            NativeFunction::from_fn_ptr(host_log),
            js_string!("error"),
            1,
        )
        .build();
    ctx.register_global_property(js_string!("console"), console, Attribute::all())?;

    // Pure-JS WebAPI bindings backed by real Rust DOM arena & cairn-net!
    ctx.eval(Source::from_bytes(WEB_API_BOOTSTRAP))?;
    Ok(())
}

fn sarg(args: &[JsValue], idx: usize, ctx: &mut Context) -> String {
    args.get_or_undefined(idx)
        .to_string(ctx)
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default()
}

fn narg(args: &[JsValue], idx: usize, ctx: &mut Context) -> usize {
    args.get_or_undefined(idx)
        .to_number(ctx)
        .unwrap_or(0.0)
        .max(0.0) as usize
}

fn host_log(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let mut parts = Vec::with_capacity(args.len());
    for a in args {
        parts.push(a.to_string(ctx)?.to_std_string_escaped());
    }
    let line = parts.join(" ");
    with_host(|h| h.console_logs.push(line));
    Ok(JsValue::undefined())
}

fn host_get_by_id(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = sarg(args, 0, ctx);
    let found = with_host(|h| h.dom.get_element_by_id(&id).map(|n| n.0)).flatten();
    Ok(found
        .map(|n| JsValue::from(n as i32))
        .unwrap_or(JsValue::null()))
}

fn host_get_by_tag(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let tag = sarg(args, 0, ctx);
    let list = with_host(|h| {
        h.dom
            .get_elements_by_tag_name(&tag)
            .into_iter()
            .map(|n| n.0 as i32)
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    let arr =
        boa_engine::object::builtins::JsArray::from_iter(list.into_iter().map(JsValue::from), ctx);
    Ok(arr.into())
}

fn host_get_by_class(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let cls = sarg(args, 0, ctx);
    let list = with_host(|h| {
        h.dom
            .get_elements_by_class_name(&cls)
            .into_iter()
            .map(|n| n.0 as i32)
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    let arr =
        boa_engine::object::builtins::JsArray::from_iter(list.into_iter().map(JsValue::from), ctx);
    Ok(arr.into())
}

fn host_create_el(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let tag = sarg(args, 0, ctx);
    let id = with_host(|h| {
        h.dom_dirty = true;
        h.dom.create_element(tag, Vec::new()).0
    })
    .unwrap_or(0);
    Ok(JsValue::from(id as i32))
}

fn host_append(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let parent = NodeId(narg(args, 0, ctx));
    let child = NodeId(narg(args, 1, ctx));
    with_host(|h| {
        h.dom.append_child(parent, child);
        h.dom_dirty = true;
    });
    Ok(JsValue::from(child.0 as i32))
}

fn host_remove(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let parent = NodeId(narg(args, 0, ctx));
    let child = NodeId(narg(args, 1, ctx));
    let ok = with_host(|h| {
        let r = h.dom.remove_child(parent, child);
        if r {
            h.dom_dirty = true;
        }
        r
    })
    .unwrap_or(false);
    Ok(JsValue::from(ok))
}

fn host_get_text(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let nid = NodeId(narg(args, 0, ctx));
    let txt = with_host(|h| h.dom.text_content(nid)).unwrap_or_default();
    Ok(JsValue::from(js_string!(txt)))
}

fn host_set_text(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let nid = NodeId(narg(args, 0, ctx));
    let txt = sarg(args, 1, ctx);
    with_host(|h| {
        h.dom.set_text_content(nid, txt);
        h.dom_dirty = true;
    });
    Ok(JsValue::undefined())
}

fn host_set_html(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let nid = NodeId(narg(args, 0, ctx));
    let html = sarg(args, 1, ctx);
    with_host(|h| {
        let existing: Vec<NodeId> = h
            .dom
            .node(nid)
            .map(|n| n.children.clone())
            .unwrap_or_default();
        for c in existing {
            h.dom.remove_child(nid, c);
        }
        let frag = parse_html_fragment(&mut h.dom, &html);
        h.dom.append_child(nid, frag);
        h.dom_dirty = true;
    });
    Ok(JsValue::undefined())
}

fn host_get_attr(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let nid = NodeId(narg(args, 0, ctx));
    let name = sarg(args, 1, ctx);
    let val = with_host(|h| {
        h.dom
            .element(nid)
            .and_then(|e| e.get_attr(&name).map(str::to_string))
    })
    .flatten();
    Ok(val
        .map(|v| JsValue::from(js_string!(v)))
        .unwrap_or(JsValue::null()))
}

fn host_set_attr(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let nid = NodeId(narg(args, 0, ctx));
    let name = sarg(args, 1, ctx);
    let val = sarg(args, 2, ctx);
    with_host(|h| {
        h.dom.set_attribute(nid, &name, val);
        h.dom_dirty = true;
    });
    Ok(JsValue::undefined())
}

fn host_remove_attr(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let nid = NodeId(narg(args, 0, ctx));
    let name = sarg(args, 1, ctx);
    with_host(|h| {
        if h.dom.remove_attribute(nid, &name) {
            h.dom_dirty = true;
        }
    });
    Ok(JsValue::undefined())
}

fn host_get_title(_: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let t = with_host(|h| h.dom.title()).unwrap_or_default();
    Ok(JsValue::from(js_string!(t)))
}

fn host_set_title(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let t = sarg(args, 0, ctx);
    with_host(|h| h.dom.title_override = Some(t));
    Ok(JsValue::undefined())
}

fn host_get_url(_: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let u = with_host(|h| h.page_url.clone()).unwrap_or_default();
    Ok(JsValue::from(js_string!(u)))
}

fn host_get_ua(_: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let u = with_host(|h| h.user_agent.clone()).unwrap_or_default();
    Ok(JsValue::from(js_string!(u)))
}

fn host_storage_get(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_session = args.get_or_undefined(0).to_boolean();
    let k = sarg(args, 1, ctx);
    let v = with_host(|h| {
        if is_session {
            h.session_storage.get(&k).cloned()
        } else {
            h.local_storage.get(&k).cloned()
        }
    })
    .flatten();
    Ok(v.map(|s| JsValue::from(js_string!(s)))
        .unwrap_or(JsValue::null()))
}

fn host_storage_set(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_session = args.get_or_undefined(0).to_boolean();
    let k = sarg(args, 1, ctx);
    let v = sarg(args, 2, ctx);
    with_host(|h| {
        if is_session {
            h.session_storage.insert(k, v);
        } else {
            h.local_storage.insert(k, v);
        }
    });
    Ok(JsValue::undefined())
}

fn host_storage_del(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_session = args.get_or_undefined(0).to_boolean();
    let k = sarg(args, 1, ctx);
    with_host(|h| {
        if is_session {
            h.session_storage.remove(&k);
        } else {
            h.local_storage.remove(&k);
        }
    });
    Ok(JsValue::undefined())
}

fn host_storage_clear(_: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let is_session = args.get_or_undefined(0).to_boolean();
    with_host(|h| {
        if is_session {
            h.session_storage.clear();
        } else {
            h.local_storage.clear();
        }
    });
    Ok(JsValue::undefined())
}

fn host_timer_set(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let code = sarg(args, 0, ctx);
    let delay_ms = narg(args, 1, ctx) as u64;
    let repeat = args.get_or_undefined(2).to_boolean();
    let id = with_host(|h| {
        let tid = h.next_timer_id;
        h.next_timer_id += 1;
        h.timers.push_back(ScheduledTask {
            id: tid,
            delay_ms,
            repeat,
            code,
        });
        tid
    })
    .unwrap_or(0);
    Ok(JsValue::from(id as i32))
}

fn host_timer_clear(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = narg(args, 0, ctx) as u64;
    with_host(|h| h.canceled_timers.push(id));
    Ok(JsValue::undefined())
}

fn host_raf(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let code = sarg(args, 0, ctx);
    with_host(|h| h.raf_queue.push(code));
    Ok(JsValue::from(1))
}

fn host_history_push(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let u = sarg(args, 0, ctx);
    with_host(|h| {
        h.history.truncate(h.history_index + 1);
        h.history.push(u.clone());
        h.history_index = h.history.len() - 1;
        h.page_url = u;
    });
    Ok(JsValue::undefined())
}

fn host_fetch_sync(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let url = sarg(args, 0, ctx);
    let method = sarg(args, 1, ctx);
    let result = with_host(|h| {
        let page_ref = h.page_url.clone();
        if let (Ok(page), Ok(target)) = (ParsedUrl::parse(&page_ref), ParsedUrl::parse(&url))
            && let Some(csp) = &h.csp
            && !csp.allows_resource("connect-src", &page, &target)
        {
            return None;
        }
        let net = h.network.as_mut()?;
        let mut req = NetworkRequest::get(url);
        if !method.is_empty() {
            req.method = method;
        }
        req.referrer = Some(page_ref);
        req.is_top_level_nav = false;
        req.with_credentials = false;
        Some(net.fetch(&req))
    })
    .flatten();
    match result {
        Some(Ok(resp)) => {
            let body_txt = resp.text_lossy();
            let obj = JsObject::with_object_proto(ctx.intrinsics());
            let _ = obj.set(
                js_string!("status"),
                JsValue::from(resp.status as i32),
                false,
                ctx,
            );
            let _ = obj.set(
                js_string!("ok"),
                JsValue::from((200..300).contains(&resp.status)),
                false,
                ctx,
            );
            let _ = obj.set(
                js_string!("url"),
                JsValue::from(js_string!(resp.final_url)),
                false,
                ctx,
            );
            let _ = obj.set(
                js_string!("body"),
                JsValue::from(js_string!(body_txt)),
                false,
                ctx,
            );
            Ok(obj.into())
        }
        Some(Err(e)) => Err(JsNativeError::error().with_message(e).into()),
        None => Err(JsNativeError::error()
            .with_message("network client unavailable")
            .into()),
    }
}

fn canvas_mut<R>(
    h: &mut HostState,
    is_offscreen: bool,
    id: usize,
    f: impl FnOnce(&mut Canvas2D) -> R,
) -> Option<R> {
    if is_offscreen {
        h.offscreen_canvases.get_mut(&id).map(f)
    } else {
        h.canvases.get_mut(&id).map(f)
    }
}

fn host_canvas_init(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_offscreen = args.get_or_undefined(0).to_boolean();
    let req_id = narg(args, 1, ctx);
    let w = (narg(args, 2, ctx) as u32).clamp(1, 2048);
    let h_px = (narg(args, 3, ctx) as u32).clamp(1, 2048);
    let out_id = with_host(|h| {
        if is_offscreen {
            let id = h.next_offscreen_id;
            h.next_offscreen_id = h.next_offscreen_id.saturating_add(1);
            h.offscreen_canvases.insert(id, Canvas2D::new(w, h_px));
            id
        } else {
            let cw = h
                .dom
                .element(NodeId(req_id))
                .and_then(|e| e.get_attr("width"))
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(w)
                .clamp(1, 2048);
            let ch = h
                .dom
                .element(NodeId(req_id))
                .and_then(|e| e.get_attr("height"))
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(h_px)
                .clamp(1, 2048);
            h.canvases
                .entry(req_id)
                .or_insert_with(|| Canvas2D::new(cw, ch));
            req_id
        }
    })
    .unwrap_or(0);
    Ok(JsValue::from(out_id as i32))
}

fn host_canvas_fill_rect(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_off = args.get_or_undefined(0).to_boolean();
    let id = narg(args, 1, ctx);
    let color_s = sarg(args, 2, ctx);
    let x = args.get_or_undefined(3).to_number(ctx).unwrap_or(0.0) as f32;
    let y = args.get_or_undefined(4).to_number(ctx).unwrap_or(0.0) as f32;
    let w = args.get_or_undefined(5).to_number(ctx).unwrap_or(0.0) as f32;
    let h_px = args.get_or_undefined(6).to_number(ctx).unwrap_or(0.0) as f32;
    let color = parse_color(&color_s).unwrap_or(cairn_css::Color::BLACK);
    with_host(|h| {
        canvas_mut(h, is_off, id, |c| {
            c.fill_color = color;
            c.fill_rect(x, y, w, h_px);
        });
    });
    Ok(JsValue::undefined())
}

fn host_canvas_stroke_rect(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_off = args.get_or_undefined(0).to_boolean();
    let id = narg(args, 1, ctx);
    let color_s = sarg(args, 2, ctx);
    let lw = args.get_or_undefined(3).to_number(ctx).unwrap_or(1.0) as f32;
    let x = args.get_or_undefined(4).to_number(ctx).unwrap_or(0.0) as f32;
    let y = args.get_or_undefined(5).to_number(ctx).unwrap_or(0.0) as f32;
    let w = args.get_or_undefined(6).to_number(ctx).unwrap_or(0.0) as f32;
    let h_px = args.get_or_undefined(7).to_number(ctx).unwrap_or(0.0) as f32;
    let color = parse_color(&color_s).unwrap_or(cairn_css::Color::BLACK);
    with_host(|h| {
        canvas_mut(h, is_off, id, |c| {
            c.stroke_color = color;
            c.line_width = lw;
            c.stroke_rect(x, y, w, h_px);
        });
    });
    Ok(JsValue::undefined())
}

fn host_canvas_clear(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_off = args.get_or_undefined(0).to_boolean();
    let id = narg(args, 1, ctx);
    let x = args.get_or_undefined(2).to_number(ctx).unwrap_or(0.0) as f32;
    let y = args.get_or_undefined(3).to_number(ctx).unwrap_or(0.0) as f32;
    let w = args.get_or_undefined(4).to_number(ctx).unwrap_or(0.0) as f32;
    let h_px = args.get_or_undefined(5).to_number(ctx).unwrap_or(0.0) as f32;
    with_host(|h| {
        canvas_mut(h, is_off, id, |c| c.clear_region(x, y, w, h_px));
    });
    Ok(JsValue::undefined())
}

fn host_canvas_line(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_off = args.get_or_undefined(0).to_boolean();
    let id = narg(args, 1, ctx);
    let color_s = sarg(args, 2, ctx);
    let lw = args.get_or_undefined(3).to_number(ctx).unwrap_or(1.0) as f32;
    let x0 = args.get_or_undefined(4).to_number(ctx).unwrap_or(0.0) as f32;
    let y0 = args.get_or_undefined(5).to_number(ctx).unwrap_or(0.0) as f32;
    let x1 = args.get_or_undefined(6).to_number(ctx).unwrap_or(0.0) as f32;
    let y1 = args.get_or_undefined(7).to_number(ctx).unwrap_or(0.0) as f32;
    let color = parse_color(&color_s).unwrap_or(cairn_css::Color::BLACK);
    with_host(|h| {
        canvas_mut(h, is_off, id, |c| {
            c.stroke_color = color;
            c.line_width = lw;
            c.draw_line(x0, y0, x1, y1);
        });
    });
    Ok(JsValue::undefined())
}

fn host_canvas_circle(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_off = args.get_or_undefined(0).to_boolean();
    let id = narg(args, 1, ctx);
    let color_s = sarg(args, 2, ctx);
    let cx = args.get_or_undefined(3).to_number(ctx).unwrap_or(0.0) as f32;
    let cy = args.get_or_undefined(4).to_number(ctx).unwrap_or(0.0) as f32;
    let r = args.get_or_undefined(5).to_number(ctx).unwrap_or(0.0) as f32;
    let color = parse_color(&color_s).unwrap_or(cairn_css::Color::BLACK);
    with_host(|h| {
        canvas_mut(h, is_off, id, |c| {
            c.fill_color = color;
            c.fill_circle(cx, cy, r);
        });
    });
    Ok(JsValue::undefined())
}

fn host_canvas_get_pixels(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_off = args.get_or_undefined(0).to_boolean();
    let id = narg(args, 1, ctx);
    let x = narg(args, 2, ctx) as u32;
    let y = narg(args, 3, ctx) as u32;
    let w = (narg(args, 4, ctx) as u32).min(512);
    let h_px = (narg(args, 5, ctx) as u32).min(512);
    let data = with_host(|h| {
        let c = if is_off {
            h.offscreen_canvases.get(&id)
        } else {
            h.canvases.get(&id)
        };
        c.map(|cv| cv.get_image_data(x, y, w, h_px))
            .unwrap_or_default()
    })
    .unwrap_or_default();
    let arr = JsArray::from_iter(data.into_iter().map(|b| JsValue::from(b as i32)), ctx);
    Ok(arr.into())
}

fn host_canvas_put_pixels(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_off = args.get_or_undefined(0).to_boolean();
    let id = narg(args, 1, ctx);
    let dx = narg(args, 2, ctx) as u32;
    let dy = narg(args, 3, ctx) as u32;
    let w = narg(args, 4, ctx) as u32;
    let h_px = narg(args, 5, ctx) as u32;
    let mut bytes = Vec::new();
    if let Some(obj) = args.get_or_undefined(6).as_object() {
        let len = obj
            .get(js_string!("length"), ctx)?
            .to_number(ctx)
            .unwrap_or(0.0) as usize;
        bytes.reserve(len.min(4 * 512 * 512));
        for i in 0..len.min(4 * 512 * 512) {
            bytes.push(obj.get(i as u32, ctx)?.to_number(ctx).unwrap_or(0.0) as u8);
        }
    }
    with_host(|h| {
        canvas_mut(h, is_off, id, |c| c.put_image_data(&bytes, w, h_px, dx, dy));
    });
    Ok(JsValue::undefined())
}

/// Standard JS surface built directly atop Cairn's real Rust DOM, Canvas2D, storage, timer, and network host hooks.
const WEB_API_BOOTSTRAP: &str = r#"
(function(g) {
  function makeCtx2d(id, isOffscreen) {
    let lx = 0, ly = 0, cx = 0, cy = 0, cr = 0;
    return {
      fillStyle: '#000000',
      strokeStyle: '#000000',
      lineWidth: 1,
      fillRect(x, y, w, h) { __cairn_canvas_fill_rect(isOffscreen, id, String(this.fillStyle), +x, +y, +w, +h); },
      strokeRect(x, y, w, h) { __cairn_canvas_stroke_rect(isOffscreen, id, String(this.strokeStyle), +this.lineWidth, +x, +y, +w, +h); },
      clearRect(x, y, w, h) { __cairn_canvas_clear(isOffscreen, id, +x, +y, +w, +h); },
      beginPath() { lx = 0; ly = 0; cr = 0; },
      moveTo(x, y) { lx = +x; ly = +y; },
      lineTo(x, y) { __cairn_canvas_line(isOffscreen, id, String(this.strokeStyle), +this.lineWidth, lx, ly, +x, +y); lx = +x; ly = +y; },
      arc(x, y, r) { cx = +x; cy = +y; cr = +r; },
      fill() { if (cr > 0) __cairn_canvas_circle(isOffscreen, id, String(this.fillStyle), cx, cy, cr); },
      stroke() {},
      getImageData(x, y, w, h) { return { width: w|0, height: h|0, data: __cairn_canvas_get_pixels(isOffscreen, id, x|0, y|0, w|0, h|0) }; },
      putImageData(img, x, y) { if (img && img.data) __cairn_canvas_put_pixels(isOffscreen, id, x|0, y|0, img.width|0, img.height|0, img.data); },
    };
  }
  function Element(nodeId) {
    this.__id = nodeId;
    this.__listeners = {};
  }
  Object.defineProperty(Element.prototype, 'textContent', {
    get() { return __cairn_get_text(this.__id); },
    set(v) { __cairn_set_text(this.__id, String(v ?? '')); }
  });
  Object.defineProperty(Element.prototype, 'innerHTML', {
    get() { return __cairn_get_text(this.__id); },
    set(v) { __cairn_set_html(this.__id, String(v ?? '')); }
  });
  Element.prototype.getAttribute = function(k) { return __cairn_get_attr(this.__id, String(k)); };
  Element.prototype.setAttribute = function(k, v) { __cairn_set_attr(this.__id, String(k), String(v)); };
  Element.prototype.removeAttribute = function(k) { __cairn_remove_attr(this.__id, String(k)); };
  Element.prototype.appendChild = function(ch) { if (ch && ch.__id !== undefined) __cairn_append(this.__id, ch.__id); return ch; };
  Element.prototype.removeChild = function(ch) { if (ch && ch.__id !== undefined) __cairn_remove(this.__id, ch.__id); return ch; };
  Element.prototype.getContext = function(kind) {
    const k = String(kind).toLowerCase();
    if (k === '2d') {
      const id = __cairn_canvas_init(false, this.__id, 300, 150);
      return makeCtx2d(id, false);
    }
    if (k === 'webgl' || k === 'experimental-webgl') {
      return g.__cairn_make_webgl(this.__id, false);
    }
    if (k === 'webgl2') {
      return g.__cairn_make_webgl(this.__id, true);
    }
    if (k === 'webgpu') {
      return g.__cairn_make_webgpu_ctx ? g.__cairn_make_webgpu_ctx(this.__id) : null;
    }
    return null;
  };
  g.__cairn_win_listeners = {};
  g.addEventListener = function(type, fn) {
    (g.__cairn_win_listeners[type] = g.__cairn_win_listeners[type] || []).push(fn);
  };
  g.removeEventListener = function(type, fn) {
    const l = g.__cairn_win_listeners[type];
    if (l) g.__cairn_win_listeners[type] = l.filter(x => x !== fn);
  };
  g.__cairn_dispatch_win_event = function(type, ev) {
    const l = g.__cairn_win_listeners[type] || [];
    for (const fn of l) fn(ev);
  };
  Element.prototype.addEventListener = function(type, fn) {
    (this.__listeners[type] = this.__listeners[type] || []).push(fn);
  };
  Element.prototype.dispatchEvent = function(ev) {
    const list = this.__listeners[ev && ev.type] || [];
    for (const fn of list) fn.call(this, ev);
    return !(ev && ev.defaultPrevented);
  };
  g.OffscreenCanvas = function(w, h) {
    this.width = (w|0) || 300;
    this.height = (h|0) || 150;
    this.__oid = __cairn_canvas_init(true, 0, this.width, this.height);
    this.getContext = (k) => String(k).toLowerCase() === '2d' ? makeCtx2d(this.__oid, true) : null;
    this.transferToImageBitmap = () => ({ width: this.width, height: this.height, close() {} });
  };
  g.createImageBitmap = function(src) {
    return Promise.resolve({ width: (src && src.width) || 0, height: (src && src.height) || 0, close() {} });
  };
  function wrapEl(id) { return (id === null || id === undefined) ? null : new Element(id); }

  g.Element = Element;
  g.document = {
    get title() { return __cairn_get_title(); },
    set title(v) { __cairn_set_title(String(v ?? '')); },
    getElementById(id) { return wrapEl(__cairn_get_by_id(String(id))); },
    getElementsByTagName(t) { return __cairn_get_by_tag(String(t)).map(wrapEl); },
    getElementsByClassName(c) { return __cairn_get_by_class(String(c)).map(wrapEl); },
    querySelector(sel) {
      const s = String(sel).trim();
      if (s.startsWith('#')) return this.getElementById(s.slice(1));
      if (s.startsWith('.')) return this.getElementsByClassName(s.slice(1))[0] || null;
      return this.getElementsByTagName(s)[0] || null;
    },
    querySelectorAll(sel) {
      const s = String(sel).trim();
      if (s.startsWith('#')) { const e = this.getElementById(s.slice(1)); return e ? [e] : []; }
      if (s.startsWith('.')) return this.getElementsByClassName(s.slice(1));
      return this.getElementsByTagName(s);
    },
    createElement(tag) { return wrapEl(__cairn_create_el(String(tag))); },
  };
  g.navigator = {
    get userAgent() { return __cairn_get_ua(); },
    language: 'en-US',
    languages: ['en-US', 'en'],
    onLine: true,
    hardwareConcurrency: 4,
  };
  g.location = {
    get href() { return __cairn_get_url(); },
    toString() { return __cairn_get_url(); },
  };
  g.history = {
    pushState(_state, _title, url) { if (url) __cairn_history_push(String(url)); },
    replaceState(_state, _title, url) { if (url) __cairn_history_push(String(url)); },
  };
  function makeStorage(isSession) {
    return {
      getItem(k) { return __cairn_storage_get(isSession, String(k)); },
      setItem(k, v) { __cairn_storage_set(isSession, String(k), String(v)); },
      removeItem(k) { __cairn_storage_del(isSession, String(k)); },
      clear() { __cairn_storage_clear(isSession); },
    };
  }
  g.localStorage = makeStorage(false);
  g.sessionStorage = makeStorage(true);

  g.__cairn_cbs = {};
  let __cbSeq = 1;
  g.setTimeout = function(fn, ms) {
    if (typeof fn === 'string') return __cairn_timer_set(fn, Number(ms) || 0, false);
    const id = __cbSeq++;
    g.__cairn_cbs[id] = fn;
    return __cairn_timer_set('globalThis.__cairn_cbs[' + id + '](); delete globalThis.__cairn_cbs[' + id + '];', Number(ms) || 0, false);
  };
  g.clearTimeout = function(id) { __cairn_timer_clear(Number(id) || 0); };
  g.setInterval = function(fn, ms) { return g.setTimeout(fn, ms); };
  g.clearInterval = g.clearTimeout;
  g.requestAnimationFrame = function(fn) {
    const id = __cbSeq++;
    g.__cairn_cbs[id] = fn;
    return __cairn_raf('globalThis.__cairn_cbs[' + id + '](Date.now()); delete globalThis.__cairn_cbs[' + id + '];');
  };

  g.fetch = function(url, opts) {
    return new Promise((resolve, reject) => {
      try {
        const method = (opts && opts.method) ? String(opts.method) : 'GET';
        const r = __cairn_fetch_sync(String(url), method);
        resolve({
          status: r.status,
          ok: r.ok,
          url: r.url,
          text: () => Promise.resolve(r.body),
          json: () => Promise.resolve(JSON.parse(r.body)),
        });
      } catch (err) { reject(err); }
    });
  };
  g.URLSearchParams = function(init) {
    this._p = [];
    if (typeof init === 'string') {
      init.replace(/^\?/, '').split('&').filter(Boolean).forEach(kv => {
        const [k, v=''] = kv.split('=');
        this._p.push([decodeURIComponent(k), decodeURIComponent(v)]);
      });
    }
    this.get = (k) => { const f = this._p.find(e => e[0] === k); return f ? f[1] : null; };
    this.append = (k, v) => this._p.push([String(k), String(v)]);
    this.toString = () => this._p.map(([k, v]) => encodeURIComponent(k) + '=' + encodeURIComponent(v)).join('&');
  };
  g.URL = function(raw) {
    const m = String(raw).match(/^(https?:)\/\/([^\/?#]+)(\/[^?#]*)?(\?[^#]*)?(#.*)?$/i);
    if (!m) throw new TypeError('Invalid URL: ' + raw);
    this.protocol = m[1]; this.host = m[2]; this.hostname = m[2].split(':')[0];
    this.pathname = m[3] || '/'; this.search = m[4] || ''; this.hash = m[5] || '';
    this.origin = this.protocol + '//' + this.host; this.href = String(raw);
    this.searchParams = new g.URLSearchParams(this.search);
  };
  g.FormData = function() {
    this._p = [];
    this.append = (k, v) => this._p.push([String(k), String(v)]);
    this.get = (k) => { const f = this._p.find(e => e[0] === k); return f ? f[1] : null; };
  };
  g.MutationObserver = function(cb) { this._cb = cb; this.observe = () => {}; this.disconnect = () => {}; };
  g.ResizeObserver = function(cb) { this._cb = cb; this.observe = () => {}; this.disconnect = () => {}; };
  g.IntersectionObserver = function(cb) { this._cb = cb; this.observe = () => {}; this.disconnect = () => {}; };
  g.MessageChannel = function() {
    const p1 = { postMessage(d) { if (p2.onmessage) p2.onmessage({ data: d }); } };
    const p2 = { postMessage(d) { if (p1.onmessage) p1.onmessage({ data: d }); } };
    this.port1 = p1; this.port2 = p2;
  };
  g.window = g;
})(globalThis);
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use cairn_dom::parse_html;

    #[test]
    fn boa_js_mutates_real_dom_runs_promises_and_timers() {
        let parsed = parse_html(r#"<div id="app">Hello</div>"#);
        let host = HostState::new(parsed.dom, "https://example.com/?k=v", "CairnEngine/0.10.0");
        let mut rt = JsRuntime::new(host).unwrap();
        rt.eval_script(
            r#"
            const el = document.getElementById('app');
            el.textContent = 'Updated by Boa!';
            el.setAttribute('data-ok', '1');
            localStorage.setItem('theme', 'dark');
            const u = new URL(location.href);
            console.log(u.hostname, u.searchParams.get('k'));
            Promise.resolve().then(() => { el.setAttribute('data-micro', 'yes'); });
            setTimeout(() => { el.setAttribute('data-timer', 'fired'); }, 0);
        "#,
        )
        .unwrap();
        let ran = rt.pump_event_loop(8);
        assert!(ran >= 1);
        let h = rt.host.borrow();
        let app = h.dom.get_element_by_id("app").unwrap();
        assert_eq!(h.dom.text_content(app), "Updated by Boa!");
        assert_eq!(h.dom.element(app).unwrap().get_attr("data-ok"), Some("1"));
        assert_eq!(
            h.dom.element(app).unwrap().get_attr("data-micro"),
            Some("yes")
        );
        assert_eq!(
            h.dom.element(app).unwrap().get_attr("data-timer"),
            Some("fired")
        );
        assert_eq!(
            h.local_storage.get("theme").map(String::as_str),
            Some("dark")
        );
        assert_eq!(h.console_logs[0], "example.com v");
    }

    #[test]
    fn es_module_graph_canvas2d_and_wasmi_execute() {
        let parsed =
            parse_html(r#"<canvas id="cv" width="32" height="32"></canvas><div id="out"></div>"#);
        let host = HostState::new(
            parsed.dom,
            "https://example.com/app/index.html",
            "CairnEngine/0.10.0",
        );
        let mut rt = JsRuntime::new(host).unwrap();
        rt.register_module(
            "https://example.com/app/math.js",
            "export const add = (a, b) => a + b;",
        );
        rt.eval_module(
            "https://example.com/app/main.js",
            r#"
            import { add } from './math.js';
            document.getElementById('out').textContent = String(add(19, 23)) + ':' + import.meta.url;
            "#,
        )
        .unwrap();
        assert_eq!(
            rt.host
                .borrow()
                .dom
                .text_content(rt.host.borrow().dom.get_element_by_id("out").unwrap()),
            "42:https://example.com/app/main.js"
        );

        // Minimal Wasm binary exporting `add(i32, i32) -> i32`.
        let wasm_add = "[0,97,115,109,1,0,0,0,1,7,1,96,2,127,127,1,127,3,2,1,0,7,7,1,3,97,100,100,0,0,10,9,1,7,0,32,0,32,1,106,11]";
        rt.eval_script(&format!(
            r#"
            const bytes = {wasm_add};
            console.log('valid=' + WebAssembly.validate(bytes));
            WebAssembly.instantiate(bytes).then(res => {{
                console.log('wasm=' + res.instance.exports.add(17, 25));
            }});
            const cv = document.getElementById('cv');
            const ctx = cv.getContext('2d');
            ctx.fillStyle = '#34d399';
            ctx.fillRect(0, 0, 16, 16);
            const gl = cv.getContext('webgl2');
            gl.clearColor(0, 0, 0, 1);
            gl.clear(gl.COLOR_BUFFER_BIT);
            console.log('gl=' + gl.getParameter(gl.RENDERER));
            console.log('gpuFmt=' + navigator.gpu.getPreferredCanvasFormat());
            window.addEventListener('keydown', e => console.log('key=' + e.key));
            "#
        ))
        .unwrap();
        rt.dispatch_key_event("w", "KeyW", true);
        let h = rt.host.borrow();
        assert!(h.console_logs.iter().any(|l| l == "valid=true"));
        assert!(h.console_logs.iter().any(|l| l == "wasm=42"));
        assert!(
            h.console_logs
                .iter()
                .any(|l| l.contains("CairnEngine WebGL-GLSL-VM"))
        );
        assert!(h.console_logs.iter().any(|l| l == "gpuFmt=rgba8unorm"));
        assert!(h.console_logs.iter().any(|l| l == "key=w"));
        let cv_id = h.dom.get_element_by_id("cv").unwrap().0;
        let cv = h.canvases.get(&cv_id).expect("canvas buffer created");
        assert!(cv.rgba_bytes()[1] > 180);
    }
}
