//! Unified Cairn web rendering engine integrating HTML5 DOM, CSS, layout (`taffy`),
//! Boa JavaScript runtime, networking/security (`rustls` + cookies/CORS/CSP),
//! `tiny-skia` rasterizer/Canvas 2D, media state/WebVTT, honest compatibility diagnostics,
//! and memory-pressure tab suspension.

#![forbid(unsafe_code)]

use cairn_compat::{CompatCategory, SiteDiagnosticLog, client_hints, user_agent};
use cairn_css::{Color, StyleMap, Stylesheet, compute_styles, parse_stylesheet};
use cairn_dom::{DomDocument, parse_html};
use cairn_gfx::{DisplayList, Rasterizer, build_display_list_full, decode_image_bytes};
use cairn_js::{HostState, JsRuntime};
use cairn_layout::{LayoutTree, compute_layout};
use cairn_media::{CodecSupport, MediaElementState, can_play_type};
use std::sync::Arc;
use std::time::Duration;

pub use cairn_net::SharedNetworkState;
use cairn_net::{BrowserNetworkClient, CspPolicy, NetworkRequest, NetworkResponse};
use cairn_search::inspect_url_safety;
use cairn_search::url::ParsedUrl;

#[derive(Debug, Clone)]
pub struct RenderResult {
    pub url: String,
    pub title: String,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub display_commands: usize,
    pub scripts_executed: usize,
    pub external_css_loaded: usize,
    pub images_loaded: usize,
    pub console_logs: Vec<String>,
    pub diagnostics: String,
    pub status: u16,
    pub tls_used: bool,
}

/// Thread-safe (`Send`) rendered page state transferred from a worker thread back to the UI thread.
pub struct LoadedPageData {
    pub url: String,
    pub title: String,
    pub dom: DomDocument,
    pub stylesheets: Vec<Stylesheet>,
    pub styles: StyleMap,
    pub layout: Option<LayoutTree>,
    pub display_list: DisplayList,
    pub images: Vec<(String, cairn_gfx::DecodedImage)>,
    pub media_elements: Vec<MediaElementState>,
    pub diagnostics: SiteDiagnosticLog,
    pub last_console_logs: Vec<String>,
    pub last_scripts_executed: usize,
    pub last_external_css: usize,
    pub last_images_loaded: usize,
    pub last_status: u16,
    pub last_tls_used: bool,
    pub viewport_w: u32,
    pub viewport_h: u32,
    pub dpr: f32,
    pub dark_mode: bool,
}

pub struct CairnPageEngine {
    pub url: String,
    pub title: String,
    pub dom: DomDocument,
    pub stylesheets: Vec<Stylesheet>,
    pub styles: StyleMap,
    pub layout: Option<LayoutTree>,
    pub display_list: DisplayList,
    pub rasterizer: Rasterizer,
    pub js: Option<JsRuntime>,
    pub network: BrowserNetworkClient,
    pub diagnostics: SiteDiagnosticLog,
    pub media_elements: Vec<MediaElementState>,
    pub scroll_y: f32,
    pub dark_mode: bool,
    pub viewport_w: u32,
    pub viewport_h: u32,
    pub dpr: f32,
    pub is_mobile: bool,
    pub suspended: bool,
    pub last_console_logs: Vec<String>,
    pub last_scripts_executed: usize,
    pub last_external_css: usize,
    pub last_images_loaded: usize,
    pub last_status: u16,
    pub last_tls_used: bool,
}

impl CairnPageEngine {
    pub fn new(is_mobile: bool, reject_third_party_cookies: bool, ephemeral: bool) -> Self {
        Self::new_with_shared(
            is_mobile,
            reject_third_party_cookies,
            ephemeral,
            Arc::new(SharedNetworkState::new()),
        )
    }

    pub fn new_with_shared(
        is_mobile: bool,
        reject_third_party_cookies: bool,
        ephemeral: bool,
        shared: Arc<SharedNetworkState>,
    ) -> Self {
        let ua = user_agent(is_mobile);
        let mut network = BrowserNetworkClient::new_with_shared(
            ua,
            reject_third_party_cookies,
            ephemeral,
            shared,
        );
        network.set_client_hints(client_hints(true));
        Self {
            url: "about:blank".to_string(),
            title: "New Tab".to_string(),
            dom: DomDocument::new(),
            stylesheets: Vec::new(),
            styles: StyleMap::new(),
            layout: None,
            display_list: DisplayList::default(),
            rasterizer: Rasterizer::new(),
            js: None,
            network,
            diagnostics: SiteDiagnosticLog::new(),
            media_elements: Vec::new(),
            scroll_y: 0.0,
            dark_mode: true,
            viewport_w: 1080,
            viewport_h: 2200,
            dpr: 1.0,
            is_mobile,
            suspended: false,
            last_console_logs: Vec::new(),
            last_scripts_executed: 0,
            last_external_css: 0,
            last_images_loaded: 0,
            last_status: 200,
            last_tls_used: false,
        }
    }

