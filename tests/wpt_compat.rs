//! Web Platform Tests (WPT) reference-derived automated compatibility suite
//! for Cairn Browser's independent Rust engine.
//!
//! Covers HTML5 parsing & recovery, DOM/Shadow DOM/Events/Forms/Observers,
//! CSS cascade/specificity/vars/@media, Flexbox & Grid layout, Boa JS runtime,
//! networking/cookies/CORS/CSP/mixed-content/WebSocket, Canvas2D/display list,
//! Media/WebVTT/MSE/DRM honesty, and non-spoofing User-Agent compliance.

use std::io::Write;

use cairn_compat::{CompatCategory, SiteDiagnosticLog, client_hints, user_agent};
use cairn_css::{
    Color, Display, compute_styles, matches_selector, parse_selector_list, parse_stylesheet,
    specificity,
};
use cairn_dom::{
    CustomElementRegistry, DomEvent, EventPhase, EventRegistry, MutationKind,
    MutationObserverOptions, MutationObserverRegistry, MutationRecord, ShadowMode, parse_html,
    parse_html_fragment,
};
use cairn_engine::CairnPageEngine;
use cairn_gfx::{Canvas2D, Rasterizer, build_display_list, encode_ppm};
use cairn_js::{HostState, JsRuntime};
use cairn_layout::compute_layout;
use cairn_media::{CodecSupport, MediaElementState, SourceBuffer, can_play_type, parse_webvtt};
use cairn_net::{
    CookieJar, CspPolicy, HttpCache, ReferrerPolicy, WsOpcode, decode_frame, decompress_body,
    encode_client_frame, is_mixed_content, parse_http_response, validate_cors_response,
};
use cairn_search::url::ParsedUrl;

#[test]
fn wpt_html5_error_recovery_entities_and_duplicate_attrs() {
    // Implicit html/head/body, auto-closing <p> before <div>, misnested <b><i></b></i>,
    // void elements, entities, and duplicate attribute first-wins semantics.
    let raw = r#"<!DOCTYPE html>
        <title>A &amp; B &#67; &#x44;</title>
        <p id="p1" class="first" class="dup">One<div id="d1">Two</div>
        <b><i>text</b></i>
        <br><img src="x.png" alt="pic">
        <script>const x = "1 < 2 && 3 > 1";</script>"#;
    let parsed = parse_html(raw);
    assert_eq!(parsed.title, "A & B C D");
    assert!(parsed.dom.document_element().is_some());
    assert!(parsed.dom.head().is_some());
    assert!(parsed.dom.body().is_some());
    let p1 = parsed.dom.get_element_by_id("p1").unwrap();
    assert_eq!(
        parsed.dom.element(p1).unwrap().get_attr("class"),
        Some("first")
    );
    assert_eq!(parsed.scripts.len(), 1);
    assert!(parsed.scripts[0].inline_code.contains("1 < 2 && 3 > 1"));
}

