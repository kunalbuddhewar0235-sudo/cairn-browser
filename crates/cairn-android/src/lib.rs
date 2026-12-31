//! Pure-Rust Android ARM64 mobile-only `NativeActivity` entry point for Cairn Browser v0.20.0.
//!
//! Zero Java, zero Kotlin, zero JNI application code, zero Android WebView / Chromium / Blink / Servo.
//! Reuses `src/adblock.rs`, `src/bookmarks.rs`, `src/downloads.rs`, `src/games.rs`, and `src/state.rs`
//! directly as single sources of truth with Cairn Shield AES-256-GCM encrypted persistence
//! (fail-closed migration + Argon2id backups), real asynchronous Cairn Search with click learning,
//! phishing/homograph checks, permission dashboard, Safari-inspired OLED dark/light UI with
//! DPR/safe-area/rounded-border fixes, Steam-like Web Gaming Hub, and immersive Game Mode HUD.

#![cfg_attr(not(target_os = "android"), forbid(unsafe_code))]

use cairn_compat::{BROWSER_VERSION, ENGINE_NAME, user_agent};
use cairn_gfx::vulkan_backend_status;

/// Describe the Android native backend configuration cleanly on both host and ARM64 targets.
pub fn android_backend_info() -> String {
    format!(
        "native_activity=android-activity-0.6.2;has_code=false;jni=app_none_transitive_android_activity;webview=none;engine={ENGINE_NAME}/{BROWSER_VERSION};gfx={};ua={}",
        vulkan_backend_status(),
        user_agent(true),
    )
}

/// Convert a row of RGBA8888 pixels into packed little-endian RGB565 pixels.
/// Used safely when an Android `ANativeWindow` surface ignores `R8G8B8A8_UNORM`
/// and supplies `R5G6B5_UNORM` (2 bytes/pixel), preventing buffer-overflow SIGSEGVs.
pub fn rgba_to_rgb565_row(src_rgba: &[u8], dst_rgb565: &mut [u8], pixel_count: usize) {
    let n = pixel_count
        .min(src_rgba.len() / 4)
        .min(dst_rgb565.len() / 2);
    for i in 0..n {
        let r = src_rgba[i * 4] as u16;
        let g = src_rgba[i * 4 + 1] as u16;
        let b = src_rgba[i * 4 + 2] as u16;
        let packed = ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3);
        let le = packed.to_le_bytes();
        dst_rgb565[i * 2] = le[0];
        dst_rgb565[i * 2 + 1] = le[1];
    }
}

pub mod ui;

#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../../src/adblock.rs"]
mod adblock;

#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../../src/bookmarks.rs"]
mod bookmarks;

#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../../src/downloads.rs"]
mod downloads;

#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../../src/engines.rs"]
mod engines;

#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../../src/games.rs"]
mod games;

#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../../src/state.rs"]
mod state;