    pub fn load_url(
        &mut self,
        url: &str,
        vw: u32,
        vh: u32,
        dpr: f32,
        dark_mode: bool,
        mut adblock_allow: impl FnMut(&str, &str) -> bool,
    ) -> Result<RenderResult, String> {
        let host = extract_host(url);
        let safety = inspect_url_safety(url);
        if !safety.safe_to_open {
            let reason = safety.warning.unwrap_or_else(|| "unsafe URL".to_string());
            self.diagnostics.record(
                &host,
                CompatCategory::NetworkFailure,
                "url_safety",
                reason.clone(),
            );
            return Err(format!("blocked unsafe URL: {reason}"));
        }
        if !adblock_allow(url, &host) {
            return Err(format!("blocked by Cairn AdBlock: {url}"));
        }

        let mut req = NetworkRequest::get(url);
        req.is_top_level_nav = true;
        let resp = match self.network.fetch(&req) {
            Ok(r) => r,
            Err(err) => {
                let low = err.to_ascii_lowercase();
                let cat =
                    if low.contains("tls") || low.contains("cert") || low.contains("handshake") {
                        CompatCategory::TlsFailure
                    } else {
                        CompatCategory::NetworkFailure
                    };
                self.diagnostics
                    .record(&host, cat, "document_fetch", err.clone());
                return Err(err);
            }
        };

        if matches!(resp.status, 401 | 403 | 407) {
            self.diagnostics.record(
                &host,
                CompatCategory::AuthFailure,
                format!("http_{}", resp.status),
                "server rejected or requested authentication",
            );
        }

        let html = resp.text_lossy();
        self.last_status = resp.status;
        self.last_tls_used = resp.tls_used;
        let mut res = self.load_html_with_csp(
            &resp.final_url,
            &html,
            vw,
            vh,
            dpr,
            dark_mode,
            true,
            resp.csp.as_ref(),
            adblock_allow,
        );
        res.status = resp.status;
        res.tls_used = resp.tls_used;
        Ok(res)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn load_html(
        &mut self,
        url: &str,
        html: &str,
        vw: u32,
        vh: u32,
        dpr: f32,
        dark_mode: bool,
        allow_network: bool,
        adblock_allow: impl FnMut(&str, &str) -> bool,
    ) -> RenderResult {
        self.last_status = 200;
        self.last_tls_used = url.starts_with("https://");
        self.load_html_with_csp(
            url,
            html,
            vw,
            vh,
            dpr,
            dark_mode,
            allow_network,
            None,
            adblock_allow,
        )
    }

    const MAX_IFRAME_DEPTH: u8 = 1;

    #[allow(clippy::too_many_arguments)]
    fn load_html_with_csp(
        &mut self,
        url: &str,
        html: &str,
        vw: u32,
        vh: u32,
        dpr: f32,
        dark_mode: bool,
        allow_network: bool,
        csp: Option<&CspPolicy>,
        mut adblock_allow: impl FnMut(&str, &str) -> bool,
    ) -> RenderResult {
        self.load_html_depth(
            url,
            html,
            vw,
            vh,
            dpr,
            dark_mode,
            allow_network,
            csp,
            true,
            0,
            &mut adblock_allow,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn load_html_depth(
        &mut self,
        url: &str,
        html: &str,
        vw: u32,
        vh: u32,
        dpr: f32,
        dark_mode: bool,
        allow_network: bool,
        csp: Option<&CspPolicy>,
        allow_scripts: bool,
        iframe_depth: u8,
        adblock_allow: &mut dyn FnMut(&str, &str) -> bool,
    ) -> RenderResult {
        self.url = url.to_string();
        self.viewport_w = vw.max(100);
        self.viewport_h = vh.max(100);
        self.dpr = dpr.max(1.0);
        self.dark_mode = dark_mode;
        self.scroll_y = 0.0;
        self.suspended = false;
        self.media_elements.clear();
        self.last_console_logs.clear();
        self.last_scripts_executed = 0;
        self.last_external_css = 0;
        self.last_images_loaded = 0;

        let host = extract_host(url);
        let parsed_page_url = ParsedUrl::parse(url).ok();

        // Stage 1: Independent HTML5 tokenization & DOM construction.
        let parsed = parse_html(html);
        self.dom = parsed.dom;
        self.title = if parsed.title.trim().is_empty() {
            host.clone()
        } else {
            parsed.title.clone()
        };

        // Stage 2: Scan media/graphics nodes & record honest diagnostics.
        self.inspect_document_capabilities(&host);

        // Stage 3: Parse stylesheets (external <link> + inline <style>).
        self.stylesheets.clear();
        if allow_network {
            let mut css_urls = Vec::new();
            for href in &parsed.stylesheets {
                if let Some(full_css_url) = resolve_relative(url, href) {
                    if !adblock_allow(&full_css_url, &host) {
                        continue;
                    }
                    if let (Some(pol), Some(pg), Ok(res_u)) = (
                        csp,
                        parsed_page_url.as_ref(),
                        ParsedUrl::parse(&full_css_url),
                    ) && !pol.allows_resource("style-src", pg, &res_u)
                    {
                        self.diagnostics.record(
                            &host,
                            CompatCategory::NetworkFailure,
                            "csp_style_src",
                            format!("blocked stylesheet {full_css_url}"),
                        );
                        continue;
                    }
                    css_urls.push(full_css_url);
                }
            }
            let css_results = fetch_batch_parallel(&self.network, &css_urls, url);
            for (full_css_url, fetch_res) in css_urls.into_iter().zip(css_results) {
                match fetch_res {
                    Ok(r) if (200..300).contains(&r.status) => {
                        self.stylesheets.push(parse_stylesheet(&r.text_lossy()));
                        self.last_external_css += 1;
                    }
                    Ok(r) => {
                        self.diagnostics.record(
                            &host,
                            CompatCategory::NetworkFailure,
                            "stylesheet_http",
                            format!("HTTP {} for {full_css_url}", r.status),
                        );
                    }
                    Err(e) => {
                        self.diagnostics.record(
                            &host,
                            CompatCategory::NetworkFailure,
                            "stylesheet_fetch",
                            e,
                        );
                    }
                }
            }
        }
        for css_text in &parsed.inline_styles {
            self.stylesheets.push(parse_stylesheet(css_text));
        }

        let vw_f = self.viewport_w as f32 / self.dpr;
        let vh_f = self.viewport_h as f32 / self.dpr;

        // Stage 4: Only compute initial layout before scripts if there are no scripts to run,
        // avoiding a full wasted style+layout pass when JS mutates the DOM on load.
        let has_scripts = !parsed.scripts.is_empty();
        if !has_scripts {
            self.styles = compute_styles(&self.dom, &self.stylesheets, vw_f, vh_f, self.dark_mode);
            let tree = compute_layout(
                &self.dom,
                &self.styles,
                vw_f,
                vh_f,
                self.dpr,
                self.rasterizer.font.as_deref(),
            );
            self.display_list = build_display_list_full(&tree);
            self.layout = Some(tree);
            self.rasterizer.invalidate_frame();
        }

        // Stage 5: Execute inline & (when allowed) external scripts in Boa JS runtime.
        // Skip booting Boa entirely on scriptless pages (such as internal cairn:// UI views)
        // to eliminate unnecessary cold-start latency, heap usage, and stack pressure.
        let mut layout_ready = !has_scripts;
        self.js = None;
        if allow_scripts && has_scripts {
            // Pre-filter and fetch all external scripts in parallel while preserving DOM order.
            let mut ext_script_urls: Vec<(usize, String)> = Vec::new();
            if allow_network {
                for (idx, st) in parsed.scripts.iter().enumerate() {
                    if let Some(ref src) = st.src
                        && let Some(full_js_url) = resolve_relative(url, src)
                        && adblock_allow(&full_js_url, &host)
                        && csp.is_none_or(|pol| {
                            parsed_page_url.as_ref().is_none_or(|pg| {
                                ParsedUrl::parse(&full_js_url)
                                    .is_ok_and(|ru| pol.allows_resource("script-src", pg, &ru))
                            })
                        })
                    {
                        ext_script_urls.push((idx, full_js_url));
                    }
                }
            }
            let raw_urls: Vec<String> = ext_script_urls.iter().map(|(_, u)| u.clone()).collect();
            let prefetched_js_vec = fetch_batch_parallel(&self.network, &raw_urls, url);
            let mut prefetched_js: std::collections::HashMap<
                usize,
                (String, Result<NetworkResponse, String>),
            > = ext_script_urls
                .into_iter()
                .zip(prefetched_js_vec)
                .map(|((idx, u), r)| (idx, (u, r)))
                .collect();

            let js_panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let ua = user_agent(self.is_mobile);
                let mut js_host = HostState::new(self.dom.clone(), url, ua);
                js_host.csp = csp.cloned();
                if allow_network {
                    let mut fallback_net = BrowserNetworkClient::new_with_shared(
                        user_agent(self.is_mobile),
                        true,
                        false,
                        self.network.shared_state(),
                    );
                    fallback_net.set_client_hints(client_hints(true));
                    let temp_net = std::mem::replace(&mut self.network, fallback_net);
                    js_host.network = Some(temp_net);
                }
                match JsRuntime::new(js_host) {
                    Ok(mut rt) => {
                        let inline_allowed = csp.is_none_or(CspPolicy::allows_inline_script);
                        for (idx, st) in parsed.scripts.iter().enumerate() {
                            if st.src.is_some() {
                                if !allow_network {
                                    continue;
                                }
                                if let Some((full_js_url, fetch_res)) = prefetched_js.remove(&idx) {
                                    match Some(fetch_res) {
                                        Some(Ok(r)) if (200..300).contains(&r.status) => {
                                            let code = r.text_lossy();
                                            let eval_res = if st.is_module {
                                                rt.eval_module(&full_js_url, &code)
                                            } else {
                                                rt.eval_script(&code).map(|_| ())
                                            };
                                            if let Err(e) = eval_res {
                                                self.diagnostics.record(
                                                    &host,
                                                    CompatCategory::UnsupportedJavaScript,
                                                    if st.is_module {
                                                        "external_module_error"
                                                    } else {
                                                        "external_script_error"
                                                    },
                                                    truncate_str(&e, 140),
                                                );
                                            } else {
                                                self.last_scripts_executed += 1;
                                            }
                                        }
                                        Some(Err(e)) => {
                                            self.diagnostics.record(
                                                &host,
                                                CompatCategory::NetworkFailure,
                                                "script_fetch",
                                                truncate_str(&e, 140),
                                            );
                                        }
                                        _ => {}
                                    }
                                }
                            } else if !st.inline_code.trim().is_empty() {
                                if !inline_allowed {
                                    self.diagnostics.record(
                                        &host,
                                        CompatCategory::UnsupportedJavaScript,
                                        "csp_inline_script",
                                        "blocked inline script per CSP policy",
                                    );
                                    continue;
                                }
                                let eval_res = if st.is_module {
                                    let spec = format!("{url}#inline-module-{idx}.js");
                                    rt.eval_module(&spec, &st.inline_code)
                                } else {
                                    rt.eval_script(&st.inline_code).map(|_| ())
                                };
                                match eval_res {
                                    Ok(()) => self.last_scripts_executed += 1,
                                    Err(e) => {
                                        self.diagnostics.record(
                                            &host,
                                            CompatCategory::UnsupportedJavaScript,
                                            if st.is_module {
                                                "inline_module_error"
                                            } else {
                                                "inline_script_error"
                                            },
                                            truncate_str(&e, 140),
                                        );
                                    }
                                }
                            }
                        }
                        let _ = rt.pump_event_loop(16);

                        let (mutated_dom, dirty, logs, title_override, returned_net, canvas_images) = {
                            let mut h = rt.host.borrow_mut();
                            let mut imgs: Vec<(String, cairn_gfx::DecodedImage)> = h
                                .canvases
                                .iter()
                                .map(|(nid, cv)| {
                                    (format!("cairn-canvas://{nid}"), cv.to_decoded_image())
                                })
                                .collect();
                            for (nid, gl) in &h.gl_contexts {
                                imgs.push((format!("cairn-canvas://{nid}"), gl.to_decoded_image()));
                            }
                            for (nid, (did, _tid)) in &h.gpu_canvas_map {
                                if let Some(dev) = h.gpu_devices.get(did)
                                    && let Some(img) = dev.canvas_decoded_image()
                                {
                                    imgs.push((format!("cairn-canvas://{nid}"), img));
                                }
                            }
                            (
                                if h.dom_dirty {
                                    Some(h.dom.clone())
                                } else {
                                    None
                                },
                                h.dom_dirty,
                                h.console_logs.clone(),
                                h.dom.title_override.clone(),
                                h.network.take(),
                                imgs,
                            )
                        };
                        for (key, img) in canvas_images {
                            self.rasterizer.insert_image(key, img);
                        }
                        if let Some(net) = returned_net {
                            self.network = net;
                        }
                        self.last_console_logs = logs;
                        if let Some(t) = title_override
                            && !t.trim().is_empty()
                        {
                            self.title = t;
                        }
                        if dirty && let Some(new_dom) = mutated_dom {
                            self.dom = new_dom;
                            layout_ready = false;
                        }
                        self.js = Some(rt);
                    }
                    Err(e) => {
                        self.diagnostics.record(
                            &host,
                            CompatCategory::UnsupportedJavaScript,
                            "js_runtime_init",
                            e,
                        );
                    }
                }
            }));
            if js_panicked.is_err() {
                self.js = None;
                layout_ready = false;
                self.diagnostics.record(
                    &host,
                    CompatCategory::UnsupportedJavaScript,
                    "js_runtime_panic",
                    "JS runtime panicked; rendered HTML/CSS without scripts",
                );
            }
        }
        if !layout_ready {
            self.styles = compute_styles(&self.dom, &self.stylesheets, vw_f, vh_f, self.dark_mode);
            let tree = compute_layout(
                &self.dom,
                &self.styles,
                vw_f,
                vh_f,
                self.dpr,
                self.rasterizer.font.as_deref(),
            );
            self.display_list = build_display_list_full(&tree);
            self.layout = Some(tree);
            self.rasterizer.invalidate_frame();
        }

        // Stage 6: Fetch and decode images within memory budget (optional).
        if allow_network {
            let img_srcs = self.collect_image_srcs();
            let mut img_jobs: Vec<(String, String)> = Vec::new();
            for src in img_srcs.into_iter().take(12) {
                if self.rasterizer.image_cache.contains_key(&src) {
                    continue;
                }
                let Some(full_url) = resolve_relative(url, &src) else {
                    continue;
                };
                if !adblock_allow(&full_url, &host) {
                    continue;
                }
                if let (Some(pol), Some(pg), Ok(res_u)) =
                    (csp, parsed_page_url.as_ref(), ParsedUrl::parse(&full_url))
                    && !pol.allows_resource("img-src", pg, &res_u)
                {
                    continue;
                }
                img_jobs.push((src, full_url));
            }
            let img_urls: Vec<String> = img_jobs.iter().map(|(_, u)| u.clone()).collect();
            let fetched_imgs = fetch_and_decode_images_parallel(&self.network, &img_urls, url);
            for ((src, _), maybe_img) in img_jobs.into_iter().zip(fetched_imgs) {
                if let Some(decoded) = maybe_img {
                    self.rasterizer.insert_image(src, decoded);
                    self.last_images_loaded += 1;
                }
            }
        }

        // Stage 6b: Render bounded nested `<iframe>` sub-documents into `cairn-iframe://<id>`.
        if iframe_depth < Self::MAX_IFRAME_DEPTH {
            type IframeSpec = (usize, Option<String>, Option<String>, bool, u32, u32);
            let iframe_specs: Vec<IframeSpec> = self
                .dom
                .get_elements_by_tag_name("iframe")
                .into_iter()
                .filter_map(|nid| {
                    let el = self.dom.element(nid)?;
                    let srcdoc = el.get_attr("srcdoc").map(str::to_string);
                    let src = el.get_attr("src").map(str::to_string);
                    let child_scripts = el.get_attr("sandbox").is_none_or(|sb| {
                        sb.split_whitespace()
                            .any(|t| t.eq_ignore_ascii_case("allow-scripts"))
                    });
                    let rect = self
                        .layout
                        .as_ref()
                        .and_then(|l| l.boxes_by_node.get(&nid).copied())
                        .unwrap_or_default();
                    let cw = (rect.width.clamp(100.0, 1280.0) * self.dpr.min(2.0))
                        .clamp(100.0, 1280.0) as u32;
                    let ch = (rect.height.clamp(100.0, 1280.0) * self.dpr.min(2.0))
                        .clamp(100.0, 1280.0) as u32;
                    Some((
                        nid.0,
                        srcdoc,
                        src,
                        child_scripts && iframe_depth == 0,
                        cw,
                        ch,
                    ))
                })
                .take(4)
                .collect();

            for (nid, srcdoc, src, child_scripts, cw, ch) in iframe_specs {
                let child_payload = if let Some(doc_html) = srcdoc {
                    Some((url.to_string(), doc_html, false))
                } else if allow_network
                    && let Some(raw_src) = src
                    && let Some(full_url) = resolve_relative(url, &raw_src)
                    && adblock_allow(&full_url, &host)
                    && (csp.is_none()
                        || parsed_page_url.as_ref().is_none_or(|pg| {
                            ParsedUrl::parse(&full_url)
                                .is_ok_and(|ru| csp.unwrap().allows_resource("frame-src", pg, &ru))
                        }))
                {
                    let mut req = NetworkRequest::get(&full_url);
                    req.referrer = Some(url.to_string());
                    req.is_top_level_nav = false;
                    req.with_credentials = false;
                    self.network
                        .fetch(&req)
                        .ok()
                        .filter(|r| (200..300).contains(&r.status))
                        .map(|r| (r.final_url.clone(), r.text_lossy(), true))
                } else {
                    None
                };
                if let Some((child_url, child_html, child_net)) = child_payload {
                    let mut child_engine = CairnPageEngine::new(self.is_mobile, true, true);
                    let child_res = child_engine.load_html_depth(
                        &child_url,
                        &child_html,
                        cw,
                        ch,
                        self.dpr,
                        self.dark_mode,
                        child_net,
                        csp,
                        child_scripts,
                        iframe_depth + 1,
                        adblock_allow,
                    );
                    self.rasterizer.insert_image(
                        format!("cairn-iframe://{nid}"),
                        cairn_gfx::DecodedImage {
                            width: child_res.width,
                            height: child_res.height,
                            rgba: child_res.rgba,
                        },
                    );
                }
            }
        }

        // Stage 7: Build display list & rasterize (reusing internal framebuffer).
        let rgba = self.render_current();
        RenderResult {
            url: self.url.clone(),
            title: self.title.clone(),
            rgba,
            width: self.viewport_w,
            height: self.viewport_h,
            display_commands: self.display_list.commands.len(),
            scripts_executed: self.last_scripts_executed,
            external_css_loaded: self.last_external_css,
            images_loaded: self.last_images_loaded,
            console_logs: self.last_console_logs.clone(),
            diagnostics: self.diagnostics.summary_for(&host),
            status: self.last_status,
            tls_used: self.last_tls_used,
        }
    }

