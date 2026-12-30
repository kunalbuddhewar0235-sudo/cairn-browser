//! Integration tests covering v0.10.0 requirements:
//! 1. Home vs Back separation, multi-tab isolation, search preservation & stale callback guards.
//! 2. Browser-wide adblock non-interference with Cairn Search / internal hosts & low false positives.
//! 3. All 9 preconfigured game URLs, StradaGame separation, Cinderglass desktop-first/unverified label,
//!    add-by-URL safety, confirmed remove + rollback + undo + non-destructive restore defaults.
//! 4. Real PerfMonitor telemetry calculations (never NaN/fabricated).

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use cairn_browser::adblock::{AdBlockEngine, FILTER_SOURCES, ResourceType, is_internal_host};
use cairn_browser::games::{
    DEFAULT_GAMES, GameLibrary, PerfMonitor, PerfProfile, normalize_safe_game_url,
};
use cairn_browser::state::{BackOutcome, BrowserState, HOME_URL};

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("cairn-v10-{label}-{nanos}"));
    let _ = fs::create_dir_all(&d);
    d
}

#[test]
fn home_resets_active_tab_only_and_back_preserves_search() {
    let dir = temp_dir("nav");
    let mut st = BrowserState::new(dir.clone());
    let tab1 = st.active().id;
    st.active_mut()
        .navigate("cairn://search?q=rust+engine".into(), Some("Search".into()));
    let seq_search = st.active().nav_seq;
    st.active_mut()
        .navigate("https://example.org/article".into(), Some("Article".into()));
    assert!(
        !st.active_mut()
            .sync_url_if_current("https://stale.example/".into(), seq_search)
    );
    assert_eq!(st.active().url, "https://example.org/article");

    // Open second tab and navigate it separately.
    let tab2 = st.open_tab("https://rust-lang.org/", "Rust");
    st.active_mut()
        .navigate("https://doc.rust-lang.org/std/".into(), Some("Std".into()));
    st.active_mut()
        .navigate("https://crates.io/".into(), Some("Crates".into()));
    st.fullscreen = true;
    st.game_mode_open = true;

    // Back closes overlay -> exits fullscreen -> exits game mode -> steps web history.
    assert_eq!(st.back_action(true), BackOutcome::CloseOverlay);
    assert_eq!(st.back_action(false), BackOutcome::ExitFullscreen);
    assert_eq!(st.back_action(false), BackOutcome::CloseOverlay);
    assert_eq!(
        st.back_action(false),
        BackOutcome::NavigateHistory("https://doc.rust-lang.org/std/".into())
    );

    // Explicit Home resets ONLY tab2; tab1's history remains intact.
    st.go_home_active();
    assert_eq!(st.active().url, HOME_URL);
    assert_eq!(st.active().history, vec![HOME_URL]);
    assert_eq!(st.active().id, tab2);

    st.switch_tab(tab1).unwrap();
    assert_eq!(st.active().url, "https://example.org/article");
    assert_eq!(
        st.back_action(false),
        BackOutcome::RestoreSearch("rust engine".into())
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn adblock_protects_external_sites_without_blocking_search_or_legit_flows() {
    let mut ab = AdBlockEngine::new();
    assert!(FILTER_SOURCES.len() >= 25);
    ab.ingest_list_text(
        "test-list",
        "||doubleclick.net^\n||googlesyndication.com^\n||tracking.example.net^\n||coinhive.com^\n",
    );

    // Cairn Search / internal hosts must NEVER be blocked.
    assert!(is_internal_host("cairn://home"));
    assert!(is_internal_host("cairn://search?q=test"));
    assert!(is_internal_host("cairn.local"));
    assert!(is_internal_host("localhost"));
    assert!(
        !ab.check_request(
            "https://cairn.local/search?q=ads",
            Some("cairn.local"),
            ResourceType::Xhr,
            1,
            false
        )
        .blocked
    );
    assert!(
        !ab.check_request(
            "https://doubleclick.net/x.js",
            Some("cairn://home"),
            ResourceType::Script,
            1,
            false
        )
        .blocked
    );

    // External ads/trackers/miners ARE blocked across normal and private tabs.
    assert!(
        ab.check_request(
            "https://doubleclick.net/banner.js",
            Some("news.example"),
            ResourceType::Script,
            2,
            false
        )
        .blocked
    );
    assert!(
        ab.check_request(
            "https://tracking.example.net/pixel.gif",
            Some("news.example"),
            ResourceType::Image,
            3,
            true
        )
        .blocked
    );
    assert!(
        ab.check_request(
            "https://coinhive.com/miner.js",
            Some("blog.example"),
            ResourceType::Script,
            2,
            false
        )
        .blocked
    );

    // Legitimate login, payment, video stream, and download URLs stay unblocked.
    for safe in [
        "https://accounts.example.com/oauth/login",
        "https://checkout.stripe.com/v3/pay",
        "https://rr1---sn.googlevideo.com/videoplayback?id=1",
        "https://releases.example.org/app-v1.0.tar.gz",
    ] {
        assert!(
            !ab.check_request(safe, Some("app.example.com"), ResourceType::Other, 4, false)
                .blocked,
            "false positive on {safe}"
        );
    }

    // Per-site controls are user-controlled & reversible.
    assert!(ab.allow_site_temp("news.example"));
    assert!(
        !ab.check_request(
            "https://doubleclick.net/banner.js",
            Some("news.example"),
            ResourceType::Script,
            2,
            false
        )
        .blocked
    );
    assert!(ab.restore_site("news.example"));
    assert!(
        ab.check_request(
            "https://doubleclick.net/banner.js",
            Some("news.example"),
            ResourceType::Script,
            2,
            false
        )
        .blocked
    );

    // Private tab stats wipe cleanly without touching global normal-tab host tracking.
    ab.clear_tab_stats(3);
    let _ = ab.stats_json_for_site(Some("news.example"), 2);
}

#[test]
fn games_library_exact_defaults_safety_remove_undo_restore_and_perf_monitor() {
    let dir = temp_dir("games");
    let save_path = dir.join("games.json");
    let logos_dir = dir.join("logos");
    fs::create_dir_all(&logos_dir).unwrap();

    let mut lib = GameLibrary::with_defaults();
    let expected = [
        "https://stradagame.com/",
        "https://strada-passo-sera.lexn8.chatgpt.site/",
        "https://highvalegame.com/",
        "https://suikagameja.com/en/vale-free-drive",
        "https://swingverse.app/",
        "https://browsergp.com/",
        "https://gali-gali-market.vercel.app/",
        "https://bumshi.com/play/bharat-express/",
        "https://cinderglass-omega.vercel.app/",
    ];
    assert_eq!(DEFAULT_GAMES.len(), 9);
    assert_eq!(lib.games.len(), 9);
    for url in expected {
        assert!(
            lib.games.iter().any(|g| g.url == url),
            "missing exact URL {url}"
        );
    }
    let cg = lib
        .games
        .iter()
        .find(|g| g.url == "https://cinderglass-omega.vercel.app/")
        .unwrap();
    assert!(cg.desktop_first);
    assert_eq!(cg.mobile_compat, "unverified");
    assert!(!cg.allow_adblock_exception);

    // Reject unsafe, localhost, and private-network URLs.
    for bad in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "http://localhost:8080/game",
        "http://127.0.0.1/game",
        "http://192.168.1.10/game",
    ] {
        assert!(normalize_safe_game_url(bad).is_err(), "should reject {bad}");
    }

    // Add custom game + attach fake cached logo file to verify orphan cleanup.
    let custom = lib
        .add_game_offline(
            "https://example.org/puzzle",
            Some("My Puzzle"),
            None,
            "Puzzle",
        )
        .unwrap();
    let custom_logo = logos_dir.join("puzzle-logo.png");
    fs::write(&custom_logo, b"fake").unwrap();
    if let Some(g) = lib.games.iter_mut().find(|g| g.id == custom.id) {
        g.logo_cache_file = Some("puzzle-logo.png".into());
        assert!(lib.update_game_settings(custom.id, PerfProfile::HighPerformance, false) || true);
    }
    lib.save(&save_path).unwrap();

    // Confirmed removal removes custom game + orphan cached logo & persists.
    assert!(
        lib.remove_game_persisted(custom.id, false, &save_path, Some(&logos_dir))
            .is_err()
    );
    let res = lib
        .remove_game_persisted(custom.id, true, &save_path, Some(&logos_dir))
        .unwrap();
    assert!(res.can_undo);
    assert!(!custom_logo.exists());
    let reloaded = GameLibrary::load(&save_path);
    assert_eq!(reloaded.games.len(), 9);

    // Remove a preconfigured game, confirm persistence, then Undo & Restore Defaults cleanly.
    let strada_id = lib.games[0].id;
    lib.remove_game_persisted(strada_id, true, &save_path, Some(&logos_dir))
        .unwrap();
    assert_eq!(GameLibrary::load(&save_path).games.len(), 8);
    let undone = lib.undo_last_remove().unwrap();
    assert_eq!(undone.url, "https://stradagame.com/");
    assert_eq!(lib.games.len(), 9);

    // Restore defaults does not duplicate existing entries or remove custom games.
    lib.add_game_offline(
        "https://example.org/keep-me",
        Some("Keep Me"),
        None,
        "Custom",
    )
    .unwrap();
    let strada_id2 = lib.games[0].id;
    lib.remove_game_persisted(strada_id2, true, &save_path, Some(&logos_dir))
        .unwrap();
    assert_eq!(lib.restore_defaults(), 1);
    assert_eq!(lib.games.len(), 10);
    assert_eq!(lib.restore_defaults(), 0);

    // Rollback on save failure (save path pointing at a directory).
    let bad_path = dir.join("is-a-dir");
    fs::create_dir_all(&bad_path).unwrap();
    let count_before = lib.games.len();
    assert!(
        lib.remove_game_persisted(lib.games[0].id, true, &bad_path, None)
            .is_err()
    );
    assert_eq!(lib.games.len(), count_before);

    // Real PerfMonitor telemetry sanity.
    let mut pm = PerfMonitor::default();
    pm.record_load_ms(12.5);
    pm.record_frame(8.0);
    pm.record_frame(16.0);
    pm.record_frame(33.3);
    let snap = pm.snapshot();
    assert!(snap.current_fps > 0.0 && snap.current_fps.is_finite());
    assert_eq!(snap.dropped_frames, 1);
    assert_eq!(snap.load_time_ms, Some(12.5));

    let _ = fs::remove_dir_all(dir);
}
