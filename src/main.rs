#![forbid(unsafe_code)]

mod adblock;
mod chrome;
mod downloads;
mod engines;
mod games;
mod motion;
mod shield;
mod state;

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use cairn_search::crawler::CrawlConfig;
use cairn_search::demo::start_demo_site;
use cairn_search::engine::{tls_backend_name, CairnEngine};
use cairn_search::http_client::{fetch, HttpConfig};
use cairn_search::inspect_url_safety;
use cairn_search::instant::compute_instant_answer;
use cairn_search::json::Json;
use cairn_search::url::ParsedUrl;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Fullscreen, WindowBuilder};
use wry::dpi::{LogicalPosition, LogicalSize as WrySize, Position, Size};
use wry::http::{header::CONTENT_TYPE, Response};
use wry::{Rect, WebView, WebViewBuilder};

use crate::adblock::AdBlockEngine;
use crate::chrome::render_shell_document;
use crate::downloads::{DownloadManagerState, DownloadStatus};
use crate::engines::SearchEngineRegistry;
use crate::games::GameLibrary;
use crate::motion::{benchmark_120fps, MotionState, TARGET_FRAME_TIME};
use crate::state::{
    apply_navigation_safety, classify_omnibox, BrowserState, HandMode, OmniboxAction, HOME_URL,
};

const DOCK_BASE_HEIGHT: f64 = 122.0;
const DOCK_TABS_EXTRA: f64 = 56.0;
const DOCK_SUGGEST_EXTRA: f64 = 176.0;

#[derive(Debug)]
enum UserEvent {
    Ipc(String),
    GameIpc(u64, String),
    TitleChanged(u64, String),
    Navigated(u64, String),
    AdblockSynced(String),
    AdblockBlocked,
    GameAdded(String),
    CrawlFinished(String),
    LiveSearchDone(u64, String),
    DownloadsChanged(Option<String>),
    SafetyWarning(String),
}

fn default_data_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("cairn-browser");
    }
    if let Ok(home) = env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join(".local/share/cairn-browser");
    }
    PathBuf::from(".cairn-browser")
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if !args.is_empty() {
        match run_cli(&args) {
            Ok(true) => return,
            Ok(false) => {}
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
    }

    if let Err(e) = run_browser() {
        eprintln!("fatal: {e}");
        std::process::exit(1);
    }
}

fn run_cli(args: &[String]) -> Result<bool, String> {
    let data_dir = default_data_dir();
    let _ = fs::create_dir_all(&data_dir);
    let adblock_path = data_dir.join("adblock_cache.txt");
    let games_path = data_dir.join("games.json");
    let engines_path = data_dir.join("engines.json");
    let search_path = data_dir.join("cairn.state");

    match args[0].as_str() {
        "-h" | "--help" | "help" => {
            println!(
                "cairn-browser {} — 100% safe Rust beta browser (Cairn Search v0.5 + PQ rustls TLS + 120 FPS + Unified Adblocker + Game Mode)\n\n\
USAGE:\n  \
  cairn-browser                                   Launch native desktop browser\n  \
  cairn-browser --sync-adblock                    Download & merge all 23 open-source adblocker lists\n  \
  cairn-browser --adblock-check <url>             Test URL against merged adblock rules\n  \
  cairn-browser --export-adblock-json <file>      Export WebKit Content Blocker JSON rules\n  \
  cairn-browser --add-game <url> [--title T] [--category C]\n  \
  cairn-browser --list-games                      List saved Game Mode tiles\n  \
  cairn-browser --list-engines                    List built-in & custom search engines + !bangs\n  \
  cairn-browser --add-engine <name> <bang> <tpl>  Add a custom search engine template containing {{query}}\n  \
  cairn-browser --search \"<query>\"                Search with embedded Cairn Search\n  \
  cairn-browser --suggest \"<prefix>\"              Autocomplete & instant-answer suggestions\n  \
  cairn-browser --answer \"<expr>\"                 Evaluate math or unit conversion instant answer\n  \
  cairn-browser --benchmark-120fps                Benchmark 1,200 spring ticks against 8.33 ms budget\n  \
  cairn-browser --headless-self-test              Verify all subsystems without opening a window",
                env!("CARGO_PKG_VERSION")
            );
            Ok(true)
        }
        "--sync-adblock" => {
            let mut ab = AdBlockEngine::new();
            let _ = ab.load_cache(&adblock_path);
            println!("Syncing {} open-source adblocker filter lists...", ab.sources.len());
            let summary = ab.sync_all_sources();
            ab.save_cache(&adblock_path)?;
            println!(
                "Synced {}/{} lists ({} failed).",
                summary.sources_succeeded, summary.sources_attempted, summary.sources_failed
            );
            println!(
                "Merged unique rules: {} blocked domains | {} exceptions | {} pattern rules | {} cosmetic selectors",
                summary.total_blocked_domains,
                summary.total_allow_domains,
                summary.total_pattern_rules,
                summary.total_cosmetic_rules
            );
            for st in ab.sources.values() {
                println!("  [{:<14}] {:<36} {}", st.ecosystem, st.name, st.last_status);
            }
            Ok(true)
        }
        "--adblock-check" => {
            let url = args
                .get(1)
                .ok_or_else(|| "missing URL after --adblock-check".to_string())?;
            let mut ab = AdBlockEngine::new();
            let _ = ab.load_cache(&adblock_path);
            let decision = ab.check_url(url, None);
            println!(
                "{} -> blocked={} exception={} rule={}",
                url,
                decision.blocked,
                decision.is_exception,
                decision.matched_rule.as_deref().unwrap_or("none")
            );
            Ok(true)
        }
        "--export-adblock-json" => {
            let out = args
                .get(1)
                .ok_or_else(|| "missing output path after --export-adblock-json".to_string())?;
            let mut ab = AdBlockEngine::new();
            let _ = ab.load_cache(&adblock_path);
            let json = ab.export_webkit_content_blocker_json(50_000);
            fs::write(out, &json).map_err(|e| format!("failed to write {out}: {e}"))?;
            println!("Exported {} bytes of WebKit content blocker JSON to {out}", json.len());
            Ok(true)
        }
        "--add-game" => {
            let url = args
                .get(1)
                .ok_or_else(|| "missing URL after --add-game".to_string())?;
            let mut title: Option<String> = None;
            let mut category = "Custom".to_string();
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--title" => {
                        title = args.get(i + 1).cloned();
                        i += 2;
                    }
                    "--category" => {
                        if let Some(c) = args.get(i + 1) {
                            category = c.clone();
                        }
                        i += 2;
                    }
                    other => return Err(format!("unknown option '{other}'")),
                }
            }
            let mut lib = GameLibrary::load(&games_path);
            let entry = lib.add_game_from_url(url, title.as_deref(), &category)?;
            lib.save(&games_path)?;
            println!(
                "Added game '{}' ({}) [{}] -> {}",
                entry.title, entry.domain, entry.category, entry.url
            );
            Ok(true)
        }
        "--list-games" => {
            let lib = GameLibrary::load(&games_path);
            println!("Game Mode Library ({} titles):", lib.games.len());
            for g in &lib.games {
                println!(
                    "  #{} [{}] {} ({}) plays={} fav={}",
                    g.id, g.category, g.title, g.url, g.play_count, g.favorite
                );
            }
            Ok(true)
        }
        "--list-engines" => {
            let reg = SearchEngineRegistry::load(&engines_path);
            println!("Search Engines ({}, default={}):", reg.engines.len(), reg.default_id);
            for e in &reg.engines {
                let tag = if e.id == reg.default_id { " [DEFAULT]" } else { "" };
                let src = if e.is_cairn { "local Cairn Search" } else { &e.url_template };
                println!("  !{:<6} {:<16} {}{}", e.bang, e.name, src, tag);
            }
            Ok(true)
        }
        "--add-engine" => {
            let name = args
                .get(1)
                .ok_or_else(|| "usage: --add-engine <name> <bang> <url_template_with_{query}>".to_string())?;
            let bang = args
                .get(2)
                .ok_or_else(|| "usage: --add-engine <name> <bang> <url_template_with_{query}>".to_string())?;
            let tpl = args
                .get(3)
                .ok_or_else(|| "usage: --add-engine <name> <bang> <url_template_with_{query}>".to_string())?;
            let mut reg = SearchEngineRegistry::load(&engines_path);
            let entry = reg.add_custom(name, bang, tpl)?;
            reg.save(&engines_path)?;
            println!("Added search engine '{}' (!{}) -> {}", entry.name, entry.bang, entry.url_template);
            Ok(true)
        }
        "--search" => {
            let q = args
                .get(1)
                .ok_or_else(|| "missing query after --search".to_string())?;
            let mut engine = CairnEngine::open(&search_path)?;
            let resp = engine.search(q, 8, true);
            engine.save()?;
            println!("{}", CairnEngine::search_response_json(&resp, true).to_pretty_string());
            Ok(true)
        }
        "--suggest" => {
            let prefix = args
                .get(1)
                .ok_or_else(|| "missing prefix after --suggest".to_string())?;
            let engine = CairnEngine::open(&search_path)?;
            let resp = engine.autocomplete(prefix, 6);
            if let Some(a) = resp.instant_answer {
                println!("[{}] {} = {}", a.kind, a.expression, a.result);
            }
            for s in resp.suggestions {
                println!("  {s}");
            }
            Ok(true)
        }
        "--answer" => {
            let expr = args
                .get(1)
                .ok_or_else(|| "missing expression after --answer".to_string())?;
            match compute_instant_answer(expr) {
                Some(a) => println!("[{}] {} = {}", a.kind, a.expression, a.result),
                None => println!("No instant answer for '{expr}'"),
            }
            Ok(true)
        }
        "--benchmark-120fps" => {
            let report = benchmark_120fps(1200);
            println!(
                "{} FPS Spring Motion Benchmark ({} frames, budget 8,333 us):",
                report.target_fps, report.frames
            );
            println!(
                "  p50={} us | p95={} us | p99={} us | max={} us",
                report.p50_us, report.p95_us, report.p99_us, report.max_us
            );
            println!(
                "  avg capacity={:.0} FPS | missed 120Hz budget={}/{}",
                report.avg_fps_capacity, report.missed_budget_frames, report.frames
            );
            Ok(true)
        }
        "--headless-self-test" => {
            let mut ab = AdBlockEngine::new();
            assert!(ab.check_url("https://pagead2.googlesyndication.com/ad.js", Some("site.com")).blocked);
            assert!(!ab.check_url("https://lichess.org/", Some("lichess.org")).blocked);
            assert!(ab.sources.len() >= 20);
            let lib = GameLibrary::with_defaults();
            assert!(lib.games.len() >= 6);
            let mut reg = SearchEngineRegistry::with_defaults();
            assert!(reg.engines.len() >= 10);
            let _ = reg.add_custom("MDN", "mdn", "https://developer.mozilla.org/en-US/search?q={query}")?;
            let (resolved, rq) = reg.resolve_query("!mdn webgl");
            assert_eq!(resolved.id, "custom-mdn");
            assert_eq!(rq, "webgl");
            let ans = compute_instant_answer("2 + 2 * 10").expect("calculator should answer");
            assert_eq!(ans.result, "22");
            let (upgraded, _) = apply_navigation_safety("http://example.com/?utm_source=x&ok=1", true, true)?;
            assert_eq!(upgraded, "https://example.com/?ok=1");
            assert!(!inspect_url_safety("javascript:alert(1)").safe_to_open);
            assert!(tls_backend_name().contains("rustls"));
            let html = render_shell_document();
            assert!(
                html.contains("Games")
                    && html.contains("data-theme=\"dark\"")
                    && html.contains("data-loop=\"2\"")
                    && html.contains("enginesSheet")
                    && html.contains("omniSuggest")
                    && html.contains("setHttpsBtn")
                    && html.contains("btnCompactWal")
                    && html.contains("downloadsSheet")
                    && html.contains("openDownloadsFromSettings")
                    && html.contains("setCookiesBtn")
                    && html.contains("tabsOverlay")
                    && html.contains("omniOverlay")
            );
            let bench = benchmark_120fps(360);
            assert_eq!(bench.missed_budget_frames, 0);
            let mut st = BrowserState::new(data_dir);
            let p = st.open_private_tab();
            assert!(st.active().is_private);
            st.push_recent_search("do-not-save");
            assert!(st.recent_searches.is_empty());
            assert_eq!(st.close_private_tabs(), vec![p]);
            let t2 = st.open_tab("https://play2048.co/", "2048");
            assert!(st.close_tab(t2));
            println!(
                "PASS headless-self-test: {} adblock sources ({} seed rules), {} games, {} engines, TLS={}, instant_answer=22, chrome {} bytes, 120Hz capacity {:.0} FPS",
                ab.sources.len(),
                ab.total_rules(),
                lib.games.len(),
                reg.engines.len(),
                tls_backend_name(),
                html.len(),
                bench.avg_fps_capacity
            );
            Ok(true)
        }
        other => Err(format!("unknown argument '{other}'. Run 'cairn-browser --help'.")),
    }
}