    fn inspect_document_capabilities(&mut self, host: &str) {
        for tag in ["video", "audio"] {
            for nid in self.dom.get_elements_by_tag_name(tag) {
                let Some(el) = self.dom.element(nid) else {
                    continue;
                };
                let src = el.get_attr("src").unwrap_or("").to_string();
                let kind = el.get_attr("type").unwrap_or("video/mp4").to_string();
                let support = can_play_type(&kind);
                match support {
                    CodecSupport::SupportedSoftwarePcm | CodecSupport::SupportedPureRustVideo => {}
                    CodecSupport::UnsupportedDrm => {
                        self.diagnostics.record(
                            host,
                            CompatCategory::ProprietaryRequirement,
                            format!("html_{tag}"),
                            format!("{kind}: {support:?}"),
                        );
                    }
                    CodecSupport::PendingNativeDecoder => {
                        self.diagnostics.record(
                            host,
                            CompatCategory::MediaIncompatibility,
                            format!("html_{tag}"),
                            format!("{kind}: {support:?}"),
                        );
                    }
                }
                self.media_elements
                    .push(MediaElementState::new(src, tag == "video"));
            }
        }
        if !self.dom.get_elements_by_tag_name("canvas").is_empty() {
            self.diagnostics.record(
                host,
                CompatCategory::GraphicsApiLimitation,
                "canvas_webgl_check",
                "Canvas 2D and WebGL 1/2 GLSL-VM software rasterizer implemented; hardware GPU requires Vulkan ICD",
            );
        }
    }

