//! Cairn Browser — independent pure-Rust web rendering host & CLI.
//!
//! Zero Chromium, zero Blink, zero WebView, zero Servo, zero Wry, zero GTK, zero JNI.
//! Connects `cairn-engine` (HTML5 DOM -> CSS -> taffy Layout -> Boa JS -> tiny-skia/Canvas2D
//! + rustls TLS/HTTP/Cookies/CORS/CSP/WebSocket) with all preserved Cairn Browser modules:
//!   Cairn Search v0.7.0, 25-source AdBlock, bookmarks, downloads, search engines, Game Mode,
//!   120 FPS spring motion, privacy shield, tabs, private browsing, and pure dark/light themes.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;

use cairn_browser::adblock::{AdBlockEngine, FILTER_SOURCES, ResourceType};
use cairn_browser::bookmarks::BookmarkStore;
use cairn_browser::downloads::DownloadManagerState;
use cairn_browser::engines::SearchEngineRegistry;
use cairn_browser::games::GameLibrary;
use cairn_browser::motion::benchmark_120fps;
use cairn_browser::shield::build_shield_js;
use cairn_browser::state::{
    BrowserState, OmniboxAction, apply_navigation_safety, classify_omnibox,
};
use cairn_compat::{BROWSER_VERSION, ENGINE_NAME, capability_matrix, client_hints, user_agent};
use cairn_engine::CairnPageEngine;
use cairn_gfx::{Canvas2D, encode_ppm, vulkan_backend_status};
use cairn_media::{CodecSupport, MediaElementState, can_play_type, parse_webvtt};
use cairn_net::{
    CookieJar, CspPolicy, HttpCache, ReferrerPolicy, WsOpcode, decode_frame, encode_client_frame,
    is_mixed_content, validate_cors_response,
};
use cairn_search::engine::tls_backend_name;
use cairn_search::instant::compute_instant_answer;
use cairn_search::url::ParsedUrl;