fn run_browser() -> Result<(), String> {
    let data_dir = default_data_dir();
    let _ = fs::create_dir_all(&data_dir);
    let prefs_path = data_dir.join("prefs.json");
    let games_path = data_dir.join("games.json");
    let engines_path = data_dir.join("engines.json");
    let downloads_path = data_dir.join("downloads.json");
    let adblock_path = data_dir.join("adblock_cache.txt");
    let search_path = data_dir.join("cairn.state");

    let mut browser_state = BrowserState::new(data_dir.clone());
    browser_state.load_prefs(&prefs_path);
    let games = Arc::new(Mutex::new(GameLibrary::load(&games_path)));
    let mut engines = SearchEngineRegistry::load(&engines_path);
    let downloads = Arc::new(Mutex::new(DownloadManagerState::load(&downloads_path)));

    let mut ab_init = AdBlockEngine::new();
    let _ = ab_init.load_cache(&adblock_path);
    let adblock = Arc::new(Mutex::new(ab_init));

    let search_engine = Arc::new(Mutex::new(
        CairnEngine::open(&search_path).unwrap_or_else(|_| CairnEngine::new(Some(search_path.clone()))),
    ));

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("Cairn Browser")
        .with_inner_size(LogicalSize::new(1240.0, 820.0))
        .with_min_inner_size(LogicalSize::new(390.0, 620.0))
        .build(&event_loop)
        .map_err(|e| format!("failed to create window: {e}"))?;

    let initial_size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let shell_html = render_shell_document();

    let shell_proxy = proxy.clone();
    let shell_webview = WebViewBuilder::new()
        .with_custom_protocol("cairn".to_string(), move |_id, request| {
            let uri = request.uri().to_string();
            let body = if uri.contains("shell") || uri.contains("home") || uri.contains("games") || uri.contains("downloads") || uri.ends_with('/') {
                shell_html.as_bytes().to_vec()
            } else {
                b"Not found".to_vec()
            };
            Response::builder()
                .header(CONTENT_TYPE, "text/html; charset=utf-8")
                .body(body.into())
                .unwrap()
        })
        .with_ipc_handler(move |req| {
            let _ = shell_proxy.send_event(UserEvent::Ipc(req.body().to_string()));
        })
        .with_url("cairn://localhost/shell")
        .with_bounds(Rect {
            position: Position::Logical(LogicalPosition::new(0.0, 0.0)),
            size: Size::Logical(WrySize::new(initial_size.width, initial_size.height)),
        })
        .build_as_child(&window)
        .map_err(|e| format!("failed to create shell webview: {e}"))?;

    let mut content_views: HashMap<u64, WebView> = HashMap::new();
    let mut tab_hosts: HashMap<u64, Arc<Mutex<String>>> = HashMap::new();
    let mut tab_private_flags: HashMap<u64, bool> = HashMap::new();
    let mut motion = MotionState::new(browser_state.theme == state::Theme::PureLight);
    let mut tab_drawer_open = false;
    let mut omni_focus = false;
    let mut suggest_open = false;
    let mut sheet_open = false;
    let mut last_frame = Instant::now();
    let mut last_dock_h = DOCK_BASE_HEIGHT;
    let live_search_seq = Arc::new(AtomicU64::new(0));

    let push_state = |wv: &WebView,
                      bs: &BrowserState,
                      gl: &Arc<Mutex<GameLibrary>>,
                      ab: &Arc<Mutex<AdBlockEngine>>,
                      se: &Arc<Mutex<CairnEngine>>,
                      dl: &Arc<Mutex<DownloadManagerState>>,
                      eng_reg: &SearchEngineRegistry,
                      tab_drawer_open: bool,
                      omni_focus: bool| {
        let mut root = Json::object();
        root.insert("theme", Json::String(bs.theme.as_str().to_string()));
        root.insert("hand_mode", Json::String(bs.hand_mode.as_str().to_string()));
        root.insert("smooth_120fps", Json::Bool(bs.smooth_120fps));
        root.insert("https_only", Json::Bool(bs.https_only));
        root.insert("strip_tracking", Json::Bool(bs.strip_tracking));
        root.insert("anti_fingerprint", Json::Bool(bs.anti_fingerprint));
        root.insert("reject_cookies", Json::Bool(bs.reject_cookies));
        root.insert("tls_backend", Json::String(tls_backend_name().to_string()));
        root.insert("engines", eng_reg.to_json());
        {
            let d = dl.lock().unwrap_or_else(|e| e.into_inner());
            root.insert("downloads", d.to_json());
        }
        root.insert("fullscreen", Json::Bool(bs.fullscreen));
        root.insert("game_mode", Json::Bool(bs.game_mode_open));
        root.insert("compact_dock", Json::Bool(!bs.active().is_internal() && !bs.game_mode_open));
        root.insert("tab_drawer_open", Json::Bool(tab_drawer_open));
        root.insert("tabs_open", Json::Bool(tab_drawer_open));
        root.insert("omni_focus", Json::Bool(omni_focus));
        root.insert("tabs", bs.tabs_json());
        root.insert(
            "recent_searches",
            Json::Array(
                bs.recent_searches
                    .iter()
                    .map(|s| Json::String(s.clone()))
                    .collect(),
            ),
        );
        {
            let g = gl.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(arr) = g.to_json().get("games") {
                root.insert("games", arr.clone());
            }
        }
        {
            let a = ab.lock().unwrap_or_else(|e| e.into_inner());
            root.insert("adblock", a.stats_json());
        }
        {
            let s = se.lock().unwrap_or_else(|e| e.into_inner());
            root.insert("search", s.stats_json());
        }
        let js = format!("window.__CAIRN_UPDATE__ && window.__CAIRN_UPDATE__({});", root.to_json_string());
        let _ = wv.evaluate_script(&js);
    };

    let apply_layout = |win: &tao::window::Window,
                        shell: &WebView,
                        views: &HashMap<u64, WebView>,
                        bs: &BrowserState,
                        dock_h: f64,
                        is_sheet_open: bool,
                        is_suggest_open: bool,
                        is_tabs_open: bool,
                        is_omni_focus: bool| {
        let size = win.inner_size().to_logical::<f64>(win.scale_factor());
        let w = size.width.max(100.0);
        let h = size.height.max(100.0);
        let active_id = bs.active().id;
        let show_web = !bs.active().is_internal()
            && !bs.game_mode_open
            && !is_sheet_open
            && !is_tabs_open
            && !is_omni_focus;

        if bs.fullscreen && !bs.active().is_internal() && !bs.game_mode_open && !is_tabs_open && !is_omni_focus {
            // Game / Web Fullscreen: active tab fills entire screen; tiny overlay strip stays clickable.
            let _ = shell.set_bounds(Rect {
                position: Position::Logical(LogicalPosition::new(w - 220.0, h - 54.0)),
                size: Size::Logical(WrySize::new(220.0, 54.0)),
            });
            for (&id, view) in views {
                let _ = view.set_visible(id == active_id);
                if id == active_id {
                    let _ = view.set_bounds(Rect {
                        position: Position::Logical(LogicalPosition::new(0.0, 0.0)),
                        size: Size::Logical(WrySize::new(w, h)),
                    });
                }
            }
        } else if show_web {
            let extra = if is_suggest_open { DOCK_SUGGEST_EXTRA } else { 0.0 };
            let clamped_dock = (dock_h + extra).clamp(DOCK_BASE_HEIGHT, h * 0.68);
            let web_h = (h - clamped_dock).max(1.0);
            let _ = shell.set_bounds(Rect {
                position: Position::Logical(LogicalPosition::new(0.0, web_h)),
                size: Size::Logical(WrySize::new(w, clamped_dock)),
            });
            for (&id, view) in views {
                let _ = view.set_visible(id == active_id);
                if id == active_id {
                    let _ = view.set_bounds(Rect {
                        position: Position::Logical(LogicalPosition::new(0.0, 0.0)),
                        size: Size::Logical(WrySize::new(w, web_h)),
                    });
                }
            }
        } else {
            for view in views.values() {
                let _ = view.set_visible(false);
            }
            let _ = shell.set_bounds(Rect {
                position: Position::Logical(LogicalPosition::new(0.0, 0.0)),
                size: Size::Logical(WrySize::new(w, h)),
            });
        }
    };

    let ensure_content_view = |views: &mut HashMap<u64, WebView>,
                               hosts: &mut HashMap<u64, Arc<Mutex<String>>>,
                               priv_flags: &mut HashMap<u64, bool>,
                               tab_id: u64,
                               is_private: bool,
                               url: &str,
                               win: &tao::window::Window,
                               ab: &Arc<Mutex<AdBlockEngine>>,
                               anti_fp: bool,
                               reject_cookies: bool,
                               px: &tao::event_loop::EventLoopProxy<UserEvent>| {
        if let Some(&prev_priv) = priv_flags.get(&tab_id)
            && prev_priv != is_private
        {
            views.remove(&tab_id);
            hosts.remove(&tab_id);
            priv_flags.remove(&tab_id);
        }
        let host = ParsedUrl::parse(url).ok().map(|u| u.host).unwrap_or_default();
        if let Some(existing) = views.get(&tab_id) {
            if let Some(h) = hosts.get(&tab_id) {
                *h.lock().unwrap_or_else(|e| e.into_inner()) = host;
            }
            let _ = existing.load_url(url);
            return;
        }
        let (cosmetic_css, blocked_json, allow_json, ab_on) = {
            let guard = ab.lock().unwrap_or_else(|e| e.into_inner());
            let (b, a) = guard.compact_domains_json(8_000);
            (guard.cosmetic_css_for_host(&host), b, a, guard.enabled)
        };
        let init_js = shield::build_shield_js(
            &cosmetic_css,
            &blocked_json,
            &allow_json,
            ab_on,
            anti_fp,
            reject_cookies,
            &host,
            true,
        );

        let nav_ab = Arc::clone(ab);
        let nav_px = px.clone();
        let nav_host = Arc::new(Mutex::new(host));
        hosts.insert(tab_id, Arc::clone(&nav_host));
        let title_px = px.clone();
        let ipc_px = px.clone();

        // True ephemeral/incognito WebsiteDataManager (cookies, localStorage, cache isolated).
        let builder = WebViewBuilder::new()
            .with_incognito(is_private)
            .with_url(url)
            .with_initialization_script(&init_js)
            .with_navigation_handler(move |target_url| {
                let low = target_url.to_ascii_lowercase();
                if low.starts_with("javascript:")
                    || low.starts_with("vbscript:")
                    || low.starts_with("file:")
                    || low.starts_with("data:")
                {
                    let _ = nav_px.send_event(UserEvent::SafetyWarning(
                        format!("Blocked unsafe navigation: {target_url}"),
                    ));
                    return false;
                }
                if target_url.starts_with("http://") || target_url.starts_with("https://") {
                    let safety = inspect_url_safety(&target_url);
                    if !safety.safe_to_open {
                        let _ = nav_px.send_event(UserEvent::SafetyWarning(
                            safety.warning.unwrap_or_else(|| "Blocked unsafe URL".to_string()),
                        ));
                        return false;
                    }
                    if let Some(w) = safety.warning {
                        let _ = nav_px.send_event(UserEvent::SafetyWarning(w));
                    }
                    let decision = nav_ab
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .check_main_frame_url(&target_url);
                    if decision.blocked {
                        let _ = nav_px.send_event(UserEvent::AdblockBlocked);
                        return false;
                    }
                    if let Ok(parsed) = ParsedUrl::parse(&target_url) {
                        *nav_host.lock().unwrap_or_else(|e| e.into_inner()) = parsed.host;
                    }
                    let _ = nav_px.send_event(UserEvent::Navigated(tab_id, target_url));
                }
                true
            })
            .with_document_title_changed_handler(move |title| {
                let _ = title_px.send_event(UserEvent::TitleChanged(tab_id, title));
            })
            .with_ipc_handler(move |req| {
                let _ = ipc_px.send_event(UserEvent::GameIpc(tab_id, req.body().to_string()));
            });

        if let Ok(wv) = builder.build_as_child(win) {
            #[cfg(target_os = "linux")]
            attach_webkit_cosmetic_stylesheet(&wv, &cosmetic_css, ab_on);
            views.insert(tab_id, wv);
            priv_flags.insert(tab_id, is_private);
        }
    };

    event_loop.run(move |event, _, control_flow| {
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                let _ = browser_state.save_prefs(&prefs_path);
                let _ = games.lock().unwrap_or_else(|e| e.into_inner()).save(&games_path);
                let _ = engines.save(&engines_path);
                let _ = downloads.lock().unwrap_or_else(|e| e.into_inner()).save(&downloads_path);
                let _ = adblock.lock().unwrap_or_else(|e| e.into_inner()).save_cache(&adblock_path);
                let _ = search_engine.lock().unwrap_or_else(|e| e.into_inner()).save();
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
            }
            Event::UserEvent(user_ev) => match user_ev {
                UserEvent::TitleChanged(tab_id, title) => {
                    if let Some(t) = browser_state.tabs.iter_mut().find(|t| t.id == tab_id) {
                        t.title = title;
                        push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                    }
                }
                UserEvent::Navigated(tab_id, url) => {
                    if let Some(t) = browser_state.tabs.iter_mut().find(|t| t.id == tab_id) {
                        t.sync_url(url);
                        push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                    }
                }
                UserEvent::AdblockBlocked => {
                    push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                }
                UserEvent::SafetyWarning(msg) => {
                    let js = format!(
                        "window.__CAIRN_SAFETY_WARN__ && window.__CAIRN_SAFETY_WARN__({});",
                        Json::String(msg).to_json_string()
                    );
                    let _ = shell_webview.evaluate_script(&js);
                }
                UserEvent::LiveSearchDone(seq, res_json) => {
                    if seq == 0 || live_search_seq.load(Ordering::Relaxed) == seq {
                        let js = format!("window.__CAIRN_SEARCH_RESULTS__ && window.__CAIRN_SEARCH_RESULTS__({res_json});");
                        let _ = shell_webview.evaluate_script(&js);
                        push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                    }
                }
                UserEvent::DownloadsChanged(opt_msg) => {
                    if let Some(msg) = opt_msg {
                        let js = format!(
                            "window.__CAIRN_STATUS__ && window.__CAIRN_STATUS__({});",
                            Json::String(msg).to_json_string()
                        );
                        let _ = shell_webview.evaluate_script(&js);
                    }
                    let dl_json = downloads.lock().unwrap_or_else(|e| e.into_inner()).to_json().to_json_string();
                    let js = format!("window.__CAIRN_DOWNLOADS__ && window.__CAIRN_DOWNLOADS__({dl_json});");
                    let _ = shell_webview.evaluate_script(&js);
                }
                UserEvent::AdblockSynced(msg) | UserEvent::CrawlFinished(msg) | UserEvent::GameAdded(msg) => {
                    let js = format!(
                        "window.__CAIRN_STATUS__ && window.__CAIRN_STATUS__({});",
                        Json::String(msg).to_json_string()
                    );
                    let _ = shell_webview.evaluate_script(&js);
                    push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                }
                UserEvent::GameIpc(_tab_id, raw) => {
                    if let Ok(msg) = Json::parse(&raw) {
                        match msg.get("type").and_then(Json::as_str) {
                            Some("toggle_fullscreen") => {
                                browser_state.fullscreen = !browser_state.fullscreen;
                                window.set_fullscreen(if browser_state.fullscreen {
                                    Some(Fullscreen::Borderless(None))
                                } else {
                                    None
                                });
                                motion.fullscreen_blend.set_target(if browser_state.fullscreen { 1.0 } else { 0.0 });
                                apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                                push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                            }
                            Some("exit_fullscreen") if browser_state.fullscreen => {
                                browser_state.fullscreen = false;
                                window.set_fullscreen(None);
                                motion.fullscreen_blend.set_target(0.0);
                                apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                                push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                            }
                            Some("ad_blocked") => {
                                if let Some(host) = msg.get("host").and_then(Json::as_str) {
                                    let mut guard = adblock.lock().unwrap_or_else(|e| e.into_inner());
                                    guard.blocked_count = guard.blocked_count.saturating_add(1);
                                    if !host.is_empty() && guard.recent_blocked_hosts.len() < 200 {
                                        *guard.recent_blocked_hosts.entry(host.to_string()).or_insert(0) += 1;
                                    }
                                }
                                push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                            }
                            _ => {}
                        }
                    }
                }
                UserEvent::Ipc(raw) => {
                    let Ok(msg) = Json::parse(&raw) else { return };
                    let kind = msg.get("type").and_then(Json::as_str).unwrap_or("");
                    match kind {
                        "ready" => {
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                        }
                        "suggest_open" => {
                            suggest_open = msg.get("open").and_then(Json::as_bool).unwrap_or(false);
                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                        }
                        "suggest" => {
                            let target = msg.get("target").and_then(Json::as_str).unwrap_or("omni");
                            let query = msg.get("query").and_then(Json::as_str).unwrap_or("");
                            let resp = {
                                let eng = search_engine.lock().unwrap_or_else(|e| e.into_inner());
                                eng.autocomplete(query, 6)
                            };
                            let mut payload = Json::object();
                            payload.insert("target", Json::String(target.to_string()));
                            payload.insert("query", Json::String(query.to_string()));
                            if let Some(a) = resp.instant_answer {
                                let mut ao = Json::object();
                                ao.insert("kind", Json::String(a.kind.to_string()));
                                ao.insert("expression", Json::String(a.expression));
                                ao.insert("result", Json::String(a.result));
                                payload.insert("instant_answer", ao);
                            }
                            payload.insert(
                                "suggestions",
                                Json::Array(resp.suggestions.into_iter().map(Json::String).collect()),
                            );
                            let js = format!("window.__CAIRN_SUGGEST__ && window.__CAIRN_SUGGEST__({});", payload.to_json_string());
                            let _ = shell_webview.evaluate_script(&js);
                        }
                        "omnibox" => {
                            let val = msg.get("value").and_then(Json::as_str).unwrap_or("");
                            let seq = msg.get("seq").and_then(Json::as_u64).unwrap_or_else(|| live_search_seq.fetch_add(1, Ordering::Relaxed) + 1);
                            live_search_seq.store(seq, Ordering::Relaxed);
                            suggest_open = false;
                            omni_focus = false;
                            tab_drawer_open = false;
                            match classify_omnibox(val) {
                                OmniboxAction::Blocked(reason) => {
                                    let _ = proxy.send_event(UserEvent::SafetyWarning(reason));
                                }
                                OmniboxAction::Internal(target) => {
                                    browser_state.game_mode_open = target == state::GAMES_URL;
                                    browser_state.active_mut().navigate(target.to_string(), Some("Cairn Home".to_string()));
                                }
                                OmniboxAction::Navigate(raw_url) => {
                                    match apply_navigation_safety(&raw_url, browser_state.https_only, browser_state.strip_tracking) {
                                        Ok((safe_url, warn)) => {
                                            if let Some(w) = warn {
                                                let _ = proxy.send_event(UserEvent::SafetyWarning(w));
                                            }
                                            browser_state.game_mode_open = false;
                                            let tab_id = browser_state.active().id;
                                            let is_priv = browser_state.active().is_private;
                                            browser_state.active_mut().navigate(safe_url.clone(), Some(safe_url.clone()));
                                            ensure_content_view(&mut content_views, &mut tab_hosts, &mut tab_private_flags, tab_id, is_priv, &safe_url, &window, &adblock, browser_state.anti_fingerprint, browser_state.reject_cookies, &proxy);
                                        }
                                        Err(e) => {
                                            let _ = proxy.send_event(UserEvent::SafetyWarning(e));
                                        }
                                    }
                                }
                                OmniboxAction::Search(q) => {
                                    browser_state.game_mode_open = false;
                                    let (target_url, title, is_local_cairn, stripped_q) = {
                                        let (eng_entry, stripped) = engines.resolve_query(&q);
                                        if eng_entry.is_cairn {
                                            (None, format!("Search: {stripped}"), true, stripped.to_string())
                                        } else {
                                            let u = eng_entry.build_url(stripped);
                                            (u, format!("{}: {stripped}", eng_entry.name), false, stripped.to_string())
                                        }
                                    };
                                    browser_state.push_recent_search(&q);
                                    if is_local_cairn {
                                        browser_state.active_mut().navigate(HOME_URL.to_string(), Some(title));
                                        let (resp_json, needs_live, resp_qid) = {
                                            let mut eng = search_engine.lock().unwrap_or_else(|e| e.into_inner());
                                            let resp = eng.search(&stripped_q, 16, true);
                                            let nl = resp.needs_live;
                                            let qid = resp.query_id;
                                            let mut payload = CairnEngine::search_response_json(&resp, true);
                                            payload.insert("searching_live", Json::Bool(nl));
                                            payload.insert("seq", Json::Number(seq as f64));
                                            payload.insert("from_bg", Json::Bool(false));
                                            (payload.to_json_string(), nl, qid)
                                        };
                                        let js = format!("window.__CAIRN_SEARCH_RESULTS__ && window.__CAIRN_SEARCH_RESULTS__({resp_json});");
                                        let _ = shell_webview.evaluate_script(&js);
                                        if needs_live {
                                            let se = Arc::clone(&search_engine);
                                            let px = proxy.clone();
                                            let q_bg = stripped_q.clone();
                                            let seq_guard = Arc::clone(&live_search_seq);
                                            thread::spawn(move || {
                                                if seq_guard.load(Ordering::Acquire) != seq {
                                                    return;
                                                }
                                                let live_hits = cairn_search::live_keyword_search(&q_bg, 16);
                                                if seq_guard.load(Ordering::Acquire) != seq {
                                                    return;
                                                }
                                                let updated = {
                                                    // Store strictly in query-keyed live cache; NEVER pollute main BM25F index.
                                                    let mut eng = se.lock().unwrap_or_else(|e| e.into_inner());
                                                    let resp = eng.apply_live_results_for_query(
                                                        Some(resp_qid),
                                                        &q_bg,
                                                        &live_hits,
                                                        16,
                                                        true,
                                                    );
                                                    let mut payload = CairnEngine::search_response_json(&resp, true);
                                                    payload.insert("searching_live", Json::Bool(false));
                                                    payload.insert("seq", Json::Number(seq as f64));
                                                    payload.insert("from_bg", Json::Bool(true));
                                                    payload.to_json_string()
                                                };
                                                if seq_guard.load(Ordering::Acquire) == seq {
                                                    let _ = px.send_event(UserEvent::LiveSearchDone(seq, updated));
                                                }
                                            });
                                        }
                                    } else if let Some(raw_dest) = target_url {
                                        match apply_navigation_safety(&raw_dest, browser_state.https_only, browser_state.strip_tracking) {
                                            Ok((safe_url, warn)) => {
                                                if let Some(w) = warn {
                                                    let _ = proxy.send_event(UserEvent::SafetyWarning(w));
                                                }
                                                let tab_id = browser_state.active().id;
                                                let is_priv = browser_state.active().is_private;
                                                browser_state.active_mut().navigate(safe_url.clone(), Some(title));
                                                ensure_content_view(&mut content_views, &mut tab_hosts, &mut tab_private_flags, tab_id, is_priv, &safe_url, &window, &adblock, browser_state.anti_fingerprint, browser_state.reject_cookies, &proxy);
                                            }
                                            Err(e) => {
                                                let _ = proxy.send_event(UserEvent::SafetyWarning(e));
                                            }
                                        }
                                    }
                                }
                            }
                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "search_click" => {
                            if let (Some(qid), Some(did), Some(url)) = (
                                msg.get("query_id").and_then(Json::as_u64),
                                msg.get("doc_id").and_then(Json::as_u64),
                                msg.get("url").and_then(Json::as_str),
                            ) {
                                match apply_navigation_safety(url, browser_state.https_only, browser_state.strip_tracking) {
                                    Ok((safe_url, warn)) => {
                                        live_search_seq.fetch_add(1, Ordering::Relaxed);
                                        if let Some(w) = warn {
                                            let _ = proxy.send_event(UserEvent::SafetyWarning(w));
                                        }
                                        let dwell = msg.get("dwell_secs").and_then(Json::as_f64).unwrap_or(10.0).max(0.0);
                                        {
                                            // O(1) WAL append inside CairnEngine::record_click (no full snapshot rewrite).
                                            let mut eng = search_engine.lock().unwrap_or_else(|e| e.into_inner());
                                            let _ = eng.record_click(qid, did as u32, dwell);
                                        }
                                        let tab_id = browser_state.active().id;
                                        let is_priv = browser_state.active().is_private;
                                        browser_state.active_mut().navigate(safe_url.clone(), Some(safe_url.clone()));
                                        ensure_content_view(&mut content_views, &mut tab_hosts, &mut tab_private_flags, tab_id, is_priv, &safe_url, &window, &adblock, browser_state.anti_fingerprint, browser_state.reject_cookies, &proxy);
                                        apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                                        push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                                    }
                                    Err(e) => {
                                        let _ = proxy.send_event(UserEvent::SafetyWarning(e));
                                    }
                                }
                            }
                        }
                        "search_rate" => {
                            if let (Some(did), Some(rating)) = (
                                msg.get("doc_id").and_then(Json::as_u64),
                                msg.get("rating").and_then(Json::as_i64),
                            ) {
                                let qid = msg.get("query_id").and_then(Json::as_u64);
                                // O(1) WAL append inside CairnEngine::record_rating.
                                let mut eng = search_engine.lock().unwrap_or_else(|e| e.into_inner());
                                let _ = eng.record_rating(qid, did as u32, if rating >= 0 { 1 } else { -1 });
                            }
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "set_search_engine" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_str)
                                && engines.set_default(id)
                            {
                                let _ = engines.save(&engines_path);
                                let note = format!("Default search engine: {}", engines.active().name);
                                let js = format!("window.__CAIRN_STATUS__ && window.__CAIRN_STATUS__({});", Json::String(note).to_json_string());
                                let _ = shell_webview.evaluate_script(&js);
                            }
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "add_search_engine" => {
                            let name = msg.get("name").and_then(Json::as_str).unwrap_or("");
                            let bang = msg.get("bang").and_then(Json::as_str).unwrap_or("");
                            let tpl = msg.get("url_template").and_then(Json::as_str).unwrap_or("");
                            let note = match engines.add_custom(name, bang, tpl) {
                                Ok(e) => {
                                    let _ = engines.save(&engines_path);
                                    format!("Added search engine '{}' (!{})", e.name, e.bang)
                                }
                                Err(err) => format!("Could not add engine: {err}"),
                            };
                            let js = format!("window.__CAIRN_STATUS__ && window.__CAIRN_STATUS__({});", Json::String(note).to_json_string());
                            let _ = shell_webview.evaluate_script(&js);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "remove_search_engine" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_str)
                                && engines.remove_custom(id)
                            {
                                let _ = engines.save(&engines_path);
                            }
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "new_tab" => {
                            live_search_seq.fetch_add(1, Ordering::Relaxed);
                            browser_state.game_mode_open = false;
                            browser_state.open_tab(HOME_URL, "Cairn Home");
                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "new_private_tab" => {
                            live_search_seq.fetch_add(1, Ordering::Relaxed);
                            browser_state.game_mode_open = false;
                            browser_state.open_private_tab();
                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "switch_tab" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                                live_search_seq.fetch_add(1, Ordering::Relaxed);
                                browser_state.game_mode_open = false;
                                browser_state.switch_tab(id);
                                apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                                push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                            }
                        }
                        "switch_tab_rel" => {
                            let delta = msg.get("delta").and_then(Json::as_i64).unwrap_or(0);
                            let len = browser_state.tabs.len();
                            if delta != 0 && len > 1 {
                                let cur_id = browser_state.active().id;
                                if let Some(idx) = browser_state.tabs.iter().position(|t| t.id == cur_id) {
                                    let next_idx = (idx as i64 + delta).rem_euclid(len as i64) as usize;
                                    let next_id = browser_state.tabs[next_idx].id;
                                    live_search_seq.fetch_add(1, Ordering::Relaxed);
                                    browser_state.game_mode_open = false;
                                    browser_state.switch_tab(next_id);
                                    apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                                    push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                                }
                            }
                        }
                        "close_tab" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                                if browser_state.close_tab(id) {
                                    content_views.remove(&id);
                                    tab_hosts.remove(&id);
                                    tab_private_flags.remove(&id);
                                }
                                apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                                push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                            }
                        }
                        "go_back" => {
                            live_search_seq.fetch_add(1, Ordering::Relaxed);
                            if let Some(url) = browser_state.active_mut().go_back() {
                                let id = browser_state.active().id;
                                let is_priv = browser_state.active().is_private;
                                if !url.starts_with("cairn://") {
                                    ensure_content_view(&mut content_views, &mut tab_hosts, &mut tab_private_flags, id, is_priv, &url, &window, &adblock, browser_state.anti_fingerprint, browser_state.reject_cookies, &proxy);
                                }
                                apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                                push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                            }
                        }
                        "go_forward" => {
                            live_search_seq.fetch_add(1, Ordering::Relaxed);
                            if let Some(url) = browser_state.active_mut().go_forward() {
                                let id = browser_state.active().id;
                                let is_priv = browser_state.active().is_private;
                                if !url.starts_with("cairn://") {
                                    ensure_content_view(&mut content_views, &mut tab_hosts, &mut tab_private_flags, id, is_priv, &url, &window, &adblock, browser_state.anti_fingerprint, browser_state.reject_cookies, &proxy);
                                }
                                apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                                push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                            }
                        }
                        "reload" => {
                            let id = browser_state.active().id;
                            if let Some(wv) = content_views.get(&id) {
                                let _ = wv.reload();
                            }
                        }
                        "omni_focus" => {
                            let open = msg.get("open").and_then(Json::as_bool).unwrap_or(false);
                            if open {
                                tab_drawer_open = false;
                            }
                            omni_focus = open;
                            if !open {
                                suggest_open = false;
                            }
                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "tab_drawer" | "tabs_open" => {
                            let open = msg.get("open").and_then(Json::as_bool).unwrap_or(false);
                            if open {
                                omni_focus = false;
                                suggest_open = false;
                                sheet_open = false;
                            }
                            tab_drawer_open = open;
                            motion.tab_drawer.set_target(if tab_drawer_open { 1.0 } else { 0.0 });
                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "sheet_open" => {
                            sheet_open = msg.get("open").and_then(Json::as_bool).unwrap_or(false);
                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                        }
                        "toggle_theme" => {
                            browser_state.theme = browser_state.theme.toggle();
                            motion.theme_blend.set_target(if browser_state.theme == state::Theme::PureLight { 1.0 } else { 0.0 });
                            let _ = browser_state.save_prefs(&prefs_path);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "set_hand" => {
                            if let Some(m) = msg.get("mode").and_then(Json::as_str) {
                                browser_state.hand_mode = HandMode::parse(m);
                                let _ = browser_state.save_prefs(&prefs_path);
                                push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                            }
                        }
                        "toggle_motion" => {
                            browser_state.smooth_120fps = !browser_state.smooth_120fps;
                            let _ = browser_state.save_prefs(&prefs_path);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "toggle_https_only" => {
                            browser_state.https_only = !browser_state.https_only;
                            let _ = browser_state.save_prefs(&prefs_path);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "toggle_strip_tracking" => {
                            browser_state.strip_tracking = !browser_state.strip_tracking;
                            let _ = browser_state.save_prefs(&prefs_path);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "toggle_anti_fingerprint" => {
                            browser_state.anti_fingerprint = !browser_state.anti_fingerprint;
                            let _ = browser_state.save_prefs(&prefs_path);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "toggle_reject_cookies" => {
                            browser_state.reject_cookies = !browser_state.reject_cookies;
                            let _ = browser_state.save_prefs(&prefs_path);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "compact_wal" => {
                            let reclaimed = search_engine.lock().unwrap_or_else(|e| e.into_inner()).compact().unwrap_or(0);
                            let note = format!("Compacted Cairn WAL ({reclaimed} bytes reclaimed).");
                            let js = format!("window.__CAIRN_STATUS__ && window.__CAIRN_STATUS__({});", Json::String(note).to_json_string());
                            let _ = shell_webview.evaluate_script(&js);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "clear_data" => {
                            let removed = browser_state.close_private_tabs();
                            for id in removed {
                                content_views.remove(&id);
                                tab_hosts.remove(&id);
                                tab_private_flags.remove(&id);
                            }
                            browser_state.recent_searches.clear();
                            let _ = browser_state.save_prefs(&prefs_path);
                            let js = "window.__CAIRN_STATUS__ && window.__CAIRN_STATUS__(\"Cleared recent searches & closed private tabs.\");";
                            let _ = shell_webview.evaluate_script(js);
                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "toggle_game_mode" => {
                            browser_state.game_mode_open = msg.get("open").and_then(Json::as_bool).unwrap_or(!browser_state.game_mode_open);
                            if browser_state.game_mode_open {
                                live_search_seq.fetch_add(1, Ordering::Relaxed);
                                sheet_open = false;
                                tab_drawer_open = false;
                                omni_focus = false;
                                suggest_open = false;
                                browser_state.fullscreen = false;
                                window.set_fullscreen(None);
                            }
                            motion.game_mode_blend.set_target(if browser_state.game_mode_open { 1.0 } else { 0.0 });
                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "set_loops" => {
                            if let Some(k) = msg.get("loops").and_then(Json::as_u64) {
                                let clamped = (k as u8).clamp(1, 4);
                                {
                                    let mut eng = search_engine.lock().unwrap_or_else(|e| e.into_inner());
                                    eng.set_recurrent_loops(clamped);
                                    let _ = eng.save();
                                }
                                let note = format!("Reasoning loops set to {clamped}×.");
                                let js = format!("window.__CAIRN_STATUS__ && window.__CAIRN_STATUS__({});", Json::String(note).to_json_string());
                                let _ = shell_webview.evaluate_script(&js);
                                push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                            }
                        }
                        "add_game" => {
                            let url = msg.get("url").and_then(Json::as_str).unwrap_or("").to_string();
                            let title = msg.get("title").and_then(Json::as_str).unwrap_or("").to_string();
                            let cat = msg.get("category").and_then(Json::as_str).unwrap_or("Custom").to_string();
                            let gl = Arc::clone(&games);
                            let gp = games_path.clone();
                            let px = proxy.clone();
                            thread::spawn(move || {
                                let res = match games::normalize_safe_game_url(&url)
                                    .and_then(|norm| ParsedUrl::parse(&norm).map(|p| p.canonical()))
                                {
                                    Ok(canon) => {
                                        let (fetched_title, fetched_desc) = adblock::fetch_page_title_and_desc(&canon);
                                        let title_opt = if title.trim().is_empty() {
                                            fetched_title.as_deref()
                                        } else {
                                            Some(title.as_str())
                                        };
                                        let mut lib = gl.lock().unwrap_or_else(|e| e.into_inner());
                                        let r = lib.add_game_offline(&canon, title_opt, fetched_desc.as_deref(), &cat);
                                        if r.is_ok() {
                                            let _ = lib.save(&gp);
                                        }
                                        r
                                    }
                                    Err(e) => Err(e),
                                };
                                let note = match res {
                                    Ok(g) => format!("Added game: {}", g.title),
                                    Err(e) => format!("Could not add game: {e}"),
                                };
                                let _ = px.send_event(UserEvent::GameAdded(note));
                            });
                        }
                        "toggle_game_fav" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                                let mut lib = games.lock().unwrap_or_else(|e| e.into_inner());
                                let _ = lib.toggle_favorite(id);
                                let _ = lib.save(&games_path);
                            }
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "remove_game" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                                let mut lib = games.lock().unwrap_or_else(|e| e.into_inner());
                                if lib.remove_game(id) {
                                    let _ = lib.save(&games_path);
                                }
                            }
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "launch_game" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                                let fs_req = msg.get("fullscreen").and_then(Json::as_bool).unwrap_or(false);
                                let launched = {
                                    let mut lib = games.lock().unwrap_or_else(|e| e.into_inner());
                                    let g = lib.mark_launched(id);
                                    let _ = lib.save(&games_path);
                                    g
                                };
                                if let Some(game) = launched {
                                    match apply_navigation_safety(&game.url, browser_state.https_only, browser_state.strip_tracking) {
                                        Ok((safe_url, warn)) => {
                                            live_search_seq.fetch_add(1, Ordering::Relaxed);
                                            if let Some(w) = warn {
                                                let _ = proxy.send_event(UserEvent::SafetyWarning(w));
                                            }
                                            browser_state.game_mode_open = false;
                                            let tab_id = browser_state.open_game_tab(game.id, safe_url.clone(), game.title);
                                            ensure_content_view(&mut content_views, &mut tab_hosts, &mut tab_private_flags, tab_id, false, &safe_url, &window, &adblock, browser_state.anti_fingerprint, browser_state.reject_cookies, &proxy);
                                            if fs_req {
                                                browser_state.fullscreen = true;
                                                window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                                                motion.fullscreen_blend.set_target(1.0);
                                            }
                                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                                        }
                                        Err(e) => {
                                            let _ = proxy.send_event(UserEvent::SafetyWarning(e));
                                        }
                                    }
                                }
                            }
                        }
                        "toggle_fullscreen" | "set_fullscreen" => {
                            browser_state.fullscreen = if kind == "set_fullscreen" {
                                msg.get("value").and_then(Json::as_bool).unwrap_or(false)
                            } else {
                                !browser_state.fullscreen
                            };
                            window.set_fullscreen(if browser_state.fullscreen {
                                Some(Fullscreen::Borderless(None))
                            } else {
                                None
                            });
                            motion.fullscreen_blend.set_target(if browser_state.fullscreen { 1.0 } else { 0.0 });
                            apply_layout(&window, &shell_webview, &content_views, &browser_state, last_dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "adblock_toggle" => {
                            {
                                let mut ab = adblock.lock().unwrap_or_else(|e| e.into_inner());
                                ab.enabled = !ab.enabled;
                                ab.dirty = true;
                                let _ = ab.save_cache(&adblock_path);
                            }
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "adblock_toggle_source" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_str) {
                                let mut ab = adblock.lock().unwrap_or_else(|e| e.into_inner());
                                if let Some(src) = ab.sources.get_mut(id) {
                                    src.enabled = !src.enabled;
                                    ab.dirty = true;
                                }
                                let _ = ab.save_cache(&adblock_path);
                            }
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "adblock_add_rule" => {
                            if let Some(rule) = msg.get("rule").and_then(Json::as_str) {
                                let mut ab = adblock.lock().unwrap_or_else(|e| e.into_inner());
                                ab.add_custom_rule(rule);
                                let _ = ab.save_cache(&adblock_path);
                            }
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "adblock_sync" => {
                            let ab_arc = Arc::clone(&adblock);
                            let ap = adblock_path.clone();
                            let px = proxy.clone();
                            thread::spawn(move || {
                                let targets = ab_arc.lock().unwrap_or_else(|e| e.into_inner()).enabled_sources();
                                let drained = AdBlockEngine::fetch_sources(targets);
                                let (summary, cache_opt, total_rules) = {
                                    let mut ab = ab_arc.lock().unwrap_or_else(|e| e.into_inner());
                                    let s = ab.apply_fetched_lists(drained);
                                    (s, ab.take_dirty_cache_payload(), ab.total_rules())
                                };
                                if let Some(payload) = cache_opt
                                    && AdBlockEngine::write_cache_atomic(&ap, &payload).is_err()
                                {
                                    ab_arc.lock().unwrap_or_else(|e| e.into_inner()).dirty = true;
                                }
                                let msg = format!(
                                    "Synced {}/{} filter lists — {} unique rules active.",
                                    summary.sources_succeeded,
                                    summary.sources_attempted,
                                    total_rules
                                );
                                let _ = px.send_event(UserEvent::AdblockSynced(msg));
                            });
                        }
                        "crawl" => {
                            if let Some(raw_url) = msg.get("url").and_then(Json::as_str) {
                                let url = raw_url.to_string();
                                let se = Arc::clone(&search_engine);
                                let px = proxy.clone();
                                thread::spawn(move || {
                                    let (priorities, validators) = se.lock().unwrap_or_else(|e| e.into_inner()).prepare_crawl();
                                    let rep = cairn_search::crawler::crawl_with_validators(
                                        &[url],
                                        &CrawlConfig::default(),
                                        &priorities,
                                        &validators,
                                    );
                                    let total_docs = {
                                        let mut eng = se.lock().unwrap_or_else(|e| e.into_inner());
                                        eng.apply_crawl_report(&rep);
                                        let _ = eng.save();
                                        eng.index.doc_count()
                                    };
                                    let _ = px.send_event(UserEvent::CrawlFinished(format!(
                                        "Crawled {} pages ({} 304 skipped, {} sitemap URLs, {} total indexed).",
                                        rep.pages_indexed,
                                        rep.not_modified_skipped,
                                        rep.sitemap_urls_found,
                                        total_docs
                                    )));
                                });
                            }
                        }
                        "seed_demo" => {
                            let se = Arc::clone(&search_engine);
                            let px = proxy.clone();
                            thread::spawn(move || {
                                let msg = match start_demo_site() {
                                    Ok(site) => {
                                        let (priorities, validators) = se.lock().unwrap_or_else(|e| e.into_inner()).prepare_crawl();
                                        let cfg = CrawlConfig {
                                            max_pages: 30,
                                            max_depth: 3,
                                            threads: 4,
                                            politeness_delay: Duration::from_millis(2),
                                            ..CrawlConfig::default()
                                        };
                                        let rep = cairn_search::crawler::crawl_with_validators(
                                            std::slice::from_ref(&site.base_url),
                                            &cfg,
                                            &priorities,
                                            &validators,
                                        );
                                        let mut eng = se.lock().unwrap_or_else(|e| e.into_inner());
                                        eng.apply_crawl_report(&rep);
                                        let _ = eng.save();
                                        format!(
                                            "Loaded demo web index: {} pages indexed ({} sitemap URLs).",
                                            rep.pages_indexed, rep.sitemap_urls_found
                                        )
                                    }
                                    Err(e) => format!("Demo crawl error: {e}"),
                                };
                                let _ = px.send_event(UserEvent::CrawlFinished(msg));
                            });
                        }
                        "reset_learning" => {
                            let mut eng = search_engine.lock().unwrap_or_else(|e| e.into_inner());
                            eng.reset_learning();
                            push_state(&shell_webview, &browser_state, &games, &adblock, &search_engine, &downloads, &engines, tab_drawer_open, omni_focus);
                        }
                        "add_download" => {
                            let url = msg.get("url").and_then(Json::as_str).unwrap_or("");
                            let name = msg.get("filename").and_then(Json::as_str);
                            let mime = msg.get("mime_type").and_then(Json::as_str).unwrap_or("");
                            let res = downloads.lock().unwrap_or_else(|e| e.into_inner()).enqueue(url, name, mime);
                            match res {
                                Ok(entry) => {
                                    let _ = downloads.lock().unwrap_or_else(|e| e.into_inner()).save(&downloads_path);
                                    let _ = proxy.send_event(UserEvent::DownloadsChanged(Some(format!("Downloading {}…", entry.filename))));
                                    spawn_desktop_download(
                                        entry.id,
                                        entry.url,
                                        entry.filename,
                                        Arc::clone(&downloads),
                                        downloads_path.clone(),
                                        default_downloads_dir(&data_dir),
                                        proxy.clone(),
                                    );
                                }
                                Err(e) => {
                                    let _ = proxy.send_event(UserEvent::SafetyWarning(e));
                                }
                            }
                        }
                        "open_download" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                                let path_opt = downloads
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .find(id)
                                    .map(|e| e.local_path.clone());
                                if let Some(p) = path_opt && !p.is_empty() {
                                    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
                                }
                            }
                        }
                        "open_downloads_folder" => {
                            let dir = default_downloads_dir(&data_dir);
                            let _ = fs::create_dir_all(&dir);
                            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
                        }
                        "cancel_download" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                                let mut dl = downloads.lock().unwrap_or_else(|e| e.into_inner());
                                let _ = dl.cancel(id);
                                let _ = dl.save(&downloads_path);
                            }
                            let _ = proxy.send_event(UserEvent::DownloadsChanged(None));
                        }
                        "retry_download" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                                let entry_opt = {
                                    let mut dl = downloads.lock().unwrap_or_else(|e| e.into_inner());
                                    let r = dl.reset_for_retry(id);
                                    if r.is_some() {
                                        let _ = dl.save(&downloads_path);
                                    }
                                    r
                                };
                                if let Some(entry) = entry_opt {
                                    let _ = proxy.send_event(UserEvent::DownloadsChanged(Some(format!("Retrying {}…", entry.filename))));
                                    spawn_desktop_download(
                                        entry.id,
                                        entry.url,
                                        entry.filename,
                                        Arc::clone(&downloads),
                                        downloads_path.clone(),
                                        default_downloads_dir(&data_dir),
                                        proxy.clone(),
                                    );
                                }
                            }
                        }
                        "remove_download" => {
                            if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                                let mut dl = downloads.lock().unwrap_or_else(|e| e.into_inner());
                                let _ = dl.remove(id);
                                let _ = dl.save(&downloads_path);
                            }
                            let _ = proxy.send_event(UserEvent::DownloadsChanged(None));
                        }
                        "clear_completed_downloads" => {
                            {
                                let mut dl = downloads.lock().unwrap_or_else(|e| e.into_inner());
                                let _ = dl.clear_finished();
                                let _ = dl.save(&downloads_path);
                            }
                            let _ = proxy.send_event(UserEvent::DownloadsChanged(None));
                        }
                        _ => {}
                    }
                }
            },
            Event::MainEventsCleared => {
                let now = Instant::now();
                let dt = now.duration_since(last_frame).as_secs_f64();
                last_frame = now;
                if motion.any_active() {
                    motion.step_all(dt);
                    let dock_h = DOCK_BASE_HEIGHT + motion.tab_drawer.value * DOCK_TABS_EXTRA;
                    if (dock_h - last_dock_h).abs() > 0.25 {
                        last_dock_h = dock_h;
                        apply_layout(&window, &shell_webview, &content_views, &browser_state, dock_h, sheet_open, suggest_open, tab_drawer_open, omni_focus);
                    }
                    *control_flow = ControlFlow::WaitUntil(Instant::now() + TARGET_FRAME_TIME);
                } else {
                    *control_flow = ControlFlow::Wait;
                }
            }
            _ => {}
        }
    });
}