    /// Case-insensitive Find-in-Page occurrence count across document text nodes.
    pub fn find_text_occurrences(&self, needle: &str) -> usize {
        let q = needle.trim().to_ascii_lowercase();
        if q.is_empty() {
            return 0;
        }
        let body_text = self.dom.text_content(self.dom.root).to_ascii_lowercase();
        body_text.matches(&q).count()
    }

    fn collect_image_srcs(&self) -> Vec<String> {
        let mut out = Vec::new();
        for nid in self.dom.get_elements_by_tag_name("img") {
            if let Some(el) = self.dom.element(nid)
                && let Some(src) = el.get_attr("src")
                && !src.is_empty()
                && !src.starts_with("data:")
            {
                out.push(src.to_string());
            }
        }
        out
    }

    pub fn scroll_by(&mut self, dy: f32) {
        let max_scroll = self
            .layout
            .as_ref()
            .map(|l| (l.content_height - l.viewport_h).max(0.0))
            .unwrap_or(0.0);
        self.scroll_y = (self.scroll_y + dy).clamp(0.0, max_scroll);
    }

    pub fn tap(&mut self, x: f32, y: f32) -> Option<String> {
        let px_x = x / self.dpr.max(1.0);
        let px_y = y / self.dpr.max(1.0);
        let layout = self.layout.as_ref()?;
        if let Some(node_id) = layout.hit_test_node(px_x, px_y, self.scroll_y)
            && let Some(js) = self.js.as_mut()
        {
            js.dispatch_dom_event(node_id, "click");
            let _ = js.pump_event_loop(4);
        }
        let (_, href) = layout.hit_test_link(px_x, px_y, self.scroll_y)?;
        resolve_relative(&self.url, &href).or(Some(href))
    }

