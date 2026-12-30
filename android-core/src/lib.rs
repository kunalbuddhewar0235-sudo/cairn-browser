//! Android JNI core for Cairn Browser v0.8.0.
//!
//! Directly reuses the exact pure-Rust desktop modules (`adblock`, `chrome`,
//! `engines`, `games`, `state`) alongside `cairn-search` v0.6.0
//! (post-quantum `rustls`, multi-source relevance-reranked live keyword search,
//! UpsertDoc WAL + compaction, Dory-2.0-style Elastic Latent Recurrent Ranker with
//! full BPTT, XML sitemaps, 304 conditional GET, BK-tree autocomplete, instant
//! answers, and URL safety guards).

#[allow(dead_code)]
#[path = "../../src/adblock.rs"]
mod adblock;
#[path = "../../src/chrome.rs"]
mod chrome;
#[allow(dead_code)]
#[path = "../../src/downloads.rs"]
mod downloads;
#[allow(dead_code)]
#[path = "../../src/engines.rs"]
mod engines;
#[allow(dead_code)]
#[path = "../../src/games.rs"]
mod games;
#[allow(dead_code)]
#[path = "../../src/shield.rs"]
mod shield;
#[allow(dead_code)]
#[path = "../../src/state.rs"]
mod state;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use cairn_search::crawler::{crawl_with_validators, CrawlConfig};
use cairn_search::demo::start_demo_site;
use cairn_search::engine::{tls_backend_name, CairnEngine};
use cairn_search::inspect_url_safety;
use cairn_search::json::Json;
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;

use crate::adblock::{fetch_page_title_and_desc, AdBlockEngine};
use crate::chrome::render_shell_document;
use crate::downloads::{DownloadManagerState, DownloadStatus};
use crate::engines::SearchEngineRegistry;
use crate::games::{normalize_safe_game_url, GameLibrary};
use crate::shield::build_shield_js;
use crate::state::{
    apply_navigation_safety, classify_omnibox, BrowserState, HandMode, OmniboxAction, HOME_URL,
};

struct AppCore {
    prefs_path: PathBuf,
    games_path: PathBuf,
    engines_path: PathBuf,
    downloads_path: PathBuf,
    adblock_path: PathBuf,
    browser_state: BrowserState,
    games: GameLibrary,
    engines: SearchEngineRegistry,
    downloads: DownloadManagerState,
    adblock: AdBlockEngine,
    search_engine: CairnEngine,
    active_search_seq: u64,
    active_search_qid: u64,
    tab_drawer_open: bool,
    omni_focus: bool,
    suggest_open: bool,
    sheet_open: bool,
    prefs_dirty: bool,
    games_dirty: bool,
    engines_dirty: bool,
    downloads_dirty: bool,
    search_dirty: bool,
}

static CORE: OnceLock<Mutex<AppCore>> = OnceLock::new();
static LIVE_SEARCH_SEQ: AtomicU64 = AtomicU64::new(0);

fn atomic_write_file(path: &Path, content: &str, ext: &str) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension(ext);
    std::fs::write(&tmp, content).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))?;
    Ok(())
}

impl AppCore {
    fn open(data_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&data_dir);
        let prefs_path = data_dir.join("prefs.json");
        let games_path = data_dir.join("games.json");
        let engines_path = data_dir.join("engines.json");
        let downloads_path = data_dir.join("downloads.json");
        let adblock_path = data_dir.join("adblock_cache.txt");
        let search_path = data_dir.join("cairn.state");

        let mut browser_state = BrowserState::new(data_dir);
        browser_state.load_prefs(&prefs_path);
        let games = GameLibrary::load(&games_path);
        let engines = SearchEngineRegistry::load(&engines_path);
        let downloads = DownloadManagerState::load(&downloads_path);
        let mut adblock = AdBlockEngine::new();
        let _ = adblock.load_cache(&adblock_path);
        let search_engine = CairnEngine::open(&search_path)
            .unwrap_or_else(|_| CairnEngine::new(Some(search_path)));