#[test]
fn wpt_dom_events_three_phase_shadow_dom_custom_elements_and_observers() {
    let mut parsed = parse_html(r#"<div id="outer"><button id="btn">Go</button></div>"#);
    let outer = parsed.dom.get_element_by_id("outer").unwrap();
    let btn = parsed.dom.get_element_by_id("btn").unwrap();

    let mut events = EventRegistry::new();
    let mut log = Vec::new();
    events.add_event_listener(outer, "click", true, false, 1);
    events.add_event_listener(btn, "click", false, true, 2);
    events.add_event_listener(outer, "click", false, false, 3);

    let mut ev = DomEvent::new("click", btn, true, true);
    let dom_snap = parsed.dom.clone();
    let not_canceled = events.dispatch(&dom_snap, &mut ev, |ev_ref, id| {
        let phase = match ev_ref.phase {
            EventPhase::Capturing => "cap",
            EventPhase::AtTarget => "at",
            EventPhase::Bubbling => "bub",
            EventPhase::None => "none",
        };
        log.push((id, phase));
    });
    assert!(not_canceled);
    assert_eq!(log, vec![(1, "cap"), (2, "at"), (3, "bub")]);

    // Shadow DOM & CustomElements foundations.
    let shadow = parsed.dom.attach_shadow(outer, ShadowMode::Open).unwrap();
    let frag = parse_html_fragment(&mut parsed.dom, "<span>Shadow!</span>");
    parsed.dom.append_child(shadow, frag);
    assert!(parsed.dom.text_content(shadow).contains("Shadow!"));

    let mut ce = CustomElementRegistry::new();
    assert!(ce.define("cairn-card", "CairnCardElement").is_ok());
    assert!(ce.define("invalid", "BadElement").is_err());

    // MutationObserver records childList mutation.
    let mut mo = MutationObserverRegistry::new();
    let oid = mo.observe(
        outer,
        MutationObserverOptions {
            child_list: true,
            attributes: true,
            character_data: false,
            subtree: true,
            attribute_old_value: false,
        },
    );
    let rec = MutationRecord {
        kind: MutationKind::ChildList,
        target: outer,
        added_nodes: vec![btn],
        removed_nodes: Vec::new(),
        attribute_name: None,
        old_value: None,
    };
    mo.notify(&parsed.dom, &rec);
    let recs = mo.take_records(oid);
    assert_eq!(recs.len(), 1);
}

#[test]
fn wpt_css_specificity_cascade_important_vars_and_media() {
    let html = r#"<div id="root" class="box" data-mode="on"><span>Text</span></div>"#;
    let parsed = parse_html(html);
    let css = r#"
        :root { --fg: #34d399; }
        div { color: #ff0000; display: block; }
        .box { color: #0000ff; }
        #root { color: #112233; }
        div[data-mode="on"] { background: #101010; }
        .box { color: var(--fg) !important; }
        @media (min-width: 400px) { #root { padding: 20px; } }
        @media (min-width: 2000px) { #root { display: none; } }
    "#;
    let sheet = parse_stylesheet(css);
    let styles = compute_styles(&parsed.dom, &[sheet], 800.0, 600.0, true);
    let root_id = parsed.dom.get_element_by_id("root").unwrap();
    let st = styles.get(&root_id).unwrap();
    assert_eq!(st.display, Display::Block);
    assert_eq!(st.color, Color::rgba(0x34, 0xd3, 0x99, 255));
    assert_eq!(st.background_color, Color::rgba(0x10, 0x10, 0x10, 255));
    assert!((st.padding.top - 20.0).abs() < 0.1);

    let sel_id = parse_selector_list("#root").into_iter().next().unwrap();
    assert!(specificity("#root") > specificity(".box"));
    assert!(matches_selector(&parsed.dom, root_id, &sel_id));
}

#[test]
fn wpt_layout_flexbox_and_grid_dimensions() {
    let html = r#"
        <div style="display:flex;flex-direction:row;gap:10px;width:410px;">
            <div id="f1" style="flex-grow:1;height:50px;">Left</div>
            <div id="f2" style="flex-grow:1;height:50px;">Right</div>
        </div>
        <div style="display:grid;grid-template-columns:repeat(3, 1fr);gap:10px;width:320px;">
            <div id="g1" style="height:24px;">1</div>
            <div id="g2" style="height:24px;">2</div>
            <div id="g3" style="height:24px;">3</div>
        </div>"#;
    let parsed = parse_html(html);
    let styles = compute_styles(&parsed.dom, &[parse_stylesheet("")], 600.0, 800.0, true);
    let tree = compute_layout(&parsed.dom, &styles, 600.0, 800.0, 1.0, None);
    let f1 = tree.boxes_by_node[&parsed.dom.get_element_by_id("f1").unwrap()];
    let f2 = tree.boxes_by_node[&parsed.dom.get_element_by_id("f2").unwrap()];
    // Per CSS Flexbox (flex-basis: auto, flex-grow: 1), free space is distributed after
    // intrinsic content size ("Left" vs "Right"), filling the 410px row with 10px gap.
    assert!((f1.width + f2.width + 10.0 - 410.0).abs() < 1.5);
    assert!((f2.x - (f1.x + f1.width + 10.0)).abs() < 1.5);
    assert!(f1.width > 150.0 && f2.width > 150.0);
    let g1 = tree.boxes_by_node[&parsed.dom.get_element_by_id("g1").unwrap()];
    let g3 = tree.boxes_by_node[&parsed.dom.get_element_by_id("g3").unwrap()];
    assert!((g1.width - 100.0).abs() < 1.0);
    assert!(g3.x > g1.x + 200.0);
}

#[test]
fn wpt_js_dom_promises_storage_url_formdata_and_messagechannel() {
    let parsed = parse_html(r#"<div id="root"></div>"#);
    let host = HostState::new(
        parsed.dom,
        "https://wpt.local/path?a=1&b=2",
        user_agent(false),
    );
    let mut rt = JsRuntime::new(host).unwrap();
    rt.eval_script(
        r#"
        const root = document.getElementById('root');
        const child = document.createElement('p');
        child.textContent = 'dynamic';
        root.appendChild(child);
        const fd = new FormData();
        fd.append('k', 'val');
        const ch = new MessageChannel();
        ch.port2.onmessage = (e) => { root.setAttribute('data-msg', e.data); };
        ch.port1.postMessage(fd.get('k'));
        const u = new URL(location.href);
        sessionStorage.setItem('b', u.searchParams.get('b'));
        Promise.resolve('ok').then(v => { root.setAttribute('data-p', v); });
        setTimeout(() => { root.setAttribute('data-t', '1'); }, 0);
        "#,
    )
    .unwrap();
    let _ = rt.pump_event_loop(8);
    let h = rt.host.borrow();
    let root = h.dom.get_element_by_id("root").unwrap();
    assert_eq!(h.dom.text_content(root), "dynamic");
    assert_eq!(
        h.dom.element(root).unwrap().get_attr("data-msg"),
        Some("val")
    );
    assert_eq!(h.dom.element(root).unwrap().get_attr("data-p"), Some("ok"));
    assert_eq!(h.dom.element(root).unwrap().get_attr("data-t"), Some("1"));
    assert_eq!(h.session_storage.get("b").map(String::as_str), Some("2"));
}

#[test]
fn wpt_networking_cookies_cors_csp_chunked_gzip_cache_and_ws() {
    // Chunked HTTP/1.1 response parser.
    let raw_http = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nX-Test: yes\r\n\r\n5\r\nHello\r\n6\r\n World\r\n0\r\n\r\n";
    let (status, hdrs, body) = parse_http_response(raw_http, 4096).unwrap();
    assert_eq!(status, 200);
    assert_eq!(body, b"Hello World");
    assert!(hdrs.iter().any(|(k, v)| k == "X-Test" && v == "yes"));

    // Gzip roundtrip.
    let mut gz_enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz_enc.write_all(b"wpt-gzip-body").unwrap();
    let gz = gz_enc.finish().unwrap();
    assert_eq!(
        decompress_body(&gz, "gzip", 4096).unwrap(),
        b"wpt-gzip-body"
    );

    // Cookies: Secure/HttpOnly/SameSite/3rd-party.
    let mut jar = CookieJar::new(true, false);
    let u = ParsedUrl::parse("https://site.example/app").unwrap();
    assert!(jar.store_set_cookie(&u, "auth=1; Secure; HttpOnly; SameSite=Strict", false));
    assert!(!jar.store_set_cookie(&u, "trk=9; Secure; SameSite=None", true));
    let js_view = jar
        .cookie_header_for_request(&u, true, false, true)
        .unwrap_or_default();
    assert!(!js_view.contains("auth="));

    // CORS / CSP / Mixed Content / ReferrerPolicy.
    let http_sub = ParsedUrl::parse("http://insecure.example/x.js").unwrap();
    assert!(is_mixed_content(&u, &http_sub));
    assert!(
        ReferrerPolicy::StrictOriginWhenCrossOrigin
            .header_value(&u, &http_sub)
            .is_none()
    );
    let csp = CspPolicy::parse("default-src 'self'");
    assert!(!csp.allows_inline_script());
    assert!(
        validate_cors_response(
            "https://site.example",
            true,
            &[("Access-Control-Allow-Origin".into(), "*".into())]
        )
        .is_err()
    );

    // Cache & WebSocket.
    let mut cache = HttpCache::new(64 * 1024);
    cache.store(
        "https://site.example/",
        200,
        &[("Cache-Control".into(), "max-age=120".into())],
        b"cached",
    );
    assert!(cache.get_fresh("https://site.example/").is_some());
    let frame = encode_client_frame(WsOpcode::Text, b"hello-ws", [4, 3, 2, 1]);
    let (decoded, used) = decode_frame(&frame).unwrap();
    assert_eq!(used, frame.len());
    assert_eq!(decoded.payload, b"hello-ws");
}

#[test]
fn wpt_graphics_media_and_honest_compat_guarantees() {
    let parsed = parse_html(r#"<div style="width:120px;height:60px;background:#34d399;">Hi</div>"#);
    let styles = compute_styles(&parsed.dom, &[parse_stylesheet("")], 240.0, 120.0, true);
    let mut rast = Rasterizer::new();
    let tree = compute_layout(
        &parsed.dom,
        &styles,
        240.0,
        120.0,
        1.0,
        rast.font.as_deref(),
    );
    let dl = build_display_list(&tree, 0.0);
    let rgba = rast.render(&dl, 240, 120, Color::BLACK);
    let ppm = encode_ppm(&rgba, 240, 120);
    assert!(ppm.starts_with(b"P6\n240 120\n255\n"));

    let mut c = Canvas2D::new(16, 16);
    c.fill_color = Color::rgba(10, 200, 100, 255);
    c.fill_rect(0.0, 0.0, 8.0, 8.0);
    assert_eq!(c.rgba_bytes()[1], 200);

    let mut media = MediaElementState::new("https://example.com/a.webm", true);
    media.cues = parse_webvtt("WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nLine 1\n");
    media.play();
    media.advance(2.0);
    assert_eq!(media.active_subtitle(), Some("Line 1"));
    assert_eq!(
        can_play_type("video/mp4; widevine"),
        CodecSupport::UnsupportedDrm
    );
    let mut sb = SourceBuffer::new("video/webm", 8);
    sb.append(0, vec![1; 5]);
    sb.append(1000, vec![2; 5]);
    assert!(sb.total_bytes() <= 8);

    // Honest identification — zero Chrome/Blink/Gecko/WebKit spoofing.
    let ua = user_agent(true);
    assert!(ua.contains("CairnEngine"));
    assert!(!ua.to_ascii_lowercase().contains("chrome/"));
    assert!(!ua.to_ascii_lowercase().contains("applewebkit/"));
    assert!(
        client_hints(true)
            .iter()
            .any(|(k, v)| *k == "Sec-CH-UA" && v.contains("CairnEngine"))
    );

    let mut diag = SiteDiagnosticLog::new();
    diag.record(
        "video.example",
        CompatCategory::ProprietaryRequirement,
        "widevine",
        "DRM unsupported",
    );
    assert!(
        diag.summary_for("video.example")
            .contains("proprietary_requirement=1")
    );

    // Unified engine pipeline sanity check.
    let mut engine = CairnPageEngine::new(false, true, false);
    let out = engine.load_html(
        "https://wpt.local/",
        r#"<title>WPT</title><a href="/next">Next</a><video type="video/mp4; widevine"></video>"#,
        320,
        240,
        1.0,
        true,
        false,
        |_, _| true,
    );
    assert_eq!(out.title, "WPT");
    assert!(out.diagnostics.contains("proprietary_requirement=1"));
}