    /// Forward physical or Game Mode virtual key presses to active JS listeners and repaint canvases.
    pub fn send_key(&mut self, key: &str, code: &str, is_down: bool) {
        if let Some(js) = self.js.as_mut() {
            js.dispatch_key_event(key, code, is_down);
            let _ = js.pump_event_loop(4);
            let canvas_images: Vec<(String, cairn_gfx::DecodedImage)> = {
                let h = js.host.borrow();
                let mut imgs: Vec<_> = h
                    .canvases
                    .iter()
                    .map(|(nid, cv)| (format!("cairn-canvas://{nid}"), cv.to_decoded_image()))
                    .collect();
                for (nid, gl) in &h.gl_contexts {
                    imgs.push((format!("cairn-canvas://{nid}"), gl.to_decoded_image()));
                }
                for (nid, (did, _tid)) in &h.gpu_canvas_map {
                    if let Some(dev) = h.gpu_devices.get(did)
                        && let Some(img) = dev.canvas_decoded_image()
                    {
                        imgs.push((format!("cairn-canvas://{nid}"), img));
                    }
                }
                imgs
            };
            for (k, img) in canvas_images {
                self.rasterizer.insert_image(k, img);
            }
        }
    }

    /// Zero-copy frame render returning a borrowed slice into the reused framebuffer.
    pub fn render_frame_slice(&mut self, vw: u32, vh: u32, dpr: f32, dark_mode: bool) -> &[u8] {
        let vw = vw.max(100);
        let vh = vh.max(100);
        let dpr = dpr.max(1.0);
        let need_relayout = self.suspended
            || self.layout.is_none()
            || self.viewport_w != vw
            || self.viewport_h != vh
            || (self.dpr - dpr).abs() > 0.01
            || self.dark_mode != dark_mode;

        self.viewport_w = vw;
        self.viewport_h = vh;
        self.dpr = dpr;
        self.dark_mode = dark_mode;
        self.suspended = false;

        if need_relayout {
            let vw_f = vw as f32 / dpr;
            let vh_f = vh as f32 / dpr;
            self.styles = compute_styles(&self.dom, &self.stylesheets, vw_f, vh_f, dark_mode);
            let tree = compute_layout(
                &self.dom,
                &self.styles,
                vw_f,
                vh_f,
                dpr,
                self.rasterizer.font.as_deref(),
            );
            self.display_list = build_display_list_full(&tree);
            self.layout = Some(tree);
            self.rasterizer.invalidate_frame();
        }
        self.render_current_slice()
    }

    pub fn render_frame(&mut self, vw: u32, vh: u32, dpr: f32, dark_mode: bool) -> Vec<u8> {
        self.render_frame_slice(vw, vh, dpr, dark_mode).to_vec()
    }

    fn render_current_slice(&mut self) -> &[u8] {
        let bg = if self.dark_mode {
            Color::BLACK
        } else {
            Color::WHITE
        };
        if self.layout.is_none() {
            self.display_list = DisplayList::default();
        }
        self.rasterizer.render_reused_scrolled(
            &self.display_list,
            self.viewport_w,
            self.viewport_h,
            self.scroll_y * self.dpr,
            bg,
            true,
        )
    }