        Self {
            prefs_path,
            games_path,
            engines_path,
            downloads_path,
            adblock_path,
            browser_state,
            games,
            engines,
            downloads,
            adblock,
            search_engine,
            active_search_seq: 0,
            active_search_qid: 0,
            tab_drawer_open: false,
            omni_focus: false,
            suggest_open: false,
            sheet_open: false,
            prefs_dirty: false,
            games_dirty: false,
            engines_dirty: false,
            downloads_dirty: false,
            search_dirty: false,
        }
    }

    fn state_json(&self) -> Json {
        let mut root = Json::object();
        root.insert("theme", Json::String(self.browser_state.theme.as_str().to_string()));
        root.insert("hand_mode", Json::String(self.browser_state.hand_mode.as_str().to_string()));
        root.insert("smooth_120fps", Json::Bool(self.browser_state.smooth_120fps));
        root.insert("https_only", Json::Bool(self.browser_state.https_only));
        root.insert("strip_tracking", Json::Bool(self.browser_state.strip_tracking));
        root.insert("anti_fingerprint", Json::Bool(self.browser_state.anti_fingerprint));
        root.insert("reject_cookies", Json::Bool(self.browser_state.reject_cookies));
        root.insert("tls_backend", Json::String(tls_backend_name().to_string()));
        root.insert("engines", self.engines.to_json());
        root.insert("downloads", self.downloads.to_json());
        root.insert("fullscreen", Json::Bool(self.browser_state.fullscreen));
        root.insert("game_mode", Json::Bool(self.browser_state.game_mode_open));
        root.insert(
            "compact_dock",
            Json::Bool(!self.browser_state.active().is_internal() && !self.browser_state.game_mode_open),
        );
        root.insert("tab_drawer_open", Json::Bool(self.tab_drawer_open));
        root.insert("tabs_open", Json::Bool(self.tab_drawer_open));
        root.insert("omni_focus", Json::Bool(self.omni_focus));
        root.insert("tabs", self.browser_state.tabs_json());
        root.insert(
            "recent_searches",
            Json::Array(
                self.browser_state
                    .recent_searches
                    .iter()
                    .map(|s| Json::String(s.clone()))
                    .collect(),
            ),
        );
        if let Some(arr) = self.games.to_json().get("games") {
            root.insert("games", arr.clone());
        }
        root.insert("adblock", self.adblock.stats_json());
        root.insert("search", self.search_engine.stats_json());
        root
    }

    fn bg_save_action() -> Json {
        let mut o = Json::object();
        o.insert("op", Json::String("bg_save_all".to_string()));
        o
    }

    fn capture_thumb_action(&self) -> Option<Json> {
        let active = self.browser_state.active();
        if !active.is_internal() && !self.browser_state.game_mode_open {
            let mut o = Json::object();
            o.insert("op", Json::String("capture_active_thumb".to_string()));
            o.insert("tab_id", Json::Number(active.id as f64));
            Some(o)
        } else {
            None
        }
    }

    fn layout_action(&self) -> Json {
        let mut o = Json::object();
        o.insert("op", Json::String("layout".to_string()));
        let active = self.browser_state.active();
        let show_web = !active.is_internal()
            && !self.browser_state.game_mode_open
            && !self.sheet_open
            && !self.omni_focus
            && !self.tab_drawer_open;
        o.insert("show_web", Json::Bool(show_web));
        o.insert("active_tab_id", Json::Number(active.id as f64));
        o.insert("fullscreen", Json::Bool(self.browser_state.fullscreen));
        o.insert("tab_drawer_open", Json::Bool(self.tab_drawer_open));
        o.insert("tabs_open", Json::Bool(self.tab_drawer_open));
        o.insert("omni_focus", Json::Bool(self.omni_focus));
        o.insert("suggest_open", Json::Bool(self.suggest_open));
        o.insert("sheet_open", Json::Bool(self.sheet_open));
        o.insert("game_mode", Json::Bool(self.browser_state.game_mode_open));
        o.insert("theme", Json::String(self.browser_state.theme.as_str().to_string()));
        o.insert("anti_fingerprint", Json::Bool(self.browser_state.anti_fingerprint));
        o.insert("reject_cookies", Json::Bool(self.browser_state.reject_cookies));
        o.insert("is_private", Json::Bool(active.is_private));
        o
    }

    fn push_state_action(&self) -> Json {
        let mut o = Json::object();
        o.insert("op", Json::String("state".to_string()));
        o.insert("data", self.state_json());
        o
    }

    fn warn_action(msg: String) -> Json {
        let mut o = Json::object();
        o.insert("op", Json::String("warn".to_string()));
        o.insert("message", Json::String(msg));
        o
    }

    fn status_action(msg: String) -> Json {
        let mut o = Json::object();
        o.insert("op", Json::String("status".to_string()));
        o.insert("message", Json::String(msg));
        o
    }

    fn open_url_action(tab_id: u64, url: String, is_private: bool) -> Json {
        let mut o = Json::object();
        o.insert("op", Json::String("open_url".to_string()));
        o.insert("tab_id", Json::Number(tab_id as f64));
        o.insert("url", Json::String(url));
        o.insert("is_private", Json::Bool(is_private));
        o
    }

    fn handle_ipc(&mut self, raw: &str) -> Vec<Json> {
        let Ok(msg) = Json::parse(raw) else {
            return Vec::new();
        };
        let kind = msg.get("type").and_then(Json::as_str).unwrap_or("");
        let mut ops = Vec::new();

        match kind {
            "ready" => {
                ops.push(self.push_state_action());
                ops.push(self.layout_action());
            }
            "omni_focus" => {
                let open = msg.get("open").and_then(Json::as_bool).unwrap_or(false);
                if open && !self.omni_focus {
                    if let Some(cap) = self.capture_thumb_action() {
                        ops.push(cap);
                    }
                    self.tab_drawer_open = false;
                }
                self.omni_focus = open;
                if !open {
                    self.suggest_open = false;
                }
                ops.push(self.layout_action());
                ops.push(self.push_state_action());
            }
            "suggest_open" => {
                self.suggest_open = msg.get("open").and_then(Json::as_bool).unwrap_or(false);
                ops.push(self.layout_action());
            }
            "suggest" => {
                let target = msg.get("target").and_then(Json::as_str).unwrap_or("omni");
                let query = msg.get("query").and_then(Json::as_str).unwrap_or("");
                let resp = self.search_engine.autocomplete(query, 6);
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
                let mut op = Json::object();
                op.insert("op", Json::String("suggest".to_string()));
                op.insert("data", payload);
                ops.push(op);
            }
            "omnibox" => {
                let val = msg.get("value").and_then(Json::as_str).unwrap_or("");
                let seq = msg.get("seq").and_then(Json::as_u64).unwrap_or(0);
                self.suggest_open = false;
                self.omni_focus = false;
                self.tab_drawer_open = false;
                match classify_omnibox(val) {
                    OmniboxAction::Blocked(reason) => ops.push(Self::warn_action(reason)),
                    OmniboxAction::Internal(target) => {
                        self.browser_state.game_mode_open = target == state::GAMES_URL;
                        self.browser_state
                            .active_mut()
                            .navigate(target.to_string(), Some("Cairn Home".to_string()));
                    }
                    OmniboxAction::Navigate(raw_url) => {
                        match apply_navigation_safety(
                            &raw_url,
                            self.browser_state.https_only,
                            self.browser_state.strip_tracking,
                        ) {
                            Ok((safe_url, warn)) => {
                                if let Some(w) = warn {
                                    ops.push(Self::warn_action(w));
                                }
                                self.browser_state.game_mode_open = false;
                                let tab = self.browser_state.active_mut();
                                let tab_id = tab.id;
                                let is_priv = tab.is_private;
                                tab.navigate(safe_url.clone(), Some(safe_url.clone()));
                                ops.push(Self::open_url_action(tab_id, safe_url, is_priv));
                            }
                            Err(e) => ops.push(Self::warn_action(e)),
                        }
                    }
                    OmniboxAction::Search(q) => {
                        self.browser_state.game_mode_open = false;
                        let (dest_url, title, is_cairn, stripped_q) = {
                            let (eng_entry, stripped) = self.engines.resolve_query(&q);
                            if eng_entry.is_cairn {
                                (None, format!("Search: {stripped}"), true, stripped.to_string())
                            } else {
                                (
                                    eng_entry.build_url(stripped),
                                    format!("{}: {stripped}", eng_entry.name),
                                    false,
                                    stripped.to_string(),
                                )
                            }
                        };
                        self.browser_state.push_recent_search(&q);
                        self.prefs_dirty = true;
                        if is_cairn {
                            LIVE_SEARCH_SEQ.store(seq, Ordering::Release);
                            self.browser_state
                                .active_mut()
                                .navigate(HOME_URL.to_string(), Some(title));
                            let resp = self.search_engine.search(&stripped_q, 16, true);
                            let needs_live = resp.needs_live;
                            self.active_search_seq = seq;
                            self.active_search_qid = resp.query_id;
                            let mut payload = CairnEngine::search_response_json(&resp, true);
                            payload.insert("searching_live", Json::Bool(needs_live));
                            payload.insert("seq", Json::Number(seq as f64));
                            payload.insert("from_bg", Json::Bool(false));
                            let mut op = Json::object();
                            op.insert("op", Json::String("search_results".to_string()));
                            op.insert("data", payload);
                            ops.push(op);
                            if needs_live {
                                let mut bg = Json::object();
                                bg.insert("op", Json::String("bg_live_search".to_string()));
                                bg.insert("query", Json::String(stripped_q));
                                bg.insert("seq", Json::Number(seq as f64));
                                ops.push(bg);
                            }
                        } else if let Some(raw_dest) = dest_url {
                            match apply_navigation_safety(
                                &raw_dest,
                                self.browser_state.https_only,
                                self.browser_state.strip_tracking,
                            ) {
                                Ok((safe_url, warn)) => {
                                    if let Some(w) = warn {
                                        ops.push(Self::warn_action(w));
                                    }
                                    let tab = self.browser_state.active_mut();
                                    let tab_id = tab.id;
                                    let is_priv = tab.is_private;
                                    tab.navigate(safe_url.clone(), Some(title));
                                    ops.push(Self::open_url_action(tab_id, safe_url, is_priv));
                                }
                                Err(e) => ops.push(Self::warn_action(e)),
                            }
                        }
                    }
                }
                ops.push(self.layout_action());
                ops.push(self.push_state_action());
            }
            "search_click" => {
                if let (Some(qid), Some(did), Some(url)) = (
                    msg.get("query_id").and_then(Json::as_u64),
                    msg.get("doc_id").and_then(Json::as_u64),
                    msg.get("url").and_then(Json::as_str),
                ) {
                    match apply_navigation_safety(
                        url,
                        self.browser_state.https_only,
                        self.browser_state.strip_tracking,
                    ) {
                        Ok((safe_url, warn)) => {
                            LIVE_SEARCH_SEQ.fetch_add(1, Ordering::Release);
                            self.active_search_seq = 0;
                            self.active_search_qid = 0;
                            if let Some(w) = warn {
                                ops.push(Self::warn_action(w));
                            }
                            let dwell = msg
                                .get("dwell_secs")
                                .and_then(Json::as_f64)
                                .unwrap_or(10.0)
                                .max(0.0);
                            let _ = self.search_engine.record_click(qid, did as u32, dwell);
                            self.search_dirty = true;
                            self.omni_focus = false;
                            self.tab_drawer_open = false;
                            let tab = self.browser_state.active_mut();
                            let tab_id = tab.id;
                            let is_priv = tab.is_private;
                            tab.navigate(safe_url.clone(), Some(safe_url.clone()));
                            ops.push(Self::open_url_action(tab_id, safe_url, is_priv));
                            ops.push(self.layout_action());
                            ops.push(self.push_state_action());
                        }
                        Err(e) => ops.push(Self::warn_action(e)),
                    }
                }
            }
            "search_rate" => {
                if let (Some(did), Some(rating)) = (
                    msg.get("doc_id").and_then(Json::as_u64),
                    msg.get("rating").and_then(Json::as_i64),
                ) {
                    let qid = msg.get("query_id").and_then(Json::as_u64);
                    let _ = self
                        .search_engine
                        .record_rating(qid, did as u32, if rating >= 0 { 1 } else { -1 });
                    self.search_dirty = true;
                }
                ops.push(self.push_state_action());
            }
            "set_search_engine" => {
                if let Some(id) = msg.get("id").and_then(Json::as_str)
                    && self.engines.set_default(id)
                {
                    self.engines_dirty = true;
                    ops.push(Self::bg_save_action());
                    ops.push(Self::status_action(format!(
                        "Default search engine: {}",
                        self.engines.active().name
                    )));
                }
                ops.push(self.push_state_action());
            }
            "add_search_engine" => {
                let name = msg.get("name").and_then(Json::as_str).unwrap_or("");
                let bang = msg.get("bang").and_then(Json::as_str).unwrap_or("");
                let tpl = msg.get("url_template").and_then(Json::as_str).unwrap_or("");
                let note = match self.engines.add_custom(name, bang, tpl) {
                    Ok(e) => {
                        self.engines_dirty = true;
                        ops.push(Self::bg_save_action());
                        format!("Added search engine '{}' (!{})", e.name, e.bang)
                    }
                    Err(err) => format!("Could not add engine: {err}"),
                };
                ops.push(Self::status_action(note));
                ops.push(self.push_state_action());
            }
            "remove_search_engine" => {
                if let Some(id) = msg.get("id").and_then(Json::as_str)
                    && self.engines.remove_custom(id)
                {
                    self.engines_dirty = true;
                    ops.push(Self::bg_save_action());
                }
                ops.push(self.push_state_action());
            }
            "new_tab" => {
                if let Some(cap) = self.capture_thumb_action() {
                    ops.push(cap);
                }
                self.browser_state.game_mode_open = false;
                self.tab_drawer_open = false;
                self.omni_focus = false;
                self.browser_state.open_tab(HOME_URL, "Cairn Home");
                ops.push(self.layout_action());
                ops.push(self.push_state_action());
            }
            "new_private_tab" => {
                if let Some(cap) = self.capture_thumb_action() {
                    ops.push(cap);
                }
                self.browser_state.game_mode_open = false;
                self.tab_drawer_open = false;
                self.omni_focus = false;
                self.browser_state.open_private_tab();
                ops.push(self.layout_action());
                ops.push(self.push_state_action());
            }
            "switch_tab" => {
                if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                    if let Some(cap) = self.capture_thumb_action() {
                        ops.push(cap);
                    }
                    self.browser_state.game_mode_open = false;
                    self.tab_drawer_open = false;
                    self.omni_focus = false;
                    self.browser_state.switch_tab(id);
                    ops.push(self.layout_action());
                    ops.push(self.push_state_action());
                }
            }
            "switch_tab_rel" => {
                let delta = msg.get("delta").and_then(Json::as_i64).unwrap_or(0);
                let len = self.browser_state.tabs.len();
                if delta != 0 && len > 1 {
                    let cur_id = self.browser_state.active().id;
                    if let Some(idx) = self.browser_state.tabs.iter().position(|t| t.id == cur_id) {
                        if let Some(cap) = self.capture_thumb_action() {
                            ops.push(cap);
                        }
                        let next_idx = (idx as i64 + delta).rem_euclid(len as i64) as usize;
                        let next_id = self.browser_state.tabs[next_idx].id;
                        self.browser_state.game_mode_open = false;
                        self.tab_drawer_open = false;
                        self.omni_focus = false;
                        self.browser_state.switch_tab(next_id);
                        ops.push(self.layout_action());
                        ops.push(self.push_state_action());
                    }
                }
            }
            "close_tab" => {
                if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                    if self.browser_state.close_tab(id) {
                        let mut o = Json::object();
                        o.insert("op", Json::String("close_tab".to_string()));
                        o.insert("tab_id", Json::Number(id as f64));
                        ops.push(o);
                    }
                    ops.push(self.layout_action());
                    ops.push(self.push_state_action());
                }
            }
            "go_back" => {
                let active = self.browser_state.active();
                if !active.is_internal() {
                    let mut o = Json::object();
                    o.insert("op", Json::String("android_go_back".to_string()));
                    o.insert("tab_id", Json::Number(active.id as f64));
                    ops.push(o);
                } else if self.browser_state.active_mut().go_back().is_some() {
                    ops.push(self.layout_action());
                    ops.push(self.push_state_action());
                }
            }
            "go_home" => {
                self.browser_state.game_mode_open = false;
                self.omni_focus = false;
                self.tab_drawer_open = false;
                let tab = self.browser_state.active_mut();
                tab.url = HOME_URL.to_string();
                tab.title = "Cairn Home".to_string();
                tab.history = vec![HOME_URL.to_string()];
                tab.history_index = 0;
                tab.is_game = false;
                tab.game_id = None;
                let mut o = Json::object();
                o.insert("op", Json::String("clear_tab_history".to_string()));
                o.insert("tab_id", Json::Number(tab.id as f64));
                ops.push(o);
                ops.push(self.layout_action());
                ops.push(self.push_state_action());
            }
            "go_forward" => {
                let active = self.browser_state.active();
                if !active.is_internal() {
                    let mut o = Json::object();
                    o.insert("op", Json::String("android_go_forward".to_string()));
                    o.insert("tab_id", Json::Number(active.id as f64));
                    ops.push(o);
                } else if let Some(url) = self.browser_state.active_mut().go_forward() {
                    let tab_id = self.browser_state.active().id;
                    let is_priv = self.browser_state.active().is_private;
                    if !url.starts_with("cairn://") {
                        ops.push(Self::open_url_action(tab_id, url, is_priv));
                    }
                    ops.push(self.layout_action());
                    ops.push(self.push_state_action());
                }
            }
            "reload" => {
                let mut o = Json::object();
                o.insert("op", Json::String("reload".to_string()));
                o.insert("tab_id", Json::Number(self.browser_state.active().id as f64));
                ops.push(o);
            }
            "tab_drawer" | "tabs_open" => {
                let open = msg.get("open").and_then(Json::as_bool).unwrap_or(false);
                if open && !self.tab_drawer_open {
                    if let Some(cap) = self.capture_thumb_action() {
                        ops.push(cap);
                    }
                    self.omni_focus = false;
                    self.suggest_open = false;
                    self.sheet_open = false;
                }
                self.tab_drawer_open = open;
                ops.push(self.layout_action());
                ops.push(self.push_state_action());
            }
            "sheet_open" => {
                self.sheet_open = msg.get("open").and_then(Json::as_bool).unwrap_or(false);
                ops.push(self.layout_action());
            }
            "toggle_theme" => {
                self.browser_state.theme = self.browser_state.theme.toggle();
                self.prefs_dirty = true;
                ops.push(Self::bg_save_action());
                ops.push(self.layout_action());
                ops.push(self.push_state_action());
            }
            "set_hand" => {
                if let Some(m) = msg.get("mode").and_then(Json::as_str) {
                    self.browser_state.hand_mode = HandMode::parse(m);
                    self.prefs_dirty = true;
                    ops.push(Self::bg_save_action());
                    ops.push(self.push_state_action());
                }
            }
            "toggle_motion" => {
                self.browser_state.smooth_120fps = !self.browser_state.smooth_120fps;
                self.prefs_dirty = true;
                ops.push(Self::bg_save_action());
                ops.push(self.push_state_action());
            }
            "toggle_https_only" => {
                self.browser_state.https_only = !self.browser_state.https_only;
                self.prefs_dirty = true;
                ops.push(Self::bg_save_action());
                ops.push(self.push_state_action());
            }
            "toggle_strip_tracking" => {
                self.browser_state.strip_tracking = !self.browser_state.strip_tracking;
                self.prefs_dirty = true;
                ops.push(Self::bg_save_action());
                ops.push(self.push_state_action());
            }
            "toggle_anti_fingerprint" => {
                self.browser_state.anti_fingerprint = !self.browser_state.anti_fingerprint;
                self.prefs_dirty = true;
                ops.push(Self::bg_save_action());
                ops.push(self.push_state_action());
            }
            "toggle_reject_cookies" => {
                self.browser_state.reject_cookies = !self.browser_state.reject_cookies;
                self.prefs_dirty = true;
                ops.push(Self::bg_save_action());
                ops.push(self.layout_action());
                ops.push(self.push_state_action());
            }
            "compact_wal" => {
                let reclaimed = self.search_engine.compact().unwrap_or(0);
                self.search_dirty = false;
                ops.push(Self::status_action(format!(
                    "Compacted Cairn WAL ({reclaimed} bytes reclaimed)."
                )));
                ops.push(self.push_state_action());
            }
            "clear_data" => {
                let removed = self.browser_state.close_private_tabs();
                self.browser_state.recent_searches.clear();
                self.prefs_dirty = true;
                ops.push(Self::bg_save_action());
                let mut o = Json::object();
                o.insert("op", Json::String("clear_private_data".to_string()));
                o.insert(
                    "tab_ids",
                    Json::Array(removed.into_iter().map(|id| Json::Number(id as f64)).collect()),
                );
                ops.push(o);
                ops.push(Self::status_action(
                    "Cleared recent searches & closed private tabs.".to_string(),
                ));
                ops.push(self.layout_action());
                ops.push(self.push_state_action());
            }
            "toggle_game_mode" => {
                let next_open = msg
                    .get("open")
                    .and_then(Json::as_bool)
                    .unwrap_or(!self.browser_state.game_mode_open);
                if next_open {
                    if let Some(cap) = self.capture_thumb_action() {
                        ops.push(cap);
                    }
                    self.sheet_open = false;
                    self.tab_drawer_open = false;
                    self.omni_focus = false;
                    self.suggest_open = false;
                    self.browser_state.fullscreen = false;
                }
                self.browser_state.game_mode_open = next_open;
                ops.push(self.layout_action());
                ops.push(self.push_state_action());
            }
            "set_loops" => {
                if let Some(k) = msg.get("loops").and_then(Json::as_u64) {
                    let clamped = (k as u8).clamp(1, 4);
                    self.search_engine.set_recurrent_loops(clamped);
                    self.search_dirty = true;
                    ops.push(Self::bg_save_action());
                    ops.push(Self::status_action(format!(
                        "Reasoning loops set to {clamped}×."
                    )));
                    ops.push(self.push_state_action());
                }
            }
            "add_game" => {
                let mut o = Json::object();
                o.insert("op", Json::String("bg_add_game".to_string()));
                o.insert(
                    "url",
                    Json::String(msg.get("url").and_then(Json::as_str).unwrap_or("").to_string()),
                );
                o.insert(
                    "title",
                    Json::String(msg.get("title").and_then(Json::as_str).unwrap_or("").to_string()),
                );
                o.insert(
                    "category",
                    Json::String(
                        msg.get("category")
                            .and_then(Json::as_str)
                            .unwrap_or("Custom")
                            .to_string(),
                    ),
                );
                ops.push(o);
            }
            "toggle_game_fav" => {
                if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                    let _ = self.games.toggle_favorite(id);
                    self.games_dirty = true;
                    ops.push(Self::bg_save_action());
                }
                ops.push(self.push_state_action());
            }
            "remove_game" => {
                if let Some(id) = msg.get("id").and_then(Json::as_u64)
                    && self.games.remove_game(id)
                {
                    self.games_dirty = true;
                    ops.push(Self::bg_save_action());
                }
                ops.push(self.push_state_action());
            }
            "launch_game" => {
                if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                    let fs_req = msg.get("fullscreen").and_then(Json::as_bool).unwrap_or(false);
                    if let Some(game) = self.games.mark_launched(id) {
                        self.games_dirty = true;
                        ops.push(Self::bg_save_action());
                        match apply_navigation_safety(
                            &game.url,
                            self.browser_state.https_only,
                            self.browser_state.strip_tracking,
                        ) {
                            Ok((safe_url, warn)) => {
                                if let Some(w) = warn {
                                    ops.push(Self::warn_action(w));
                                }
                                self.browser_state.game_mode_open = false;
                                self.omni_focus = false;
                                self.tab_drawer_open = false;
                                let tab_id = self.browser_state.open_game_tab(
                                    game.id,
                                    safe_url.clone(),
                                    game.title,
                                );
                                if fs_req {
                                    self.browser_state.fullscreen = true;
                                }
                                ops.push(Self::open_url_action(tab_id, safe_url, false));
                                ops.push(self.layout_action());
                                ops.push(self.push_state_action());
                            }
                            Err(e) => ops.push(Self::warn_action(e)),
                        }
                    }
                }
            }
            "toggle_fullscreen" | "set_fullscreen" => {
                self.browser_state.fullscreen = if kind == "set_fullscreen" {
                    msg.get("value").and_then(Json::as_bool).unwrap_or(false)
                } else {
                    !self.browser_state.fullscreen
                };
                ops.push(self.layout_action());
                ops.push(self.push_state_action());
            }
            "adblock_toggle" => {
                self.adblock.enabled = !self.adblock.enabled;
                self.adblock.dirty = true;
                ops.push(Self::bg_save_action());
                ops.push(self.push_state_action());
            }
            "adblock_toggle_source" => {
                if let Some(id) = msg.get("id").and_then(Json::as_str)
                    && let Some(src) = self.adblock.sources.get_mut(id)
                {
                    src.enabled = !src.enabled;
                    self.adblock.dirty = true;
                    ops.push(Self::bg_save_action());
                }
                ops.push(self.push_state_action());
            }
            "adblock_add_rule" => {
                if let Some(rule) = msg.get("rule").and_then(Json::as_str)
                    && self.adblock.add_custom_rule(rule)
                {
                    ops.push(Self::bg_save_action());
                } else if self.adblock.dirty {
                    ops.push(Self::bg_save_action());
                }
                ops.push(self.push_state_action());
            }
            "adblock_sync" => {
                let mut o = Json::object();
                o.insert("op", Json::String("bg_sync_adblock".to_string()));
                ops.push(o);
            }
            "crawl" => {
                if let Some(url) = msg.get("url").and_then(Json::as_str) {
                    let mut o = Json::object();
                    o.insert("op", Json::String("bg_crawl".to_string()));
                    o.insert("url", Json::String(url.to_string()));
                    ops.push(o);
                }
            }
            "seed_demo" => {
                let mut o = Json::object();
                o.insert("op", Json::String("bg_seed_demo".to_string()));
                ops.push(o);
            }
            "reset_learning" => {
                self.search_engine.reset_learning();
                self.search_dirty = true;
                ops.push(Self::bg_save_action());
                ops.push(Self::status_action("Search learning reset.".to_string()));
                ops.push(self.push_state_action());
            }
            "add_download" => {
                let url = msg.get("url").and_then(Json::as_str).unwrap_or("");
                let name = msg.get("filename").and_then(Json::as_str);
                let mime = msg.get("mime_type").and_then(Json::as_str).unwrap_or("");
                match self.downloads.enqueue(url, name, mime) {
                    Ok(entry) => {
                        self.downloads_dirty = true;
                        let mut dl = Json::object();
                        dl.insert("op", Json::String("android_download".to_string()));
                        dl.insert("id", Json::Number(entry.id as f64));
                        dl.insert("url", Json::String(entry.url));
                        dl.insert("filename", Json::String(entry.filename.clone()));
                        dl.insert("mime_type", Json::String(entry.mime_type));
                        ops.push(dl);
                        ops.push(Self::bg_save_action());
                        ops.push(Self::status_action(format!("Downloading {}…", entry.filename)));
                        ops.push(self.push_state_action());
                    }
                    Err(e) => ops.push(Self::warn_action(e)),
                }
            }
            "open_download" => {
                if let Some(id) = msg.get("id").and_then(Json::as_u64)
                    && let Some(entry) = self.downloads.find(id)
                {
                    let mut dl = Json::object();
                    dl.insert("op", Json::String("android_open_download".to_string()));
                    dl.insert("id", Json::Number(entry.id as f64));
                    dl.insert("dm_id", Json::Number(entry.android_dm_id as f64));
                    dl.insert("mime_type", Json::String(entry.mime_type.clone()));
                    dl.insert("content_uri", Json::String(entry.content_uri.clone()));
                    dl.insert("filename", Json::String(entry.filename.clone()));
                    ops.push(dl);
                }
            }
            "open_downloads_folder" => {
                let mut dl = Json::object();
                dl.insert("op", Json::String("android_open_downloads_folder".to_string()));
                ops.push(dl);
            }
            "cancel_download" => {
                if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                    if let Some(dm_id) = self.downloads.cancel(id) {
                        let mut dl = Json::object();
                        dl.insert("op", Json::String("android_cancel_download".to_string()));
                        dl.insert("dm_id", Json::Number(dm_id as f64));
                        ops.push(dl);
                    }
                    self.downloads_dirty = true;
                    ops.push(Self::bg_save_action());
                    ops.push(self.push_state_action());
                }
            }
            "retry_download" => {
                if let Some(id) = msg.get("id").and_then(Json::as_u64)
                    && let Some(entry) = self.downloads.reset_for_retry(id)
                {
                    self.downloads_dirty = true;
                    let mut dl = Json::object();
                    dl.insert("op", Json::String("android_download".to_string()));
                    dl.insert("id", Json::Number(entry.id as f64));
                    dl.insert("url", Json::String(entry.url));
                    dl.insert("filename", Json::String(entry.filename.clone()));
                    dl.insert("mime_type", Json::String(entry.mime_type));
                    ops.push(dl);
                    ops.push(Self::bg_save_action());
                    ops.push(Self::status_action(format!("Retrying {}…", entry.filename)));
                    ops.push(self.push_state_action());
                }
            }
            "remove_download" => {
                if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                    if let Some(dm_id) = self.downloads.remove(id) {
                        let mut dl = Json::object();
                        dl.insert("op", Json::String("android_remove_download".to_string()));
                        dl.insert("dm_id", Json::Number(dm_id as f64));
                        ops.push(dl);
                    }
                    self.downloads_dirty = true;
                    ops.push(Self::bg_save_action());
                    ops.push(self.push_state_action());
                }
            }
            "clear_completed_downloads" => {
                if self.downloads.clear_finished() > 0 {
                    self.downloads_dirty = true;
                    ops.push(Self::bg_save_action());
                }
                ops.push(self.push_state_action());
            }
            _ => {}
        }

        ops
    }
}