#[cfg(target_os = "linux")]
fn attach_webkit_cosmetic_stylesheet(wv: &WebView, cosmetic_css: &str, enabled: bool) {
    use webkit2gtk::{
        UserContentInjectedFrames, UserContentManagerExt, UserStyleLevel, UserStyleSheet,
        WebViewExt,
    };
    use wry::WebViewExtUnix;

    if !enabled || cosmetic_css.is_empty() {
        return;
    }
    let gtk_wv = wv.webview();
    if let Some(ucm) = gtk_wv.user_content_manager() {
        let sheet = UserStyleSheet::new(
            cosmetic_css,
            UserContentInjectedFrames::AllFrames,
            UserStyleLevel::User,
            &[],
            &[],
        );
        ucm.add_style_sheet(&sheet);
    }
}

fn default_downloads_dir(data_dir: &std::path::Path) -> PathBuf {
    if let Ok(xdg) = env::var("XDG_DOWNLOAD_DIR")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg);
    }
    if let Ok(home) = env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join("Downloads");
    }
    data_dir.join("downloads")
}

fn unique_download_path(dir: &std::path::Path, filename: &str) -> PathBuf {
    let base = dir.join(filename);
    if !base.exists() {
        return base;
    }
    let (stem, ext) = match filename.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() && e.len() <= 12 => (s, Some(e)),
        _ => (filename, None),
    };
    for idx in 1..1000 {
        let next = match ext {
            Some(e) => format!("{stem} ({idx}).{e}"),
            None => format!("{stem} ({idx})"),
        };
        let candidate = dir.join(next);
        if !candidate.exists() {
            return candidate;
        }
    }
    base
}