    fn render_current(&mut self) -> Vec<u8> {
        self.render_current_slice().to_vec()
    }

    pub fn suspend(&mut self) {
        self.rasterizer.clear_caches();
        self.network.clear_ephemeral_caches();
        self.layout = None;
        self.display_list = DisplayList::default();
        self.js = None;
        self.suspended = true;
    }

    pub fn resume(&mut self) {
        if self.suspended {
            self.suspended = false;
            let _ =
                self.render_frame_slice(self.viewport_w, self.viewport_h, self.dpr, self.dark_mode);
        }
    }

    pub fn diagnostics_summary(&self) -> String {
        let host = extract_host(&self.url);
        self.diagnostics.summary_for(&host)
    }

    /// Extract a clean Safari-inspired Reader Mode document from the active DOM (skips nav/ads/scripts).
    pub fn extract_reader_html(&self, dark_mode: bool, accent_hex: &str) -> String {
        let bg = if dark_mode { "#0b0d11" } else { "#faf8f4" };
        let fg = if dark_mode { "#e5e7eb" } else { "#1f2937" };
        let muted = if dark_mode { "#94a3b8" } else { "#64748b" };
        let mut blocks = Vec::new();
        let mut toc = Vec::new();
        let mut word_count = 0usize;

        // Walk document order so headings and paragraphs stay sequenced accurately.
        let mut stack = vec![cairn_dom::NodeId(0)];
        while let Some(nid) = stack.pop() {
            if let Some(el) = self.dom.element(nid) {
                let tag = el.tag.as_str();
                if matches!(
                    tag,
                    "script" | "style" | "nav" | "header" | "footer" | "aside" | "noscript" | "svg"
                ) {
                    continue;
                }
                if matches!(tag, "h1" | "h2" | "h3" | "p" | "blockquote" | "li" | "pre") {
                    let txt = self.dom.text_content(nid);
                    let clean = txt.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !clean.is_empty() {
                        word_count += clean.split_whitespace().count();
                        let esc = clean
                            .replace('&', "&amp;")
                            .replace('<', "&lt;")
                            .replace('>', "&gt;");
                        if matches!(tag, "h1" | "h2" | "h3") {
                            toc.push(format!(
                                r#"<div style="color:{accent_hex};font-size:12px;">• {esc}</div>"#
                            ));
                            blocks.push(format!(
                                r#"<{tag} style="color:{accent_hex};margin:14px 0 6px 0;">{esc}</{tag}>"#
                            ));
                        } else if tag == "blockquote" {
                            blocks.push(format!(
                                r#"<blockquote style="border-left:3px solid {accent_hex};padding-left:12px;color:{muted};margin:8px 0;">{esc}</blockquote>"#
                            ));
                        } else if tag == "pre" {
                            blocks.push(format!(
                                r#"<pre style="padding:10px;background:#111827;color:#e5e7eb;border-radius:8px;font-size:11px;">{esc}</pre>"#
                            ));
                        } else {
                            blocks.push(format!(
                                r#"<p style="line-height:1.55;margin:8px 0;font-size:15px;">{esc}</p>"#
                            ));
                        }
                        continue;
                    }
                }
            }
            if let Some(node) = self.dom.node(nid) {
                for &child in node.children.iter().rev() {
                    stack.push(child);
                }
            }
        }
        let read_mins = word_count.div_ceil(200).max(1);
        let body = if blocks.is_empty() {
            format!(
                r#"<p style="color:{muted};">No readable article content extracted from this page yet.</p>"#
            )
        } else {
            blocks.join("")
        };
        let toc_html = if toc.len() >= 2 {
            format!(
                r#"<div style="padding:10px 12px;border:1px solid {muted};border-radius:10px;margin:10px 0;"><div style="font-size:11px;color:{muted};">Contents</div>{}</div>"#,
                toc.iter().take(6).cloned().collect::<String>()
            )
        } else {
            String::new()
        };
        let title_esc = self
            .title
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        format!(
            r#"<!doctype html><html><head><title>Reader: {title_esc}</title></head>
            <body style="margin:0;padding:18px;background:{bg};color:{fg};">
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <a href="cairn://back" style="color:{accent_hex};padding:6px 10px;">&lt; Exit Reader</a>
                <a href="cairn://home" style="color:{muted};padding:6px 10px;">Home</a>
            </div>
            <h1 style="margin:4px 0;color:{accent_hex};">{title_esc}</h1>
            <div style="font-size:11px;color:{muted};margin-bottom:10px;">~{read_mins} min read • {word_count} words • Extracted locally in Rust</div>
            {toc_html}{body}</body></html>"#
        )
    }

    /// Trigger HTML5 `<video>`/`<audio>` playback controls in the active page JS runtime (Video Assistant).
    pub fn dispatch_media_control(&mut self, action: &str) {
        let code = match action {
            "play_pause" => {
                "var m=document.querySelector('video,audio');if(m){if(m.paused)m.play();else m.pause();}"
            }
            "seek_back" => {
                "var m=document.querySelector('video,audio');if(m){m.currentTime=Math.max(0,(m.currentTime||0)-10);}"
            }
            "seek_fwd" => {
                "var m=document.querySelector('video,audio');if(m){m.currentTime=(m.currentTime||0)+10;}"
            }
            "mute" => "var m=document.querySelector('video,audio');if(m){m.muted=!m.muted;}",
            "speed_05" => "var m=document.querySelector('video,audio');if(m){m.playbackRate=0.5;}",
            "speed_1" => "var m=document.querySelector('video,audio');if(m){m.playbackRate=1.0;}",
            "speed_125" => {
                "var m=document.querySelector('video,audio');if(m){m.playbackRate=1.25;}"
            }
            "speed_15" => "var m=document.querySelector('video,audio');if(m){m.playbackRate=1.5;}",
            "speed_2" => "var m=document.querySelector('video,audio');if(m){m.playbackRate=2.0;}",
            "captions" => {
                "var m=document.querySelector('video');if(m&&m.textTracks&&m.textTracks[0]){m.textTracks[0].mode=m.textTracks[0].mode==='showing'?'hidden':'showing';}"
            }
            _ => return,
        };
        if self.js.is_none() && !self.media_elements.is_empty() {
            let ua = user_agent(self.is_mobile);
            let host = HostState::new(self.dom.clone(), &self.url, ua);
            if let Ok(rt) = JsRuntime::new(host) {
                self.js = Some(rt);
            }
        }
        if let Some(js) = self.js.as_mut() {
            let _ = js.eval_script(code);
            let _ = js.pump_event_loop(4);
        }
    }