fn jstr(env: &mut JNIEnv, s: JString) -> String {
    env.get_string(&s).map(|v| v.into()).unwrap_or_default()
}

fn to_jstring(env: &JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map(|j| j.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn with_core<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut AppCore) -> R,
{
    let lock = CORE.get()?;
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    Some(f(&mut guard))
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeInit(
    mut env: JNIEnv,
    _cls: JClass,
    data_dir: JString,
) -> jstring {
    let dir = PathBuf::from(jstr(&mut env, data_dir));
    let _ = CORE.get_or_init(|| Mutex::new(AppCore::open(dir)));
    to_jstring(&env, &render_shell_document())
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeHandleIpc(
    mut env: JNIEnv,
    _cls: JClass,
    msg_json: JString,
) -> jstring {
    let raw = jstr(&mut env, msg_json);
    let ops = with_core(|c| c.handle_ipc(&raw)).unwrap_or_default();
    to_jstring(&env, &Json::Array(ops).to_json_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeStateJson(
    env: JNIEnv,
    _cls: JClass,
) -> jstring {
    let json = with_core(|c| c.state_json().to_json_string()).unwrap_or_else(|| "{}".to_string());
    to_jstring(&env, &json)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeShouldBlockUrl(
    mut env: JNIEnv,
    _cls: JClass,
    url: JString,
    page_host: JString,
) -> jboolean {
    let u = jstr(&mut env, url);
    let h = jstr(&mut env, page_host);
    let blocked = with_core(|c| {
        let host_opt = if h.is_empty() { None } else { Some(h.as_str()) };
        c.adblock.check_url(&u, host_opt).blocked
    })
    .unwrap_or(false);
    if blocked { JNI_TRUE } else { JNI_FALSE }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeCheckUrlSafety(
    mut env: JNIEnv,
    _cls: JClass,
    url: JString,
) -> jstring {
    let u = jstr(&mut env, url);
    let report = inspect_url_safety(&u);
    let mut o = Json::object();
    o.insert("safe", Json::Bool(report.safe_to_open));
    if let Some(w) = report.warning {
        o.insert("warning", Json::String(w));
    }
    to_jstring(&env, &o.to_json_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeCosmeticCssForHost(
    mut env: JNIEnv,
    _cls: JClass,
    host: JString,
) -> jstring {
    let h = jstr(&mut env, host);
    let css = with_core(|c| {
        if c.adblock.enabled {
            c.adblock.cosmetic_css_for_host(&h)
        } else {
            String::new()
        }
    })
    .unwrap_or_default();
    to_jstring(&env, &css)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeShieldJsForHost(
    mut env: JNIEnv,
    _cls: JClass,
    host: JString,
    reject_cookies: jboolean,
) -> jstring {
    let h = jstr(&mut env, host);
    let rej = reject_cookies == JNI_TRUE;
    let js = with_core(|c| {
        let (blocked_json, allow_json) = c.adblock.compact_domains_json(8_000);
        let extra_css = if c.adblock.enabled {
            c.adblock.cosmetic_css_for_host(&h)
        } else {
            String::new()
        };
        build_shield_js(
            &extra_css,
            &blocked_json,
            &allow_json,
            c.adblock.enabled,
            c.browser_state.anti_fingerprint,
            rej,
            &h,
            false,
        )
    })
    .unwrap_or_default();
    to_jstring(&env, &js)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeAdblockNeedsSync(
    _env: JNIEnv,
    _cls: JClass,
) -> jboolean {
    let needs = with_core(|c| c.adblock.needs_auto_sync()).unwrap_or(false);
    if needs { JNI_TRUE } else { JNI_FALSE }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeShouldBlockMainFrame(
    mut env: JNIEnv,
    _cls: JClass,
    url: JString,
) -> jboolean {
    let u = jstr(&mut env, url);
    let blocked = with_core(|c| c.adblock.check_main_frame_url(&u).blocked).unwrap_or(false);
    if blocked { JNI_TRUE } else { JNI_FALSE }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeBlockedCount(
    _env: JNIEnv,
    _cls: JClass,
) -> jlong {
    with_core(|c| c.adblock.blocked_count as jlong).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeOnNavigated(
    mut env: JNIEnv,
    _cls: JClass,
    tab_id: jlong,
    url: JString,
) {
    let u = jstr(&mut env, url);
    let _ = with_core(|c| {
        if let Some(t) = c
            .browser_state
            .tabs
            .iter_mut()
            .find(|t| t.id == tab_id.max(0) as u64)
        {
            t.sync_url(u);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeOnTitle(
    mut env: JNIEnv,
    _cls: JClass,
    tab_id: jlong,
    title: JString,
) {
    let title_s = jstr(&mut env, title);
    let _ = with_core(|c| {
        if let Some(t) = c
            .browser_state
            .tabs
            .iter_mut()
            .find(|t| t.id == tab_id.max(0) as u64)
        {
            t.title = title_s;
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeSyncAdblock(
    env: JNIEnv,
    _cls: JClass,
) -> jstring {
    let Some(targets) = with_core(|c| c.adblock.enabled_sources()) else {
        return to_jstring(&env, "Core not initialized");
    };
    // Perform all 23 filter list downloads outside CORE mutex so WebView adblocking & UI stay instant.
    let drained = AdBlockEngine::fetch_sources(targets);
    let Some((summary, total_rules, cache_opt, ab_path)) = with_core(|c| {
        let s = c.adblock.apply_fetched_lists(drained);
        (
            s,
            c.adblock.total_rules(),
            c.adblock.take_dirty_cache_payload(),
            c.adblock_path.clone(),
        )
    }) else {
        return to_jstring(&env, "Core not initialized");
    };
    if let Some(payload) = cache_opt
        && AdBlockEngine::write_cache_atomic(&ab_path, &payload).is_err()
    {
        let _ = with_core(|c| {
            c.adblock.dirty = true;
        });
    }
    let msg = format!(
        "Synced {}/{} filter lists — {} unique rules active.",
        summary.sources_succeeded, summary.sources_attempted, total_rules
    );
    to_jstring(&env, &msg)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeAddGame(
    mut env: JNIEnv,
    _cls: JClass,
    url: JString,
    title: JString,
    category: JString,
) -> jstring {
    let u = jstr(&mut env, url);
    let t = jstr(&mut env, title);
    let cat = jstr(&mut env, category);
    let canon = match normalize_safe_game_url(&u)
        .and_then(|norm| cairn_search::url::ParsedUrl::parse(&norm).map(|p| p.canonical()))
    {
        Ok(c) => c,
        Err(e) => return to_jstring(&env, &format!("Could not add game: {e}")),
    };
    // Fetch page title & description outside CORE mutex so UI never freezes on slow game hosts.
    let (fetched_title, fetched_desc) = fetch_page_title_and_desc(&canon);
    let title_opt = if t.trim().is_empty() {
        fetched_title.as_deref()
    } else {
        Some(t.as_str())
    };
    let cat_s = if cat.is_empty() { "Custom" } else { &cat };
    let snapshot = with_core(|c| {
        let res = c
            .games
            .add_game_offline(&canon, title_opt, fetched_desc.as_deref(), cat_s);
        match res {
            Ok(g) => {
                let payload = c.games.to_json().to_pretty_string();
                c.games_dirty = false;
                Ok((g.title, payload, c.games_path.clone()))
            }
            Err(e) => Err(e),
        }
    });
    let msg = match snapshot {
        Some(Ok((title_added, payload, games_path))) => {
            if atomic_write_file(&games_path, &payload, "games.tmp").is_err() {
                let _ = with_core(|c| {
                    c.games_dirty = true;
                });
            }
            format!("Added game: {title_added}")
        }
        Some(Err(e)) => format!("Could not add game: {e}"),
        None => "Core not initialized".to_string(),
    };
    to_jstring(&env, &msg)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeCrawl(
    mut env: JNIEnv,
    _cls: JClass,
    url: JString,
) -> jstring {
    let u = jstr(&mut env, url);
    let Some((priorities, validators)) = with_core(|c| c.search_engine.prepare_crawl()) else {
        return to_jstring(&env, "Core not initialized");
    };
    // Crawl network pages completely outside CORE mutex.
    let rep = crawl_with_validators(&[u], &CrawlConfig::default(), &priorities, &validators);
    let msg = with_core(|c| {
        c.search_engine.apply_crawl_report(&rep);
        if c.search_engine.save().is_ok() {
            c.search_dirty = false;
        }
        format!(
            "Crawled {} pages ({} 304 skipped, {} sitemap URLs, {} total indexed).",
            rep.pages_indexed,
            rep.not_modified_skipped,
            rep.sitemap_urls_found,
            c.search_engine.index.doc_count()
        )
    })
    .unwrap_or_else(|| "Core not initialized".to_string());
    to_jstring(&env, &msg)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeSeedDemo(
    env: JNIEnv,
    _cls: JClass,
) -> jstring {
    let site = match start_demo_site() {
        Ok(s) => s,
        Err(e) => return to_jstring(&env, &format!("Demo crawl error: {e}")),
    };
    let Some((priorities, validators)) = with_core(|c| c.search_engine.prepare_crawl()) else {
        return to_jstring(&env, "Core not initialized");
    };
    let cfg = CrawlConfig {
        max_pages: 30,
        max_depth: 3,
        threads: 4,
        politeness_delay: Duration::from_millis(2),
        ..CrawlConfig::default()
    };
    // Crawl demo site outside CORE mutex.
    let rep = crawl_with_validators(
        std::slice::from_ref(&site.base_url),
        &cfg,
        &priorities,
        &validators,
    );
    let msg = with_core(|c| {
        c.search_engine.apply_crawl_report(&rep);
        if c.search_engine.save().is_ok() {
            c.search_dirty = false;
        }
        format!(
            "Loaded demo web index: {} pages indexed ({} sitemap URLs).",
            rep.pages_indexed, rep.sitemap_urls_found
        )
    })
    .unwrap_or_else(|| "Core not initialized".to_string());
    to_jstring(&env, &msg)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeLiveSearch(
    mut env: JNIEnv,
    _cls: JClass,
    query: JString,
    seq: jlong,
) -> jstring {
    let q = jstr(&mut env, query);
    let seq_u64 = seq.max(0) as u64;
    if seq_u64 > 0 && LIVE_SEARCH_SEQ.load(Ordering::Acquire) != seq_u64 {
        return to_jstring(&env, "");
    }
    // Perform network I/O outside CORE mutex so the 120 Hz UI thread never blocks!
    let live_hits = cairn_search::live_keyword_search(&q, 16);
    if seq_u64 > 0 && LIVE_SEARCH_SEQ.load(Ordering::Acquire) != seq_u64 {
        return to_jstring(&env, "");
    }
    let seq_num = seq_u64 as f64;
    let json = with_core(|c| {
        if seq_u64 > 0 && c.active_search_seq != seq_u64 {
            return String::new();
        }
        // Store strictly in query-keyed live cache; never pollute the permanent BM25F index.
        let qid = if c.active_search_qid > 0 {
            Some(c.active_search_qid)
        } else {
            None
        };
        let resp = c
            .search_engine
            .apply_live_results_for_query(qid, &q, &live_hits, 16, true);
        let mut payload = CairnEngine::search_response_json(&resp, true);
        payload.insert("searching_live", Json::Bool(false));
        payload.insert("seq", Json::Number(seq_num));
        payload.insert("from_bg", Json::Bool(true));
        payload.to_json_string()
    })
    .unwrap_or_default();
    to_jstring(&env, &json)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeDownloadsJson(
    env: JNIEnv,
    _cls: JClass,
) -> jstring {
    let json = with_core(|c| c.downloads.to_json().to_json_string())
        .unwrap_or_else(|| "{\"next_id\":1,\"active_count\":0,\"items\":[]}".to_string());
    to_jstring(&env, &json)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeEnqueueDownload(
    mut env: JNIEnv,
    _cls: JClass,
    url: JString,
    filename: JString,
    mime_type: JString,
) -> jstring {
    let u = jstr(&mut env, url);
    let f = jstr(&mut env, filename);
    let m = jstr(&mut env, mime_type);
    let f_opt = if f.trim().is_empty() { None } else { Some(f.as_str()) };
    let res = with_core(|c| match c.downloads.enqueue(&u, f_opt, &m) {
        Ok(entry) => {
            c.downloads_dirty = true;
            let mut o = Json::object();
            o.insert("ok", Json::Bool(true));
            o.insert("id", Json::Number(entry.id as f64));
            o.insert("url", Json::String(entry.url));
            o.insert("filename", Json::String(entry.filename));
            o.insert("mime_type", Json::String(entry.mime_type));
            o.to_json_string()
        }
        Err(e) => {
            let mut o = Json::object();
            o.insert("ok", Json::Bool(false));
            o.insert("error", Json::String(e));
            o.to_json_string()
        }
    })
    .unwrap_or_else(|| "{\"ok\":false,\"error\":\"Core not initialized\"}".to_string());
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeAttachDownloadDmId(
    _env: JNIEnv,
    _cls: JClass,
    id: jlong,
    dm_id: jlong,
) {
    let _ = with_core(|c| {
        if c.downloads.attach_android_dm_id(id.max(0) as u64, dm_id) {
            c.downloads_dirty = true;
        }
    });
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeUpdateDownload(
    mut env: JNIEnv,
    _cls: JClass,
    id: jlong,
    dm_id: jlong,
    status: JString,
    downloaded_bytes: jlong,
    total_bytes: jlong,
    local_path: JString,
    content_uri: JString,
    error: JString,
) -> jboolean {
    let st = DownloadStatus::parse(&jstr(&mut env, status));
    let lp = jstr(&mut env, local_path);
    let cu = jstr(&mut env, content_uri);
    let err = jstr(&mut env, error);
    let changed = with_core(|c| {
        let ch = c.downloads.update_progress(
            id.max(0) as u64,
            dm_id,
            st,
            downloaded_bytes.max(0) as u64,
            total_bytes.max(0) as u64,
            &lp,
            &cu,
            &err,
        );
        if ch {
            c.downloads_dirty = true;
        }
        ch
    })
    .unwrap_or(false);
    if changed { JNI_TRUE } else { JNI_FALSE }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_dev_cairn_browser_MainActivity_nativeSaveAll(
    _env: JNIEnv,
    _cls: JClass,
) {
    let Some((prefs_opt, games_opt, engines_opt, downloads_opt, adblock_opt, do_search_save)) = with_core(|c| {
        let prefs = if c.prefs_dirty {
            c.prefs_dirty = false;
            Some((c.prefs_path.clone(), c.browser_state.prefs_json_string()))
        } else {
            None
        };
        let games = if c.games_dirty {
            c.games_dirty = false;
            Some((c.games_path.clone(), c.games.to_json().to_pretty_string()))
        } else {
            None
        };
        let engines = if c.engines_dirty {
            c.engines_dirty = false;
            Some((c.engines_path.clone(), c.engines.to_json().to_pretty_string()))
        } else {
            None
        };
        let downloads = if c.downloads_dirty {
            c.downloads_dirty = false;
            Some((c.downloads_path.clone(), c.downloads.to_json().to_pretty_string()))
        } else {
            None
        };
        let ab = c
            .adblock
            .take_dirty_cache_payload()
            .map(|payload| (c.adblock_path.clone(), payload));
        let search = c.search_dirty;
        if search {
            c.search_dirty = false;
        }
        (prefs, games, engines, downloads, ab, search)
    }) else {
        return;
    };

    if let Some((path, body)) = prefs_opt
        && atomic_write_file(&path, &body, "prefs.tmp").is_err()
    {
        let _ = with_core(|c| {
            c.prefs_dirty = true;
        });
    }
    if let Some((path, body)) = games_opt
        && atomic_write_file(&path, &body, "games.tmp").is_err()
    {
        let _ = with_core(|c| {
            c.games_dirty = true;
        });
    }
    if let Some((path, body)) = engines_opt
        && atomic_write_file(&path, &body, "eng.tmp").is_err()
    {
        let _ = with_core(|c| {
            c.engines_dirty = true;
        });
    }
    if let Some((path, body)) = downloads_opt
        && atomic_write_file(&path, &body, "dl.tmp").is_err()
    {
        let _ = with_core(|c| {
            c.downloads_dirty = true;
        });
    }
    if let Some((path, body)) = adblock_opt
        && AdBlockEngine::write_cache_atomic(&path, &body).is_err()
    {
        let _ = with_core(|c| {
            c.adblock.dirty = true;
        });
    }
    if do_search_save {
        let ok = with_core(|c| c.search_engine.save().is_ok()).unwrap_or(false);
        if !ok {
            let _ = with_core(|c| {
                c.search_dirty = true;
            });
        }
    }
}