#[cfg(target_os = "android")]
mod android_entry {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, RwLock};
    use std::time::{Duration, Instant};

    use android_activity::input::{InputEvent, KeyAction, Keycode, MotionAction};
    use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
    use cairn_compat::{BROWSER_VERSION, ENGINE_NAME};
    use cairn_engine::{CairnPageEngine, LoadedPageData, extract_host};
    use cairn_net::SharedNetworkState;
    use cairn_search::instant::compute_instant_answer;
    use cairn_search::live::{
        LiveProviderKeys, LiveSearchResult, live_keyword_search_bundle_cancellable,
    };
    use cairn_search::{CairnEngine, SearchResponse};
    use cairn_shield::{EncryptedStore, KeyDomain, PermissionStore, inspect_phishing_risk};
    use ndk::hardware_buffer_format::HardwareBufferFormat;
    use ndk::native_window::NativeWindow;

    use super::adblock::{AdBlockEngine, FILTER_SOURCES, ResourceType, is_internal_host};
    use super::bookmarks::BookmarkStore;
    use super::downloads::DownloadManagerState;
    use super::engines::SearchEngineRegistry;
    use super::games::{
        GameLibrary, GamePreview, PerfMonitor, PerfProfile, normalize_safe_game_url,
    };
    use super::state::{
        ALL_MENU_ACTIONS, AccentColor, BrowserState, ClosedTabRecord, HOME_URL, HomeBgPreset,
        HomeSection, OmniboxAction, ThemeMode, ToolbarLayout, apply_navigation_safety,
        classify_omnibox,
    };
    use super::ui::{self, SafeArea, UiPalette};

    const MAX_TABS: usize = 12;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum InputMode {
        None,
        Omnibox,
        AddGameUrl,
        SearchGames,
        SetGameLogo(u64),
        AddEngine,
        SearchTabs,
        FindInPage,
        SetSearchKeys,
    }

    impl InputMode {
        fn label(self) -> &'static str {
            match self {
                Self::None => "",
                Self::Omnibox => "Search or enter URL",
                Self::AddGameUrl => "Paste game HTTPS URL",
                Self::SearchGames => "Filter gaming hub",
                Self::SetGameLogo(_) => "Manual logo HTTPS URL",
                Self::AddEngine => "Name|https://site/search?q={query}",
                Self::SearchTabs => "Filter open tabs",
                Self::FindInPage => "Find in page",
                Self::SetSearchKeys => "brave:KEY or google:KEY|CX or clear",
            }
        }
    }

    enum BgJobResult {
        GamePreviewReady(Result<GamePreview, String>),
        LogoCached {
            id: u64,
            result: Result<String, String>,
        },
        SearchLiveReady {
            seq: u64,
            query_id: u64,
            query: String,
            hits: Vec<LiveSearchResult>,
            suggestions: Vec<String>,
        },
        PageLoaded {
            tab_id: u64,
            seq: u64,
            url: String,
            started: Instant,
            result: Result<Box<LoadedPageData>, String>,
        },
    }

    struct TabEntry {
        id: u64,
        url: String,
        title: String,
        history: Vec<String>,
        history_idx: usize,
        group: String,
        pinned: bool,
        locked: bool,
        is_private: bool,
        is_game: bool,
        game_id: Option<u64>,
        saved_search_query: Option<String>,
        nav_seq: u64,
        loading: bool,
        engine: CairnPageEngine,
    }

    impl TabEntry {
        fn new(id: u64, url: &str, title: &str, is_private: bool) -> Self {
            Self {
                id,
                url: url.to_string(),
                title: title.to_string(),
                history: vec![url.to_string()],
                history_idx: 0,
                group: "Default".to_string(),
                pinned: false,
                locked: false,
                is_private,
                is_game: false,
                game_id: None,
                saved_search_query: None,
                nav_seq: 1,
                loading: false,
                engine: CairnPageEngine::new(true, true, is_private),
            }
        }

        fn bump_nav_seq(&mut self) -> u64 {
            self.nav_seq = self.nav_seq.saturating_add(1);
            self.nav_seq
        }

        fn is_stale_nav(&self, seq: u64) -> bool {
            seq != self.nav_seq
        }

        fn go_home(&mut self) {
            self.url = HOME_URL.to_string();
            self.title = "Cairn Home".to_string();
            self.history.clear();
            self.history.push(HOME_URL.to_string());
            self.history_idx = 0;
            self.is_game = false;
            self.game_id = None;
            self.saved_search_query = None;
            self.loading = false;
            self.bump_nav_seq();
        }
    }

    struct NativeBrowserApp {
        tabs: Vec<TabEntry>,
        next_tab_id: u64,
        active: usize,
        dark_mode: bool,
        fullscreen: bool,
        game_mode_open: bool,
        gamepad_open: bool,
        overlay_open: bool,
        toolbar_collapsed: bool,
        scroll_hide_accum: f32,
        tab_search_query: String,
        game_search_query: String,
        game_category: String,
        game_favs_only: bool,
        game_sort_recent: bool,
        pending_preview: Option<GamePreview>,
        bg_tx: Sender<BgJobResult>,
        bg_rx: Receiver<BgJobResult>,
        status_banner: Option<String>,
        prefs: BrowserState,
        engines: SearchEngineRegistry,
        search_engine: CairnEngine,
        search_seq: u64,
        search_cancel: Arc<AtomicBool>,
        search_loading: bool,
        last_search_response: Option<SearchResponse>,
        last_search_query: String,
        shared_net: Arc<SharedNetworkState>,
        adblock: Arc<RwLock<AdBlockEngine>>,
        bookmarks: BookmarkStore,
        downloads: DownloadManagerState,
        games: GameLibrary,
        shield_store: Option<EncryptedStore>,
        permissions: PermissionStore,
        perf: PerfMonitor,
        data_dir: Option<PathBuf>,
        omnibox_buf: String,
        input_mode: InputMode,
        last_internal_page: String,
        window: Option<NativeWindow>,
        width: u32,
        height: u32,
        safe_area: SafeArea,
        dirty: bool,
        hud_dirty: bool,
        composed_buf: Vec<u8>,
        hud_engine: CairnPageEngine,
        pad_engine: CairnPageEngine,
        last_touch_y: Option<f32>,
        multi_touch_seen: bool,
        drag_accum: f32,
        last_frame: Instant,
    }

    impl NativeBrowserApp {
        fn new(data_dir: Option<PathBuf>) -> Self {
            eprintln!(
                "[cairn-boot] NativeBrowserApp::new data_dir_present={}",
                data_dir.is_some()
            );
            let mut adblock = AdBlockEngine::new();
            let mut games = GameLibrary::with_defaults();
            let mut bookmarks = BookmarkStore::new();
            let mut downloads = DownloadManagerState::default();
            let mut engines = SearchEngineRegistry::with_defaults();
            let mut prefs = BrowserState::new(data_dir.clone().unwrap_or_default());
            eprintln!("[cairn-boot] core stores initialized");
            let mut shield_store = None;
            let permissions = PermissionStore::new();
            if let Some(dir) = &data_dir {
                let _ = std::fs::create_dir_all(dir);
                let ab_path = dir.join("adblock_cache.txt");
                if ab_path.exists() {
                    let _ = adblock.load_cache(&ab_path);
                }
                shield_store = match EncryptedStore::open(dir) {
                    Ok(store) => {
                        eprintln!(
                            "[cairn-boot] shield_store ok level={}",
                            store.security_level().as_str()
                        );
                        Some(store)
                    }
                    Err(error) => {
                        eprintln!(
                            "[cairn-security] encrypted storage initialization failed; refusing plaintext fallback: {error}"
                        );
                        None
                    }
                };
                let mut storage_load_failed = false;
                for scratch in [
                    ".prefs_migrate.tmp",
                    ".engines_migrate.tmp",
                    ".games_migrate.tmp",
                    ".bookmarks_migrate.tmp",
                    ".downloads_migrate.tmp",
                ] {
                    let scratch_path = dir.join(scratch);
                    if scratch_path.exists()
                        && let Err(error) = std::fs::remove_file(&scratch_path)
                    {
                        storage_load_failed = true;
                        eprintln!(
                            "[cairn-security] could not remove stale plaintext migration file: {error}"
                        );
                    }
                }
                let mut load_or_legacy = |enc_name: &str, legacy_name: &str, domain: KeyDomain| {
                    let Some(store) = &shield_store else {
                        return None;
                    };
                    let enc_path = dir.join(enc_name);
                    let legacy_path = dir.join(legacy_name);
                    match store.load_or_migrate_legacy(&enc_path, &legacy_path, domain) {
                        Ok(Some(pt)) => {
                            let Ok(text) = std::str::from_utf8(&pt) else {
                                storage_load_failed = true;
                                eprintln!(
                                    "[cairn-security] encrypted record is not valid UTF-8: {enc_name}"
                                );
                                return None;
                            };
                            if cairn_search::json::Json::parse(text).is_err() {
                                storage_load_failed = true;
                                eprintln!(
                                    "[cairn-security] encrypted record has invalid JSON: {enc_name}"
                                );
                                return None;
                            }
                            Some(pt)
                        }
                        Ok(None) => None,
                        Err(error) => {
                            storage_load_failed = true;
                            eprintln!(
                                "[cairn-security] could not load encrypted record {enc_name}: {error}"
                            );
                            None
                        }
                    }
                };
                if let Some(raw) =
                    load_or_legacy("prefs.cairn.enc", "prefs.json", KeyDomain::Preferences)
                {
                    if let Ok(text) = std::str::from_utf8(&raw) {
                        prefs.load_prefs_json(text);
                    }
                }
                if let Some(raw) = load_or_legacy(
                    "engines.cairn.enc",
                    "engines.json",
                    KeyDomain::SearchEngines,
                ) {
                    if let Ok(text) = std::str::from_utf8(&raw) {
                        engines = SearchEngineRegistry::load_json(text);
                    }
                }
                if let Some(raw) = load_or_legacy("games.cairn.enc", "games.json", KeyDomain::Games)
                {
                    if let Ok(text) = std::str::from_utf8(&raw) {
                        games = GameLibrary::load_json(text);
                    }
                }
                if let Some(raw) = load_or_legacy(
                    "bookmarks.cairn.enc",
                    "bookmarks.json",
                    KeyDomain::Bookmarks,
                ) {
                    if let Ok(text) = std::str::from_utf8(&raw) {
                        bookmarks = BookmarkStore::load_json(text);
                    }
                }
                if let Some(raw) = load_or_legacy(
                    "downloads.cairn.enc",
                    "downloads.json",
                    KeyDomain::Downloads,
                ) {
                    if let Ok(text) = std::str::from_utf8(&raw) {
                        downloads = DownloadManagerState::load_json(text);
                    }
                }
                drop(load_or_legacy);
                if storage_load_failed {
                    shield_store = None;
                    eprintln!(
                        "[cairn-security] encrypted storage is unavailable; persistent writes are disabled"
                    );
                }
            }
            let dark_mode = prefs.theme_mode.resolve_dark(true);
            let (bg_tx, bg_rx) = mpsc::channel();
            let perf = PerfMonitor::new(16.67, "gfx: tiny-skia (Vulkan deferred)".to_string());
            let first_tab = TabEntry::new(1, HOME_URL, "Cairn Home", false);
            eprintln!(
                "[cairn-boot] first tab ok font_loaded={} shield_active={}",
                first_tab.engine.rasterizer.font.is_some(),
                shield_store.is_some()
            );
            if !engines.engines.iter().any(|e| e.id == engines.default_id) {
                engines.set_default("cairn");
            }
            eprintln!(
                "[cairn-boot] default_search={} is_cairn={}",
                engines.active().id,
                engines.active().is_cairn
            );
            let adblock = Arc::new(RwLock::new(adblock));
            let search_state_path = data_dir.as_ref().map(|d| d.join("cairn_search.bin"));
            let search_engine = match search_state_path.as_deref() {
                Some(p) if p.exists() => CairnEngine::open(p).unwrap_or_else(|e| {
                    eprintln!("[cairn-boot] cairn_search open fallback (err={e})");
                    CairnEngine::new(Some(p.to_path_buf()))
                }),
                Some(p) => CairnEngine::new(Some(p.to_path_buf())),
                None => CairnEngine::new(None),
            };
            let mut app = Self {
                tabs: vec![first_tab],
                next_tab_id: 2,
                active: 0,
                dark_mode,
                fullscreen: false,
                game_mode_open: false,
                gamepad_open: false,
                overlay_open: false,
                toolbar_collapsed: false,
                scroll_hide_accum: 0.0,
                tab_search_query: String::new(),
                game_search_query: String::new(),
                game_category: String::new(),
                game_favs_only: false,
                game_sort_recent: false,
                pending_preview: None,
                bg_tx,
                bg_rx,
                status_banner: None,
                prefs,
                engines,
                search_engine,
                search_seq: 0,
                search_cancel: Arc::new(AtomicBool::new(false)),
                search_loading: false,
                last_search_response: None,
                last_search_query: String::new(),
                shared_net: Arc::new(SharedNetworkState::new()),
                adblock,
                bookmarks,
                downloads,
                games,
                shield_store,
                permissions,
                perf,
                data_dir,
                omnibox_buf: String::new(),
                input_mode: InputMode::None,
                last_internal_page: HOME_URL.to_string(),
                window: None,
                width: 1080,
                height: 2392,
                safe_area: SafeArea::default(),
                dirty: true,
                hud_dirty: true,
                composed_buf: Vec::new(),
                hud_engine: CairnPageEngine::new(false, true, false),
                pad_engine: CairnPageEngine::new(false, true, false),
                last_touch_y: None,
                multi_touch_seen: false,
                drag_accum: 0.0,
                last_frame: Instant::now(),
            };
            eprintln!("[cairn-boot] rendering initial HOME_URL");
            app.navigate_active(HOME_URL, false);
            eprintln!("[cairn-boot] NativeBrowserApp::new complete");
            app
        }

        fn active_idx(&self) -> usize {
            self.active.min(self.tabs.len().saturating_sub(1))
        }

        fn active_tab(&mut self) -> &mut TabEntry {
            let idx = self.active_idx();
            &mut self.tabs[idx]
        }

        fn file_path(&self, name: &str) -> PathBuf {
            self.data_dir
                .clone()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(name)
        }

        fn logos_dir(&self) -> Option<PathBuf> {
            self.data_dir.as_ref().map(|d| d.join("logos"))
        }

        fn save_adblock_if_dirty(&mut self) {
            if let Some(dir) = &self.data_dir
                && let Some(payload) = self
                    .adblock
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .take_dirty_cache_payload()
            {
                let _ = AdBlockEngine::write_cache_atomic(&dir.join("adblock_cache.txt"), &payload);
            }
        }

        fn save_prefs(&self) {
            if let Some(dir) = &self.data_dir {
                let raw = self.prefs.prefs_json_string();
                if let Some(store) = &self.shield_store {
                    if let Err(error) = store.save_domain(
                        &dir.join("prefs.cairn.enc"),
                        KeyDomain::Preferences,
                        raw.as_bytes(),
                    ) {
                        eprintln!(
                            "[cairn-security] could not persist encrypted preferences: {error}"
                        );
                    }
                }
            }
        }

        fn save_engines(&self) {
            if let Some(dir) = &self.data_dir {
                let raw = self.engines.to_json().to_pretty_string();
                if let Some(store) = &self.shield_store {
                    if let Err(error) = store.save_domain(
                        &dir.join("engines.cairn.enc"),
                        KeyDomain::SearchEngines,
                        raw.as_bytes(),
                    ) {
                        eprintln!(
                            "[cairn-security] could not persist encrypted search engines: {error}"
                        );
                    }
                }
            }
        }

        fn save_bookmarks_enc(&self) {
            if let Some(dir) = &self.data_dir {
                let raw = self.bookmarks.to_json().to_string();
                if let Some(store) = &self.shield_store {
                    if let Err(error) = store.save_domain(
                        &dir.join("bookmarks.cairn.enc"),
                        KeyDomain::Bookmarks,
                        raw.as_bytes(),
                    ) {
                        eprintln!(
                            "[cairn-security] could not persist encrypted bookmarks: {error}"
                        );
                    }
                }
            }
        }

        fn save_downloads_enc(&self) {
            if let Some(dir) = &self.data_dir {
                let raw = self.downloads.to_json().to_pretty_string();
                if let Some(store) = &self.shield_store {
                    if let Err(error) = store.save_domain(
                        &dir.join("downloads.cairn.enc"),
                        KeyDomain::Downloads,
                        raw.as_bytes(),
                    ) {
                        eprintln!(
                            "[cairn-security] could not persist encrypted downloads: {error}"
                        );
                    }
                }
            }
        }

        fn save_games_enc(&self) {
            if let Some(dir) = &self.data_dir {
                let raw = self.games.to_json().to_pretty_string();
                if let Some(store) = &self.shield_store {
                    if let Err(error) = store.save_domain(
                        &dir.join("games.cairn.enc"),
                        KeyDomain::Games,
                        raw.as_bytes(),
                    ) {
                        eprintln!("[cairn-security] could not persist encrypted games: {error}");
                    }
                }
            }
        }

        fn ui_palette(&self) -> UiPalette<'_> {
            let bg = self.prefs.home_bg.bg_hex(self.dark_mode);
            let accent = self.prefs.accent.hex(self.dark_mode);
            UiPalette::build(self.dark_mode, bg, accent, self.prefs.translucent_chrome)
                .with_safe_area(self.safe_area)
        }

        fn start_cairn_search(&mut self, query: &str) {
            let trimmed = query.trim().to_string();
            if trimmed.is_empty() {
                self.search_loading = false;
                self.last_search_response = None;
                self.last_search_query.clear();
                return;
            }
            self.search_cancel.store(true, Ordering::Release);
            let cancel = Arc::new(AtomicBool::new(false));
            self.search_cancel = Arc::clone(&cancel);
            self.search_seq = self.search_seq.saturating_add(1);
            let seq = self.search_seq;

            let resp = self.search_engine.search(&trimmed, 12, true);
            let query_id = resp.query_id;
            let needs_live = resp.needs_live || resp.hits.is_empty();
            self.last_search_query = trimmed.clone();
            self.last_search_response = Some(resp);
            self.search_loading = needs_live;

            if needs_live {
                let tx = self.bg_tx.clone();
                let mut keys = LiveProviderKeys::from_env();
                if !self.prefs.brave_api_key.is_empty() {
                    keys.brave_api_key = Some(self.prefs.brave_api_key.clone());
                }
                if !self.prefs.google_api_key.is_empty() && !self.prefs.google_cx.is_empty() {
                    keys.google_api_key = Some(self.prefs.google_api_key.clone());
                    keys.google_cx = Some(self.prefs.google_cx.clone());
                }
                std::thread::spawn(move || {
                    let bundle =
                        live_keyword_search_bundle_cancellable(&trimmed, 12, &cancel, &keys);
                    if !cancel.load(Ordering::Acquire) {
                        let _ = tx.send(BgJobResult::SearchLiveReady {
                            seq,
                            query_id,
                            query: trimmed,
                            hits: bundle.results,
                            suggestions: bundle.suggestions,
                        });
                    }
                });
            }
        }

        fn update_safe_area(&mut self, app: &AndroidApp, w: u32, h: u32) {
            let rect = app.content_rect();
            let top_px = if rect.top > 0 { rect.top as u32 } else { 0 };
            let bot_px = if rect.bottom > 0 && (h as i32) > rect.bottom {
                ((h as i32) - rect.bottom) as u32
            } else {
                0
            };
            let next = if top_px > 0 || bot_px > 0 {
                SafeArea {
                    top_dp: (top_px / 2).clamp(16, 64) as u16,
                    bottom_dp: (bot_px / 2).clamp(12, 48) as u16,
                }
            } else if h > w {
                // Android 15 edge-to-edge fallback for portrait phones when content_rect is full-screen.
                SafeArea {
                    top_dp: 44,
                    bottom_dp: 24,
                }
            } else {
                SafeArea {
                    top_dp: 12,
                    bottom_dp: 12,
                }
            };
            if next != self.safe_area {
                self.safe_area = next;
                self.hud_dirty = true;
                if !self.is_active_external() {
                    let page = self.last_internal_page.clone();
                    self.render_internal_page(&page);
                }
                self.dirty = true;
            }
        }

        fn game_exception_host(&self, tab_idx: usize) -> Option<String> {
            let gid = self.tabs.get(tab_idx)?.game_id?;
            let g = self.games.games.iter().find(|g| g.id == gid)?;
            if g.allow_adblock_exception {
                Some(g.domain.clone())
            } else {
                None
            }
        }

        fn perform_back(&mut self, allow_exit_app: bool) -> bool {
            if self.input_mode != InputMode::None {
                self.input_mode = InputMode::None;
                self.omnibox_buf.clear();
                self.render_internal_page(&self.last_internal_page.clone());
                return false;
            }
            if self.overlay_open {
                self.overlay_open = false;
                let cur = self.tabs[self.active_idx()].url.clone();
                self.navigate_active(&cur, false);
                return false;
            }
            if self.fullscreen {
                self.fullscreen = false;
                self.gamepad_open = false;
                let cur = self.tabs[self.active_idx()].url.clone();
                self.navigate_active(&cur, false);
                return false;
            }
            if self.game_mode_open {
                self.game_mode_open = false;
                self.gamepad_open = false;
                let cur = self.tabs[self.active_idx()].url.clone();
                self.navigate_active(&cur, false);
                return false;
            }
            let back_dest = {
                let t = self.active_tab();
                if t.history_idx > 0 {
                    t.history_idx -= 1;
                    Some(t.history[t.history_idx].clone())
                } else if let Some(q) = t.saved_search_query.clone() {
                    let s_url = format!("cairn://search?q={}", encode_query(&q));
                    t.history = vec![s_url.clone()];
                    t.history_idx = 0;
                    Some(s_url)
                } else {
                    None
                }
            };
            if let Some(u) = back_dest {
                self.navigate_active(&u, false);
                false
            } else {
                allow_exit_app
            }
        }

        fn open_tab(&mut self, url: &str, title: &str, is_private: bool) {
            if self.tabs.len() >= MAX_TABS {
                self.status_banner = Some("Tab limit reached (12)".to_string());
                return;
            }
            let id = self.next_tab_id;
            self.next_tab_id = self.next_tab_id.saturating_add(1);
            self.tabs.push(TabEntry::new(id, url, title, is_private));
            self.active = self.tabs.len() - 1;
            self.overlay_open = false;
            self.game_mode_open = false;
            self.toolbar_collapsed = false;
            self.navigate_active(url, false);
        }

        fn navigate_active(&mut self, target: &str, push_history: bool) {
            let t0 = Instant::now();
            match target {
                "cairn://home" => {
                    self.fullscreen = false;
                    self.game_mode_open = false;
                    self.gamepad_open = false;
                    self.overlay_open = false;
                    self.status_banner = None;
                    self.input_mode = InputMode::None;
                    self.search_cancel.store(true, Ordering::Release);
                    self.search_seq = self.search_seq.saturating_add(1);
                    self.search_loading = false;
                    self.hud_dirty = true;
                    self.active_tab().go_home();
                    self.render_internal_page(HOME_URL);
                    self.perf
                        .record_load_ms(t0.elapsed().as_secs_f64() * 1000.0);
                    return;
                }
                "cairn://back" => {
                    self.hud_dirty = true;
                    let _ = self.perform_back(false);
                    return;
                }
                "cairn://cancel-input" => {
                    self.input_mode = InputMode::None;
                    self.omnibox_buf.clear();
                    self.hud_dirty = true;
                    if !self.is_active_external() {
                        self.render_internal_page(&self.last_internal_page.clone());
                    }
                    self.dirty = true;
                    return;
                }
                "cairn://toggle-theme" => {
                    self.dark_mode = !self.dark_mode;
                    self.hud_dirty = true;
                    if !self.is_active_external() {
                        let cur = self.last_internal_page.clone();
                        self.render_internal_page(&cur);
                    }
                    self.dirty = true;
                    return;
                }
                "cairn://toggle-fullscreen" => {
                    self.fullscreen = !self.fullscreen;
                    self.hud_dirty = true;
                    let cur = self.tabs[self.active_idx()].url.clone();
                    self.navigate_active(&cur, false);
                    return;
                }
                "cairn://toggle-gamepad" => {
                    self.gamepad_open = !self.gamepad_open;
                    self.hud_dirty = true;
                    if !self.is_active_external() {
                        self.render_internal_page(&self.last_internal_page.clone());
                    }
                    self.dirty = true;
                    return;
                }
                "cairn://toggle-perf" => {
                    self.perf.enabled = !self.perf.enabled;
                    self.hud_dirty = true;
                    if !self.is_active_external() {
                        let cur = self.last_internal_page.clone();
                        self.render_internal_page(&cur);
                    }
                    self.dirty = true;
                    return;
                }
                "cairn://new-tab" => {
                    self.open_tab(HOME_URL, "Cairn Home", false);
                    return;
                }
                "cairn://new-private-tab" => {
                    self.open_tab(HOME_URL, "Private Tab", true);
                    return;
                }
                "cairn://close-private-tabs" => {
                    let removed: Vec<u64> = self
                        .tabs
                        .iter()
                        .filter(|t| t.is_private)
                        .map(|t| t.id)
                        .collect();
                    for id in removed {
                        self.adblock
                            .write()
                            .unwrap_or_else(|e| e.into_inner())
                            .clear_tab_stats(id);
                    }
                    self.tabs.retain(|t| !t.is_private);
                    if self.tabs.is_empty() {
                        let id = self.next_tab_id;
                        self.next_tab_id = self.next_tab_id.saturating_add(1);
                        self.tabs
                            .push(TabEntry::new(id, HOME_URL, "Cairn Home", false));
                    }
                    self.active = self.active.min(self.tabs.len() - 1);
                    self.overlay_open = false;
                    let cur = self.tabs[self.active_idx()].url.clone();
                    self.navigate_active(&cur, false);
                    return;
                }
                "cairn://bookmark-current" => {
                    let idx = self.active_idx();
                    let url = self.tabs[idx].url.clone();
                    let title = self.tabs[idx].title.clone();
                    if url.starts_with("http://") || url.starts_with("https://") {
                        match self.bookmarks.add(&url, &title, "Saved") {
                            Ok(_) => {
                                self.save_bookmarks_enc();
                                self.status_banner = Some(format!("Bookmarked '{title}'"));
                            }
                            Err(e) => self.status_banner = Some(format!("Bookmark failed: {e}")),
                        }
                    } else {
                        self.status_banner = Some("Open a website to bookmark it".to_string());
                    }
                    self.render_internal_page("cairn://bookmarks");
                    return;
                }
                "cairn://adblock-toggle" => {
                    let mut ab = self.adblock.write().unwrap_or_else(|e| e.into_inner());
                    let next = !ab.enabled;
                    ab.set_enabled(next);
                    drop(ab);
                    self.save_adblock_if_dirty();
                    self.render_internal_page("cairn://shield");
                    return;
                }
                "cairn://shield-allow-temp" => {
                    let h = extract_host(&self.tabs[self.active_idx()].url);
                    if self
                        .adblock
                        .write()
                        .unwrap_or_else(|e| e.into_inner())
                        .allow_site_temp(&h)
                    {
                        self.status_banner = Some(format!("Temporarily allowed {h}"));
                    }
                    self.render_internal_page("cairn://shield");
                    return;
                }
                "cairn://shield-allow-perm" => {
                    let h = extract_host(&self.tabs[self.active_idx()].url);
                    if self
                        .adblock
                        .write()
                        .unwrap_or_else(|e| e.into_inner())
                        .allow_site_perm(&h)
                    {
                        self.save_adblock_if_dirty();
                        self.status_banner = Some(format!("Allowlisted {h}"));
                    }
                    self.render_internal_page("cairn://shield");
                    return;
                }
                "cairn://shield-restore" => {
                    let h = extract_host(&self.tabs[self.active_idx()].url);
                    let _ = self
                        .adblock
                        .write()
                        .unwrap_or_else(|e| e.into_inner())
                        .restore_site(&h);
                    self.save_adblock_if_dirty();
                    self.status_banner = Some(format!("Restored protection for {h}"));
                    self.render_internal_page("cairn://shield");
                    return;
                }
                "cairn://undo-remove-game" => {
                    if let Some(restored) = self.games.undo_last_remove() {
                        self.save_games_enc();
                        self.status_banner = Some(format!("Restored '{}'", restored.title));
                    }
                    self.render_internal_page("cairn://games");
                    return;
                }
                "cairn://restore-default-games" => {
                    let n = self.games.restore_defaults();
                    self.save_games_enc();
                    self.status_banner = Some(format!("Restored {n} default game(s)"));
                    self.render_internal_page("cairn://games");
                    return;
                }
                "cairn://toggle-game-favs" => {
                    self.game_favs_only = !self.game_favs_only;
                    self.render_internal_page("cairn://games");
                    return;
                }
                "cairn://toggle-game-recent" => {
                    self.game_sort_recent = !self.game_sort_recent;
                    self.render_internal_page("cairn://games");
                    return;
                }
                "cairn://clear-game-search" => {
                    self.game_search_query.clear();
                    self.game_category.clear();
                    self.render_internal_page("cairn://games");
                    return;
                }
                "cairn://confirm-add-game" => {
                    if let Some(prev) = self.pending_preview.take() {
                        match self.games.add_game_offline(
                            &prev.canonical_url,
                            Some(&prev.title),
                            Some(&prev.description),
                            "Custom",
                        ) {
                            Ok(entry) => {
                                if let Some(slot) =
                                    self.games.games.iter_mut().find(|g| g.id == entry.id)
                                    && slot.logo_url.is_none()
                                {
                                    slot.logo_url = prev.logo_url.clone();
                                }
                                self.save_games_enc();
                                self.status_banner =
                                    Some(format!("Added '{}' (caching logo...)", entry.title));
                                self.spawn_logo_cache(entry.id);
                            }
                            Err(e) => {
                                self.status_banner = Some(format!("Could not add game: {e}"));
                            }
                        }
                    }
                    self.render_internal_page("cairn://games");
                    return;
                }
                "cairn://restore-toolbar" => {
                    self.toolbar_collapsed = false;
                    self.scroll_hide_accum = 0.0;
                    self.hud_dirty = true;
                    self.dirty = true;
                    return;
                }
                "cairn://forward" => {
                    let next = {
                        let t = self.active_tab();
                        if t.history_idx + 1 < t.history.len() {
                            t.history_idx += 1;
                            Some(t.history[t.history_idx].clone())
                        } else {
                            None
                        }
                    };
                    if let Some(u) = next {
                        self.hud_dirty = true;
                        self.navigate_active(&u, false);
                    }
                    return;
                }
                "cairn://reload" => {
                    let cur = self.tabs[self.active_idx()].url.clone();
                    self.hud_dirty = true;
                    self.navigate_active(&cur, false);
                    return;
                }
                "cairn://stop" => {
                    let idx = self.active_idx();
                    let cur_url = self.tabs[idx].url.clone();
                    let (w, h, dark) = (self.width.max(100), self.height.max(100), self.dark_mode);
                    let err_html = self.render_error_html(&cur_url, "Stopped loading.");
                    let t = &mut self.tabs[idx];
                    t.loading = false;
                    let seq = t.bump_nav_seq();
                    let res =
                        t.engine
                            .load_html(&cur_url, &err_html, w, h, 2.0, dark, false, |_, _| true);
                    if !t.is_stale_nav(seq) {
                        t.title = res.title;
                    }
                    self.hud_dirty = true;
                    self.dirty = true;
                    return;
                }
                "cairn://toggle-auto-hide" => {
                    self.prefs.auto_hide_toolbar = !self.prefs.auto_hide_toolbar;
                    self.toolbar_collapsed = false;
                    self.save_prefs();
                    self.render_internal_page("cairn://settings");
                    return;
                }
                "cairn://toggle-translucent" => {
                    self.prefs.translucent_chrome = !self.prefs.translucent_chrome;
                    self.hud_dirty = true;
                    self.save_prefs();
                    self.render_internal_page("cairn://settings");
                    return;
                }
                "cairn://toggle-tab-view" => {
                    self.prefs.tab_grid_view = !self.prefs.tab_grid_view;
                    self.save_prefs();
                    self.render_internal_page("cairn://tabs");
                    return;
                }
                "cairn://pin-active-tab" => {
                    let t = self.active_tab();
                    t.pinned = !t.pinned;
                    self.status_banner = Some(if t.pinned {
                        "Tab pinned".to_string()
                    } else {
                        "Tab unpinned".to_string()
                    });
                    self.render_internal_page("cairn://tabs");
                    return;
                }
                "cairn://dup-active-tab" => {
                    let src = &self.tabs[self.active_idx()];
                    let (u, ti, priv_f, grp) = (
                        src.url.clone(),
                        src.title.clone(),
                        src.is_private,
                        src.group.clone(),
                    );
                    self.open_tab(&u, &ti, priv_f);
                    self.active_tab().group = grp;
                    return;
                }
                "cairn://restore-closed" => {
                    if let Some(rec) = self.prefs.closed_tabs.first().cloned() {
                        self.prefs.closed_tabs.remove(0);
                        self.open_tab(&rec.url, &rec.title, false);
                        let t = self.active_tab();
                        t.group = rec.group;
                        t.is_game = rec.is_game;
                        t.game_id = rec.game_id;
                    }
                    return;
                }
                "cairn://close-other-tabs" => {
                    let keep_id = self.tabs[self.active_idx()].id;
                    let mut saved = Vec::new();
                    self.tabs.retain(|t| {
                        let keep = t.id == keep_id || t.pinned || t.locked;
                        if !keep && !t.is_private && t.url != HOME_URL {
                            saved.push(ClosedTabRecord {
                                url: t.url.clone(),
                                title: t.title.clone(),
                                group: t.group.clone(),
                                is_game: t.is_game,
                                game_id: t.game_id,
                            });
                        }
                        keep
                    });
                    for rec in saved {
                        self.prefs.push_closed_tab(rec);
                    }
                    self.active = self.tabs.iter().position(|t| t.id == keep_id).unwrap_or(0);
                    self.render_internal_page("cairn://tabs");
                    return;
                }
                "cairn://close-all-tabs" => {
                    self.tabs.retain(|t| t.pinned || t.locked);
                    if self.tabs.is_empty() {
                        let id = self.next_tab_id;
                        self.next_tab_id = self.next_tab_id.saturating_add(1);
                        self.tabs
                            .push(TabEntry::new(id, HOME_URL, "Cairn Home", false));
                    }
                    self.active = self.active.min(self.tabs.len() - 1);
                    self.render_internal_page(HOME_URL);
                    return;
                }
                "cairn://reading-add" => {
                    let idx = self.active_idx();
                    let u = self.tabs[idx].url.clone();
                    let ti = self.tabs[idx].title.clone();
                    let priv_t = self.tabs[idx].is_private;
                    if priv_t {
                        self.status_banner =
                            Some("Private tabs are not saved to Reading List".into());
                    } else if self.prefs.add_reading_list(&u, &ti) {
                        self.save_prefs();
                        self.status_banner = Some(format!("Saved '{ti}' to Reading List"));
                    } else {
                        self.status_banner = Some("Open a web page not already saved".into());
                    }
                    self.render_internal_page("cairn://reading-list");
                    return;
                }
                "cairn://favorite-current" => {
                    let idx = self.active_idx();
                    let u = self.tabs[idx].url.clone();
                    let ti = self.tabs[idx].title.clone();
                    if u.starts_with("http") {
                        let added = self.prefs.toggle_favorite_site(&u, &ti);
                        self.save_prefs();
                        self.status_banner = Some(if added {
                            format!("Added '{ti}' to Favorites")
                        } else {
                            format!("Removed '{ti}' from Favorites")
                        });
                    }
                    self.render_internal_page("cairn://menu");
                    return;
                }
                "cairn://clear-history" => {
                    self.prefs.clear_browsing_history();
                    self.save_prefs();
                    self.status_banner =
                        Some("History, recent searches & closed tabs cleared".into());
                    self.render_internal_page("cairn://history");
                    return;
                }
                "cairn://clear-caches" => {
                    self.shared_net.clear_all();
                    for t in &mut self.tabs {
                        t.engine.rasterizer.clear_caches();
                        t.engine.network.clear_all_caches();
                    }
                    self.status_banner = Some("Cleared page, DNS, socket, and image caches".into());
                    self.render_internal_page("cairn://settings");
                    return;
                }
                "cairn://share" => {
                    let u = self.tabs[self.active_idx()].url.clone();
                    self.status_banner = Some(format!("Share / Copy URL: {u}"));
                    self.render_internal_page("cairn://menu");
                    return;
                }
                "cairn://dl-clear-done" => {
                    let n = self.downloads.clear_finished();
                    self.save_downloads_enc();
                    self.status_banner = Some(format!("Cleared {n} finished download(s)"));
                    self.render_internal_page("cairn://downloads");
                    return;
                }
                _ => {}
            }

            if let Some(lay) = target.strip_prefix("cairn://layout/") {
                self.prefs.toolbar_layout = ToolbarLayout::parse(lay);
                self.toolbar_collapsed = false;
                self.hud_dirty = true;
                self.save_prefs();
                self.render_internal_page("cairn://settings");
                return;
            }
            if let Some(ac) = target.strip_prefix("cairn://accent/") {
                self.prefs.accent = AccentColor::parse(ac);
                self.hud_dirty = true;
                self.save_prefs();
                self.render_internal_page("cairn://settings");
                return;
            }
            if let Some(tm) = target.strip_prefix("cairn://theme-mode/") {
                self.prefs.theme_mode = ThemeMode::parse(tm);
                self.dark_mode = self.prefs.theme_mode.resolve_dark(true);
                self.hud_dirty = true;
                self.save_prefs();
                self.render_internal_page("cairn://settings");
                return;
            }
            if let Some(z) = target.strip_prefix("cairn://zoom/") {
                match z {
                    "in" => {
                        let v = self.prefs.adjust_zoom(10);
                        self.status_banner = Some(format!("Zoom: {v}%"));
                    }
                    "out" => {
                        let v = self.prefs.adjust_zoom(-10);
                        self.status_banner = Some(format!("Zoom: {v}%"));
                    }
                    "reset" => {
                        self.prefs.page_zoom_pct = 100;
                        self.status_banner = Some("Zoom reset to 100%".into());
                    }
                    _ => {}
                }
                self.hud_dirty = true;
                self.save_prefs();
                self.render_internal_page("cairn://menu");
                return;
            }
            if let Some(pv) = target.strip_prefix("cairn://privacy-toggle/") {
                match pv {
                    "https" => self.prefs.https_only = !self.prefs.https_only,
                    "tracking" => self.prefs.strip_tracking = !self.prefs.strip_tracking,
                    "cookies" => self.prefs.reject_cookies = !self.prefs.reject_cookies,
                    "fp" => self.prefs.anti_fingerprint = !self.prefs.anti_fingerprint,
                    "news" => self.prefs.hide_newsletters = !self.prefs.hide_newsletters,
                    _ => {}
                }
                self.save_prefs();
                self.render_internal_page("cairn://settings");
                return;
            }
            if target == "cairn://security" {
                self.render_internal_page("cairn://security");
                return;
            }
            if target == "cairn://permissions" {
                self.render_internal_page("cairn://permissions");
                return;
            }
            if target == "cairn://perm-clear" {
                self.permissions.clear_all();
                self.status_banner = Some("Revoked all website permissions".into());
                self.render_internal_page("cairn://permissions");
                return;
            }
            if target == "cairn://rotate-keys" {
                if let (Some(dir), Some(store)) =
                    (self.data_dir.clone(), self.shield_store.as_mut())
                {
                    let records = vec![
                        (dir.join("prefs.cairn.enc"), KeyDomain::Preferences),
                        (dir.join("engines.cairn.enc"), KeyDomain::SearchEngines),
                        (dir.join("bookmarks.cairn.enc"), KeyDomain::Bookmarks),
                        (dir.join("downloads.cairn.enc"), KeyDomain::Downloads),
                        (dir.join("games.cairn.enc"), KeyDomain::Games),
                    ];
                    match store.rotate_and_reencrypt(&records) {
                        Ok(new_id) => {
                            self.status_banner =
                                Some(format!("Rotated encryption key to #{new_id}"));
                        }
                        Err(e) => {
                            self.status_banner = Some(format!("Key rotation failed: {e}"));
                        }
                    }
                } else {
                    self.status_banner = Some("Encrypted store unavailable on this session".into());
                }
                self.render_internal_page("cairn://security");
                return;
            }
            if target == "cairn://clear-all-data" {
                self.prefs.clear_browsing_history();
                self.permissions.clear_all();
                self.shared_net.clear_all();
                self.save_prefs();
                self.status_banner = Some("Cleared history and site permissions".into());
                self.render_internal_page("cairn://security");
                return;
            }
            if let Some(sec_s) = target.strip_prefix("cairn://home-toggle/")
                && let Some(sec) = HomeSection::parse(sec_s)
            {
                self.prefs.toggle_home_section(sec);
                self.save_prefs();
                self.render_internal_page("cairn://home-edit");
                return;
            }
            if let Some(mv) = target.strip_prefix("cairn://home-move/")
                && let Some((idx_s, dir)) = mv.split_once('/')
                && let Ok(idx) = idx_s.parse::<usize>()
            {
                self.prefs.move_home_section(idx, dir == "up");
                self.save_prefs();
                self.render_internal_page("cairn://home-edit");
                return;
            }
            if let Some(bg) = target.strip_prefix("cairn://home-bg/") {
                self.prefs.home_bg = HomeBgPreset::parse(bg);
                self.save_prefs();
                self.render_internal_page("cairn://home-edit");
                return;
            }
            if let Some(pin) = target.strip_prefix("cairn://menu-pin/") {
                self.prefs.toggle_menu_pin(pin);
                self.save_prefs();
                self.render_internal_page("cairn://menu-edit");
                return;
            }
            if let Some(eid) = target.strip_prefix("cairn://set-engine/") {
                if self.engines.set_default(eid) {
                    self.save_engines();
                    self.status_banner =
                        Some(format!("Default search: {}", self.engines.active().name));
                }
                self.render_internal_page("cairn://engines");
                return;
            }
            if let Some(eid) = target.strip_prefix("cairn://del-engine/") {
                if self.engines.remove_custom(eid) {
                    self.save_engines();
                    self.status_banner = Some("Removed custom search engine".into());
                }
                self.render_internal_page("cairn://engines");
                return;
            }
            if target == "cairn://search-retry" {
                let q = self.last_search_query.clone();
                if !q.is_empty() {
                    self.start_cairn_search(&q);
                    self.render_internal_page(&format!("cairn://search?q={}", encode_query(&q)));
                } else {
                    self.render_internal_page(HOME_URL);
                }
                return;
            }
            if let Some(rest) = target.strip_prefix("cairn://search-open/")
                && let Some((qid_s, did_s)) = rest.split_once('/')
                && let (Ok(qid), Ok(did)) = (qid_s.parse::<u64>(), did_s.parse::<u32>())
            {
                let hit_url = self
                    .last_search_response
                    .as_ref()
                    .filter(|r| r.query_id == qid)
                    .and_then(|r| r.hits.iter().find(|h| h.doc_id == did))
                    .map(|h| h.url.clone());
                if let Some(dest) = hit_url {
                    let _ = self.search_engine.record_click(qid, did, 12.0);
                    self.navigate_active(&dest, true);
                } else {
                    self.status_banner = Some("Search result expired; retry query".into());
                    self.render_internal_page(&format!(
                        "cairn://search?q={}",
                        encode_query(&self.last_search_query)
                    ));
                }
                return;
            }
            if let Some(act) = target.strip_prefix("cairn://media/") {
                self.active_tab().engine.dispatch_media_control(act);
                self.status_banner = Some(format!("Dispatched media action: {act}"));
                self.render_internal_page("cairn://video-assistant");
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://reading-del/")
                && let Ok(rid) = id_s.parse::<u64>()
            {
                self.prefs.remove_reading_list(rid);
                self.save_prefs();
                self.render_internal_page("cairn://reading-list");
                return;
            }
            if let Some(idx_s) = target.strip_prefix("cairn://pin-tab/")
                && let Ok(idx) = idx_s.parse::<usize>()
                && idx < self.tabs.len()
            {
                self.tabs[idx].pinned = !self.tabs[idx].pinned;
                self.render_internal_page("cairn://tabs");
                return;
            }
            if let Some(idx_s) = target.strip_prefix("cairn://lock-tab/")
                && let Ok(idx) = idx_s.parse::<usize>()
                && idx < self.tabs.len()
            {
                self.tabs[idx].locked = !self.tabs[idx].locked;
                self.render_internal_page("cairn://tabs");
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://dl-pause/")
                && let Ok(did) = id_s.parse::<u64>()
            {
                if self.downloads.pause(did) {
                    self.save_downloads_enc();
                }
                self.render_internal_page("cairn://downloads");
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://dl-resume/")
                && let Ok(did) = id_s.parse::<u64>()
            {
                if self.downloads.resume(did) {
                    self.save_downloads_enc();
                }
                self.render_internal_page("cairn://downloads");
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://dl-cancel/")
                && let Ok(did) = id_s.parse::<u64>()
            {
                let _ = self.downloads.cancel(did);
                self.save_downloads_enc();
                self.render_internal_page("cairn://downloads");
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://dl-retry/")
                && let Ok(did) = id_s.parse::<u64>()
            {
                let _ = self.downloads.reset_for_retry(did);
                self.save_downloads_enc();
                self.render_internal_page("cairn://downloads");
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://dl-del/")
                && let Ok(did) = id_s.parse::<u64>()
            {
                let _ = self.downloads.remove(did);
                self.save_downloads_enc();
                self.render_internal_page("cairn://downloads");
                return;
            }
            if let Some(cat) = target.strip_prefix("cairn://game-cat/") {
                self.game_category = if cat == "All" {
                    String::new()
                } else {
                    cat.to_string()
                };
                self.render_internal_page("cairn://games");
                return;
            }
            if let Some(key_spec) = target.strip_prefix("cairn://vkey/") {
                let (key, code) = match key_spec {
                    "up" => ("ArrowUp", "ArrowUp"),
                    "down" => ("ArrowDown", "ArrowDown"),
                    "left" => ("ArrowLeft", "ArrowLeft"),
                    "right" => ("ArrowRight", "ArrowRight"),
                    "space" => (" ", "Space"),
                    "enter" => ("Enter", "Enter"),
                    _ => return,
                };
                self.active_tab().engine.send_key(key, code, true);
                self.active_tab().engine.send_key(key, code, false);
                self.dirty = true;
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://fetch-game-logo/")
                && let Ok(gid) = id_s.parse::<u64>()
            {
                self.status_banner = Some("Fetching official logo in background...".to_string());
                self.spawn_logo_cache(gid);
                self.render_internal_page(&format!("cairn://game-settings/{gid}"));
                return;
            }
            if let Some(idx_s) = target.strip_prefix("cairn://switch-tab/")
                && let Ok(idx) = idx_s.parse::<usize>()
                && idx < self.tabs.len()
            {
                self.active = idx;
                self.overlay_open = false;
                self.toolbar_collapsed = false;
                self.hud_dirty = true;
                self.dirty = true;
                return;
            }
            if let Some(idx_s) = target.strip_prefix("cairn://close-tab/")
                && let Ok(idx) = idx_s.parse::<usize>()
                && idx < self.tabs.len()
            {
                if self.tabs[idx].locked {
                    self.status_banner = Some("Tab is locked — unlock before closing".into());
                    self.render_internal_page("cairn://tabs");
                    return;
                }
                let tab_id = self.tabs[idx].id;
                let closing = &self.tabs[idx];
                if !closing.is_private && closing.url != HOME_URL {
                    self.prefs.push_closed_tab(ClosedTabRecord {
                        url: closing.url.clone(),
                        title: closing.title.clone(),
                        group: closing.group.clone(),
                        is_game: closing.is_game,
                        game_id: closing.game_id,
                    });
                }
                self.adblock
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .clear_tab_stats(tab_id);
                if self.tabs.len() == 1 {
                    self.tabs[0].go_home();
                    self.render_internal_page(HOME_URL);
                } else {
                    self.tabs.remove(idx);
                    self.active = self.active.min(self.tabs.len() - 1);
                    self.overlay_open = false;
                    let cur = self.tabs[self.active_idx()].url.clone();
                    self.navigate_active(&cur, false);
                }
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://play-game/")
                && let Ok(gid) = id_s.parse::<u64>()
                && let Some(entry) = self.games.mark_launched(gid)
            {
                self.save_games_enc();
                self.game_mode_open = true;
                self.overlay_open = false;
                self.fullscreen = true;
                self.toolbar_collapsed = false;
                let t = self.active_tab();
                t.is_game = true;
                t.game_id = Some(gid);
                t.group = "Gaming".to_string();
                self.navigate_active(&entry.url, true);
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://fav-game/")
                && let Ok(gid) = id_s.parse::<u64>()
            {
                let _ = self.games.toggle_favorite(gid);
                self.save_games_enc();
                self.render_internal_page("cairn://games");
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://confirm-remove-game/")
                && let Ok(gid) = id_s.parse::<u64>()
            {
                let save_p = self.file_path("games.json");
                let logo_d = self.logos_dir();
                match self
                    .games
                    .remove_game_persisted(gid, true, &save_p, logo_d.as_deref())
                {
                    Ok(res) => {
                        let mut msg = format!("Removed '{}'", res.removed_title);
                        if let Some(w) = res.cleanup_warning {
                            msg.push_str(&format!(" ({w})"));
                        }
                        self.status_banner = Some(msg);
                    }
                    Err(e) => self.status_banner = Some(format!("Remove failed: {e}")),
                }
                self.overlay_open = false;
                self.render_internal_page("cairn://games");
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://toggle-game-adblock/")
                && let Ok(gid) = id_s.parse::<u64>()
            {
                if let Some(g) = self.games.games.iter().find(|g| g.id == gid) {
                    let prof = g.perf_profile;
                    let allow = !g.allow_adblock_exception;
                    self.games.update_game_settings(gid, prof, allow);
                    self.save_games_enc();
                }
                self.render_internal_page(&format!("cairn://game-settings/{gid}"));
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://cycle-game-perf/")
                && let Ok(gid) = id_s.parse::<u64>()
            {
                if let Some(g) = self.games.games.iter().find(|g| g.id == gid) {
                    let next = match g.perf_profile {
                        PerfProfile::BatterySaver => PerfProfile::Balanced,
                        PerfProfile::Balanced => PerfProfile::HighPerformance,
                        PerfProfile::HighPerformance => PerfProfile::BatterySaver,
                    };
                    let allow = g.allow_adblock_exception;
                    self.games.update_game_settings(gid, next, allow);
                    self.save_games_enc();
                }
                self.render_internal_page(&format!("cairn://game-settings/{gid}"));
                return;
            }

            if target.starts_with("cairn://") {
                if matches!(
                    target,
                    "cairn://tabs"
                        | "cairn://menu"
                        | "cairn://menu-edit"
                        | "cairn://reader"
                        | "cairn://video-assistant"
                        | "cairn://settings"
                        | "cairn://home-edit"
                        | "cairn://engines"
                        | "cairn://history"
                        | "cairn://reading-list"
                        | "cairn://shield"
                        | "cairn://security"
                        | "cairn://permissions"
                        | "cairn://compat"
                        | "cairn://bookmarks"
                        | "cairn://downloads"
                ) || target.starts_with("cairn://remove-game/")
                    || target.starts_with("cairn://game-settings/")
                {
                    self.overlay_open = true;
                } else {
                    self.overlay_open = false;
                    self.game_mode_open = target == "cairn://games";
                }
                let mut search_to_start: Option<String> = None;
                if !self.overlay_open {
                    let decoded_search = target
                        .strip_prefix("cairn://search?q=")
                        .map(|q| percent_decode_query(q).trim().to_string());
                    if let Some(ref decoded) = decoded_search
                        && (push_history
                            || self.last_search_query != *decoded
                            || self.last_search_response.is_none())
                    {
                        search_to_start = Some(decoded.clone());
                    }
                    let t = self.active_tab();
                    t.url = target.to_string();
                    if let Some(decoded) = decoded_search {
                        t.saved_search_query = Some(decoded);
                    }
                    if push_history {
                        t.history.truncate(t.history_idx + 1);
                        t.history.push(target.to_string());
                        t.history_idx = t.history.len() - 1;
                    }
                    t.bump_nav_seq();
                }
                if let Some(q) = search_to_start {
                    self.start_cairn_search(&q);
                }
                self.render_internal_page(target);
                self.perf
                    .record_load_ms(t0.elapsed().as_secs_f64() * 1000.0);
                return;
            }

            let safe_url = match apply_navigation_safety(
                target,
                self.prefs.https_only,
                self.prefs.strip_tracking,
            ) {
                Ok((u, nav_warn)) => {
                    let phish = inspect_phishing_risk(&u);
                    if let Some(w) = phish.warning {
                        self.status_banner = Some(format!("Security warning: {w}"));
                    } else if let Some(w) = nav_warn {
                        self.status_banner = Some(w);
                    }
                    u
                }
                Err(e) => {
                    self.status_banner = Some(format!("Blocked unsafe URL: {e}"));
                    self.render_internal_page(HOME_URL);
                    return;
                }
            };
            self.overlay_open = false;
            self.toolbar_collapsed = false;
            let idx = self.active_idx();
            let game_exc = self.game_exception_host(idx);
            let dark = self.dark_mode;
            let zoom = (self.prefs.page_zoom_pct as f32 / 100.0).clamp(0.8, 1.6);
            let (vw, vh, dpr) = (self.width.max(100), self.height.max(100), 2.0 * zoom);
            let (top_h, bot_h) = self.external_hud_heights(self.height.max(100));
            let content_h = vh.saturating_sub(top_h + bot_h).max(100);
            let tab_id = self.tabs[idx].id;
            let is_private = self.tabs[idx].is_private;
            let seq = self.tabs[idx].bump_nav_seq();
            let host = extract_host(&safe_url);
            self.tabs[idx].url = safe_url.clone();
            self.tabs[idx].title = host;
            self.tabs[idx].loading = true;
            if push_history {
                let t = &mut self.tabs[idx];
                t.history.truncate(t.history_idx + 1);
                t.history.push(safe_url.clone());
                t.history_idx = t.history.len() - 1;
            }
            let loading_html = render_loading_html(dark, self.safe_area, &safe_url);
            let _ = self.tabs[idx].engine.load_html(
                &safe_url,
                &loading_html,
                vw,
                content_h,
                2.0,
                dark,
                false,
                |_, _| true,
            );

            let adblock_arc = Arc::clone(&self.adblock);
            let tx = self.bg_tx.clone();
            let url_c = safe_url.clone();
            let reject_cookies = self.prefs.reject_cookies;
            let https_only = self.prefs.https_only;
            let net_pool = if is_private {
                Arc::new(SharedNetworkState::new())
            } else {
                Arc::clone(&self.shared_net)
            };
            let load_started = t0;
            let spawn_res = std::thread::Builder::new()
                .name("cairn-loader".to_string())
                .stack_size(8 * 1024 * 1024)
                .spawn(move || {
                    let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let mut worker = CairnPageEngine::new_with_shared(
                            true,
                            reject_cookies,
                            is_private,
                            net_pool,
                        );
                        worker.network.https_only = https_only;
                        let allow_fn = |req_url: &str, page_host: &str| -> bool {
                            let h = extract_host(req_url);
                            if req_url.starts_with("cairn://")
                                || is_internal_host(&h)
                                || is_internal_host(page_host)
                            {
                                return true;
                            }
                            if let Some(ref exc) = game_exc
                                && (page_host.eq_ignore_ascii_case(exc)
                                    || page_host.ends_with(&format!(".{exc}")))
                            {
                                return true;
                            }
                            let rtype = ResourceType::infer(req_url, "", "", "", req_url == url_c);
                            let Ok(guard) = adblock_arc.read() else {
                                return true;
                            };
                            !guard
                                .check_request_readonly(
                                    req_url,
                                    Some(page_host),
                                    rtype,
                                    tab_id,
                                    is_private,
                                )
                                .blocked
                        };
                        worker
                            .load_url(&url_c, vw, content_h, dpr, dark, allow_fn)
                            .map(|_| Box::new(worker.into_loaded_page()))
                    }));
                    let result = match loaded {
                        Ok(r) => r,
                        Err(_) => {
                            eprintln!("[cairn-panic] website load panic url={url_c}");
                            Err("Website renderer stopped safely after an internal error."
                                .to_string())
                        }
                    };
                    let _ = tx.send(BgJobResult::PageLoaded {
                        tab_id,
                        seq,
                        url: url_c,
                        started: load_started,
                        result,
                    });
                });
            if let Err(e) = spawn_res {
                let err_html =
                    self.render_error_html(&safe_url, &format!("Could not start page loader: {e}"));
                self.tabs[idx].loading = false;
                let res = self.tabs[idx].engine.load_html(
                    &safe_url,
                    &err_html,
                    self.width.max(100),
                    content_h,
                    2.0,
                    dark,
                    false,
                    |_, _| true,
                );
                if !self.tabs[idx].is_stale_nav(seq) {
                    self.tabs[idx].title = res.title;
                }
            }
            self.hud_dirty = true;
            self.perf
                .record_load_ms(t0.elapsed().as_secs_f64() * 1000.0);
            self.dirty = true;
        }

        fn render_internal_page(&mut self, page: &str) {
            self.last_internal_page = page.to_string();
            let dark = self.dark_mode;
            let w = self.width.max(100);
            let h = self.height.max(100);
            let tab_count = self.tabs.len();
            let active_idx = self.active_idx();
            let active_url = self.tabs[active_idx].url.clone();
            let active_host = extract_host(&active_url);
            let active_tab_id = self.tabs[active_idx].id;
            let is_private = self.tabs[active_idx].is_private;
            let p = self.ui_palette();
            let safe = self.safe_area;

            let mut html = if page == HOME_URL {
                render_home_html(
                    dark,
                    tab_count,
                    safe,
                    is_private,
                    &self.games,
                    &self.engines.active().name,
                    self.prefs.closed_tabs.len(),
                    self.status_banner.as_deref(),
                )
            } else if page == "cairn://tabs" {
                let tabs_snapshot: Vec<(usize, &str, &str, bool, bool, bool, bool)> = self
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        (
                            i,
                            t.title.as_str(),
                            t.url.as_str(),
                            t.is_private,
                            t.is_game,
                            t.pinned,
                            t.locked,
                        )
                    })
                    .collect();
                render_tabs_html(
                    dark,
                    is_private,
                    safe,
                    &tabs_snapshot,
                    active_idx,
                    self.prefs.closed_tabs.len(),
                )
            } else if page == "cairn://menu" {
                let has_brave = !self.prefs.brave_api_key.is_empty();
                let has_google =
                    !self.prefs.google_api_key.is_empty() && !self.prefs.google_cx.is_empty();
                render_chrome_menu_html(
                    dark,
                    is_private,
                    safe,
                    &active_host,
                    &active_url,
                    active_url.starts_with("https://"),
                    self.prefs.page_zoom_pct,
                    self.prefs.closed_tabs.len(),
                    has_brave,
                    has_google,
                    self.status_banner.as_deref(),
                )
            } else if page == "cairn://menu-edit" {
                ui::render_menu_editor(&p, &self.prefs.menu_pins, &ALL_MENU_ACTIONS)
            } else if page == "cairn://reader" {
                self.tabs[active_idx]
                    .engine
                    .extract_reader_html(dark, self.prefs.accent.hex(dark))
            } else if page == "cairn://video-assistant" {
                ui::render_video_assistant(&p, &active_host, self.status_banner.as_deref())
            } else if page == "cairn://settings" {
                ui::render_settings_html(
                    &p,
                    self.prefs.toolbar_layout.as_str(),
                    self.prefs.theme_mode.as_str(),
                    self.prefs.accent.as_str(),
                    self.prefs.auto_hide_toolbar,
                    self.prefs.translucent_chrome,
                    self.prefs.https_only,
                    self.prefs.strip_tracking,
                    self.prefs.reject_cookies,
                    self.prefs.anti_fingerprint,
                    self.prefs.hide_newsletters,
                    &self.engines.active().name,
                    self.status_banner.as_deref(),
                )
            } else if page == "cairn://home-edit" {
                let secs: Vec<(&str, &str, bool)> = self
                    .prefs
                    .home_sections
                    .iter()
                    .map(|(s, v)| (s.as_str(), s.label(), *v))
                    .collect();
                let bgs: Vec<(&str, &str)> = HomeBgPreset::ALL
                    .iter()
                    .map(|b| (b.as_str(), b.label()))
                    .collect();
                ui::render_home_editor(&p, &secs, self.prefs.home_bg.as_str(), &bgs)
            } else if page == "cairn://engines" {
                let list: Vec<(String, String, String, bool)> = self
                    .engines
                    .engines
                    .iter()
                    .map(|e| (e.id.clone(), e.name.clone(), e.bang.clone(), e.builtin))
                    .collect();
                let key_status = format!(
                    "Brave API: {} • Google CSE: {}",
                    if self.prefs.brave_api_key.is_empty() {
                        "not set (optional)"
                    } else {
                        "configured"
                    },
                    if !self.prefs.google_api_key.is_empty() && !self.prefs.google_cx.is_empty() {
                        "configured"
                    } else {
                        "not set (optional)"
                    },
                );
                let mut eh = ui::render_search_engines_html(
                    &p,
                    &self.engines.default_id,
                    &list,
                    self.status_banner.as_deref(),
                );
                let keys_card = format!(
                    r#"<div style="padding:12px 14px;background:{};border:1px solid {};border-radius:14px;margin-top:10px;display:flex;flex-direction:column;gap:6px;">
                        <div style="font-weight:bold;color:{};">Optional Live API Keys (Encrypted)</div>
                        <div style="font-size:11px;color:{};">{key_status}</div>
                        <a href="cairn://search-keys" style="padding:10px 12px;background:{};color:{};border-radius:10px;font-weight:bold;">Configure Brave / Google API Keys</a>
                    </div>"#,
                    p.surface, p.border, p.fg, p.muted, p.accent, p.accent_fg,
                );
                eh = eh.replace("</body>", &format!("{keys_card}</body>"));
                eh
            } else if page == "cairn://history" {
                let rows: Vec<(&str, &str, u32)> = self
                    .prefs
                    .history_log
                    .iter()
                    .map(|e| (e.url.as_str(), e.title.as_str(), e.visits))
                    .collect();
                ui::render_history_html(&p, &rows, self.status_banner.as_deref())
            } else if page == "cairn://reading-list" {
                let rows: Vec<(u64, &str, &str)> = self
                    .prefs
                    .reading_list
                    .iter()
                    .map(|r| (r.id, r.url.as_str(), r.title.as_str()))
                    .collect();
                ui::render_reading_list_html(&p, &rows, self.status_banner.as_deref())
            } else if page == "cairn://games" {
                render_games_html(
                    dark,
                    tab_count,
                    safe,
                    &self.games,
                    &self.game_search_query,
                    &self.game_category,
                    self.game_favs_only,
                    self.game_sort_recent,
                    self.status_banner.as_deref(),
                )
            } else if page == "cairn://game-preview" {
                render_game_preview_html(dark, tab_count, safe, self.pending_preview.as_ref())
            } else if let Some(id_s) = page.strip_prefix("cairn://remove-game/")
                && let Ok(gid) = id_s.parse::<u64>()
            {
                render_remove_game_confirm_html(dark, tab_count, safe, &self.games, gid)
            } else if let Some(id_s) = page.strip_prefix("cairn://game-settings/")
                && let Ok(gid) = id_s.parse::<u64>()
            {
                render_game_settings_html(dark, tab_count, safe, &self.games, gid)
            } else if page == "cairn://security" {
                let (lvl, kid, fp, active) = match &self.shield_store {
                    Some(st) => (
                        st.security_level().as_str(),
                        st.key_id(),
                        st.key_fingerprint_hex(),
                        true,
                    ),
                    None => ("unavailable", 0, "none".to_string(), false),
                };
                ui::render_security_center_html(
                    &p,
                    lvl,
                    kid,
                    &fp,
                    active,
                    true,
                    self.status_banner.as_deref(),
                )
            } else if page == "cairn://permissions" {
                let entries: Vec<(&str, &str, &str)> = self
                    .permissions
                    .list()
                    .into_iter()
                    .map(|(o, perm, d)| (o, perm.as_str(), d.as_str()))
                    .collect();
                ui::render_permissions_html(&p, &entries, self.status_banner.as_deref())
            } else if page == "cairn://shield" {
                let (stats_pretty, enabled) = {
                    let ab = self.adblock.read().unwrap_or_else(|e| e.into_inner());
                    let stats = ab.stats_json_for_site(Some(&active_host), active_tab_id);
                    (stats.to_pretty_string(), ab.enabled)
                };
                render_shield_html(
                    dark,
                    tab_count,
                    safe,
                    &active_host,
                    &stats_pretty,
                    enabled,
                    FILTER_SOURCES.len(),
                    self.status_banner.as_deref(),
                )
            } else if page == "cairn://bookmarks" {
                render_bookmarks_html(
                    dark,
                    tab_count,
                    safe,
                    &self.bookmarks,
                    self.status_banner.as_deref(),
                )
            } else if page == "cairn://downloads" {
                render_downloads_html(
                    dark,
                    tab_count,
                    safe,
                    &self.downloads,
                    self.status_banner.as_deref(),
                )
            } else if page == "cairn://compat" {
                render_compat_html(dark, tab_count, safe)
            } else if let Some(q) = page.strip_prefix("cairn://search?q=") {
                let decoded = percent_decode_query(q).trim().to_string();
                let resp = self
                    .last_search_response
                    .as_ref()
                    .filter(|_| self.last_search_query == decoded);
                let loading = self.search_loading && self.last_search_query == decoded;
                render_search_html(
                    dark,
                    tab_count,
                    safe,
                    &decoded,
                    resp,
                    loading,
                    self.status_banner.as_deref(),
                )
            } else {
                render_home_html(
                    dark,
                    tab_count,
                    safe,
                    is_private,
                    &self.games,
                    &self.engines.active().name,
                    self.prefs.closed_tabs.len(),
                    self.status_banner.as_deref(),
                )
            };

            if self.input_mode != InputMode::None {
                let mut sugs = Vec::new();
                if self.input_mode == InputMode::Omnibox && !self.omnibox_buf.trim().is_empty() {
                    let ql = self.omnibox_buf.trim().to_ascii_lowercase();
                    for (i, t) in self.tabs.iter().enumerate() {
                        if t.title.to_ascii_lowercase().contains(&ql)
                            || t.url.to_ascii_lowercase().contains(&ql)
                        {
                            sugs.push((
                                "Tab".to_string(),
                                t.title.clone(),
                                format!("cairn://switch-tab/{i}"),
                            ));
                        }
                    }
                    for b in self.bookmarks.search(&ql).into_iter().take(2) {
                        sugs.push(("Mark".to_string(), b.title.clone(), b.url.clone()));
                    }
                    for h in self.prefs.history_log.iter() {
                        if h.title.to_ascii_lowercase().contains(&ql)
                            || h.url.to_ascii_lowercase().contains(&ql)
                        {
                            sugs.push(("Hist".to_string(), h.title.clone(), h.url.clone()));
                        }
                    }
                    for s in &self.prefs.recent_searches {
                        if s.to_ascii_lowercase().contains(&ql) {
                            sugs.push((
                                "Search".to_string(),
                                s.clone(),
                                format!("cairn://search?q={}", encode_query(s)),
                            ));
                        }
                    }
                }
                let sug_html = ui::render_omnibox_suggestions(&p, &self.omnibox_buf, &sugs);
                let pt = p.safe.top_dp;
                let input_bar = format!(
                    r#"<div style="padding-top:{pt}px;background:{};display:flex;flex-direction:column;">
                        <div style="display:flex;flex-direction:row;align-items:center;gap:8px;padding:12px 14px;">
                            <div style="flex-grow:1;color:{};font-size:14px;font-weight:bold;">{}: {}|</div>
                            <a href="cairn://cancel-input" style="padding:6px 12px;background:{};color:#ffffff;border-radius:10px;font-size:12px;font-weight:bold;">Cancel</a>
                        </div>
                        <div style="height:2px;background:{};"></div>
                    </div>{sug_html}"#,
                    p.surface,
                    p.fg,
                    self.input_mode.label(),
                    esc_html(&self.omnibox_buf),
                    p.danger,
                    p.accent,
                );
                html = html.replace("<body>", &format!("<body>{input_bar}"));
            }

            if self.gamepad_open && self.fullscreen {
                let pb = p.safe.bottom_dp.max(8);
                let pad = format!(
                    r#"<div style="display:flex;flex-direction:row;gap:8px;padding-top:10px;padding-right:10px;padding-bottom:{pb}px;padding-left:10px;background:#0a0b0d;">
                    <a href="cairn://vkey/left" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;padding:12px;background:#1a1e26;color:#f4f5f7;border-radius:10px;text-decoration:none;font-weight:700;">&lt;</a>
                    <a href="cairn://vkey/up" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;padding:12px;background:#1a1e26;color:#f4f5f7;border-radius:10px;text-decoration:none;font-weight:700;">^</a>
                    <a href="cairn://vkey/down" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;padding:12px;background:#1a1e26;color:#f4f5f7;border-radius:10px;text-decoration:none;font-weight:700;">v</a>
                    <a href="cairn://vkey/right" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;padding:12px;background:#1a1e26;color:#f4f5f7;border-radius:10px;text-decoration:none;font-weight:700;">&gt;</a>
                    <a href="cairn://vkey/space" style="padding:12px 16px;background:#34d399;color:#07110d;border-radius:10px;text-decoration:none;font-weight:700;">Jump</a>
                    <a href="cairn://vkey/enter" style="padding:12px 16px;background:#38bdf8;color:#07110d;border-radius:10px;text-decoration:none;font-weight:700;">OK</a>
                </div>"#
                );
                html = html.replace("</body>", &format!("{pad}</body>"));
            }

            if self.perf.enabled {
                let snap = self.perf.snapshot();
                let overlay = format!(
                    r#"<div style="padding:8px 14px;background:{};color:{};font-size:11px;font-weight:bold;">PERF • {:.1} FPS (avg {:.1}, 1% low {:.1}) • {:.2} ms • drop {} • load {} • RSS {} • {}</div>"#,
                    p.surface,
                    p.accent,
                    snap.current_fps,
                    snap.average_fps,
                    snap.one_percent_low_fps,
                    snap.frame_time_ms,
                    snap.dropped_frames,
                    snap.load_time_ms
                        .map(|m| format!("{m:.1}ms"))
                        .unwrap_or_else(|| "n/a".into()),
                    snap.rss_bytes
                        .map(|b| format!("{:.0}MB", b as f64 / (1024.0 * 1024.0)))
                        .unwrap_or_else(|| "n/a".into()),
                    snap.gpu_info,
                );
                html = html.replace("</body>", &format!("{overlay}</body>"));
            }

            let t = self.active_tab();
            let seq = t.bump_nav_seq();
            let res = t
                .engine
                .load_html(page, &html, w, h, 2.0, dark, false, |_, _| true);
            if !t.is_stale_nav(seq) {
                t.title = res.title;
            }
            self.dirty = true;
        }

        fn render_error_html(&self, url: &str, err: &str) -> String {
            let (bg, card, fg, accent) = palette(self.dark_mode);
            let pt = self.safe_area.top_dp.saturating_add(24);
            format!(
                r#"<!doctype html><html><head><title>Load Error</title>
                <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
                </head>
                <body style="margin:0;padding-top:{pt}px;padding-right:24px;padding-bottom:24px;padding-left:24px;background:{bg};color:{fg};">
                <h1 style="color:#f87171;">Unable to load page</h1>
                <div style="padding:14px;background:{card};border-radius:12px;">
                    <p style="font-weight:bold;">{}</p>
                    <p>{}</p>
                </div>
                <p><a href="cairn://home" style="padding:12px 16px;background:{accent};color:#000000;border-radius:10px;font-weight:bold;">Return Home</a></p>
                </body></html>"#,
                esc_html(url),
                esc_html(err)
            )
        }

        fn suspend_background_tabs(&mut self) {
            let active = self.active_idx();
            for (i, t) in self.tabs.iter_mut().enumerate() {
                // Never suspend active tab, active game sessions, pinned, or locked tabs.
                if i != active && !t.is_game && !t.pinned && !t.locked {
                    t.engine.suspend();
                }
            }
        }

        fn is_active_external(&self) -> bool {
            let idx = self.active_idx();
            let u = &self.tabs[idx].url;
            u.starts_with("http://") || u.starts_with("https://")
        }

        fn external_hud_heights(&self, h: u32) -> (u32, u32) {
            if !self.is_active_external() || h < 320 {
                return (0, 0);
            }
            let safe_top_px = (self.safe_area.top_dp as u32) * 2;
            let safe_bot_px = (self.safe_area.bottom_dp as u32) * 2;
            let top = if self.fullscreen {
                safe_top_px + 88
            } else {
                safe_top_px + 100
            }
            .min(h / 4);
            let bot = if self.fullscreen && self.gamepad_open {
                safe_bot_px + 128
            } else if self.perf.enabled {
                safe_bot_px + 52
            } else {
                0
            }
            .min(h / 4);
            (top, bot)
        }

        fn refresh_external_hud(&mut self, w: u32, top_h: u32, bot_h: u32) {
            let dark = self.dark_mode;
            let tab_count = self.tabs.len();
            let safe = self.safe_area;
            let (hud_html, pad_html) = {
                let p = self.ui_palette();
                let style = ui::reset_style(&p);
                let idx = self.active_idx();
                let cur_url = self.tabs[idx].url.as_str();
                let is_priv = self.tabs[idx].is_private;
                let loading = self.tabs[idx].loading;
                let (bg_c, card_c, fg_c, acc_c, _, _) = chrome_colors(dark, is_priv);
                let bar = if self.input_mode != InputMode::None {
                    format!(
                        r#"<div style="padding-top:{}px;background:{bg_c};display:flex;flex-direction:column;">
                            <div style="display:flex;flex-direction:row;align-items:center;gap:8px;padding:8px 12px;">
                                <div style="flex-grow:1;background:{card_c};color:{fg_c};padding:8px 14px;border-radius:20px;font-size:13px;font-weight:bold;">{}: {}|</div>
                                <a href="cairn://cancel-input" style="color:#f28b82;padding:6px 8px;font-weight:bold;">Cancel</a>
                            </div>
                            <div style="height:2px;background:{acc_c};"></div>
                        </div>"#,
                        safe.top_dp,
                        self.input_mode.label(),
                        esc_html(&self.omnibox_buf),
                    )
                } else {
                    chrome_top_bar_html(
                        dark,
                        is_priv,
                        tab_count,
                        safe,
                        cur_url,
                        loading,
                        self.fullscreen,
                        self.gamepad_open,
                    )
                };
                let top_html = format!(
                    r#"<!doctype html><html><head>{style}</head><body>{bar}</body></html>"#
                );
                let bot_html = if bot_h > 0 {
                    let mut bot_body = String::new();
                    if self.fullscreen && self.gamepad_open {
                        bot_body.push_str(&format!(
                            r#"<div style="display:flex;flex-direction:row;gap:8px;padding-top:8px;padding-right:10px;padding-bottom:{}px;padding-left:10px;background:#090b0f;">
                                <a href="cairn://vkey/left" style="padding:10px 14px;background:#1f2937;color:#f8fafc;border-radius:8px;">&lt;</a>
                                <a href="cairn://vkey/up" style="padding:10px 14px;background:#1f2937;color:#f8fafc;border-radius:8px;">^</a>
                                <a href="cairn://vkey/down" style="padding:10px 14px;background:#1f2937;color:#f8fafc;border-radius:8px;">v</a>
                                <a href="cairn://vkey/right" style="padding:10px 14px;background:#1f2937;color:#f8fafc;border-radius:8px;">&gt;</a>
                                <a href="cairn://vkey/space" style="padding:10px 14px;background:#34d399;color:#000000;border-radius:8px;font-weight:bold;">Jump</a>
                                <a href="cairn://vkey/enter" style="padding:10px 14px;background:#1e40af;color:#ffffff;border-radius:8px;font-weight:bold;">OK</a>
                            </div>"#,
                            safe.bottom_dp.max(8)
                        ));
                    }
                    if self.perf.enabled {
                        let snap = self.perf.snapshot();
                        bot_body.push_str(&format!(
                            r#"<div style="padding:4px 10px;background:#061a14;color:#34d399;font-size:11px;">PERF | {:.1} FPS | {:.2} ms | drop {} | {}</div>"#,
                            snap.current_fps, snap.frame_time_ms, snap.dropped_frames, snap.gpu_info
                        ));
                    }
                    Some(format!(
                        r#"<!doctype html><html><head>{style}</head><body>{bot_body}</body></html>"#
                    ))
                } else {
                    None
                };
                (top_html, bot_html)
            };

            let _ = self.hud_engine.load_html(
                "cairn://hud",
                &hud_html,
                w,
                top_h.max(10),
                2.0,
                dark,
                false,
                |_, _| true,
            );
            if let Some(pad_html) = pad_html {
                let _ = self.pad_engine.load_html(
                    "cairn://pad",
                    &pad_html,
                    w,
                    bot_h.max(40),
                    2.0,
                    dark,
                    false,
                    |_, _| true,
                );
            }
            self.hud_dirty = false;
        }

        fn draw_frame(&mut self) {
            if !self.dirty {
                return;
            }
            let Some((w, h)) = self.window.as_ref().and_then(|win| {
                let ww = win.width();
                let hh = win.height();
                if ww > 0 && hh > 0 {
                    Some((ww as u32, hh as u32))
                } else {
                    None
                }
            }) else {
                return;
            };
            let t0 = Instant::now();
            self.width = w;
            self.height = h;
            let dark = self.dark_mode;
            let idx = self.active_idx();
            let (top_h, bot_h) = self.external_hud_heights(h);
            let content_h = h.saturating_sub(top_h + bot_h).max(1);
            if (top_h > 0 || bot_h > 0) && self.hud_dirty {
                self.refresh_external_hud(w, top_h, bot_h);
            }
            let blitted = if let Some(win) = self.window.as_ref() {
                if top_h == 0 && bot_h == 0 {
                    let rgba = self.tabs[idx].engine.render_frame_slice(w, h, 2.0, dark);
                    blit_rgba_to_native_window(win, rgba, w, h)
                } else {
                    let total_bytes = (w as usize) * (h as usize) * 4;
                    if self.composed_buf.len() != total_bytes {
                        self.composed_buf.resize(total_bytes, 0);
                    }
                    let row_stride = (w as usize) * 4;
                    let top_bytes = (top_h as usize) * row_stride;
                    if top_h > 0 {
                        let top_rgba = self.hud_engine.render_frame_slice(w, top_h, 2.0, dark);
                        if top_rgba.len() >= top_bytes {
                            self.composed_buf[..top_bytes].copy_from_slice(&top_rgba[..top_bytes]);
                        }
                    }
                    let zoom = (self.prefs.page_zoom_pct as f32 / 100.0).clamp(0.8, 1.6);
                    let mid_dpr = 2.0 * zoom;
                    let mid_rgba = self.tabs[idx]
                        .engine
                        .render_frame_slice(w, content_h, mid_dpr, dark);
                    let mid_bytes = (content_h as usize) * row_stride;
                    if mid_rgba.len() >= mid_bytes
                        && top_bytes + mid_bytes <= self.composed_buf.len()
                    {
                        self.composed_buf[top_bytes..top_bytes + mid_bytes]
                            .copy_from_slice(&mid_rgba[..mid_bytes]);
                    }
                    if bot_h > 0 {
                        let bot_rgba = self.pad_engine.render_frame_slice(w, bot_h, 2.0, dark);
                        let bot_off = top_bytes + mid_bytes;
                        let bot_bytes = (bot_h as usize) * row_stride;
                        if bot_rgba.len() >= bot_bytes
                            && bot_off + bot_bytes <= self.composed_buf.len()
                        {
                            self.composed_buf[bot_off..bot_off + bot_bytes]
                                .copy_from_slice(&bot_rgba[..bot_bytes]);
                        }
                    }
                    blit_rgba_to_native_window(win, &self.composed_buf, w, h)
                }
            } else {
                false
            };
            if blitted {
                self.perf.record_frame(t0.elapsed().as_secs_f64() * 1000.0);
                self.dirty = false;
                self.last_frame = Instant::now();
            }
        }

        fn handle_tap(&mut self, x: f32, y: f32, app: &AndroidApp) {
            let (top_h, bot_h) = self.external_hud_heights(self.height);
            let href = if top_h > 0 && y < top_h as f32 {
                self.hud_engine.tap(x, y)
            } else if bot_h > 0 && y >= self.height.saturating_sub(bot_h) as f32 {
                self.pad_engine
                    .tap(x, y - self.height.saturating_sub(bot_h) as f32)
            } else {
                self.active_tab().engine.tap(x, (y - top_h as f32).max(0.0))
            };
            if let Some(href) = href {
                match href.as_str() {
                    "cairn://omnibox" => {
                        self.input_mode = InputMode::Omnibox;
                        self.omnibox_buf.clear();
                        self.hud_dirty = true;
                        if !self.is_active_external() {
                            self.render_internal_page(&self.last_internal_page.clone());
                        }
                        app.show_soft_input(true);
                    }
                    "cairn://add-game" => {
                        self.input_mode = InputMode::AddGameUrl;
                        self.omnibox_buf.clear();
                        self.render_internal_page(&self.last_internal_page.clone());
                        app.show_soft_input(true);
                    }
                    "cairn://search-games" => {
                        self.input_mode = InputMode::SearchGames;
                        self.omnibox_buf = self.game_search_query.clone();
                        self.render_internal_page(&self.last_internal_page.clone());
                        app.show_soft_input(true);
                    }
                    "cairn://add-engine" => {
                        self.input_mode = InputMode::AddEngine;
                        self.omnibox_buf.clear();
                        self.render_internal_page(&self.last_internal_page.clone());
                        app.show_soft_input(true);
                    }
                    "cairn://search-tabs" => {
                        self.input_mode = InputMode::SearchTabs;
                        self.omnibox_buf = self.tab_search_query.clone();
                        self.render_internal_page(&self.last_internal_page.clone());
                        app.show_soft_input(true);
                    }
                    "cairn://find" => {
                        self.input_mode = InputMode::FindInPage;
                        self.omnibox_buf.clear();
                        self.hud_dirty = true;
                        if !self.is_active_external() {
                            self.render_internal_page(&self.last_internal_page.clone());
                        }
                        app.show_soft_input(true);
                    }
                    "cairn://search-keys" => {
                        self.input_mode = InputMode::SetSearchKeys;
                        self.omnibox_buf.clear();
                        self.render_internal_page(&self.last_internal_page.clone());
                        app.show_soft_input(true);
                    }
                    other if other.starts_with("cairn://set-game-logo/") => {
                        if let Ok(gid) = other
                            .trim_start_matches("cairn://set-game-logo/")
                            .parse::<u64>()
                        {
                            self.input_mode = InputMode::SetGameLogo(gid);
                            self.omnibox_buf.clear();
                            self.render_internal_page(&self.last_internal_page.clone());
                            app.show_soft_input(true);
                        }
                    }
                    _ => {
                        self.input_mode = InputMode::None;
                        self.hud_dirty = true;
                        self.navigate_active(&href, true);
                    }
                }
            }
            self.dirty = true;
        }

        fn spawn_logo_cache(&self, gid: u64) {
            let Some(logo_dir) = self.logos_dir() else {
                return;
            };
            let mut lib_clone = self.games.clone();
            let tx = self.bg_tx.clone();
            std::thread::spawn(move || {
                let res = lib_clone.cache_game_logo(gid, &logo_dir).map(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string()
                });
                let _ = tx.send(BgJobResult::LogoCached {
                    id: gid,
                    result: res,
                });
            });
        }

        fn poll_bg_jobs(&mut self) {
            while let Ok(msg) = self.bg_rx.try_recv() {
                match msg {
                    BgJobResult::GamePreviewReady(Ok(preview)) => {
                        self.pending_preview = Some(preview);
                        self.status_banner =
                            Some("Preview loaded (no scripts executed)".to_string());
                        self.render_internal_page("cairn://game-preview");
                    }
                    BgJobResult::GamePreviewReady(Err(e)) => {
                        self.status_banner = Some(format!("Preview failed: {e}"));
                        self.render_internal_page("cairn://games");
                    }
                    BgJobResult::LogoCached { id, result } => match result {
                        Ok(fname) if !fname.is_empty() => {
                            if let Some(g) = self.games.games.iter_mut().find(|g| g.id == id) {
                                g.logo_cache_file = Some(fname);
                            }
                            self.save_games_enc();
                            self.status_banner = Some("Official logo cached locally".to_string());
                            self.dirty = true;
                        }
                        Ok(_) => {}
                        Err(e) => {
                            self.status_banner = Some(format!("Logo cache failed: {e}"));
                            self.dirty = true;
                        }
                    },
                    BgJobResult::SearchLiveReady {
                        seq,
                        query_id,
                        query,
                        hits,
                        suggestions,
                    } => {
                        if seq != self.search_seq {
                            continue;
                        }
                        let resp = self.search_engine.apply_live_bundle_for_query(
                            Some(query_id),
                            &query,
                            &hits,
                            &suggestions,
                            12,
                            true,
                        );
                        self.last_search_query = query;
                        self.last_search_response = Some(resp);
                        self.search_loading = false;
                        if !self.is_active_external()
                            && let Some(raw_q) =
                                self.last_internal_page.strip_prefix("cairn://search?q=")
                            && percent_decode_query(raw_q).trim() == self.last_search_query
                        {
                            let page = self.last_internal_page.clone();
                            self.render_internal_page(&page);
                        }
                    }
                    BgJobResult::PageLoaded {
                        tab_id,
                        seq,
                        url,
                        started,
                        result,
                    } => {
                        let Some(idx) = self.tabs.iter().position(|t| t.id == tab_id) else {
                            continue;
                        };
                        if self.tabs[idx].is_stale_nav(seq) {
                            continue;
                        }
                        self.tabs[idx].loading = false;
                        self.perf
                            .record_load_ms(started.elapsed().as_secs_f64() * 1000.0);
                        match result {
                            Ok(data) => {
                                let final_url = data.url.clone();
                                let title = data.title.clone();
                                let is_private = self.tabs[idx].is_private;
                                self.tabs[idx].url = final_url.clone();
                                self.tabs[idx].title = title.clone();
                                self.tabs[idx].engine.apply_loaded_page(*data);
                                if !is_private {
                                    self.prefs.record_history(&final_url, &title);
                                    self.save_prefs();
                                }
                            }
                            Err(err) => {
                                let err_html = self.render_error_html(&url, &err);
                                let (w, h, dark) =
                                    (self.width.max(100), self.height.max(100), self.dark_mode);
                                let res = self.tabs[idx].engine.load_html(
                                    &url,
                                    &err_html,
                                    w,
                                    h,
                                    2.0,
                                    dark,
                                    false,
                                    |_, _| true,
                                );
                                if !self.tabs[idx].is_stale_nav(seq) {
                                    self.tabs[idx].title = res.title;
                                }
                            }
                        }
                        self.hud_dirty = true;
                        self.dirty = true;
                    }
                }
            }
        }

        fn submit_input(&mut self) {
            let raw = self.omnibox_buf.trim().to_string();
            let mode = self.input_mode;
            self.omnibox_buf.clear();
            self.input_mode = InputMode::None;
            match mode {
                InputMode::Omnibox if !raw.is_empty() => match classify_omnibox(&raw) {
                    OmniboxAction::Navigate(u) => self.navigate_active(&u, true),
                    OmniboxAction::Search(q) => {
                        if !self.tabs[self.active_idx()].is_private {
                            self.prefs.push_recent_search(&q);
                            self.save_prefs();
                        }
                        let dest = {
                            let (eng, clean_q) = self.engines.resolve_query(&q);
                            if eng.is_cairn {
                                format!("cairn://search?q={}", encode_query(clean_q))
                            } else {
                                eng.build_url(clean_q).unwrap_or_else(|| {
                                    format!("cairn://search?q={}", encode_query(&q))
                                })
                            }
                        };
                        self.navigate_active(&dest, true);
                    }
                    OmniboxAction::Internal(dest) => self.navigate_active(dest, dest != HOME_URL),
                    OmniboxAction::Blocked(reason) => {
                        self.status_banner = Some(reason);
                        self.render_internal_page(HOME_URL);
                    }
                },
                InputMode::AddEngine if !raw.is_empty() => {
                    if let Some((name, tpl)) = raw.split_once('|') {
                        let bang: String = name
                            .chars()
                            .filter(|c| c.is_ascii_alphanumeric())
                            .take(4)
                            .collect::<String>()
                            .to_ascii_lowercase();
                        match self.engines.add_custom(name.trim(), &bang, tpl.trim()) {
                            Ok(entry) => {
                                self.save_engines();
                                self.status_banner =
                                    Some(format!("Added search engine '{}'", entry.name));
                            }
                            Err(e) => self.status_banner = Some(format!("Engine rejected: {e}")),
                        }
                    } else {
                        self.status_banner =
                            Some("Use format: Name|https://site/search?q={query}".into());
                    }
                    self.render_internal_page("cairn://engines");
                }
                InputMode::SearchTabs => {
                    self.tab_search_query = raw;
                    self.render_internal_page("cairn://tabs");
                }
                InputMode::FindInPage if !raw.is_empty() => {
                    let count = self.tabs[self.active_idx()]
                        .engine
                        .find_text_occurrences(&raw);
                    self.status_banner = Some(format!("Find '{raw}': {count} match(es) on page"));
                    self.hud_dirty = true;
                    if !self.is_active_external() {
                        let page = self.last_internal_page.clone();
                        self.render_internal_page(&page);
                    }
                    self.dirty = true;
                }
                InputMode::SetSearchKeys if !raw.is_empty() => {
                    if raw.eq_ignore_ascii_case("clear") {
                        self.prefs.brave_api_key.clear();
                        self.prefs.google_api_key.clear();
                        self.prefs.google_cx.clear();
                        self.save_prefs();
                        self.status_banner = Some("Cleared optional Brave/Google API keys".into());
                    } else if let Some(key) = raw.strip_prefix("brave:") {
                        self.prefs.brave_api_key = key.trim().to_string();
                        self.save_prefs();
                        self.status_banner = Some("Saved encrypted Brave Search API key".into());
                    } else if let Some(rest) = raw.strip_prefix("google:")
                        && let Some((k, cx)) = rest.split_once('|')
                    {
                        self.prefs.google_api_key = k.trim().to_string();
                        self.prefs.google_cx = cx.trim().to_string();
                        self.save_prefs();
                        self.status_banner = Some("Saved encrypted Google CSE key & CX".into());
                    } else {
                        self.status_banner =
                            Some("Use: brave:KEY or google:KEY|CX or clear".into());
                    }
                    self.render_internal_page("cairn://engines");
                }
                InputMode::AddGameUrl if !raw.is_empty() => {
                    match normalize_safe_game_url(&raw) {
                        Ok(safe) => {
                            let lib_clone = self.games.clone();
                            let tx = self.bg_tx.clone();
                            self.status_banner =
                                Some(format!("Fetching metadata preview for {safe}..."));
                            std::thread::spawn(move || {
                                let res = lib_clone.preview_game_url(&safe);
                                let _ = tx.send(BgJobResult::GamePreviewReady(res));
                            });
                        }
                        Err(e) => self.status_banner = Some(format!("Rejected game URL: {e}")),
                    }
                    self.render_internal_page("cairn://games");
                }
                InputMode::SetGameLogo(gid) => {
                    if self.games.set_custom_logo(gid, Some(&raw)) {
                        self.save_games_enc();
                        self.spawn_logo_cache(gid);
                        self.status_banner = Some("Updated manual logo override".to_string());
                    }
                    self.render_internal_page(&format!("cairn://game-settings/{gid}"));
                }
                InputMode::SearchGames => {
                    self.game_search_query = raw;
                    self.render_internal_page("cairn://games");
                }
                _ => {
                    self.render_internal_page(&self.last_internal_page.clone());
                }
            }
        }
    }

    /// Blit software-rasterized RGBA8888 pixels straight into `ANativeWindow` memory.
    ///
    /// Prevents Android `RGB_565` 2x buffer-overflow `SIGSEGV` crashes by checking
    /// `guard.format()` explicitly (handling `R8G8B8A8_UNORM`, `R8G8B8X8_UNORM`, and
    /// `R5G6B5_UNORM`, rejecting unknown formats cleanly) and rejecting non-positive
    /// dimensions before calling `win.lock(None)` (`ndk 0.9.0` unwraps `try_from` on them).
    ///
    /// # Safety
    /// Calls `ANativeWindow` buffer lock/unlock strictly scoped to `guard` and writes only
    /// inside `stride * height * bpp` bytes verified against the exact buffer format.
    fn blit_rgba_to_native_window(win: &NativeWindow, rgba: &[u8], src_w: u32, src_h: u32) -> bool {
        if win.width() <= 0 || win.height() <= 0 || src_w == 0 || src_h == 0 {
            return false;
        }
        let Ok(mut guard) = win.lock(None) else {
            return false;
        };
        let fmt = guard.format();
        let Some(bpp) = fmt.bytes_per_pixel() else {
            eprintln!("[cairn-boot] unsupported ANativeWindow format: {fmt:?}");
            return false;
        };
        if !matches!(
            fmt,
            HardwareBufferFormat::R8G8B8A8_UNORM
                | HardwareBufferFormat::R8G8B8X8_UNORM
                | HardwareBufferFormat::R5G6B5_UNORM
        ) {
            eprintln!("[cairn-boot] refusing unsupported ANativeWindow format: {fmt:?}");
            return false;
        }
        let ptr = guard.bits() as *mut u8;
        if ptr.is_null() {
            return false;
        }
        let dst_w = guard.width();
        let dst_h = guard.height();
        let stride = guard.stride().max(dst_w);
        if dst_w == 0 || dst_h == 0 || stride == 0 {
            return false;
        }
        let Some(dst_total_bytes) = stride.checked_mul(dst_h).and_then(|px| px.checked_mul(bpp))
        else {
            return false;
        };
        let copy_w = dst_w.min(src_w as usize);
        let copy_h = dst_h.min(src_h as usize);
        let src_stride = (src_w as usize).saturating_mul(4);
        // SAFETY: `guard` exclusively locks `dst_total_bytes` bytes for `stride * dst_h * bpp`
        // pixels in verified format `fmt`; every row write checks `dst_off + dst_row_bytes <= dst_total_bytes`.
        unsafe {
            let dst_slice = std::slice::from_raw_parts_mut(ptr, dst_total_bytes);
            if bpp == 4 {
                let row_bytes = copy_w * 4;
                for y in 0..copy_h {
                    let src_off = y * src_stride;
                    let dst_off = y * stride * 4;
                    if src_off + row_bytes <= rgba.len() && dst_off + row_bytes <= dst_slice.len() {
                        dst_slice[dst_off..dst_off + row_bytes]
                            .copy_from_slice(&rgba[src_off..src_off + row_bytes]);
                    }
                }
            } else {
                let dst_row_bytes = copy_w * 2;
                for y in 0..copy_h {
                    let src_off = y * src_stride;
                    let dst_off = y * stride * 2;
                    if src_off + copy_w * 4 <= rgba.len()
                        && dst_off + dst_row_bytes <= dst_slice.len()
                    {
                        super::rgba_to_rgb565_row(
                            &rgba[src_off..src_off + copy_w * 4],
                            &mut dst_slice[dst_off..dst_off + dst_row_bytes],
                            copy_w,
                        );
                    }
                }
            }
        }
        true
    }

    fn esc_html(s: &str) -> String {
        ui::esc_html(s)
    }

    fn encode_query(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for b in s.bytes() {
            match b {
                b' ' => out.push('+'),
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    out.push(b as char);
                }
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    }

    fn percent_decode_query(s: &str) -> String {
        let bytes = s.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'+' => {
                    out.push(b' ');
                    i += 1;
                }
                b'%' if i + 2 < bytes.len() => {
                    let hi = (bytes[i + 1] as char).to_digit(16);
                    let lo = (bytes[i + 2] as char).to_digit(16);
                    if let (Some(h), Some(l)) = (hi, lo) {
                        out.push(((h << 4) | l) as u8);
                        i += 3;
                    } else {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
                b => {
                    out.push(b);
                    i += 1;
                }
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn palette(dark: bool) -> (&'static str, &'static str, &'static str, &'static str) {
        if dark {
            ("#202124", "#303134", "#e8eaed", "#8ab4f8")
        } else {
            ("#ffffff", "#f1f3f4", "#202124", "#1a73e8")
        }
    }

    /// Chrome Android Material You palette: `(bg, surface, fg, accent, border, muted)`.
    fn chrome_colors(
        dark: bool,
        is_private: bool,
    ) -> (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    ) {
        if is_private {
            (
                "#1f2023", "#2d2e31", "#e8eaed", "#c58af9", "#3c4043", "#9aa0a6",
            )
        } else if dark {
            (
                "#202124", "#303134", "#e8eaed", "#8ab4f8", "#3c4043", "#9aa0a6",
            )
        } else {
            (
                "#ffffff", "#f1f3f4", "#202124", "#1a73e8", "#dadce0", "#5f6368",
            )
        }
    }

    fn top_nav_html(
        dark: bool,
        tab_count: usize,
        safe: SafeArea,
        fullscreen: bool,
        gamepad_open: bool,
    ) -> String {
        chrome_top_bar_html(
            dark,
            false,
            tab_count,
            safe,
            "cairn://home",
            false,
            fullscreen,
            gamepad_open,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn chrome_top_bar_html(
        dark: bool,
        is_private: bool,
        tab_count: usize,
        safe: SafeArea,
        active_url: &str,
        loading: bool,
        fullscreen: bool,
        gamepad_open: bool,
    ) -> String {
        let pt = safe.top_dp.saturating_add(8);
        if fullscreen {
            let pad_lbl = if gamepad_open { "Hide Pad" } else { "Pad" };
            return format!(
                r#"<div style="display:flex;flex-direction:row;gap:8px;padding-top:{pt}px;padding-right:10px;padding-bottom:8px;padding-left:10px;background:#202124;">
                    <a href="cairn://back" style="color:#8ab4f8;padding:6px 10px;background:#303134;border-radius:16px;">&lt; Exit</a>
                    <a href="cairn://home" style="color:#e8eaed;padding:6px 10px;background:#303134;border-radius:16px;">Home</a>
                    <a href="cairn://toggle-gamepad" style="color:#fdd663;padding:6px 10px;background:#303134;border-radius:16px;">{pad_lbl}</a>
                    <a href="cairn://toggle-perf" style="color:#9aa0a6;padding:6px 10px;background:#303134;border-radius:16px;">Perf</a>
                </div>"#
            );
        }
        let (bg, card, fg, accent, border, muted) = chrome_colors(dark, is_private);
        let pill_label = if active_url == HOME_URL || active_url.is_empty() {
            "Search or type URL".to_string()
        } else if active_url.starts_with("cairn://search") {
            "Cairn Search".to_string()
        } else if active_url.starts_with("cairn://") {
            active_url.to_string()
        } else {
            let h = extract_host(active_url);
            let lock = if active_url.starts_with("https://") {
                "HTTPS "
            } else {
                ""
            };
            format!("{lock}{h}")
        };
        let prog = if loading {
            format!(r#"<div style="height:3px;width:72%;background:{accent};"></div>"#)
        } else {
            format!(r#"<div style="height:1px;background:{border};"></div>"#)
        };
        format!(
            r#"<div style="display:flex;flex-direction:column;background:{bg};">
                <div style="display:flex;flex-direction:row;align-items:center;gap:8px;padding-top:{pt}px;padding-right:10px;padding-bottom:8px;padding-left:10px;">
                    <a href="cairn://home" style="color:{fg};padding:8px;font-weight:bold;font-size:14px;">H</a>
                    <a href="cairn://omnibox" style="flex-grow:1;background:{card};border:1px solid {border};color:{muted};padding:9px 14px;border-radius:24px;font-size:13px;">{}</a>
                    <a href="cairn://new-tab" style="color:{fg};padding:6px 8px;font-size:16px;font-weight:bold;">+</a>
                    <a href="cairn://tabs" style="color:{fg};border:1px solid {fg};border-radius:6px;padding:3px 7px;font-size:11px;font-weight:bold;">{tab_count}</a>
                    <a href="cairn://menu" style="color:{fg};padding:6px 8px;font-size:16px;font-weight:bold;">:</a>
                </div>{prog}
            </div>"#,
            esc_html(&pill_label)
        )
    }

    fn thumb_dock_html(dark: bool, tab_count: usize, safe: SafeArea) -> String {
        let (bg, _card, fg, accent, border, _muted) = chrome_colors(dark, false);
        let pb = safe.bottom_dp.max(8);
        format!(
            r#"<div style="display:flex;flex-direction:row;align-items:center;gap:4px;padding-top:8px;padding-right:10px;padding-bottom:{pb}px;padding-left:10px;background:{bg};border-top:1px solid {border};margin-top:14px;">
                <a href="cairn://back" style="flex-grow:1;color:{fg};padding:8px;font-size:12px;">&lt; Back</a>
                <a href="cairn://forward" style="flex-grow:1;color:{fg};padding:8px;font-size:12px;">Fwd &gt;</a>
                <a href="cairn://home" style="flex-grow:1;color:{accent};padding:8px;font-size:12px;font-weight:bold;">Home</a>
                <a href="cairn://tabs" style="flex-grow:1;color:{fg};padding:8px;font-size:12px;">Tabs ({tab_count})</a>
                <a href="cairn://menu" style="flex-grow:1;color:{fg};padding:8px;font-size:12px;">Menu</a>
            </div>"#
        )
    }

    fn banner_html(banner: Option<&str>) -> String {
        match banner {
            Some(msg) => format!(
                r#"<div style="padding:10px 14px;background:#303134;border:1px solid #8ab4f8;color:#e8eaed;border-radius:12px;margin-bottom:8px;font-size:12px;">{}</div>"#,
                esc_html(msg)
            ),
            None => String::new(),
        }
    }

    fn render_loading_html(dark: bool, safe: SafeArea, url: &str) -> String {
        let (bg, card, fg, accent, border, muted) = chrome_colors(dark, false);
        let pt = safe.top_dp.saturating_add(16);
        let host = extract_host(url);
        format!(
            r#"<!doctype html><html><head><title>Loading {}</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;padding-top:{pt}px;padding-right:18px;padding-bottom:24px;padding-left:18px;background:{bg};color:{fg};">
            <div style="height:3px;width:65%;background:{accent};border-radius:2px;margin-bottom:16px;"></div>
            <div style="padding:16px;background:{card};border:1px solid {border};border-radius:16px;display:flex;flex-direction:column;gap:8px;">
                <div style="font-size:16px;font-weight:bold;color:{fg};">Loading {}...</div>
                <div style="font-size:12px;color:{muted};">{}</div>
            </div>
            <div style="display:flex;flex-direction:row;gap:10px;margin-top:14px;">
                <a href="cairn://stop" style="padding:10px 16px;background:{card};border:1px solid {border};color:#f28b82;border-radius:20px;font-weight:bold;">Stop</a>
                <a href="cairn://home" style="padding:10px 16px;background:{accent};color:#202124;border-radius:20px;font-weight:bold;">Home</a>
            </div>
            </body></html>"#,
            esc_html(&host),
            esc_html(&host),
            esc_html(url)
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_home_html(
        dark: bool,
        tab_count: usize,
        safe: SafeArea,
        is_private: bool,
        lib: &GameLibrary,
        active_engine_name: &str,
        closed_count: usize,
        banner: Option<&str>,
    ) -> String {
        let (bg, card, fg, accent, border, muted) = chrome_colors(dark, is_private);
        let bar = chrome_top_bar_html(
            dark, is_private, tab_count, safe, HOME_URL, false, false, false,
        );
        let dock = thumb_dock_html(dark, tab_count, safe);
        let notice = banner_html(banner);
        let accent_fg = if dark || is_private {
            "#202124"
        } else {
            "#ffffff"
        };

        if is_private {
            return format!(
                r#"<!doctype html><html><head><title>New Incognito Tab</title>
                <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
                </head><body style="margin:0;background:{bg};color:{fg};">{bar}
                <div style="padding:20px;display:flex;flex-direction:column;gap:14px;">{notice}
                    <div style="font-size:26px;font-weight:bold;color:{accent};">You've gone Incognito</div>
                    <div style="font-size:13px;color:{fg};line-height:1.45;">Now you can browse privately on this device. Cairn won't save:</div>
                    <div style="padding:14px;background:{card};border:1px solid {border};border-radius:14px;display:flex;flex-direction:column;gap:6px;font-size:12px;color:{muted};">
                        <div>- Your browsing history and recent searches</div>
                        <div>- Cookies, site data, DNS cache, or keep-alive sockets</div>
                        <div>- Reading list entries or closed-tab history</div>
                    </div>
                    <a href="cairn://omnibox" style="padding:14px 18px;background:{card};border:1px solid {accent};border-radius:28px;color:{fg};font-size:14px;">Search privately or type URL</a>
                    <div style="display:flex;flex-direction:row;gap:8px;">
                        <a href="cairn://new-tab" style="flex-grow:1;padding:12px;background:{accent};color:{accent_fg};border-radius:20px;font-weight:bold;">Normal Tab</a>
                        <a href="cairn://close-private-tabs" style="flex-grow:1;padding:12px;background:{card};border:1px solid {border};color:#f28b82;border-radius:20px;">Close Incognito</a>
                    </div>
                </div>{dock}</body></html>"#
            );
        }

        let shortcuts = [
            ("G", "cairn://games", "Games", "#34a853"),
            ("B", "cairn://bookmarks", "Bookmarks", "#1a73e8"),
            ("D", "cairn://downloads", "Downloads", "#fbbc04"),
            ("H", "cairn://history", "History", "#ea4335"),
            ("R", "cairn://reading-list", "Reading", "#9334e6"),
            ("S", "cairn://shield", "Shield", "#00acc1"),
            ("E", "cairn://engines", "Search", "#1a73e8"),
            ("*", "cairn://settings", "Settings", "#5f6368"),
        ];
        let mut sc_html = String::new();
        for (glyph, href, label, color) in shortcuts {
            sc_html.push_str(&format!(
                r#"<a href="{href}" style="display:flex;flex-direction:column;align-items:center;gap:6px;padding:8px 4px;color:{fg};">
                    <div style="padding:12px 16px;background:{card};border:1px solid {border};border-radius:22px;color:{color};font-weight:bold;font-size:15px;">{glyph}</div>
                    <div style="font-size:11px;color:{muted};">{label}</div>
                </a>"#
            ));
        }
        let mut quick_games = String::new();
        for g in lib.games.iter().take(4) {
            quick_games.push_str(&format!(
                r#"<a href="cairn://play-game/{}" style="display:flex;flex-direction:row;align-items:center;gap:8px;padding:10px 12px;background:{card};border:1px solid {border};border-radius:14px;color:{fg};">
                    <div style="padding:6px 8px;background:{};color:#ffffff;border-radius:8px;font-weight:bold;font-size:11px;">{}</div>
                    <div style="font-size:12px;font-weight:bold;">{}</div>
                </a>"#,
                g.id,
                g.accent_primary,
                esc_html(&g.monogram),
                esc_html(&g.title)
            ));
        }
        let reopen_card = if closed_count > 0 {
            format!(
                r#"<a href="cairn://restore-closed" style="padding:10px 14px;background:{card};border:1px solid {border};border-radius:14px;color:{accent};font-size:12px;font-weight:bold;">Continue: Reopen closed tab ({closed_count})</a>"#
            )
        } else {
            String::new()
        };
        format!(
            r#"<!doctype html><html><head><title>New Tab</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head><body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:18px;display:flex;flex-direction:column;gap:14px;">{notice}
                <div style="display:flex;flex-direction:column;align-items:center;gap:4px;margin-top:8px;">
                    <div style="font-size:32px;font-weight:bold;color:{accent};">Cairn</div>
                    <div style="font-size:11px;color:{muted};">{ENGINE_NAME} v{BROWSER_VERSION} • {} • DDG + Google + Brave • {} lists</div>
                </div>
                <a href="cairn://omnibox" style="padding:14px 18px;background:{card};border:1px solid {border};border-radius:28px;color:{muted};font-size:14px;">Search or type URL</a>
                <div style="display:grid;grid-template-columns:repeat(4, 1fr);gap:6px;">{sc_html}</div>
                {reopen_card}
                <div style="display:flex;flex-direction:row;align-items:center;gap:8px;">
                    <div style="flex-grow:1;font-size:13px;font-weight:bold;color:{fg};">Quick Play</div>
                    <a href="cairn://games" style="font-size:12px;color:{accent};font-weight:bold;">All ({}) &gt;</a>
                </div>
                <div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:8px;">{quick_games}</div>
                <div style="display:flex;flex-direction:row;gap:8px;">
                    <a href="cairn://new-private-tab" style="flex-grow:1;padding:10px;background:{card};border:1px solid {border};color:{fg};border-radius:20px;font-size:12px;">Incognito</a>
                    <a href="cairn://toggle-theme" style="flex-grow:1;padding:10px;background:{card};border:1px solid {border};color:{fg};border-radius:20px;font-size:12px;">Theme</a>
                    <a href="cairn://toggle-perf" style="flex-grow:1;padding:10px;background:{card};border:1px solid {border};color:{fg};border-radius:20px;font-size:12px;">Perf</a>
                </div>
            </div>{dock}</body></html>"#,
            esc_html(active_engine_name),
            FILTER_SOURCES.len(),
            lib.games.len()
        )
    }

    fn render_tabs_html(
        dark: bool,
        is_private: bool,
        safe: SafeArea,
        tabs: &[(usize, &str, &str, bool, bool, bool, bool)],
        active_idx: usize,
        closed_count: usize,
    ) -> String {
        let (bg, card, fg, accent, border, muted) = chrome_colors(dark, is_private);
        let accent_fg = if dark || is_private {
            "#202124"
        } else {
            "#ffffff"
        };
        let pt = safe.top_dp.saturating_add(12);
        let pb = safe.bottom_dp.saturating_add(24);
        let mut cards = String::new();
        for (i, title, url, t_priv, is_game, pinned, locked) in tabs {
            let hdr_bg = if *t_priv {
                "#4a2d6b"
            } else if *i == active_idx {
                accent
            } else {
                card
            };
            let hdr_fg = if *t_priv {
                "#f3e8ff"
            } else if *i == active_idx {
                accent_fg
            } else {
                fg
            };
            let ring = if *i == active_idx { accent } else { border };
            let badge = if *t_priv {
                "Incognito"
            } else if *is_game {
                "Game"
            } else if *pinned {
                "Pinned"
            } else if *locked {
                "Locked"
            } else {
                ""
            };
            let host = if url.starts_with("cairn://") {
                url.to_string()
            } else {
                extract_host(url)
            };
            let pin_lbl = if *pinned { "Unpin" } else { "Pin" };
            let lock_lbl = if *locked { "Unlock" } else { "Lock" };
            cards.push_str(&format!(
                r#"<div style="display:flex;flex-direction:column;background:{card};border:1px solid {ring};border-radius:16px;overflow:hidden;">
                    <div style="display:flex;flex-direction:row;align-items:center;gap:6px;padding:8px 10px;background:{hdr_bg};">
                        <a href="cairn://switch-tab/{i}" style="flex-grow:1;color:{hdr_fg};font-size:12px;font-weight:bold;">{}</a>
                        <a href="cairn://close-tab/{i}" style="color:{hdr_fg};padding:0 4px;font-weight:bold;">X</a>
                    </div>
                    <a href="cairn://switch-tab/{i}" style="padding:14px 10px;display:flex;flex-direction:column;gap:4px;color:{fg};">
                        <div style="font-size:11px;color:{accent};font-weight:bold;">{badge}</div>
                        <div style="font-size:11px;color:{muted};">{}</div>
                    </a>
                    <div style="display:flex;flex-direction:row;gap:8px;padding:0 10px 8px 10px;font-size:10px;">
                        <a href="cairn://pin-tab/{i}" style="color:{muted};">{pin_lbl}</a>
                        <a href="cairn://lock-tab/{i}" style="color:{muted};">{lock_lbl}</a>
                    </div>
                </div>"#,
                esc_html(title),
                esc_html(&host)
            ));
        }
        let reopen = if closed_count > 0 {
            format!(
                r#"<a href="cairn://restore-closed" style="padding:10px 14px;background:{card};border:1px solid {border};color:{accent};border-radius:20px;font-size:12px;">Reopen closed ({closed_count})</a>"#
            )
        } else {
            String::new()
        };
        format!(
            r#"<!doctype html><html><head><title>Tabs</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;padding-top:{pt}px;padding-right:14px;padding-bottom:{pb}px;padding-left:14px;background:{bg};color:{fg};">
            <div style="display:flex;flex-direction:row;align-items:center;gap:8px;margin-bottom:12px;">
                <a href="cairn://new-tab" style="padding:9px 14px;background:{accent};color:{accent_fg};border-radius:20px;font-size:12px;font-weight:bold;">+ New tab</a>
                <a href="cairn://new-private-tab" style="padding:9px 12px;background:{card};border:1px solid {border};color:{fg};border-radius:20px;font-size:12px;">Incognito</a>
                <a href="cairn://search-tabs" style="padding:9px 12px;background:{card};border:1px solid {border};color:{fg};border-radius:20px;font-size:12px;">Search</a>
                <a href="cairn://back" style="margin-left:auto;color:{accent};font-weight:bold;padding:8px;">Done</a>
            </div>
            <div style="font-size:12px;color:{muted};margin-bottom:8px;">{} open tab(s)</div>
            <div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:10px;">{cards}</div>
            <div style="display:flex;flex-direction:row;flex-wrap:wrap;gap:8px;margin-top:14px;">
                {reopen}
                <a href="cairn://close-other-tabs" style="padding:10px 14px;background:{card};border:1px solid {border};color:{fg};border-radius:20px;font-size:12px;">Close others</a>
                <a href="cairn://close-private-tabs" style="padding:10px 14px;background:{card};border:1px solid {border};color:#f28b82;border-radius:20px;font-size:12px;">Close Incognito</a>
            </div></body></html>"#,
            tabs.len()
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_chrome_menu_html(
        dark: bool,
        is_private: bool,
        safe: SafeArea,
        active_host: &str,
        _active_url: &str,
        is_https: bool,
        zoom_pct: u16,
        closed_count: usize,
        has_brave: bool,
        has_google: bool,
        banner: Option<&str>,
    ) -> String {
        let (bg, card, fg, accent, border, muted) = chrome_colors(dark, is_private);
        let pt = safe.top_dp.saturating_add(14);
        let pb = safe.bottom_dp.saturating_add(24);
        let notice = banner_html(banner);
        let sec = if is_https { "HTTPS" } else { "HTTP / Local" };
        let api_tag = match (has_brave, has_google) {
            (true, true) => "Brave + Google APIs active",
            (true, false) => "Brave API active",
            (false, true) => "Google CSE active",
            (false, false) => "Keyless mode (DDG/Bing/Google News)",
        };
        let row = |href: &str, label: &str, sub: &str| {
            format!(
                r#"<a href="{href}" style="display:flex;flex-direction:row;align-items:center;padding:12px 14px;background:{card};border-radius:12px;color:{fg};">
                    <div style="flex-grow:1;font-size:14px;">{label}</div>
                    <div style="font-size:11px;color:{muted};">{sub}</div>
                </a>"#
            )
        };
        format!(
            r#"<!doctype html><html><head><title>Menu</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;padding-top:{pt}px;padding-right:16px;padding-bottom:{pb}px;padding-left:16px;background:{bg};color:{fg};">
            <div style="display:flex;flex-direction:row;align-items:center;margin-bottom:10px;">
                <div style="flex-grow:1;font-size:18px;font-weight:bold;color:{fg};">Menu</div>
                <a href="cairn://back" style="color:{accent};font-weight:bold;padding:6px 10px;">Done</a>
            </div>
            {notice}
            <div style="display:flex;flex-direction:row;gap:6px;padding:10px;background:{card};border:1px solid {border};border-radius:16px;margin-bottom:12px;">
                <a href="cairn://forward" style="flex-grow:1;padding:8px;color:{fg};font-size:12px;font-weight:bold;">Fwd &gt;</a>
                <a href="cairn://bookmark-current" style="flex-grow:1;padding:8px;color:{fg};font-size:12px;font-weight:bold;">Save *</a>
                <a href="cairn://downloads" style="flex-grow:1;padding:8px;color:{fg};font-size:12px;font-weight:bold;">Down</a>
                <a href="cairn://shield" style="flex-grow:1;padding:8px;color:{accent};font-size:12px;font-weight:bold;">Info</a>
                <a href="cairn://reload" style="flex-grow:1;padding:8px;color:{fg};font-size:12px;font-weight:bold;">Reload</a>
            </div>
            <div style="font-size:11px;color:{muted};margin-bottom:10px;">{} • {sec} • Zoom {zoom_pct}%</div>
            <div style="display:flex;flex-direction:column;gap:6px;">
                {}
                {}
                {}
                {}
                {}
                {}
                {}
                {}
                {}
                {}
                <div style="display:flex;flex-direction:row;gap:6px;">
                    <a href="cairn://zoom/out" style="flex-grow:1;padding:10px;background:{card};border:1px solid {border};color:{fg};border-radius:12px;font-size:12px;">Zoom -</a>
                    <a href="cairn://zoom/reset" style="flex-grow:1;padding:10px;background:{card};border:1px solid {border};color:{accent};border-radius:12px;font-size:12px;">{zoom_pct}%</a>
                    <a href="cairn://zoom/in" style="flex-grow:1;padding:10px;background:{card};border:1px solid {border};color:{fg};border-radius:12px;font-size:12px;">Zoom +</a>
                </div>
                {}
                {}
                {}
                {}
                {}
                {}
                {}
            </div></body></html>"#,
            esc_html(active_host),
            row("cairn://new-tab", "New tab", ""),
            row("cairn://new-private-tab", "New Incognito tab", "Private"),
            row("cairn://find", "Find in page", "Search DOM"),
            row("cairn://share", "Share / Copy URL", ""),
            row("cairn://history", "History", ""),
            row("cairn://downloads", "Downloads", ""),
            row("cairn://bookmarks", "Bookmarks", ""),
            row("cairn://reading-list", "Reading list", ""),
            row(
                "cairn://restore-closed",
                "Recent tabs (reopen closed)",
                &format!("{closed_count}")
            ),
            row("cairn://dup-active-tab", "Duplicate tab", ""),
            row("cairn://games", "Gaming Hub", "Play"),
            row("cairn://engines", "Search engines & API keys", api_tag),
            row("cairn://reader", "Reader mode", "Clean text"),
            row("cairn://video-assistant", "Video assistant", "Media"),
            row("cairn://shield", "Ad & Tracker Shield", "Privacy"),
            row("cairn://settings", "Settings", "Chrome UI"),
            row(
                "cairn://compat",
                "Site diagnostics",
                &format!("v{BROWSER_VERSION}")
            ),
        )
    }

    fn render_downloads_html(
        dark: bool,
        tab_count: usize,
        safe: SafeArea,
        dl: &DownloadManagerState,
        banner: Option<&str>,
    ) -> String {
        let (bg, card, fg, accent, border, muted) = chrome_colors(dark, false);
        let bar = top_nav_html(dark, tab_count, safe, false, false);
        let dock = thumb_dock_html(dark, tab_count, safe);
        let notice = banner_html(banner);
        let mut rows = String::new();
        for item in &dl.items {
            rows.push_str(&format!(
                r#"<div style="padding:12px 14px;background:{card};border:1px solid {border};border-radius:14px;display:flex;flex-direction:column;gap:6px;">
                    <div style="font-weight:bold;color:{fg};font-size:14px;">{}</div>
                    <div style="font-size:11px;color:{muted};">Status: {}</div>
                    <div style="display:flex;flex-direction:row;gap:12px;font-size:12px;">
                        <a href="cairn://dl-pause/{}" style="color:{muted};">Pause</a>
                        <a href="cairn://dl-resume/{}" style="color:{accent};font-weight:bold;">Resume</a>
                        <a href="cairn://dl-cancel/{}" style="color:#fdd663;">Cancel</a>
                        <a href="cairn://dl-del/{}" style="color:#f28b82;">Delete</a>
                    </div>
                </div>"#,
                esc_html(&item.filename),
                esc_html(item.status.as_str()),
                item.id,
                item.id,
                item.id,
                item.id
            ));
        }
        if rows.is_empty() {
            rows = format!(
                r#"<div style="padding:18px;background:{card};border:1px solid {border};border-radius:14px;color:{muted};font-size:13px;">Files you download appear here.</div>"#
            );
        }
        format!(
            r#"<!doctype html><html><head><title>Downloads</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:18px;display:flex;flex-direction:column;gap:10px;">{notice}
                <h1 style="color:{fg};margin:0;font-size:22px;">Downloads ({})</h1>{rows}
                <div style="display:flex;flex-direction:row;gap:8px;margin-top:6px;">
                    <a href="cairn://dl-clear-done" style="flex-grow:1;padding:10px 14px;background:{card};border:1px solid {border};color:{muted};border-radius:20px;font-size:12px;">Clear finished</a>
                    <a href="cairn://back" style="flex-grow:1;padding:10px 14px;background:{accent};color:#202124;border-radius:20px;font-size:12px;font-weight:bold;">Done</a>
                </div>
            </div>{dock}</body></html>"#,
            dl.items.len()
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_games_html(
        dark: bool,
        tab_count: usize,
        safe: SafeArea,
        lib: &GameLibrary,
        query: &str,
        category: &str,
        favs_only: bool,
        sort_recent: bool,
        banner: Option<&str>,
    ) -> String {
        let (bg, card, fg, accent) = palette(dark);
        let bar = top_nav_html(dark, tab_count, safe, false, false);
        let dock = thumb_dock_html(dark, tab_count, safe);
        let notice = banner_html(banner);
        let cat_opt = if category.is_empty() {
            None
        } else {
            Some(category)
        };
        let list = lib.query_games(query, cat_opt, favs_only, sort_recent);

        let mut cat_chips = String::new();
        for cat in [
            "All",
            "Racing",
            "Action",
            "Adventure",
            "Arcade",
            "Sim",
            "Custom",
        ] {
            let active =
                (cat == "All" && category.is_empty()) || category.eq_ignore_ascii_case(cat);
            let chip_bg = if active { accent } else { card };
            let chip_fg = if active { "#000000" } else { fg };
            cat_chips.push_str(&format!(
                r#"<a href="cairn://game-cat/{cat}" style="padding:8px 10px;background:{chip_bg};color:{chip_fg};border-radius:8px;">{cat}</a>"#
            ));
        }

        let mut tiles = String::new();
        for g in list {
            let fav_lbl = if g.favorite { "Unfav" } else { "Fav" };
            let compat = if g.desktop_first {
                "Android mobile • unverified"
            } else {
                "mobile: unverified"
            };
            let badge = if g.logo_cache_file.is_some() {
                "Logo"
            } else {
                &g.monogram
            };
            tiles.push_str(&format!(
                r#"<div style="padding:12px;background:{card};border-radius:12px;display:flex;flex-direction:column;gap:6px;">
                    <div style="padding:10px;background:{};color:#ffffff;border-radius:8px;font-weight:bold;">[{}] {}</div>
                    <div style="font-size:11px;color:#94a3b8;">{} • {compat}</div>
                    <a href="cairn://play-game/{}" style="padding:10px;background:{accent};color:#000000;border-radius:8px;font-weight:bold;">Play Now</a>
                    <div style="display:flex;flex-direction:row;gap:8px;">
                        <a href="cairn://fav-game/{}" style="flex-grow:1;color:{fg};padding:4px;">{fav_lbl}</a>
                        <a href="cairn://game-settings/{}" style="flex-grow:1;color:{fg};padding:4px;">Opts</a>
                        <a href="cairn://remove-game/{}" style="color:#f87171;padding:4px;">Del</a>
                    </div>
                </div>"#,
                g.accent_primary,
                esc_html(badge),
                esc_html(&g.title),
                esc_html(&g.category),
                g.id,
                g.id,
                g.id,
                g.id
            ));
        }
        if tiles.is_empty() {
            tiles = format!(
                r#"<div style="padding:14px;background:{card};border-radius:12px;color:#94a3b8;">No matching games. <a href="cairn://clear-game-search" style="color:{accent};font-weight:bold;">Clear filters</a></div>"#
            );
        }
        let undo_html = if let Some(t) = lib.last_removed_title() {
            format!(
                r#"<a href="cairn://undo-remove-game" style="padding:10px;background:#1e293b;color:{accent};border-radius:8px;">Undo remove: {}</a>"#,
                esc_html(t)
            )
        } else {
            String::new()
        };
        let fav_btn = if favs_only { "All Games" } else { "Favs" };
        let sort_btn = if sort_recent {
            "Default Order"
        } else {
            "Recent"
        };
        format!(
            r#"<!doctype html><html><head><title>Web Gaming Hub</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:16px;display:flex;flex-direction:column;gap:10px;">{notice}
                <div style="display:flex;flex-direction:row;gap:8px;">
                    <h1 style="flex-grow:1;color:{accent};margin:0;">Gaming Hub ({})</h1>
                    <a href="cairn://add-game" style="padding:10px 14px;background:{accent};color:#000000;border-radius:8px;font-weight:bold;">+ Add</a>
                </div>
                <div style="display:flex;flex-direction:row;gap:6px;">
                    <a href="cairn://search-games" style="padding:8px 10px;background:{card};color:{fg};border-radius:8px;">Search</a>
                    <a href="cairn://toggle-game-favs" style="padding:8px 10px;background:{card};color:{fg};border-radius:8px;">{fav_btn}</a>
                    <a href="cairn://toggle-game-recent" style="padding:8px 10px;background:{card};color:{fg};border-radius:8px;">{sort_btn}</a>
                    <a href="cairn://restore-default-games" style="padding:8px 10px;background:{card};color:{fg};border-radius:8px;">Defaults</a>
                </div>
                <div style="display:flex;flex-direction:row;gap:6px;">{cat_chips}</div>
                {undo_html}
                <div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:10px;">{tiles}</div>
            </div>{dock}</body></html>"#,
            lib.games.len(),
        )
    }

    fn render_bookmarks_html(
        dark: bool,
        tab_count: usize,
        safe: SafeArea,
        store: &BookmarkStore,
        banner: Option<&str>,
    ) -> String {
        let (bg, card, fg, accent) = palette(dark);
        let bar = top_nav_html(dark, tab_count, safe, false, false);
        let dock = thumb_dock_html(dark, tab_count, safe);
        let notice = banner_html(banner);
        let mut rows = String::new();
        for b in store.list() {
            rows.push_str(&format!(
                r#"<a href="{}" style="padding:12px;background:{card};border-radius:10px;color:{fg};">{} — {}</a>"#,
                esc_html(&b.url),
                esc_html(&b.title),
                esc_html(&b.url)
            ));
        }
        if rows.is_empty() {
            rows = format!(
                r#"<div style="padding:14px;background:{card};border-radius:10px;color:#94a3b8;">No bookmarks saved yet.</div>"#
            );
        }
        format!(
            r#"<!doctype html><html><head><title>Bookmarks</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}{notice}
            <div style="padding:18px;display:flex;flex-direction:column;gap:10px;">
                <h1 style="color:{accent};">Bookmarks ({})</h1>
                <a href="cairn://bookmark-current" style="padding:12px;background:{accent};color:#000000;border-radius:10px;font-weight:bold;">+ Bookmark Current Page</a>
                {rows}
                <a href="cairn://back" style="padding:12px;background:{card};color:{fg};border-radius:10px;">Back</a>
            </div>{dock}</body></html>"#,
            store.list().len()
        )
    }

    fn render_remove_game_confirm_html(
        dark: bool,
        tab_count: usize,
        safe: SafeArea,
        lib: &GameLibrary,
        gid: u64,
    ) -> String {
        let (bg, card, fg, accent) = palette(dark);
        let bar = top_nav_html(dark, tab_count, safe, false, false);
        let Some(conf) = lib.removal_confirmation(gid) else {
            return render_games_html(
                dark,
                tab_count,
                safe,
                lib,
                "",
                "",
                false,
                false,
                Some("Game not found"),
            );
        };
        format!(
            r#"<!doctype html><html><head><title>Remove Game</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:22px;display:flex;flex-direction:column;gap:12px;">
                <h1 style="color:#f87171;">Remove Game?</h1>
                <div style="padding:14px;background:{card};border-radius:12px;">
                    <p>{}</p>
                    <p style="font-size:12px;color:#94a3b8;">{}</p>
                </div>
                <div style="display:flex;flex-direction:row;gap:12px;">
                    <a href="cairn://confirm-remove-game/{}" style="padding:12px 16px;background:#ef4444;color:#ffffff;border-radius:10px;">Confirm Remove</a>
                    <a href="cairn://games" style="padding:12px 16px;background:{card};color:{accent};border-radius:10px;">Cancel</a>
                </div>
            </div></body></html>"#,
            esc_html(&conf.message),
            esc_html(&conf.url),
            conf.id
        )
    }

    fn render_game_preview_html(
        dark: bool,
        tab_count: usize,
        safe: SafeArea,
        preview: Option<&GamePreview>,
    ) -> String {
        let (bg, card, fg, accent) = palette(dark);
        let bar = top_nav_html(dark, tab_count, safe, false, false);
        let Some(p) = preview else {
            return format!(
                r#"<!doctype html><html><head><title>Preview</title>
                <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
                </head>
                <body style="margin:0;background:{bg};color:{fg};">{bar}
                <div style="padding:24px;"><p>No preview pending.</p>
                <a href="cairn://games" style="color:{accent};">Back to Games</a></div></body></html>"#
            );
        };
        let dup_note = if p.is_duplicate {
            "<p style=\"color:#fbbf24;\">This URL already exists in your library.</p>"
        } else {
            ""
        };
        let logo_note = p.logo_url.as_deref().unwrap_or("none (monogram fallback)");
        format!(
            r#"<!doctype html><html><head><title>Game Preview</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:22px;display:flex;flex-direction:column;gap:10px;">
                <h1 style="color:{accent};">Preview Before Adding</h1>
                <div style="padding:14px;background:{card};border-radius:12px;">
                    <p style="font-weight:bold;">{}</p>
                    <p>{}</p>
                    <p style="font-size:12px;color:#94a3b8;">URL: {}</p>
                    <p style="font-size:12px;color:#94a3b8;">Logo: {}</p>
                    {dup_note}
                </div>
                <div style="display:flex;flex-direction:row;gap:10px;">
                    <a href="cairn://confirm-add-game" style="padding:12px 16px;background:{accent};color:#000000;border-radius:10px;font-weight:bold;">Confirm Add</a>
                    <a href="cairn://games" style="padding:12px 16px;background:{card};color:{fg};border-radius:10px;">Cancel</a>
                </div>
            </div></body></html>"#,
            esc_html(&p.title),
            esc_html(&p.description),
            esc_html(&p.canonical_url),
            esc_html(logo_note)
        )
    }

    fn render_game_settings_html(
        dark: bool,
        tab_count: usize,
        safe: SafeArea,
        lib: &GameLibrary,
        gid: u64,
    ) -> String {
        let (bg, card, fg, accent) = palette(dark);
        let bar = top_nav_html(dark, tab_count, safe, false, false);
        let Some(g) = lib.games.iter().find(|g| g.id == gid) else {
            return render_games_html(
                dark,
                tab_count,
                safe,
                lib,
                "",
                "",
                false,
                false,
                Some("Game not found"),
            );
        };
        let ab_state = if g.allow_adblock_exception {
            "Exception ENABLED (user override)"
        } else {
            "Protected (default)"
        };
        let logo_status = g
            .logo_cache_file
            .as_deref()
            .or(g.custom_logo_override.as_deref())
            .or(g.logo_url.as_deref())
            .unwrap_or("monogram fallback");
        format!(
            r#"<!doctype html><html><head><title>Game Settings</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:20px;display:flex;flex-direction:column;gap:10px;">
                <h1 style="color:{accent};">{}</h1>
                <div style="padding:14px;background:{card};border-radius:12px;">
                    <p>URL: {}</p>
                    <p>Profile: {}</p>
                    <p>AdBlock: {ab_state}</p>
                    <p>Logo: {}</p>
                    <p>Mobile compat: {}</p>
                </div>
                <a href="cairn://play-game/{}" style="padding:12px;background:{accent};color:#000000;border-radius:10px;font-weight:bold;">Launch Game</a>
                <a href="cairn://fetch-game-logo/{}" style="padding:12px;background:{card};color:{fg};border-radius:10px;">Fetch / Cache Official Logo</a>
                <a href="cairn://set-game-logo/{}" style="padding:12px;background:{card};color:{fg};border-radius:10px;">Set Manual Logo URL</a>
                <a href="cairn://cycle-game-perf/{}" style="padding:12px;background:{card};color:{fg};border-radius:10px;">Cycle Perf Profile</a>
                <a href="cairn://toggle-game-adblock/{}" style="padding:12px;background:{card};color:{fg};border-radius:10px;">Toggle Per-Game AdBlock Exception</a>
                <a href="cairn://remove-game/{}" style="padding:12px;background:{card};color:#f87171;border-radius:10px;">Remove Game</a>
                <a href="cairn://games" style="padding:12px;background:{card};color:{accent};border-radius:10px;">Back to Games</a>
            </div></body></html>"#,
            esc_html(&g.title),
            esc_html(&g.url),
            g.perf_profile.as_str(),
            esc_html(logo_status),
            esc_html(&g.mobile_compat),
            g.id,
            g.id,
            g.id,
            g.id,
            g.id,
            g.id
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_shield_html(
        dark: bool,
        tab_count: usize,
        safe: SafeArea,
        host: &str,
        stats_json: &str,
        enabled: bool,
        source_count: usize,
        banner: Option<&str>,
    ) -> String {
        let (bg, card, fg, accent) = palette(dark);
        let bar = top_nav_html(dark, tab_count, safe, false, false);
        let dock = thumb_dock_html(dark, tab_count, safe);
        let notice = banner_html(banner);
        let toggle_lbl = if enabled {
            "Disable Shield Globally"
        } else {
            "Enable Shield Globally"
        };
        format!(
            r#"<!doctype html><html><head><title>Cairn Shield</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:18px;display:flex;flex-direction:column;gap:10px;">{notice}
                <h1 style="color:{accent};">Ad &amp; Tracker Shield</h1>
                <p>Site: {} | Active lists: {source_count}</p>
                <a href="cairn://shield-allow-temp" style="padding:12px;background:{card};color:{fg};border-radius:10px;">Allow Temp (this session)</a>
                <a href="cairn://shield-allow-perm" style="padding:12px;background:{card};color:{fg};border-radius:10px;">Allow Permanently</a>
                <a href="cairn://shield-restore" style="padding:12px;background:{card};color:{accent};border-radius:10px;">Restore Default Protection</a>
                <a href="cairn://adblock-toggle" style="padding:12px;background:{card};color:#f87171;border-radius:10px;">{toggle_lbl}</a>
                <pre style="padding:10px;background:{card};border-radius:10px;font-size:11px;">{}</pre>
            </div>{dock}</body></html>"#,
            esc_html(host),
            esc_html(stats_json)
        )
    }

    fn render_compat_html(dark: bool, tab_count: usize, safe: SafeArea) -> String {
        let (bg, card, fg, accent) = palette(dark);
        let bar = top_nav_html(dark, tab_count, safe, false, false);
        let dock = thumb_dock_html(dark, tab_count, safe);
        let mut rows = String::new();
        for (k, v) in cairn_compat::capability_matrix() {
            rows.push_str(&format!(
                r#"<div style="padding:8px 10px;background:{card};border-radius:8px;">{k}: {v}</div>"#
            ));
        }
        format!(
            r#"<!doctype html><html><head><title>Diagnostics</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:18px;display:flex;flex-direction:column;gap:8px;">
                <h1 style="color:{accent};">CairnEngine Diagnostics</h1>
                <p>UA: {}</p>{rows}
            </div>{dock}</body></html>"#,
            esc_html(&cairn_compat::user_agent(true))
        )
    }

    fn render_search_html(
        dark: bool,
        tab_count: usize,
        safe: SafeArea,
        query: &str,
        resp: Option<&SearchResponse>,
        loading: bool,
        banner: Option<&str>,
    ) -> String {
        let (bg, card, fg, accent, border, muted) = chrome_colors(dark, false);
        let accent_fg = if dark { "#202124" } else { "#ffffff" };
        let bar = chrome_top_bar_html(
            dark,
            false,
            tab_count,
            safe,
            "cairn://search",
            loading,
            false,
            false,
        );
        let dock = thumb_dock_html(dark, tab_count, safe);
        let notice = banner_html(banner);
        let instant_owned = if resp.is_some() {
            None
        } else {
            compute_instant_answer(query)
        };
        let instant_html = resp
            .and_then(|r| r.instant_answer.as_ref())
            .or(instant_owned.as_ref())
            .map(|a| {
                format!(
                    r#"<div style="padding:14px 16px;background:{card};border:1px solid {accent};border-radius:16px;">
                        <div style="font-size:11px;color:{accent};font-weight:bold;">{}</div>
                        <div style="font-size:18px;color:{fg};font-weight:bold;">{} = {}</div>
                    </div>"#,
                    esc_html(a.kind),
                    esc_html(&a.expression),
                    esc_html(&a.result)
                )
            })
            .unwrap_or_default();

        let status_text = if loading {
            "Fusing DDG, Bing, Google News & Brave via RRF...".to_string()
        } else if let Some(r) = resp {
            format!(
                "{} result(s) • Cairn Search v0.8 (RRF + Dory learned)",
                r.hits.len()
            )
        } else {
            "Preparing Cairn Search...".to_string()
        };

        let mut spell_html = String::new();
        if let Some(r) = resp
            && !r.spell_suggestions.is_empty()
        {
            let mut chips = String::new();
            for (_, sugg) in r.spell_suggestions.iter().take(4) {
                chips.push_str(&format!(
                    r#"<a href="cairn://search?q={}" style="padding:6px 12px;background:{card};border:1px solid {border};color:{accent};border-radius:18px;font-size:12px;">{}</a>"#,
                    encode_query(sugg),
                    esc_html(sugg)
                ));
            }
            spell_html = format!(
                r#"<div style="display:flex;flex-direction:row;flex-wrap:wrap;align-items:center;gap:6px;">
                    <span style="font-size:12px;color:{muted};">Did you mean:</span>{chips}
                </div>"#
            );
        }

        let mut results_html = String::new();
        if let Some(r) = resp {
            let qid = r.query_id;
            for hit in &r.hits {
                let host = extract_host(&hit.url);
                let monogram = host
                    .chars()
                    .find(|c| c.is_ascii_alphanumeric())
                    .map(|c| c.to_ascii_uppercase())
                    .unwrap_or('C');
                let badge = if hit.is_live {
                    if hit.source.is_empty() {
                        "Live".to_string()
                    } else {
                        hit.source.to_ascii_uppercase()
                    }
                } else if hit.learned {
                    "LEARNED".to_string()
                } else {
                    "INDEXED".to_string()
                };
                let snippet = if hit.snippet.is_empty() {
                    String::new()
                } else {
                    format!(
                        r#"<div style="font-size:12px;color:{fg};line-height:1.45;">{}</div>"#,
                        esc_html(&hit.snippet)
                    )
                };
                results_html.push_str(&format!(
                    r#"<a href="cairn://search-open/{qid}/{}" style="display:flex;flex-direction:column;gap:5px;padding:12px 14px;background:{card};border:1px solid {border};border-radius:16px;color:{fg};">
                        <div style="display:flex;flex-direction:row;align-items:center;gap:8px;">
                            <div style="padding:3px 7px;background:{bg};border:1px solid {border};border-radius:12px;font-size:10px;font-weight:bold;color:{accent};">{monogram}</div>
                            <div style="flex-grow:1;font-size:11px;color:{muted};">{}</div>
                            <div style="font-size:10px;color:{accent};font-weight:bold;">{}</div>
                        </div>
                        <div style="font-size:15px;color:{accent};font-weight:bold;">{}</div>
                        {snippet}
                    </a>"#,
                    hit.doc_id,
                    esc_html(&host),
                    esc_html(&badge),
                    esc_html(&hit.title),
                ));
            }
        }
        if results_html.is_empty() {
            if loading {
                results_html = format!(
                    r#"<div style="padding:18px;background:{card};border:1px solid {border};border-radius:16px;color:{muted};font-size:13px;">Gathering ranked results from DuckDuckGo, Google, Brave, Bing &amp; Wiki...</div>"#
                );
            } else {
                results_html = format!(
                    r#"<div style="padding:18px;background:{card};border:1px solid {border};border-radius:16px;display:flex;flex-direction:column;gap:10px;">
                        <div style="color:{fg};font-weight:bold;">No live Cairn Search results yet</div>
                        <div style="font-size:12px;color:{muted};">Check internet connectivity and tap Retry.</div>
                        <a href="cairn://search-retry" style="padding:10px 14px;background:{accent};color:{accent_fg};border-radius:20px;font-weight:bold;">Retry Search</a>
                    </div>"#
                );
            }
        }

        let mut related_html = String::new();
        if let Some(r) = resp
            && !r.related_queries.is_empty()
        {
            let mut chips = String::new();
            for rq in r.related_queries.iter().take(6) {
                chips.push_str(&format!(
                    r#"<a href="cairn://search?q={}" style="padding:8px 12px;background:{card};border:1px solid {border};color:{fg};border-radius:18px;font-size:12px;">{}</a>"#,
                    encode_query(rq),
                    esc_html(rq)
                ));
            }
            related_html = format!(
                r#"<div style="font-size:12px;color:{muted};margin-top:4px;">People also searched for</div>
                <div style="display:flex;flex-direction:row;flex-wrap:wrap;gap:6px;">{chips}</div>"#
            );
        }

        format!(
            r#"<!doctype html><html><head><title>Cairn Search: {}</title>
            <style>html,body{{margin:0;padding:0;background:{bg};color:{fg};}}a{{text-decoration:none;}}</style>
            </head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:14px;display:flex;flex-direction:column;gap:10px;">{notice}
                <div style="display:flex;flex-direction:row;align-items:center;gap:8px;">
                    <a href="cairn://omnibox" style="flex-grow:1;padding:12px 16px;background:{card};border:1px solid {accent};border-radius:26px;color:{fg};font-size:14px;">{}</a>
                    <a href="cairn://search-retry" style="padding:10px 14px;background:{card};border:1px solid {border};color:{accent};border-radius:20px;font-size:12px;font-weight:bold;">Retry</a>
                </div>
                <div style="font-size:11px;color:{muted};">{status_text}</div>
                {instant_html}
                {spell_html}
                <div style="display:flex;flex-direction:column;gap:8px;">{results_html}</div>
                {related_html}
            </div>{dock}</body></html>"#,
            esc_html(query),
            esc_html(query),
        )
    }

    fn keycode_to_char(code: Keycode) -> Option<char> {
        Some(match code {
            Keycode::A => 'a',
            Keycode::B => 'b',
            Keycode::C => 'c',
            Keycode::D => 'd',
            Keycode::E => 'e',
            Keycode::F => 'f',
            Keycode::G => 'g',
            Keycode::H => 'h',
            Keycode::I => 'i',
            Keycode::J => 'j',
            Keycode::K => 'k',
            Keycode::L => 'l',
            Keycode::M => 'm',
            Keycode::N => 'n',
            Keycode::O => 'o',
            Keycode::P => 'p',
            Keycode::Q => 'q',
            Keycode::R => 'r',
            Keycode::S => 's',
            Keycode::T => 't',
            Keycode::U => 'u',
            Keycode::V => 'v',
            Keycode::W => 'w',
            Keycode::X => 'x',
            Keycode::Y => 'y',
            Keycode::Z => 'z',
            Keycode::Keycode0 => '0',
            Keycode::Keycode1 => '1',
            Keycode::Keycode2 => '2',
            Keycode::Keycode3 => '3',
            Keycode::Keycode4 => '4',
            Keycode::Keycode5 => '5',
            Keycode::Keycode6 => '6',
            Keycode::Keycode7 => '7',
            Keycode::Keycode8 => '8',
            Keycode::Keycode9 => '9',
            Keycode::Space => ' ',
            Keycode::Period => '.',
            Keycode::Slash => '/',
            Keycode::Minus => '-',
            Keycode::Semicolon => ':',
            Keycode::Equals => '=',
            _ => return None,
        })
    }

    #[unsafe(no_mangle)]
    pub fn android_main(app: AndroidApp) {
        std::panic::set_hook(Box::new(|info| {
            eprintln!("[cairn-panic] {info}");
        }));
        eprintln!("[cairn-boot] android_main entered");
        let data_dir = app.internal_data_path();
        let mut browser = Box::new(NativeBrowserApp::new(data_dir));
        let mut logged_first_draw = false;
        let mut running = true;

        while running {
            app.poll_events(Some(Duration::from_millis(8)), |event| match event {
                PollEvent::Main(MainEvent::InitWindow { .. }) => {
                    browser.window = app.native_window();
                    if let Some(ref win) = browser.window {
                        let ww = win.width().max(0) as u32;
                        let hh = win.height().max(0) as u32;
                        let req = win.set_buffers_geometry(
                            0,
                            0,
                            Some(HardwareBufferFormat::R8G8B8A8_UNORM),
                        );
                        eprintln!(
                            "[cairn-boot] InitWindow w={ww} h={hh} fmt={:?} set_rgba={:?}",
                            win.format(),
                            req
                        );
                        if ww > 0 && hh > 0 {
                            browser.update_safe_area(&app, ww, hh);
                        }
                    }
                    browser.dirty = true;
                }
                PollEvent::Main(MainEvent::TerminateWindow { .. }) => {
                    browser.window = None;
                }
                PollEvent::Main(MainEvent::WindowResized { .. })
                | PollEvent::Main(MainEvent::ConfigChanged { .. })
                | PollEvent::Main(MainEvent::RedrawNeeded { .. }) => {
                    if let Some((ww, hh)) = browser.window.as_ref().and_then(|win| {
                        let ww = win.width();
                        let hh = win.height();
                        (ww > 0 && hh > 0).then_some((ww as u32, hh as u32))
                    }) {
                        browser.update_safe_area(&app, ww, hh);
                    }
                    browser.dirty = true;
                }
                PollEvent::Main(MainEvent::LowMemory) | PollEvent::Main(MainEvent::Pause) => {
                    browser.suspend_background_tabs();
                    browser.save_adblock_if_dirty();
                    browser.save_prefs();
                }
                PollEvent::Main(MainEvent::Resume { .. }) => {
                    browser.active_tab().engine.resume();
                    browser.dirty = true;
                }
                PollEvent::Main(MainEvent::Destroy) => {
                    browser.save_adblock_if_dirty();
                    browser.save_prefs();
                    running = false;
                }
                _ => {}
            });

            if let Ok(mut iter) = app.input_events_iter() {
                while iter.next(|ev| match ev {
                    InputEvent::MotionEvent(me) => {
                        let pcount = me.pointer_count();
                        if pcount > 1 {
                            browser.multi_touch_seen = true;
                        }
                        if let Some(p) = me.pointers().next() {
                            match me.action() {
                                MotionAction::Down => {
                                    browser.last_touch_y = Some(p.y());
                                    browser.drag_accum = 0.0;
                                    browser.multi_touch_seen = pcount > 1;
                                }
                                MotionAction::Move => {
                                    if pcount == 1
                                        && let Some(py) = browser.last_touch_y
                                    {
                                        let dy = py - p.y();
                                        browser.drag_accum += dy.abs();
                                        browser.active_tab().engine.scroll_by(dy / 2.0);
                                        if browser.prefs.auto_hide_toolbar
                                            && !browser.fullscreen
                                            && !browser.game_mode_open
                                            && browser.is_active_external()
                                        {
                                            browser.scroll_hide_accum = (browser.scroll_hide_accum
                                                + dy)
                                                .clamp(-120.0, 120.0);
                                            if browser.scroll_hide_accum > 64.0
                                                && !browser.toolbar_collapsed
                                            {
                                                browser.toolbar_collapsed = true;
                                                browser.hud_dirty = true;
                                            } else if browser.scroll_hide_accum < -24.0
                                                && browser.toolbar_collapsed
                                            {
                                                browser.toolbar_collapsed = false;
                                                browser.hud_dirty = true;
                                            }
                                        }
                                        browser.dirty = true;
                                    }
                                    browser.last_touch_y = Some(p.y());
                                }
                                MotionAction::Up => {
                                    if !browser.multi_touch_seen && browser.drag_accum < 18.0 {
                                        browser.handle_tap(p.x(), p.y(), &app);
                                    }
                                    browser.last_touch_y = None;
                                    browser.multi_touch_seen = false;
                                }
                                _ => {}
                            }
                        }
                        InputStatus::Handled
                    }
                    InputEvent::KeyEvent(ke)
                        if ke.action() == KeyAction::Down || ke.action() == KeyAction::Up =>
                    {
                        let is_down = ke.action() == KeyAction::Down;
                        let code = ke.key_code();
                        if !is_down {
                            if browser.game_mode_open && browser.input_mode == InputMode::None {
                                let mapped = match code {
                                    Keycode::DpadUp => Some(("ArrowUp", "ArrowUp")),
                                    Keycode::DpadDown => Some(("ArrowDown", "ArrowDown")),
                                    Keycode::DpadLeft => Some(("ArrowLeft", "ArrowLeft")),
                                    Keycode::DpadRight => Some(("ArrowRight", "ArrowRight")),
                                    Keycode::Space => Some((" ", "Space")),
                                    Keycode::Enter => Some(("Enter", "Enter")),
                                    _ => None,
                                };
                                if let Some((k, c)) = mapped {
                                    browser.active_tab().engine.send_key(k, c, false);
                                    browser.dirty = true;
                                } else if let Some(ch) = keycode_to_char(code) {
                                    let s = ch.to_string();
                                    browser.active_tab().engine.send_key(&s, &s, false);
                                    browser.dirty = true;
                                }
                            }
                            return InputStatus::Handled;
                        }
                        match code {
                            Keycode::Back => {
                                if browser.perform_back(true) {
                                    running = false;
                                }
                            }
                            Keycode::Home => {
                                browser.navigate_active(HOME_URL, false);
                            }
                            Keycode::Enter if browser.input_mode != InputMode::None => {
                                browser.submit_input();
                            }
                            Keycode::Del if browser.input_mode != InputMode::None => {
                                browser.omnibox_buf.pop();
                                if browser.is_active_external() {
                                    browser.hud_dirty = true;
                                    browser.dirty = true;
                                } else {
                                    let cur = browser.last_internal_page.clone();
                                    browser.render_internal_page(&cur);
                                }
                            }
                            other if browser.input_mode != InputMode::None => {
                                if let Some(ch) = keycode_to_char(other) {
                                    browser.omnibox_buf.push(ch);
                                    if browser.is_active_external() {
                                        browser.hud_dirty = true;
                                        browser.dirty = true;
                                    } else {
                                        let cur = browser.last_internal_page.clone();
                                        browser.render_internal_page(&cur);
                                    }
                                }
                            }
                            other if browser.game_mode_open => {
                                let mapped = match other {
                                    Keycode::DpadUp => Some(("ArrowUp", "ArrowUp")),
                                    Keycode::DpadDown => Some(("ArrowDown", "ArrowDown")),
                                    Keycode::DpadLeft => Some(("ArrowLeft", "ArrowLeft")),
                                    Keycode::DpadRight => Some(("ArrowRight", "ArrowRight")),
                                    Keycode::Space => Some((" ", "Space")),
                                    Keycode::Enter => Some(("Enter", "Enter")),
                                    _ => None,
                                };
                                if let Some((k, c)) = mapped {
                                    browser.active_tab().engine.send_key(k, c, true);
                                    browser.dirty = true;
                                } else if let Some(ch) = keycode_to_char(other) {
                                    let s = ch.to_string();
                                    browser.active_tab().engine.send_key(&s, &s, true);
                                    browser.dirty = true;
                                }
                            }
                            _ => {}
                        }
                        InputStatus::Handled
                    }
                    _ => InputStatus::Unhandled,
                }) {}
            }

            browser.poll_bg_jobs();
            if browser.dirty && browser.last_frame.elapsed() >= Duration::from_millis(8) {
                if !logged_first_draw {
                    eprintln!("[cairn-boot] first draw_frame start");
                }
                browser.draw_frame();
                if !logged_first_draw && !browser.dirty {
                    eprintln!("[cairn-boot] first draw_frame ok");
                    logged_first_draw = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod blitter_tests {
    use super::rgba_to_rgb565_row;

    #[test]
    fn converts_rgba_to_rgb565_without_overflow() {
        let rgba = [
            255, 0, 0, 255, // pure red -> 0xF800
            0, 255, 0, 255, // pure green -> 0x07E0
            0, 0, 255, 255, // pure blue -> 0x001F
            255, 255, 255, 255, // white -> 0xFFFF
        ];
        let mut out = [0u8; 8];
        rgba_to_rgb565_row(&rgba, &mut out, 4);
        assert_eq!(u16::from_le_bytes([out[0], out[1]]), 0xF800);
        assert_eq!(u16::from_le_bytes([out[2], out[3]]), 0x07E0);
        assert_eq!(u16::from_le_bytes([out[4], out[5]]), 0x001F);
        assert_eq!(u16::from_le_bytes([out[6], out[7]]), 0xFFFF);

        // Short destination buffer must not panic or overflow.
        let mut short = [0u8; 2];
        rgba_to_rgb565_row(&rgba, &mut short, 4);
        assert_eq!(u16::from_le_bytes(short), 0xF800);
    }
}