    /// Consume a worker-thread `CairnPageEngine` into a `Send`-safe [`LoadedPageData`] snapshot
    /// (drops any `!Send` Boa `JsRuntime`).
    pub fn into_loaded_page(self) -> LoadedPageData {
        LoadedPageData {
            url: self.url,
            title: self.title,
            dom: self.dom,
            stylesheets: self.stylesheets,
            styles: self.styles,
            layout: self.layout,
            display_list: self.display_list,
            images: self.rasterizer.image_cache.into_iter().collect(),
            media_elements: self.media_elements,
            diagnostics: self.diagnostics,
            last_console_logs: self.last_console_logs,
            last_scripts_executed: self.last_scripts_executed,
            last_external_css: self.last_external_css,
            last_images_loaded: self.last_images_loaded,
            last_status: self.last_status,
            last_tls_used: self.last_tls_used,
            viewport_w: self.viewport_w,
            viewport_h: self.viewport_h,
            dpr: self.dpr,
            dark_mode: self.dark_mode,
        }
    }

    /// Apply a completed background [`LoadedPageData`] snapshot into this UI-thread page engine.
    pub fn apply_loaded_page(&mut self, data: LoadedPageData) {
        self.url = data.url;
        self.title = data.title;
        self.dom = data.dom;
        self.stylesheets = data.stylesheets;
        self.styles = data.styles;
        self.layout = data.layout;
        self.display_list = data.display_list;
        self.media_elements = data.media_elements;
        self.diagnostics = data.diagnostics;
        self.last_console_logs = data.last_console_logs;
        self.last_scripts_executed = data.last_scripts_executed;
        self.last_external_css = data.last_external_css;
        self.last_images_loaded = data.last_images_loaded;
        self.last_status = data.last_status;
        self.last_tls_used = data.last_tls_used;
        self.viewport_w = data.viewport_w;
        self.viewport_h = data.viewport_h;
        self.dpr = data.dpr;
        self.dark_mode = data.dark_mode;
        self.scroll_y = 0.0;
        self.suspended = false;
        self.js = None;
        self.rasterizer.clear_caches();
        for (k, img) in data.images {
            self.rasterizer.insert_image(k, img);
        }
        self.rasterizer.invalidate_frame();
    }
}

pub fn extract_host(url: &str) -> String {
    if let Ok(p) = ParsedUrl::parse(url) {
        return p.host;
    }
    url.strip_prefix("cairn://")
        .map(|s| format!("cairn://{}", s.split('/').next().unwrap_or("")))
        .unwrap_or_else(|| "local".to_string())
}