fn spawn_desktop_download(
    id: u64,
    url: String,
    filename: String,
    downloads: Arc<Mutex<DownloadManagerState>>,
    downloads_path: PathBuf,
    target_dir: PathBuf,
    proxy: tao::event_loop::EventLoopProxy<UserEvent>,
) {
    thread::spawn(move || {
        let parsed = match ParsedUrl::parse(&url) {
            Ok(p) => p,
            Err(e) => {
                let mut dl = downloads.lock().unwrap_or_else(|err| err.into_inner());
                let _ = dl.update_progress(id, -1, DownloadStatus::Failed, 0, 0, "", "", &e);
                let _ = dl.save(&downloads_path);
                let _ = proxy.send_event(UserEvent::DownloadsChanged(Some(format!("Download failed: {filename}"))));
                return;
            }
        };
        {
            let mut dl = downloads.lock().unwrap_or_else(|err| err.into_inner());
            let _ = dl.update_progress(id, -1, DownloadStatus::Downloading, 0, 0, "", "", "");
            let _ = dl.save(&downloads_path);
        }
        let _ = proxy.send_event(UserEvent::DownloadsChanged(None));

        let cfg = HttpConfig {
            user_agent: "CairnBrowser/0.6".to_string(),
            timeout: Duration::from_secs(120),
            max_body_bytes: 256 * 1024 * 1024,
            max_redirects: 8,
            enable_openssl_tls: true,
            block_private_ips: true,
        };
        match fetch(&parsed, &cfg) {
            Ok(resp) if (200..300).contains(&resp.status) => {
                let canceled = downloads
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .find(id)
                    .is_none_or(|e| e.status == DownloadStatus::Canceled);
                if canceled {
                    return;
                }
                if let Err(e) = fs::create_dir_all(&target_dir) {
                    let mut dl = downloads.lock().unwrap_or_else(|err| err.into_inner());
                    let msg = format!("mkdir failed: {e}");
                    let _ = dl.update_progress(id, -1, DownloadStatus::Failed, 0, 0, "", "", &msg);
                    let _ = dl.save(&downloads_path);
                    let _ = proxy.send_event(UserEvent::DownloadsChanged(Some(format!("Download failed: {filename}"))));
                    return;
                }
                let out_path = unique_download_path(&target_dir, &filename);
                match fs::write(&out_path, &resp.body) {
                    Ok(()) => {
                        let sz = resp.body.len() as u64;
                        let path_s = out_path.to_string_lossy().into_owned();
                        let mut dl = downloads.lock().unwrap_or_else(|err| err.into_inner());
                        let _ = dl.update_progress(id, -1, DownloadStatus::Completed, sz, sz, &path_s, "", "");
                        let _ = dl.save(&downloads_path);
                        let _ = proxy.send_event(UserEvent::DownloadsChanged(Some(format!("Downloaded {filename}"))));
                    }
                    Err(e) => {
                        let msg = format!("write failed: {e}");
                        let mut dl = downloads.lock().unwrap_or_else(|err| err.into_inner());
                        let _ = dl.update_progress(id, -1, DownloadStatus::Failed, 0, 0, "", "", &msg);
                        let _ = dl.save(&downloads_path);
                        let _ = proxy.send_event(UserEvent::DownloadsChanged(Some(format!("Download failed: {filename}"))));
                    }
                }
            }
            Ok(resp) => {
                let msg = format!("HTTP {}", resp.status);
                let mut dl = downloads.lock().unwrap_or_else(|err| err.into_inner());
                let _ = dl.update_progress(id, -1, DownloadStatus::Failed, 0, 0, "", "", &msg);
                let _ = dl.save(&downloads_path);
                let _ = proxy.send_event(UserEvent::DownloadsChanged(Some(format!("Download failed: {filename} ({msg})"))));
            }
            Err(e) => {
                let mut dl = downloads.lock().unwrap_or_else(|err| err.into_inner());
                let _ = dl.update_progress(id, -1, DownloadStatus::Failed, 0, 0, "", "", &e);
                let _ = dl.save(&downloads_path);
                let _ = proxy.send_event(UserEvent::DownloadsChanged(Some(format!("Download failed: {filename}"))));
            }
        }
    });
}
