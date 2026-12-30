//! Pure-Rust Android ARM64 `NativeActivity` entry point for Cairn Browser v0.10.0.
//!
//! Zero Java, zero Kotlin, zero JNI, zero Android WebView / Chromium / Blink / Servo.
//! Reuses the exact same `src/adblock.rs`, `src/games.rs`, and `src/state.rs` modules
//! as the desktop crate and renders Cairn Home, Cairn Search v0.7.0, tabs, shields,
//! Game Mode (9 configured games + add/preview/remove/undo/restore/settings/perf overlay),
//! and live web pages directly through `cairn_engine::CairnPageEngine` into Android's
//! `ANativeWindow` pixel buffer.

#![cfg_attr(not(target_os = "android"), forbid(unsafe_code))]

use cairn_compat::{BROWSER_VERSION, ENGINE_NAME, user_agent};
use cairn_gfx::vulkan_backend_status;

/// Describe the Android native backend configuration cleanly on both host and ARM64 targets.
pub fn android_backend_info() -> String {
    format!(
        "native_activity=android-activity-0.6.2;has_code=false;jni=none;webview=none;engine={ENGINE_NAME}/{BROWSER_VERSION};gfx={};ua={}",
        vulkan_backend_status(),
        user_agent(true),
    )
}

#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../../src/adblock.rs"]
mod adblock;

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
    use std::time::{Duration, Instant};

    use android_activity::input::{InputEvent, KeyAction, Keycode, MotionAction};
    use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
    use cairn_compat::{BROWSER_VERSION, ENGINE_NAME};
    use cairn_engine::{CairnPageEngine, extract_host};
    use cairn_gfx::vulkan_backend_status;
    use cairn_search::instant::compute_instant_answer;
    use ndk::native_window::NativeWindow;

    use std::sync::mpsc::{self, Receiver, Sender};
    use super::adblock::{AdBlockEngine, FILTER_SOURCES, ResourceType, is_internal_host};
    use super::games::{GameLibrary, GamePreview, PerfMonitor, PerfProfile, normalize_safe_game_url};
    use super::state::{HOME_URL, apply_navigation_safety, classify_omnibox, OmniboxAction};

    const MAX_TABS: usize = 12;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum InputMode {
        None,
        Omnibox,
        AddGameUrl,
        SearchGames,
        SetGameLogo(u64),
    }

    enum BgJobResult {
        GamePreviewReady(Result<GamePreview, String>),
        LogoCached { id: u64, result: Result<String, String> },
    }

    struct TabEntry {
        id: u64,
        url: String,
        title: String,
        history: Vec<String>,
        history_idx: usize,
        is_private: bool,
        is_game: bool,
        game_id: Option<u64>,
        saved_search_query: Option<String>,
        nav_seq: u64,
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
                is_private,
                is_game: false,
                game_id: None,
                saved_search_query: None,
                nav_seq: 1,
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

        /// Explicit Home action strictly separate from Back: resets ONLY this tab's history.
        fn go_home(&mut self) {
            self.url = HOME_URL.to_string();
            self.title = "Cairn Home".to_string();
            self.history.clear();
            self.history.push(HOME_URL.to_string());
            self.history_idx = 0;
            self.is_game = false;
            self.game_id = None;
            self.saved_search_query = None;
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
        overlay_open: bool,
        game_search_query: String,
        game_favs_only: bool,
        pending_preview: Option<GamePreview>,
        bg_tx: Sender<BgJobResult>,
        bg_rx: Receiver<BgJobResult>,
        status_banner: Option<String>,
        adblock: AdBlockEngine,
        games: GameLibrary,
        perf: PerfMonitor,
        data_dir: Option<PathBuf>,
        omnibox_buf: String,
        input_mode: InputMode,
        window: Option<NativeWindow>,
        width: u32,
        height: u32,
        dirty: bool,
        last_touch_y: Option<f32>,
        multi_touch_seen: bool,
        drag_accum: f32,
        last_frame: Instant,
    }

    impl NativeBrowserApp {
        fn new(data_dir: Option<PathBuf>) -> Self {
            let mut adblock = AdBlockEngine::new();
            let mut games = GameLibrary::with_defaults();
            if let Some(dir) = &data_dir {
                let _ = std::fs::create_dir_all(dir);
                let ab_path = dir.join("adblock_cache.txt");
                if ab_path.exists() {
                    let _ = adblock.load_cache(&ab_path);
                }
                games = GameLibrary::load(&dir.join("games.json"));
            }
            let (bg_tx, bg_rx) = mpsc::channel();
            let perf = PerfMonitor::new(
                16.67,
                format!("unavailable ({})", vulkan_backend_status()),
            );
            let mut app = Self {
                tabs: vec![TabEntry::new(1, HOME_URL, "Cairn Home", false)],
                next_tab_id: 2,
                active: 0,
                dark_mode: true,
                fullscreen: false,
                game_mode_open: false,
                overlay_open: false,
                game_search_query: String::new(),
                game_favs_only: false,
                pending_preview: None,
                bg_tx,
                bg_rx,
                status_banner: None,
                adblock,
                games,
                perf,
                data_dir,
                omnibox_buf: String::new(),
                input_mode: InputMode::None,
                window: None,
                width: 1080,
                height: 2200,
                dirty: true,
                last_touch_y: None,
                multi_touch_seen: false,
                drag_accum: 0.0,
                last_frame: Instant::now(),
            };
            app.navigate_active(HOME_URL, false);
            app
        }

        fn active_idx(&self) -> usize {
            self.active.min(self.tabs.len().saturating_sub(1))
        }

        fn active_tab(&mut self) -> &mut TabEntry {
            let idx = self.active_idx();
            &mut self.tabs[idx]
        }

        fn games_path(&self) -> PathBuf {
            self.data_dir
                .clone()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("games.json")
        }

        fn logos_dir(&self) -> Option<PathBuf> {
            self.data_dir.as_ref().map(|d| d.join("logos"))
        }

        fn save_adblock_if_dirty(&mut self) {
            if let Some(dir) = &self.data_dir
                && let Some(payload) = self.adblock.take_dirty_cache_payload()
            {
                let _ = AdBlockEngine::write_cache_atomic(&dir.join("adblock_cache.txt"), &payload);
            }
        }

        fn game_exception_host(&self, tab_idx: usize) -> Option<String> {
            let t = self.tabs.get(tab_idx)?;
            let gid = t.game_id?;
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
                self.dirty = true;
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
                let cur = self.tabs[self.active_idx()].url.clone();
                self.navigate_active(&cur, false);
                return false;
            }
            if self.game_mode_open {
                self.game_mode_open = false;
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
                    let s_url = format!("cairn://search?q={}", q.replace(' ', "+"));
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
            self.navigate_active(url, false);
        }

        fn navigate_active(&mut self, target: &str, push_history: bool) {
            let t0 = Instant::now();
            match target {
                "cairn://home" => {
                    self.fullscreen = false;
                    self.game_mode_open = false;
                    self.overlay_open = false;
                    self.status_banner = None;
                    self.active_tab().go_home();
                    self.render_internal_page(HOME_URL);
                    self.perf.record_load_ms(t0.elapsed().as_secs_f64() * 1000.0);
                    return;
                }
                "cairn://back" => {
                    let _ = self.perform_back(false);
                    return;
                }
                "cairn://toggle-theme" => {
                    self.dark_mode = !self.dark_mode;
                    let cur = self.tabs[self.active_idx()].url.clone();
                    self.navigate_active(&cur, false);
                    return;
                }
                "cairn://toggle-fullscreen" => {
                    self.fullscreen = !self.fullscreen;
                    let cur = self.tabs[self.active_idx()].url.clone();
                    self.navigate_active(&cur, false);
                    return;
                }
                "cairn://toggle-perf" => {
                    self.perf.enabled = !self.perf.enabled;
                    let cur = self.tabs[self.active_idx()].url.clone();
                    self.navigate_active(&cur, false);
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
                        self.adblock.clear_tab_stats(id);
                    }
                    self.tabs.retain(|t| !t.is_private);
                    if self.tabs.is_empty() {
                        let id = self.next_tab_id;
                        self.next_tab_id = self.next_tab_id.saturating_add(1);
                        self.tabs.push(TabEntry::new(id, HOME_URL, "Cairn Home", false));
                    }
                    self.active = self.active.min(self.tabs.len() - 1);
                    self.overlay_open = false;
                    let cur = self.tabs[self.active_idx()].url.clone();
                    self.navigate_active(&cur, false);
                    return;
                }
                "cairn://adblock-toggle" => {
                    self.adblock.set_enabled(!self.adblock.enabled);
                    self.save_adblock_if_dirty();
                    self.render_internal_page("cairn://shield");
                    return;
                }
                "cairn://shield-allow-temp" => {
                    let h = extract_host(&self.tabs[self.active_idx()].url);
                    if self.adblock.allow_site_temp(&h) {
                        self.status_banner = Some(format!("Temporarily allowed {h}"));
                    }
                    self.render_internal_page("cairn://shield");
                    return;
                }
                "cairn://shield-allow-perm" => {
                    let h = extract_host(&self.tabs[self.active_idx()].url);
                    if self.adblock.allow_site_perm(&h) {
                        self.save_adblock_if_dirty();
                        self.status_banner = Some(format!("Allowlisted {h}"));
                    }
                    self.render_internal_page("cairn://shield");
                    return;
                }
                "cairn://shield-restore" => {
                    let h = extract_host(&self.tabs[self.active_idx()].url);
                    let _ = self.adblock.restore_site(&h);
                    self.save_adblock_if_dirty();
                    self.status_banner = Some(format!("Restored protection for {h}"));
                    self.render_internal_page("cairn://shield");
                    return;
                }
                "cairn://undo-remove-game" => {
                    if let Some(restored) = self.games.undo_last_remove() {
                        let _ = self.games.save(&self.games_path());
                        self.status_banner = Some(format!("Restored '{}'", restored.title));
                    }
                    self.render_internal_page("cairn://games");
                    return;
                }
                "cairn://restore-default-games" => {
                    let n = self.games.restore_defaults();
                    let _ = self.games.save(&self.games_path());
                    self.status_banner = Some(format!("Restored {n} default game(s)"));
                    self.render_internal_page("cairn://games");
                    return;
                }
                "cairn://toggle-game-favs" => {
                    self.game_favs_only = !self.game_favs_only;
                    self.render_internal_page("cairn://games");
                    return;
                }
                "cairn://clear-game-search" => {
                    self.game_search_query.clear();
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
                                if let Some(slot) = self.games.games.iter_mut().find(|g| g.id == entry.id)
                                    && slot.logo_url.is_none()
                                {
                                    slot.logo_url = prev.logo_url.clone();
                                }
                                let _ = self.games.save(&self.games_path());
                                self.status_banner = Some(format!("Added '{}' (caching logo...)", entry.title));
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
                "cairn://game-preview" => {
                    self.render_internal_page("cairn://game-preview");
                    return;
                }
                _ => {}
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
                self.dirty = true;
                return;
            }
            if let Some(idx_s) = target.strip_prefix("cairn://close-tab/")
                && let Ok(idx) = idx_s.parse::<usize>()
                && idx < self.tabs.len()
            {
                let tab_id = self.tabs[idx].id;
                self.adblock.clear_tab_stats(tab_id);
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
                let _ = self.games.save(&self.games_path());
                self.game_mode_open = true;
                self.overlay_open = false;
                self.fullscreen = true;
                let t = self.active_tab();
                t.is_game = true;
                t.game_id = Some(gid);
                self.navigate_active(&entry.url, true);
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://fav-game/")
                && let Ok(gid) = id_s.parse::<u64>()
            {
                let _ = self.games.toggle_favorite(gid);
                let _ = self.games.save(&self.games_path());
                self.render_internal_page("cairn://games");
                return;
            }
            if let Some(id_s) = target.strip_prefix("cairn://confirm-remove-game/")
                && let Ok(gid) = id_s.parse::<u64>()
            {
                let save_p = self.games_path();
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
                    Err(e) => {
                        self.status_banner = Some(format!("Remove failed: {e}"));
                    }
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
                    let _ = self.games.save(&self.games_path());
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
                    let _ = self.games.save(&self.games_path());
                }
                self.render_internal_page(&format!("cairn://game-settings/{gid}"));
                return;
            }

            if target.starts_with("cairn://") {
                if matches!(target, "cairn://tabs" | "cairn://shield" | "cairn://compat")
                    || target.starts_with("cairn://remove-game/")
                    || target.starts_with("cairn://game-settings/")
                {
                    self.overlay_open = true;
                } else {
                    self.overlay_open = false;
                    self.game_mode_open = target == "cairn://games";
                }
                if push_history && !self.overlay_open {
                    let t = self.active_tab();
                    t.url = target.to_string();
                    if let Some(q) = target.strip_prefix("cairn://search?q=") {
                        t.saved_search_query = Some(q.replace('+', " "));
                    }
                    t.history.truncate(t.history_idx + 1);
                    t.history.push(target.to_string());
                    t.history_idx = t.history.len() - 1;
                    t.bump_nav_seq();
                }
                self.render_internal_page(target);
                self.perf.record_load_ms(t0.elapsed().as_secs_f64() * 1000.0);
                return;
            }

            // External website navigation — apply safety upgrades & AdBlock (user-controlled exceptions only).
            let safe_url = match apply_navigation_safety(target, true, true) {
                Ok((u, _)) => u,
                Err(e) => {
                    self.status_banner = Some(format!("Blocked unsafe URL: {e}"));
                    self.render_internal_page(HOME_URL);
                    return;
                }
            };
            self.overlay_open = false;
            let idx = self.active_idx();
            let game_exc = self.game_exception_host(idx);
            let dark = self.dark_mode;
            let w = self.width.max(100);
            let h = self.height.max(100);
            let tab_id = self.tabs[idx].id;
            let is_private = self.tabs[idx].is_private;
            let seq = self.tabs[idx].bump_nav_seq();
            self.tabs[idx].url = safe_url.clone();
            if push_history {
                let t = &mut self.tabs[idx];
                t.history.truncate(t.history_idx + 1);
                t.history.push(safe_url.clone());
                t.history_idx = t.history.len() - 1;
            }

            let adblock = &mut self.adblock;
            let allow_fn = |req_url: &str, page_host: &str| -> bool {
                let h = extract_host(req_url);
                if req_url.starts_with("cairn://") || is_internal_host(&h) || is_internal_host(page_host) {
                    return true;
                }
                if let Some(ref exc) = game_exc
                    && (page_host.eq_ignore_ascii_case(exc)
                        || page_host.ends_with(&format!(".{exc}")))
                {
                    return true;
                }
                let rtype = ResourceType::infer(req_url, "", "", "", req_url == safe_url);
                !adblock
                    .check_request(req_url, Some(page_host), rtype, tab_id, is_private)
                    .blocked
            };

            let load_res = self.tabs[idx].engine.load_url(&safe_url, w, h, 2.0, dark, allow_fn);
            match load_res {
                Ok(res) => {
                    if !self.tabs[idx].is_stale_nav(seq) {
                        self.tabs[idx].title = res.title;
                    }
                }
                Err(err) => {
                    let err_html = self.render_error_html(&safe_url, &err);
                    let res = self.tabs[idx].engine.load_html(
                        &safe_url,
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
            self.perf.record_load_ms(t0.elapsed().as_secs_f64() * 1000.0);
            self.dirty = true;
        }

        fn render_internal_page(&mut self, page: &str) {
            let dark = self.dark_mode;
            let w = self.width.max(100);
            let h = self.height.max(100);
            let tab_count = self.tabs.len();
            let active_idx = self.active_idx();
            let active_url = self.tabs[active_idx].url.clone();
            let active_tab_id = self.tabs[active_idx].id;
            let is_private = self.tabs[active_idx].is_private;
            let tabs_snapshot: Vec<(usize, String, String, bool, bool)> = self
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| (i, t.title.clone(), t.url.clone(), t.is_private, t.is_game))
                .collect();

            let html = if page == HOME_URL {
                render_home_html(dark, tab_count, is_private, self.status_banner.as_deref())
            } else if page == "cairn://tabs" {
                render_tabs_html(dark, &tabs_snapshot, active_idx)
            } else if page == "cairn://games" {
                render_games_html(
                    dark,
                    tab_count,
                    &self.games,
                    &self.game_search_query,
                    self.game_favs_only,
                    self.status_banner.as_deref(),
                )
            } else if page == "cairn://game-preview" {
                render_game_preview_html(dark, tab_count, self.pending_preview.as_ref())
            } else if let Some(id_s) = page.strip_prefix("cairn://remove-game/")
                && let Ok(gid) = id_s.parse::<u64>()
            {
                render_remove_game_confirm_html(dark, tab_count, &self.games, gid)
            } else if let Some(id_s) = page.strip_prefix("cairn://game-settings/")
                && let Ok(gid) = id_s.parse::<u64>()
            {
                render_game_settings_html(dark, tab_count, &self.games, gid)
            } else if page == "cairn://shield" {
                let host = extract_host(&active_url);
                let stats = self.adblock.stats_json_for_site(Some(&host), active_tab_id);
                render_shield_html(dark, tab_count, &host, &stats.to_pretty_string(), self.adblock.enabled, FILTER_SOURCES.len(), self.status_banner.as_deref())
            } else if page == "cairn://compat" {
                render_compat_html(dark, tab_count)
            } else if let Some(q) = page.strip_prefix("cairn://search?q=") {
                render_search_html(dark, tab_count, &q.replace('+', " "))
            } else {
                render_home_html(dark, tab_count, is_private, self.status_banner.as_deref())
            };

            let html = if self.perf.enabled {
                let snap = self.perf.snapshot();
                let overlay = format!(
                    r#"<div style="padding:8px 12px;background:#0a1914;color:#34d399;font-size:12px;">PERF | FPS: {:.1} (avg {:.1}, 1% low {:.1}) | frame: {:.2} ms | dropped: {} | load: {} | RSS: {} | GPU: {}</div>"#,
                    snap.current_fps,
                    snap.average_fps,
                    snap.one_percent_low_fps,
                    snap.frame_time_ms,
                    snap.dropped_frames,
                    snap.load_time_ms
                        .map(|m| format!("{m:.1} ms"))
                        .unwrap_or_else(|| "n/a".into()),
                    snap.rss_bytes
                        .map(|b| format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)))
                        .unwrap_or_else(|| "n/a".into()),
                    snap.gpu_info,
                );
                html.replace("</body>", &format!("{overlay}</body>"))
            } else {
                html
            };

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
            let (bg, card, fg, _) = base_palette(self.dark_mode);
            let bar = nav_bar_html(self.dark_mode, self.tabs.len(), self.fullscreen);
            format!(
                r#"<!doctype html><html><head><title>Load Error</title></head>
                <body style="margin:0;background:{bg};color:{fg};">{bar}
                <div style="padding:20px;">
                    <h1>Unable to load page</h1>
                    <div style="padding:14px;background:{card};border-radius:10px;">
                        <p>{url}</p><p>{err}</p>
                    </div>
                </div></body></html>"#
            )
        }

        fn suspend_background_tabs(&mut self) {
            let active = self.active_idx();
            for (i, t) in self.tabs.iter_mut().enumerate() {
                if i != active {
                    t.engine.suspend();
                }
            }
        }

        fn draw_frame(&mut self) {
            if !self.dirty {
                return;
            }
            let Some((w, h)) = self
                .window
                .as_ref()
                .map(|win| (win.width().max(1) as u32, win.height().max(1) as u32))
            else {
                return;
            };
            let t0 = Instant::now();
            self.width = w;
            self.height = h;
            let dark = self.dark_mode;
            let idx = self.active_idx();
            let win_opt = self.window.as_ref();
            let blitted = if let Some(win) = win_opt {
                let rgba = self.tabs[idx].engine.render_frame_slice(w, h, 2.0, dark);
                blit_rgba_to_native_window(win, rgba, w, h)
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
            if let Some(href) = self.active_tab().engine.tap(x, y) {
                match href.as_str() {
                    "cairn://omnibox" => {
                        self.input_mode = InputMode::Omnibox;
                        self.omnibox_buf.clear();
                        app.show_soft_input(true);
                    }
                    "cairn://add-game" => {
                        self.input_mode = InputMode::AddGameUrl;
                        self.omnibox_buf.clear();
                        app.show_soft_input(true);
                    }
                    "cairn://search-games" => {
                        self.input_mode = InputMode::SearchGames;
                        self.omnibox_buf = self.game_search_query.clone();
                        app.show_soft_input(true);
                    }
                    other if other.starts_with("cairn://set-game-logo/") => {
                        if let Ok(gid) = other.trim_start_matches("cairn://set-game-logo/").parse::<u64>() {
                            self.input_mode = InputMode::SetGameLogo(gid);
                            self.omnibox_buf.clear();
                            app.show_soft_input(true);
                        }
                    }
                    _ => {
                        self.input_mode = InputMode::None;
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
                let res = lib_clone
                    .cache_game_logo(gid, &logo_dir)
                    .map(|p| p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string());
                let _ = tx.send(BgJobResult::LogoCached { id: gid, result: res });
            });
        }

        fn poll_bg_jobs(&mut self) {
            while let Ok(msg) = self.bg_rx.try_recv() {
                match msg {
                    BgJobResult::GamePreviewReady(Ok(preview)) => {
                        self.pending_preview = Some(preview);
                        self.status_banner = Some("Preview loaded (no scripts executed)".to_string());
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
                            let _ = self.games.save(&self.games_path());
                            self.status_banner = Some("Official logo cached locally".to_string());
                            self.dirty = true;
                        }
                        Ok(_) => {}
                        Err(e) => {
                            self.status_banner = Some(format!("Logo cache failed: {e}"));
                            self.dirty = true;
                        }
                    },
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
                        self.navigate_active(&format!("cairn://search?q={}", q.replace(' ', "+")), true);
                    }
                    OmniboxAction::Internal(dest) => self.navigate_active(dest, dest != HOME_URL),
                    OmniboxAction::Blocked(reason) => {
                        self.status_banner = Some(reason);
                        self.render_internal_page(HOME_URL);
                    }
                },
                InputMode::AddGameUrl if !raw.is_empty() => {
                    match normalize_safe_game_url(&raw) {
                        Ok(safe) => {
                            let lib_clone = self.games.clone();
                            let tx = self.bg_tx.clone();
                            self.status_banner = Some(format!("Fetching safe metadata preview for {safe}..."));
                            std::thread::spawn(move || {
                                let res = lib_clone.preview_game_url(&safe);
                                let _ = tx.send(BgJobResult::GamePreviewReady(res));
                            });
                        }
                        Err(e) => {
                            self.status_banner = Some(format!("Rejected game URL: {e}"));
                        }
                    }
                    self.render_internal_page("cairn://games");
                }
                InputMode::SetGameLogo(gid) => {
                    if self.games.set_custom_logo(gid, Some(&raw)) {
                        let _ = self.games.save(&self.games_path());
                        self.spawn_logo_cache(gid);
                        self.status_banner = Some("Updated manual logo override".to_string());
                    }
                    self.render_internal_page(&format!("cairn://game-settings/{gid}"));
                }
                InputMode::SearchGames => {
                    self.game_search_query = raw;
                    self.render_internal_page("cairn://games");
                }
                _ => {}
            }
        }
    }

    /// Blit software-rasterized RGBA8888 pixels straight into `ANativeWindow` memory.
    ///
    /// # Safety
    /// Calls `ANativeWindow` buffer lock/unlock strictly scoped to the returned guard and writes
    /// only within `stride * height * 4` bytes after validating format, pointers, and row bounds.
    fn blit_rgba_to_native_window(
        win: &NativeWindow,
        rgba: &[u8],
        src_w: u32,
        src_h: u32,
    ) -> bool {
        let Ok(mut guard) = win.lock(None) else {
            return false;
        };
        let ptr = guard.bits() as *mut u8;
        if ptr.is_null() {
            return false;
        }
        let dst_w = guard.width();
        let dst_h = guard.height();
        let stride = guard.stride().max(dst_w);
        let copy_w = dst_w.min(src_w as usize);
        let copy_h = dst_h.min(src_h as usize);
        let row_bytes = copy_w * 4;
        // SAFETY: `guard` holds the exclusive lock on `ANativeWindow`'s backing memory for
        // `stride * dst_h` RGBA8888 pixels; every write stays inside `0..(y * stride + copy_w) * 4`.
        unsafe {
            for y in 0..copy_h {
                let src_off = y * (src_w as usize) * 4;
                let dst_off = y * stride * 4;
                if src_off + row_bytes <= rgba.len() {
                    std::ptr::copy_nonoverlapping(
                        rgba.as_ptr().add(src_off),
                        ptr.add(dst_off),
                        row_bytes,
                    );
                }
            }
        }
        true
    }

    fn base_palette(dark: bool) -> (&'static str, &'static str, &'static str, &'static str) {
        if dark {
            ("#000000", "#111318", "#f5f6f8", "#34d399")
        } else {
            ("#ffffff", "#f1f3f5", "#111318", "#059669")
        }
    }

    fn nav_bar_html(dark: bool, tab_count: usize, fullscreen: bool) -> String {
        if fullscreen {
            return r#"<div style="display:flex;flex-direction:row;gap:8px;padding:6px 10px;background:#090b0f;">
                <a href="cairn://back" style="color:#34d399;padding:6px;">&lt; Exit</a>
                <a href="cairn://home" style="color:#f5f6f8;padding:6px;">Home</a>
                <a href="cairn://toggle-perf" style="color:#94a3b8;padding:6px;">Perf</a>
            </div>"#
                .to_string();
        }
        let (_, card, fg, accent) = base_palette(dark);
        format!(
            r#"<div style="display:flex;flex-direction:row;gap:8px;padding:12px;background:{card};">
                <a href="cairn://back" style="color:{fg};padding:8px;">&lt;</a>
                <a href="cairn://home" style="color:{accent};padding:8px;">Home</a>
                <a href="cairn://tabs" style="color:{fg};padding:8px;">Tabs ({tab_count})</a>
                <a href="cairn://games" style="color:{fg};padding:8px;">Games</a>
                <a href="cairn://shield" style="color:{fg};padding:8px;">Shield</a>
                <a href="cairn://toggle-theme" style="color:{fg};padding:8px;">Theme</a>
            </div>"#
        )
    }

    fn banner_html(banner: Option<&str>) -> String {
        match banner {
            Some(msg) => format!(
                r#"<div style="padding:10px 14px;background:#10251c;color:#34d399;border-radius:8px;margin-bottom:10px;">{msg}</div>"#
            ),
            None => String::new(),
        }
    }

    fn render_home_html(
        dark: bool,
        tab_count: usize,
        is_private: bool,
        banner: Option<&str>,
    ) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let bar = nav_bar_html(dark, tab_count, false);
        let notice = banner_html(banner);
        let mode_badge = if is_private { " (Private)" } else { "" };
        format!(
            r#"<!doctype html><html><head><title>Cairn Home</title>
            <style>body{{margin:0;background:{bg};color:{fg};}} a{{color:{accent};}}</style>
            </head><body>{bar}
            <div style="padding:24px;">{notice}
                <h1 style="color:{accent};">Cairn Browser{mode_badge}</h1>
                <p>Independent Rust engine ({ENGINE_NAME} {BROWSER_VERSION}) — Cairn Search v0.7.0, {} filter sources, zero WebView/Java/JNI.</p>
                <div style="display:flex;flex-direction:column;gap:12px;">
                    <a href="cairn://omnibox" style="padding:14px;background:{card};border-radius:10px;color:{fg};">Tap to search or enter URL...</a>
                    <a href="cairn://games" style="padding:12px;background:{card};border-radius:10px;">Web Gaming Hub (Game Mode)</a>
                    <a href="cairn://shield" style="padding:12px;background:{card};border-radius:10px;">Ad &amp; Tracker Shield</a>
                    <a href="cairn://toggle-perf" style="padding:12px;background:{card};border-radius:10px;">Toggle Performance Overlay</a>
                    <a href="cairn://compat" style="padding:12px;background:{card};border-radius:10px;">Engine Diagnostics</a>
                </div>
            </div></body></html>"#,
            FILTER_SOURCES.len(),
        )
    }

    fn render_tabs_html(
        dark: bool,
        tabs: &[(usize, String, String, bool, bool)],
        active_idx: usize,
    ) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let mut items = String::new();
        for (i, title, url, is_priv, is_game) in tabs {
            let tag = if *is_priv {
                "[Private] "
            } else if *is_game {
                "[Game] "
            } else if *i == active_idx {
                "[Active] "
            } else {
                ""
            };
            items.push_str(&format!(
                r#"<div style="display:flex;flex-direction:row;gap:8px;padding:12px;background:{card};border-radius:10px;">
                    <a href="cairn://switch-tab/{i}" style="flex-grow:1;color:{fg};">{tag}{title} — {url}</a>
                    <a href="cairn://close-tab/{i}" style="color:#f87171;">X</a>
                </div>"#
            ));
        }
        format!(
            r#"<!doctype html><html><head><title>Tabs</title></head>
            <body style="margin:0;padding:20px;background:{bg};color:{fg};">
            <h1 style="color:{accent};">Open Tabs</h1>
            <div style="display:flex;flex-direction:column;gap:10px;">{items}
                <a href="cairn://new-tab" style="padding:12px;background:{accent};color:#000000;border-radius:10px;">+ New Tab</a>
                <a href="cairn://new-private-tab" style="padding:12px;background:{card};color:{fg};border-radius:10px;">+ Private Tab</a>
                <a href="cairn://close-private-tabs" style="padding:10px;background:{card};color:#f87171;border-radius:10px;">Close Private Tabs</a>
                <a href="cairn://back" style="padding:10px;background:{card};color:{fg};border-radius:10px;">Back</a>
            </div></body></html>"#
        )
    }

    fn render_games_html(
        dark: bool,
        tab_count: usize,
        lib: &GameLibrary,
        query: &str,
        favs_only: bool,
        banner: Option<&str>,
    ) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let bar = nav_bar_html(dark, tab_count, false);
        let notice = banner_html(banner);
        let list = lib.query_games(query, None, favs_only, false);
        let mut tiles = String::new();
        for g in list {
            let fav_label = if g.favorite { "Unfav" } else { "Fav" };
            let compat = if g.desktop_first {
                "Desktop-first | mobile: unverified"
            } else {
                "mobile: unverified"
            };
            let logo_note = if g.logo_cache_file.is_some() {
                "Logo cached"
            } else {
                &g.monogram
            };
            tiles.push_str(&format!(
                r#"<div style="padding:14px;background:{card};border-radius:10px;display:flex;flex-direction:column;gap:6px;">
                    <div style="color:{accent};font-weight:bold;">[{logo_note}] {}</div>
                    <div style="font-size:12px;color:#94a3b8;">{} | {compat}</div>
                    <div style="font-size:12px;color:#cbd5e1;">{}</div>
                    <div style="display:flex;flex-direction:row;gap:10px;">
                        <a href="cairn://play-game/{}" style="color:{accent};">Play</a>
                        <a href="cairn://fav-game/{}" style="color:{fg};">{fav_label}</a>
                        <a href="cairn://game-settings/{}" style="color:{fg};">Settings</a>
                        <a href="cairn://remove-game/{}" style="color:#f87171;">Remove</a>
                    </div>
                </div>"#,
                g.title, g.category, g.url, g.id, g.id, g.id, g.id
            ));
        }
        let undo_html = if let Some(t) = lib.last_removed_title() {
            format!(
                r#"<a href="cairn://undo-remove-game" style="padding:10px;background:#1e293b;color:{accent};border-radius:8px;">Undo remove: {t}</a>"#
            )
        } else {
            String::new()
        };
        let fav_btn = if favs_only { "All Games" } else { "Favorites Only" };
        format!(
            r#"<!doctype html><html><head><title>Web Gaming Hub</title></head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:20px;display:flex;flex-direction:column;gap:10px;">{notice}
                <h1 style="color:{accent};">Web Gaming Hub ({})</h1>
                <div style="display:flex;flex-direction:row;gap:8px;">
                    <a href="cairn://add-game" style="padding:10px;background:{accent};color:#000000;border-radius:8px;">+ Add URL</a>
                    <a href="cairn://search-games" style="padding:10px;background:{card};color:{fg};border-radius:8px;">Search</a>
                    <a href="cairn://toggle-game-favs" style="padding:10px;background:{card};color:{fg};border-radius:8px;">{fav_btn}</a>
                    <a href="cairn://restore-default-games" style="padding:10px;background:{card};color:{fg};border-radius:8px;">Restore Defaults</a>
                </div>
                {undo_html}
                <div style="display:flex;flex-direction:column;gap:10px;">{tiles}</div>
            </div></body></html>"#,
            lib.games.len(),
        )
    }

    fn render_remove_game_confirm_html(
        dark: bool,
        tab_count: usize,
        lib: &GameLibrary,
        gid: u64,
    ) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let bar = nav_bar_html(dark, tab_count, false);
        let Some(conf) = lib.removal_confirmation(gid) else {
            return render_games_html(dark, tab_count, lib, "", false, Some("Game not found"));
        };
        format!(
            r#"<!doctype html><html><head><title>Remove Game</title></head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:24px;display:flex;flex-direction:column;gap:12px;">
                <h1 style="color:#f87171;">Remove Game?</h1>
                <div style="padding:14px;background:{card};border-radius:10px;">
                    <p>{}</p>
                    <p style="font-size:12px;color:#94a3b8;">{}</p>
                </div>
                <div style="display:flex;flex-direction:row;gap:12px;">
                    <a href="cairn://confirm-remove-game/{}" style="padding:12px;background:#ef4444;color:#ffffff;border-radius:8px;">Confirm Remove</a>
                    <a href="cairn://games" style="padding:12px;background:{card};color:{accent};border-radius:8px;">Cancel</a>
                </div>
            </div></body></html>"#,
            conf.message, conf.url, conf.id
        )
    }

    fn render_game_preview_html(
        dark: bool,
        tab_count: usize,
        preview: Option<&GamePreview>,
    ) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let bar = nav_bar_html(dark, tab_count, false);
        let Some(p) = preview else {
            return format!(
                r#"<!doctype html><html><head><title>Preview</title></head>
                <body style="margin:0;background:{bg};color:{fg};">{bar}
                <div style="padding:24px;"><p>No preview pending.</p>
                <a href="cairn://games" style="color:{accent};">Back to Games</a></div></body></html>"#
            );
        };
        let dup_note = if p.is_duplicate {
            "<p style=\"color:#fbbf24;\">Note: This canonical URL already exists in your library.</p>"
        } else {
            ""
        };
        let logo_note = p.logo_url.as_deref().unwrap_or("none (initials monogram fallback)");
        format!(
            r#"<!doctype html><html><head><title>Game Preview</title></head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:24px;display:flex;flex-direction:column;gap:10px;">
                <h1 style="color:{accent};">Preview Before Adding</h1>
                <div style="padding:14px;background:{card};border-radius:10px;">
                    <p style="font-weight:bold;">{}</p>
                    <p>{}</p>
                    <p style="font-size:12px;color:#94a3b8;">URL: {}</p>
                    <p style="font-size:12px;color:#94a3b8;">Detected logo: {logo_note}</p>
                    {dup_note}
                </div>
                <div style="display:flex;flex-direction:row;gap:10px;">
                    <a href="cairn://confirm-add-game" style="padding:12px;background:{accent};color:#000000;border-radius:8px;">Confirm Add Game</a>
                    <a href="cairn://games" style="padding:12px;background:{card};color:{fg};border-radius:8px;">Cancel</a>
                </div>
            </div></body></html>"#,
            p.title, p.description, p.canonical_url
        )
    }

    fn render_game_settings_html(
        dark: bool,
        tab_count: usize,
        lib: &GameLibrary,
        gid: u64,
    ) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let bar = nav_bar_html(dark, tab_count, false);
        let Some(g) = lib.games.iter().find(|g| g.id == gid) else {
            return render_games_html(dark, tab_count, lib, "", false, Some("Game not found"));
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
            r#"<!doctype html><html><head><title>Game Settings</title></head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:24px;display:flex;flex-direction:column;gap:10px;">
                <h1 style="color:{accent};">{}</h1>
                <div style="padding:14px;background:{card};border-radius:10px;">
                    <p>URL: {}</p>
                    <p>Profile: {}</p>
                    <p>AdBlock: {ab_state}</p>
                    <p>Logo: {logo_status}</p>
                    <p>Mobile compat: {}</p>
                    <p>Engine: ES modules, wasmi Wasm &amp; Canvas 2D supported; WebGL 1/2 not yet implemented.</p>
                </div>
                <a href="cairn://fetch-game-logo/{}" style="padding:12px;background:{card};color:{accent};border-radius:8px;">Fetch / Cache Official Logo</a>
                <a href="cairn://set-game-logo/{}" style="padding:12px;background:{card};color:{fg};border-radius:8px;">Set Manual Logo URL</a>
                <a href="cairn://cycle-game-perf/{}" style="padding:12px;background:{card};color:{fg};border-radius:8px;">Cycle Perf Profile</a>
                <a href="cairn://toggle-game-adblock/{}" style="padding:12px;background:{card};color:{fg};border-radius:8px;">Toggle Per-Game AdBlock Exception</a>
                <a href="cairn://remove-game/{}" style="padding:12px;background:{card};color:#f87171;border-radius:8px;">Remove Game</a>
                <a href="cairn://games" style="padding:12px;background:{card};color:{accent};border-radius:8px;">Back to Games</a>
            </div></body></html>"#,
            g.title,
            g.url,
            g.perf_profile.as_str(),
            g.mobile_compat,
            g.id,
            g.id,
            g.id,
            g.id,
            g.id,
        )
    }

    fn render_shield_html(
        dark: bool,
        tab_count: usize,
        host: &str,
        stats_json: &str,
        enabled: bool,
        source_count: usize,
        banner: Option<&str>,
    ) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let bar = nav_bar_html(dark, tab_count, false);
        let notice = banner_html(banner);
        let toggle_lbl = if enabled { "Disable Shield Globally" } else { "Enable Shield Globally" };
        format!(
            r#"<!doctype html><html><head><title>Cairn Shield</title></head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:20px;display:flex;flex-direction:column;gap:10px;">{notice}
                <h1 style="color:{accent};">Ad &amp; Tracker Shield</h1>
                <p>Site: {host} | Active lists: {source_count}</p>
                <div style="display:flex;flex-direction:column;gap:8px;">
                    <a href="cairn://shield-allow-temp" style="padding:10px;background:{card};color:{fg};border-radius:8px;">Allow Temp (this session)</a>
                    <a href="cairn://shield-allow-perm" style="padding:10px;background:{card};color:{fg};border-radius:8px;">Allow Permanently</a>
                    <a href="cairn://shield-restore" style="padding:10px;background:{card};color:{accent};border-radius:8px;">Restore Default Protection</a>
                    <a href="cairn://adblock-toggle" style="padding:10px;background:{card};color:#f87171;border-radius:8px;">{toggle_lbl}</a>
                    <a href="cairn://back" style="padding:10px;background:{card};color:{fg};border-radius:8px;">Back</a>
                </div>
                <pre style="padding:10px;background:{card};border-radius:8px;font-size:11px;">{stats_json}</pre>
            </div></body></html>"#
        )
    }

    fn render_compat_html(dark: bool, tab_count: usize) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let mut rows = String::new();
        for (k, v) in cairn_compat::capability_matrix() {
            rows.push_str(&format!(
                r#"<div style="padding:8px;background:{card};border-radius:6px;">{k}: {v}</div>"#
            ));
        }
        let bar = nav_bar_html(dark, tab_count, false);
        format!(
            r#"<!doctype html><html><head><title>Diagnostics</title></head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:20px;display:flex;flex-direction:column;gap:8px;">
                <h1 style="color:{accent};">CairnEngine Diagnostics</h1>
                <p>UA: {}</p>{rows}
            </div></body></html>"#,
            cairn_compat::user_agent(true)
        )
    }

    fn render_search_html(dark: bool, tab_count: usize, query: &str) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let bar = nav_bar_html(dark, tab_count, false);
        let instant = compute_instant_answer(query)
            .map(|a| format!(r#"<div style="padding:14px;background:{card};border-radius:10px;">[{}] {} = {}</div>"#, a.kind, a.expression, a.result))
            .unwrap_or_default();
        format!(
            r#"<!doctype html><html><head><title>Search: {query}</title></head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:20px;display:flex;flex-direction:column;gap:12px;">
                <h1 style="color:{accent};">Cairn Search</h1>
                <p>Query: {query}</p>{instant}
                <a href="https://duckduckgo.com/html/?q={query}" style="padding:12px;background:{card};border-radius:10px;">Browse live web results</a>
            </div></body></html>"#
        )
    }

    fn keycode_to_char(code: Keycode) -> Option<char> {
        Some(match code {
            Keycode::A => 'a', Keycode::B => 'b', Keycode::C => 'c', Keycode::D => 'd',
            Keycode::E => 'e', Keycode::F => 'f', Keycode::G => 'g', Keycode::H => 'h',
            Keycode::I => 'i', Keycode::J => 'j', Keycode::K => 'k', Keycode::L => 'l',
            Keycode::M => 'm', Keycode::N => 'n', Keycode::O => 'o', Keycode::P => 'p',
            Keycode::Q => 'q', Keycode::R => 'r', Keycode::S => 's', Keycode::T => 't',
            Keycode::U => 'u', Keycode::V => 'v', Keycode::W => 'w', Keycode::X => 'x',
            Keycode::Y => 'y', Keycode::Z => 'z',
            Keycode::Keycode0 => '0', Keycode::Keycode1 => '1', Keycode::Keycode2 => '2',
            Keycode::Keycode3 => '3', Keycode::Keycode4 => '4', Keycode::Keycode5 => '5',
            Keycode::Keycode6 => '6', Keycode::Keycode7 => '7', Keycode::Keycode8 => '8',
            Keycode::Keycode9 => '9',
            Keycode::Space => ' ', Keycode::Period => '.', Keycode::Slash => '/',
            Keycode::Minus => '-', Keycode::Semicolon => ':', Keycode::Equals => '=',
            _ => return None,
        })
    }

    #[unsafe(no_mangle)]
    pub fn android_main(app: AndroidApp) {
        let data_dir = app.internal_data_path();
        let mut browser = NativeBrowserApp::new(data_dir);
        let mut running = true;

        while running {
            app.poll_events(Some(Duration::from_millis(8)), |event| match event {
                PollEvent::Main(MainEvent::InitWindow { .. }) => {
                    browser.window = app.native_window();
                    browser.dirty = true;
                }
                PollEvent::Main(MainEvent::TerminateWindow { .. }) => {
                    browser.window = None;
                }
                PollEvent::Main(MainEvent::WindowResized { .. })
                | PollEvent::Main(MainEvent::ConfigChanged { .. })
                | PollEvent::Main(MainEvent::RedrawNeeded { .. }) => {
                    browser.dirty = true;
                }
                PollEvent::Main(MainEvent::LowMemory) | PollEvent::Main(MainEvent::Pause) => {
                    browser.suspend_background_tabs();
                    browser.save_adblock_if_dirty();
                }
                PollEvent::Main(MainEvent::Resume { .. }) => {
                    browser.active_tab().engine.resume();
                    browser.dirty = true;
                }
                PollEvent::Main(MainEvent::Destroy) => {
                    browser.save_adblock_if_dirty();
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
                    InputEvent::KeyEvent(ke) if ke.action() == KeyAction::Down => {
                        match ke.key_code() {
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
                            }
                            other if browser.input_mode != InputMode::None => {
                                if let Some(ch) = keycode_to_char(other) {
                                    browser.omnibox_buf.push(ch);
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
                browser.draw_frame();
            }
        }
    }
}