pub fn resolve_relative(base: &str, href: &str) -> Option<String> {
    let trimmed = href.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    if trimmed.starts_with("cairn://")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
    {
        return Some(trimmed.to_string());
    }
    if trimmed.starts_with("javascript:") || trimmed.starts_with("vbscript:") {
        return None;
    }
    let parsed = ParsedUrl::parse(base).ok()?;
    parsed.resolve(trimmed).map(|u| u.canonical())
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

const SUBRESOURCE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PARALLEL_FETCHES: usize = 6;

fn fetch_batch_parallel(
    base: &BrowserNetworkClient,
    urls: &[String],
    page_url: &str,
) -> Vec<Result<NetworkResponse, String>> {
    if urls.is_empty() {
        return Vec::new();
    }
    if urls.len() == 1 {
        let mut req = NetworkRequest::get(&urls[0]);
        req.referrer = Some(page_url.to_string());
        req.is_top_level_nav = false;
        req.with_credentials = false;
        let mut worker = base.subresource_worker(SUBRESOURCE_TIMEOUT);
        return vec![worker.fetch(&req)];
    }
    let slots: Vec<std::sync::Mutex<Option<Result<NetworkResponse, String>>>> = (0..urls.len())
        .map(|_| std::sync::Mutex::new(None))
        .collect();
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let workers = urls.len().min(MAX_PARALLEL_FETCHES);
    std::thread::scope(|s| {
        for _ in 0..workers {
            let slots_ref = &slots;
            let idx_ref = &next_idx;
            s.spawn(move || {
                let mut client = base.subresource_worker(SUBRESOURCE_TIMEOUT);
                loop {
                    let i = idx_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= urls.len() {
                        break;
                    }
                    let mut req = NetworkRequest::get(&urls[i]);
                    req.referrer = Some(page_url.to_string());
                    req.is_top_level_nav = false;
                    req.with_credentials = false;
                    let res = client.fetch(&req);
                    if let Ok(mut slot) = slots_ref[i].lock() {
                        *slot = Some(res);
                    }
                }
            });
        }
    });
    slots
        .into_iter()
        .map(|m| {
            m.into_inner()
                .ok()
                .flatten()
                .unwrap_or_else(|| Err("subresource fetch aborted".to_string()))
        })
        .collect()
}

fn fetch_and_decode_images_parallel(
    base: &BrowserNetworkClient,
    urls: &[String],
    page_url: &str,
) -> Vec<Option<cairn_gfx::DecodedImage>> {
    if urls.is_empty() {
        return Vec::new();
    }
    if urls.len() == 1 {
        let mut req = NetworkRequest::get(&urls[0]);
        req.referrer = Some(page_url.to_string());
        req.is_top_level_nav = false;
        req.with_credentials = false;
        let mut worker = base.subresource_worker(SUBRESOURCE_TIMEOUT);
        let decoded = worker
            .fetch(&req)
            .ok()
            .filter(|r| (200..300).contains(&r.status))
            .and_then(|r| decode_image_bytes(&r.body).ok());
        return vec![decoded];
    }
    let slots: Vec<std::sync::Mutex<Option<cairn_gfx::DecodedImage>>> = (0..urls.len())
        .map(|_| std::sync::Mutex::new(None))
        .collect();
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let workers = urls.len().min(MAX_PARALLEL_FETCHES);
    std::thread::scope(|s| {
        for _ in 0..workers {
            let slots_ref = &slots;
            let idx_ref = &next_idx;
            s.spawn(move || {
                let mut client = base.subresource_worker(SUBRESOURCE_TIMEOUT);
                loop {
                    let i = idx_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= urls.len() {
                        break;
                    }
                    let mut req = NetworkRequest::get(&urls[i]);
                    req.referrer = Some(page_url.to_string());
                    req.is_top_level_nav = false;
                    req.with_credentials = false;
                    let decoded = client
                        .fetch(&req)
                        .ok()
                        .filter(|r| (200..300).contains(&r.status))
                        .and_then(|r| decode_image_bytes(&r.body).ok());
                    if let Some(img) = decoded
                        && let Ok(mut slot) = slots_ref[i].lock()
                    {
                        *slot = Some(img);
                    }
                }
            });
        }
    });
    slots
        .into_iter()
        .map(|m| m.into_inner().ok().flatten())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_pipeline_parses_styles_runs_js_renders_and_suspends() {
        let html = r#"<!doctype html>
        <html>
        <head>
            <title>Cairn Pipeline Test</title>
            <style>
                body { margin: 0; padding: 12px; background: #000000; color: #f5f5f5; }
                .card { display: flex; flex-direction: row; gap: 12px; padding: 16px; background: #16181d; border-radius: 10px; }
                a { color: #34d399; }
            </style>
        </head>
        <body>
            <div class="card">
                <h1 id="heading">Initial</h1>
                <a id="lnk" href="https://example.org/next">Next Page</a>
            </div>
            <script>
                document.getElementById('heading').textContent = 'Mutated by Boa!';
                console.log('engine-ready');
            </script>
        </body>
        </html>"#;

        let mut engine = CairnPageEngine::new(false, true, false);
        let res = engine.load_html(
            "https://example.com/",
            html,
            480,
            320,
            1.0,
            true,
            false,
            |_, _| true,
        );
        assert_eq!(res.title, "Cairn Pipeline Test");
        assert_eq!(res.scripts_executed, 1);
        assert_eq!(res.console_logs, vec!["engine-ready"]);
        assert_eq!(res.rgba.len(), 480 * 320 * 4);
        assert!(res.display_commands >= 2);
        // Card background (#16181d) or accent text (#34d399) should appear in rendered pixels.
        assert!(res.rgba.as_chunks::<4>().0.iter().any(|p| p[1] > 18));

        let heading_id = engine.dom.get_element_by_id("heading").unwrap();
        assert_eq!(engine.dom.text_content(heading_id), "Mutated by Boa!");

        engine.scroll_by(12.0);
        engine.suspend();
        assert!(engine.suspended);
        assert!(engine.layout.is_none());
        engine.resume();
        assert!(!engine.suspended);
        assert!(engine.layout.is_some());
    }

    #[test]
    fn engine_es_modules_wasm_canvas_and_iframe_render() {
        let html = r#"<!doctype html>
        <html><head><title>Gap Closure Test</title>
        <style>body { margin: 0; background: #000000; color: #ffffff; }</style>
        </head><body>
          <canvas id="cv" width="80" height="80"></canvas>
          <iframe width="120" height="80" sandbox srcdoc="<html><body style='margin:0;background:#1d4ed8;'><p id='s'>Safe</p><script>document.getElementById('s').textContent='Pwned';</script></body></html>"></iframe>
          <div id="mod-out">pending</div>
          <script type="module">
            const label = 'module-ok';
            document.getElementById('mod-out').textContent = label;
          </script>
          <script>
            const cv = document.getElementById('cv');
            const ctx = cv.getContext('2d');
            ctx.fillStyle = '#34d399';
            ctx.fillRect(0, 0, 80, 80);
            const wasmAdd = [0,97,115,109,1,0,0,0,1,7,1,96,2,127,127,1,127,3,2,1,0,7,7,1,3,97,100,100,0,0,10,9,1,7,0,32,0,32,1,106,11];
            WebAssembly.instantiate(wasmAdd).then(r => console.log('wasm=' + r.instance.exports.add(20, 22)));
          </script>
        </body></html>"#;

        let mut engine = CairnPageEngine::new(false, true, false);
        let res = engine.load_html(
            "https://example.com/",
            html,
            320,
            240,
            1.0,
            true,
            false,
            |_, _| true,
        );
        assert_eq!(res.scripts_executed, 2);
        assert!(res.console_logs.iter().any(|l| l == "wasm=42"));
        let mod_el = engine.dom.get_element_by_id("mod-out").unwrap();
        assert_eq!(engine.dom.text_content(mod_el), "module-ok");
        // Green canvas pixel (#34d399 -> g=211) AND blue sandboxed iframe pixel (#1d4ed8 -> b=216) must both appear!
        assert!(
            res.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[1] > 180 && p[2] > 120)
        );
        assert!(
            res.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[2] > 180 && p[0] < 60)
        );
    }

    #[test]
    fn scriptless_page_skips_js_runtime_and_fits_small_stack() {
        let handle = std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(|| {
                let mut engine = CairnPageEngine::new(true, true, false);
                let html = r#"<!doctype html><html><head><title>Cairn Home</title>
                    <style>body{margin:0;background:#000;color:#fff;}</style></head>
                    <body><div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:10px;">
                    <a href="cairn://games" style="padding:12px;background:#34d399;color:#000;border-radius:12px;">Games</a>
                    <a href="cairn://tabs" style="padding:12px;background:#121720;color:#fff;border-radius:12px;">Tabs</a>
                    </div></body></html>"#;
                let res = engine.load_html("cairn://home", html, 1080, 2200, 2.0, true, false, |_, _| true);
                assert!(engine.js.is_none(), "scriptless page must not boot boa_engine");
                assert_eq!(res.title, "Cairn Home");
                assert_eq!(res.scripts_executed, 0);
                assert!(res.rgba.len() >= 1080 * 2200 * 4);
            })
            .expect("spawn 1 MiB stack test thread");
        handle
            .join()
            .expect("1 MiB stack scriptless render must not overflow");
    }
}