fn data_dir() -> PathBuf {
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let dir = PathBuf::from(home).join(".cairn-browser");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn parse_dim_arg(args: &[String], flag: &str, default: u32) -> u32 {
    args.windows(2)
        .find(|w| w[0] == flag)
        .and_then(|w| w[1].parse::<u32>().ok())
        .unwrap_or(default)
        .max(100)
}

fn find_flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

fn print_usage() {
    println!("Cairn Browser v{BROWSER_VERSION} ({ENGINE_NAME}) — Independent Pure-Rust Engine");
    println!("Usage:");
    println!("  cairn-browser --headless-self-test");
    println!(
        "  cairn-browser --render-html <in.html> --out <out.ppm> [--width W] [--height H] [--light]"
    );
    println!(
        "  cairn-browser --render-url <https://...> --out <out.ppm> [--width W] [--height H] [--light]"
    );
    println!("  cairn-browser --search <query>");
    println!("  cairn-browser --answer <expr>");
    println!("  cairn-browser --compat-report <url>");
    println!("  cairn-browser --adblock-stats");
    println!("  cairn-browser --list-bookmarks | --add-bookmark <url> [title]");
    println!("  cairn-browser --list-downloads | --list-games | --list-engines");
    println!(
        "  cairn-browser --add-game <url> [title] | --remove-game <id> | --restore-default-games"
    );
    println!("  cairn-browser --benchmark-120fps");
    println!("  cairn-browser --capabilities");
    println!("  cairn-browser --gui [url]  (requires --features desktop-gui)");
}

fn run_headless_self_test() -> Result<(), String> {
    let dir = data_dir();
    let mut state = BrowserState::new(dir);
    let mut adblock = AdBlockEngine::new();
    let _ = adblock.ingest_list_text("self-test", "||doubleclick.net^\n||ads.example.com^\n");
    let engines = SearchEngineRegistry::with_defaults();
    let games = GameLibrary::with_defaults();
    let downloads = DownloadManagerState::default();
    let mut bookmarks = BookmarkStore::new();
    let _ = bookmarks.add("https://rust-lang.org/", "Rust", "Dev")?;

    // 1. Verify Cairn Search instant answer + omnibox + URL safety.
    let ans = compute_instant_answer("2 + 2 * 10").ok_or("instant answer failed")?;
    if ans.result != "22" {
        return Err(format!("unexpected instant answer: {}", ans.result));
    }
    let (upgraded, _) =
        apply_navigation_safety("http://example.com/?utm_source=x&ok=1", true, true)?;
    if upgraded != "https://example.com/?ok=1" {
        return Err(format!("unexpected URL upgrade: {upgraded}"));
    }
    if !matches!(
        classify_omnibox("rust browser engine"),
        OmniboxAction::Search(_)
    ) {
        return Err("omnibox search classification failed".to_string());
    }

    // 2. Verify full Cairn rendering pipeline (HTML5 -> DOM -> CSS -> Layout -> Boa JS -> tiny-skia).
    let html = r#"<!doctype html>
    <html><head><title>Cairn Self-Test</title>
    <style>
      :root { --accent: #34d399; }
      body { margin: 0; padding: 16px; background: #000000; color: #f5f5f5; }
      .row { display: flex; flex-direction: row; gap: 12px; }
      .card { flex-grow: 1; padding: 14px; background: #14171c; border-radius: 8px; }
      h1 { color: var(--accent); }
    </style></head>
    <body>
      <div class="row">
        <div class="card"><h1 id="t">Before</h1><p>Independent Rust renderer.</p></div>
        <div class="card"><a href="https://example.org/">Link</a></div>
      </div>
      <script>
        document.getElementById('t').textContent = 'Rendered by Cairn';
        Promise.resolve().then(() => console.log('microtask-ok'));
      </script>
    </body></html>"#;

    let mut page = CairnPageEngine::new(false, true, false);
    let rendered = page.load_html(
        "https://cairn.local/",
        html,
        640,
        360,
        1.0,
        true,
        false,
        |u, host| !adblock.check_url(u, Some(host)).blocked,
    );
    if rendered.title != "Cairn Self-Test" || rendered.scripts_executed != 1 {
        return Err("rendering pipeline check failed".to_string());
    }
    let tid = page
        .dom
        .get_element_by_id("t")
        .ok_or("missing #t element")?;
    if page.dom.text_content(tid) != "Rendered by Cairn" {
        return Err("Boa DOM mutation did not persist".to_string());
    }
    if !rendered.console_logs.iter().any(|l| l == "microtask-ok") {
        return Err("Promise microtask did not flush".to_string());
    }

    // 3. Verify Canvas2D, networking security, WebSocket codec, Media/WebVTT.
    let mut canvas = Canvas2D::new(32, 32);
    canvas.fill_color = cairn_css::Color::rgba(52, 211, 153, 255);
    canvas.fill_rect(0.0, 0.0, 16.0, 16.0);
    if canvas.rgba_bytes()[1] != 211 {
        return Err("Canvas2D pixel check failed".to_string());
    }
    let mut jar = CookieJar::new(true, false);
    let u = ParsedUrl::parse("https://example.com/")?;
    jar.store_set_cookie(&u, "session=1; Secure; HttpOnly; SameSite=Strict", false);
    let page_u = ParsedUrl::parse("https://a.example/")?;
    let http_u = ParsedUrl::parse("http://b.example/")?;
    if !is_mixed_content(&page_u, &http_u) {
        return Err("mixed content guard failed".to_string());
    }
    let _ = CspPolicy::parse("default-src 'self'");
    let _ = ReferrerPolicy::StrictOriginWhenCrossOrigin;
    let _ = HttpCache::new(64 * 1024);
    if validate_cors_response(
        "https://a.example",
        true,
        &[("Access-Control-Allow-Origin".into(), "*".into())],
    )
    .is_ok()
    {
        return Err("CORS wildcard credential check failed".to_string());
    }
    let ws = encode_client_frame(WsOpcode::Text, b"ok", [9, 8, 7, 6]);
    let (dec, _) = decode_frame(&ws).ok_or("WebSocket frame decode returned None")?;
    if dec.payload != b"ok" {
        return Err("WebSocket frame codec failed".to_string());
    }
    let mut media = MediaElementState::new("https://example.com/a.mp4", true);
    media.duration_s = 10.0;
    media.cues = parse_webvtt("WEBVTT\n\n00:00:00.000 --> 00:00:05.000\nSub ok\n");
    media.play();
    media.advance(1.0);
    if media.active_subtitle() != Some("Sub ok")
        || can_play_type("video/mp4; widevine") != CodecSupport::UnsupportedDrm
    {
        return Err("media/WebVTT/DRM honesty check failed".to_string());
    }

    // 4. Verify shield JS (no IPC required), private tab, and 120 FPS motion bench.
    let shield_js = build_shield_js("", "[]", "[]", true, true, true, "example.com", false);
    if shield_js.is_empty() {
        return Err("shield JS empty".to_string());
    }
    let pt = state.open_private_tab();
    if state.close_private_tabs() != vec![pt] {
        return Err("private tab cleanup failed".to_string());
    }
    let bench = benchmark_120fps(240);

    println!(
        "SELF-TEST OK | engine={ENGINE_NAME} {BROWSER_VERSION} | tls={} | gfx={} | ua={}",
        tls_backend_name(),
        vulkan_backend_status(),
        user_agent(false)
    );
    println!(
        "  pipeline: cmds={} scripts={} console={:?} pixels={} bytes | adblock_sources={} blocked_test={}",
        rendered.display_commands,
        rendered.scripts_executed,
        rendered.console_logs,
        rendered.rgba.len(),
        FILTER_SOURCES.len(),
        adblock
            .check_url("https://doubleclick.net/ad.js", Some("example.com"))
            .blocked
    );
    println!(
        "  modules: engines={} games={} bookmarks={} downloads={} | 120Hz capacity={:.0} FPS",
        engines.engines.len(),
        games.games.len(),
        bookmarks.list().len(),
        downloads.items.len(),
        bench.avg_fps_capacity
    );
    Ok(())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        return Ok(());
    }
    let dir = data_dir();
    match args[0].as_str() {
        "--headless-self-test" => run_headless_self_test(),
        "--capabilities" => {
            println!("UA (desktop): {}", user_agent(false));
            println!("UA (mobile):  {}", user_agent(true));
            for (k, v) in client_hints(false) {
                println!("Header {k}: {v}");
            }
            for (k, v) in capability_matrix() {
                println!("{k}: {v}");
            }
            Ok(())
        }
        "--answer" => {
            let expr = args.get(1).ok_or("missing expression after --answer")?;
            match compute_instant_answer(expr) {
                Some(a) => println!("[{}] {} = {}", a.kind, a.expression, a.result),
                None => println!("No instant answer for '{expr}'"),
            }
            Ok(())
        }
        "--search" => {
            let q = args[1..].join(" ");
            if q.is_empty() {
                return Err("missing query after --search".to_string());
            }
            let reg = SearchEngineRegistry::load(&dir.join("engines.json"));
            let (eng, clean_q) = reg.resolve_query(&q);
            if let Some(ans) = compute_instant_answer(clean_q) {
                println!("[instant:{}] {} = {}", ans.kind, ans.expression, ans.result);
            }
            if let Some(url) = eng.build_url(clean_q) {
                println!("Engine: {} -> {url}", eng.name);
            } else {
                println!(
                    "Engine: {} (local Cairn Search v0.7.0) query='{clean_q}'",
                    eng.name
                );
            }
            Ok(())
        }
        "--adblock-stats" => {
            let mut adblock = AdBlockEngine::new();
            let cache = dir.join("adblock_cache.txt");
            if cache.exists() {
                let _ = adblock.load_cache(&cache);
            }
            println!("{}", adblock.stats_json().to_pretty_string());
            Ok(())
        }
        "--render-html" => {
            let path = args.get(1).ok_or("missing input HTML path")?;
            let out_path = find_flag_value(&args, "--out").ok_or("missing --out <file.ppm>")?;
            let w = parse_dim_arg(&args, "--width", 1024);
            let h = parse_dim_arg(&args, "--height", 768);
            let dark = !args.iter().any(|a| a == "--light");
            let html = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
            let mut engine = CairnPageEngine::new(false, true, false);
            let res = engine.load_html(
                "file://local/page.html",
                &html,
                w,
                h,
                1.0,
                dark,
                false,
                |_, _| true,
            );
            let ppm = encode_ppm(&res.rgba, res.width, res.height);
            fs::write(out_path, ppm).map_err(|e| format!("write {out_path}: {e}"))?;
            println!(
                "Rendered '{}' ({}x{}, cmds={}, scripts={}, console={:?}) -> {}",
                res.title,
                res.width,
                res.height,
                res.display_commands,
                res.scripts_executed,
                res.console_logs,
                out_path
            );
            println!("Diagnostics: {}", res.diagnostics);
            Ok(())
        }
        "--render-url" => {
            let url = args.get(1).ok_or("missing URL")?;
            let out_path = find_flag_value(&args, "--out").ok_or("missing --out <file.ppm>")?;
            let w = parse_dim_arg(&args, "--width", 1024);
            let h = parse_dim_arg(&args, "--height", 768);
            let dark = !args.iter().any(|a| a == "--light");
            let mut adblock = AdBlockEngine::new();
            let cache = dir.join("adblock_cache.txt");
            if cache.exists() {
                let _ = adblock.load_cache(&cache);
            }
            let mut engine = CairnPageEngine::new(false, true, false);
            let res = engine.load_url(url, w, h, 1.0, dark, |u, host| {
                let rtype = ResourceType::infer(u, "", "", "", u == url);
                !adblock
                    .check_request(u, Some(host), rtype, 0, false)
                    .blocked
            })?;
            let ppm = encode_ppm(&res.rgba, res.width, res.height);
            fs::write(out_path, ppm).map_err(|e| format!("write {out_path}: {e}"))?;
            println!(
                "Rendered '{}' HTTP {} tls={} ({}x{}, css={}, imgs={}, scripts={}, cmds={}) -> {}",
                res.title,
                res.status,
                res.tls_used,
                res.width,
                res.height,
                res.external_css_loaded,
                res.images_loaded,
                res.scripts_executed,
                res.display_commands,
                out_path
            );
            println!("Diagnostics: {}", res.diagnostics);
            Ok(())
        }
        "--compat-report" => {
            let url = args.get(1).ok_or("missing URL")?;
            let mut engine = CairnPageEngine::new(false, true, false);
            match engine.load_url(url, 1024, 768, 1.0, true, |_, _| true) {
                Ok(res) => {
                    println!(
                        "HTTP {} | tls={} | title='{}'",
                        res.status, res.tls_used, res.title
                    );
                    println!("{}", res.diagnostics);
                }
                Err(err) => {
                    println!("FAILED: {err}");
                    println!("{}", engine.diagnostics_summary());
                }
            }
            Ok(())
        }
        "--list-bookmarks" => {
            let store = BookmarkStore::load(&dir.join("bookmarks.json"));
            for b in store.list() {
                println!("[{}] {} — {} ({})", b.id, b.title, b.url, b.folder);
            }
            Ok(())
        }
        "--add-bookmark" => {
            let url = args.get(1).ok_or("missing URL")?;
            let title = args.get(2).map(String::as_str).unwrap_or("");
            let path = dir.join("bookmarks.json");
            let mut store = BookmarkStore::load(&path);
            let b = store.add(url, title, "General")?;
            store.save(&path)?;
            println!("Saved bookmark [{}]: {} -> {}", b.id, b.title, b.url);
            Ok(())
        }
        "--list-downloads" => {
            let dl = DownloadManagerState::load(&dir.join("downloads.json"));
            for d in &dl.items {
                println!("[{}] {} ({:?}) {}", d.id, d.filename, d.status, d.url);
            }
            Ok(())
        }
        "--list-games" => {
            let lib = GameLibrary::load(&dir.join("games.json"));
            for g in &lib.games {
                let compat = if g.desktop_first {
                    format!("desktop-first, mobile={}", g.mobile_compat)
                } else {
                    format!("mobile={}", g.mobile_compat)
                };
                println!(
                    "[{}] {} ({}, {compat}) — {}",
                    g.id, g.title, g.category, g.url
                );
            }
            Ok(())
        }
        "--add-game" => {
            let url = args.get(1).ok_or("missing game URL")?;
            let title = args.get(2).map(String::as_str);
            let path = dir.join("games.json");
            let mut lib = GameLibrary::load(&path);
            let entry = lib.add_game_from_url(url, title, "Custom")?;
            lib.save(&path)?;
            println!(
                "Saved game [{}]: {} -> {}",
                entry.id, entry.title, entry.url
            );
            Ok(())
        }
        "--remove-game" => {
            let id: u64 = args
                .get(1)
                .ok_or("missing game id")?
                .parse()
                .map_err(|_| "game id must be an integer".to_string())?;
            let path = dir.join("games.json");
            let logos_dir = dir.join("logos");
            let mut lib = GameLibrary::load(&path);
            let conf = lib
                .removal_confirmation(id)
                .ok_or_else(|| format!("game id {id} not found"))?;
            let res = lib.remove_game_persisted(id, true, &path, Some(&logos_dir))?;
            println!("{}", conf.message);
            println!("Removed '{}' (id={}).", res.removed_title, res.removed_id);
            if let Some(w) = res.cleanup_warning {
                eprintln!("warning: {w}");
            }
            Ok(())
        }
        "--restore-default-games" => {
            let path = dir.join("games.json");
            let mut lib = GameLibrary::load(&path);
            let n = lib.restore_defaults();
            lib.save(&path)?;
            println!("Restored {n} default game(s); total={}.", lib.games.len());
            Ok(())
        }
        "--list-engines" => {
            let reg = SearchEngineRegistry::load(&dir.join("engines.json"));
            for e in &reg.engines {
                let mark = if e.id == reg.default_id { "*" } else { " " };
                println!("{mark} [{}] {} ({})", e.id, e.name, e.bang);
            }
            Ok(())
        }
        "--benchmark-120fps" => {
            let r = benchmark_120fps(1200);
            println!("{r:?}");
            Ok(())
        }
        "--gui" => {
            #[cfg(feature = "desktop-gui")]
            {
                let target = args.get(1).map(String::as_str).unwrap_or("cairn://home");
                cairn_browser::gui::launch_desktop_gui(target)
            }
            #[cfg(not(feature = "desktop-gui"))]
            {
                Err(
                    "rebuild with --features desktop-gui to launch the pure-Rust desktop window"
                        .to_string(),
                )
            }
        }
        other => Err(format!(
            "unknown option '{other}' (run with no args for usage)"
        )),
    }
}

fn main() {
    if let Err(err) = run() {
        eprintln!("cairn-browser error: {err}");
        std::process::exit(1);
    }
}
