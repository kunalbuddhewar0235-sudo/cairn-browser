//! Browser tab model, one-handed ergonomics config, pure dark/light theme,
//! and Cairn Search omnibox routing.

use std::fs;
use std::path::{Path, PathBuf};

use cairn_search::inspect_url_safety;
use cairn_search::json::Json;
use cairn_search::url::ParsedUrl;

pub const HOME_URL: &str = "cairn://home";
pub const GAMES_URL: &str = "cairn://games";

/// Strict pure OLED dark (`#000000`) or pure light (`#FFFFFF`) theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    PureDark,
    PureLight,
}

impl Theme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PureDark => "dark",
            Self::PureLight => "light",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::PureDark => Self::PureLight,
            Self::PureLight => Self::PureDark,
        }
    }
}

/// One-handed thumb-zone alignment for the bottom dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandMode {
    Right,
    Left,
    Center,
}

impl HandMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Left => "left",
            Self::Center => "center",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "left" => Self::Left,
            "center" => Self::Center,
            _ => Self::Right,
        }
    }
}

/// Browser tab state with per-tab navigation history.
#[derive(Debug, Clone)]
pub struct Tab {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub history: Vec<String>,
    pub history_index: usize,
    pub is_game: bool,
    pub game_id: Option<u64>,
    pub is_private: bool,
    pub loading: bool,
}

impl Tab {
    pub fn new(id: u64, url: impl Into<String>, title: impl Into<String>) -> Self {
        let u = url.into();
        Self {
            id,
            title: title.into(),
            history: vec![u.clone()],
            history_index: 0,
            url: u,
            is_game: false,
            game_id: None,
            is_private: false,
            loading: false,
        }
    }

    pub fn is_internal(&self) -> bool {
        self.url.starts_with("cairn://")
    }

    pub fn can_go_back(&self) -> bool {
        self.history_index > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.history_index + 1 < self.history.len()
    }

    pub fn navigate(&mut self, url: String, title: Option<String>) {
        if self.history_index + 1 < self.history.len() {
            self.history.truncate(self.history_index + 1);
        }
        if self.url != url {
            self.history.push(url.clone());
            self.history_index = self.history.len() - 1;
        }
        self.url = url;
        if let Some(t) = title {
            self.title = t;
        }
    }

    /// Sync the tab URL reported by WebView callbacks (`onPageStarted`, `onPageFinished`,
    /// `doUpdateVisitedHistory`) without wiping forward history on trailing-slash/duplicate updates.
    pub fn sync_url(&mut self, url: String) {
        let cur_norm = normalize_history_key(&self.url);
        let new_norm = normalize_history_key(&url);
        if cur_norm == new_norm {
            self.url = url;
            if let Some(slot) = self.history.get_mut(self.history_index) {
                *slot = self.url.clone();
            }
            return;
        }
        // Ignore transient consent wall bounce URLs in history mirror.
        if is_consent_bounce_url(&url) {
            self.url = url;
            return;
        }
        // If WebView reported the previous or next history entry (e.g. swipe gesture / OS back),
        // move history_index instead of truncating forward stack.
        if self.history_index > 0
            && normalize_history_key(&self.history[self.history_index - 1]) == new_norm
        {
            self.history_index -= 1;
            self.url = url;
            self.history[self.history_index] = self.url.clone();
            return;
        }
        if self.history_index + 1 < self.history.len()
            && normalize_history_key(&self.history[self.history_index + 1]) == new_norm
        {
            self.history_index += 1;
            self.url = url;
            self.history[self.history_index] = self.url.clone();
            return;
        }
        self.navigate(url, None);
    }

    pub fn go_back(&mut self) -> Option<String> {
        if self.can_go_back() {
            self.history_index -= 1;
            self.url = self.history[self.history_index].clone();
            Some(self.url.clone())
        } else {
            None
        }
    }

    pub fn go_forward(&mut self) -> Option<String> {
        if self.can_go_forward() {
            self.history_index += 1;
            self.url = self.history[self.history_index].clone();
            Some(self.url.clone())
        } else {
            None
        }
    }
}

fn is_consent_bounce_url(url: &str) -> bool {
    let low = url.to_ascii_lowercase();
    low.starts_with("https://consent.youtube.com/")
        || low.starts_with("http://consent.youtube.com/")
        || low.starts_with("https://consent.google.")
        || low.starts_with("http://consent.google.")
}

fn normalize_history_key(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    let low = trimmed.to_ascii_lowercase();
    if let Some(rest) = low.strip_prefix("https://m.youtube.com") {
        return format!("https://youtube.com{rest}");
    }
    if let Some(rest) = low.strip_prefix("https://www.youtube.com") {
        return format!("https://youtube.com{rest}");
    }
    if let Some(rest) = low.strip_prefix("http://m.youtube.com") {
        return format!("https://youtube.com{rest}");
    }
    if let Some(rest) = low.strip_prefix("http://www.youtube.com") {
        return format!("https://youtube.com{rest}");
    }
    low
}

/// Top-level persistent browser state.
#[derive(Debug, Clone)]
pub struct BrowserState {
    pub next_tab_id: u64,
    pub tabs: Vec<Tab>,
    pub active_tab: usize,
    pub theme: Theme,
    pub hand_mode: HandMode,
    pub one_hand_bottom_bar: bool,
    pub smooth_120fps: bool,
    pub https_only: bool,
    pub strip_tracking: bool,
    pub anti_fingerprint: bool,
    pub reject_cookies: bool,
    pub game_mode_open: bool,
    pub fullscreen: bool,
    pub recent_searches: Vec<String>,
}

impl BrowserState {
    pub fn new(_data_dir: PathBuf) -> Self {
        let initial = Tab::new(1, HOME_URL, "Cairn Home");
        Self {
            next_tab_id: 2,
            tabs: vec![initial],
            active_tab: 0,
            theme: Theme::PureDark,
            hand_mode: HandMode::Right,
            one_hand_bottom_bar: true,
            smooth_120fps: true,
            https_only: true,
            strip_tracking: true,
            anti_fingerprint: true,
            reject_cookies: true,
            game_mode_open: false,
            fullscreen: false,
            recent_searches: Vec::new(),
        }
    }

    pub fn active(&self) -> &Tab {
        &self.tabs[self.active_tab.min(self.tabs.len() - 1)]
    }

    pub fn active_mut(&mut self) -> &mut Tab {
        let idx = self.active_tab.min(self.tabs.len() - 1);
        &mut self.tabs[idx]
    }

    pub fn open_tab(&mut self, url: impl Into<String>, title: impl Into<String>) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id = self.next_tab_id.saturating_add(1);
        self.tabs.push(Tab::new(id, url, title));
        self.active_tab = self.tabs.len() - 1;
        id
    }

    pub fn open_private_tab(&mut self) -> u64 {
        let id = self.open_tab(HOME_URL, "Private Tab");
        self.active_mut().is_private = true;
        id
    }

    pub fn open_game_tab(&mut self, game_id: u64, url: String, title: String) -> u64 {
        if let Some(idx) = self.tabs.iter().position(|t| t.game_id == Some(game_id)) {
            self.active_tab = idx;
            return self.tabs[idx].id;
        }
        let id = self.open_tab(url, title);
        let tab = self.active_mut();
        tab.is_game = true;
        tab.game_id = Some(game_id);
        id
    }

    pub fn switch_tab(&mut self, tab_id: u64) -> Option<usize> {
        let idx = self.tabs.iter().position(|t| t.id == tab_id)?;
        self.active_tab = idx;
        Some(idx)
    }

    pub fn close_tab(&mut self, tab_id: u64) -> bool {
        let Some(idx) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return false;
        };
        if self.tabs.len() == 1 {
            self.tabs[0] = Tab::new(self.tabs[0].id, HOME_URL, "Cairn Home");
            self.active_tab = 0;
            return false;
        }
        self.tabs.remove(idx);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        true
    }

    /// Close all private tabs and return their removed tab IDs (for WebView cleanup).
    pub fn close_private_tabs(&mut self) -> Vec<u64> {
        let removed: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| t.is_private)
            .map(|t| t.id)
            .collect();
        self.tabs.retain(|t| !t.is_private);
        if self.tabs.is_empty() {
            let id = self.next_tab_id;
            self.next_tab_id = self.next_tab_id.saturating_add(1);
            self.tabs.push(Tab::new(id, HOME_URL, "Cairn Home"));
        }
        self.active_tab = self.active_tab.min(self.tabs.len() - 1);
        removed
    }

    pub fn push_recent_search(&mut self, q: &str) {
        if self.active().is_private {
            return;
        }
        let trimmed = q.trim();
        if trimmed.is_empty() {
            return;
        }
        self.recent_searches.retain(|s| s != trimmed);
        self.recent_searches.insert(0, trimmed.to_string());
        self.recent_searches.truncate(12);
    }

    pub fn prefs_json_string(&self) -> String {
        let mut o = Json::object();
        o.insert("theme", Json::String(self.theme.as_str().to_string()));
        o.insert("hand_mode", Json::String(self.hand_mode.as_str().to_string()));
        o.insert("one_hand_bottom_bar", Json::Bool(self.one_hand_bottom_bar));
        o.insert("smooth_120fps", Json::Bool(self.smooth_120fps));
        o.insert("https_only", Json::Bool(self.https_only));
        o.insert("strip_tracking", Json::Bool(self.strip_tracking));
        o.insert("anti_fingerprint", Json::Bool(self.anti_fingerprint));
        o.insert("reject_cookies", Json::Bool(self.reject_cookies));
        o.insert(
            "recent_searches",
            Json::Array(
                self.recent_searches
                    .iter()
                    .map(|s| Json::String(s.clone()))
                    .collect(),
            ),
        );
        o.to_pretty_string()
    }

    pub fn save_prefs(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(path, self.prefs_json_string())
            .map_err(|e| format!("failed to save prefs: {e}"))
    }

    pub fn load_prefs(&mut self, path: &Path) {
        let Ok(raw) = fs::read_to_string(path) else {
            return;
        };
        let Ok(json) = Json::parse(&raw) else {
            return;
        };
        if let Some(t) = json.get("theme").and_then(Json::as_str) {
            self.theme = if t == "light" {
                Theme::PureLight
            } else {
                Theme::PureDark
            };
        }
        if let Some(h) = json.get("hand_mode").and_then(Json::as_str) {
            self.hand_mode = HandMode::parse(h);
        }
        if let Some(b) = json.get("one_hand_bottom_bar").and_then(Json::as_bool) {
            self.one_hand_bottom_bar = b;
        }
        if let Some(f) = json.get("smooth_120fps").and_then(Json::as_bool) {
            self.smooth_120fps = f;
        }
        if let Some(v) = json.get("https_only").and_then(Json::as_bool) {
            self.https_only = v;
        }
        if let Some(v) = json.get("strip_tracking").and_then(Json::as_bool) {
            self.strip_tracking = v;
        }
        if let Some(v) = json.get("anti_fingerprint").and_then(Json::as_bool) {
            self.anti_fingerprint = v;
        }
        if let Some(v) = json.get("reject_cookies").and_then(Json::as_bool) {
            self.reject_cookies = v;
        }
        if let Some(arr) = json.get("recent_searches").and_then(Json::as_array) {
            self.recent_searches = arr
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_string)
                .take(12)
                .collect();
        }
    }

    pub fn tabs_json(&self) -> Json {
        Json::Array(
            self.tabs
                .iter()
                .enumerate()
                .map(|(idx, t)| {
                    let mut o = Json::object();
                    o.insert("id", Json::Number(t.id as f64));
                    o.insert("title", Json::String(t.title.clone()));
                    o.insert("url", Json::String(t.url.clone()));
                    o.insert("active", Json::Bool(idx == self.active_tab));
                    o.insert("is_game", Json::Bool(t.is_game));
                    o.insert("is_private", Json::Bool(t.is_private));
                    o.insert("is_internal", Json::Bool(t.is_internal()));
                    o.insert("can_back", Json::Bool(t.can_go_back()));
                    o.insert("can_forward", Json::Bool(t.can_go_forward()));
                    o.insert("loading", Json::Bool(t.loading));
                    o
                })
                .collect(),
        )
    }
}

/// Classify omnibox input into an internal view, direct URL navigation, blocked unsafe scheme, or search query.
pub enum OmniboxAction {
    Navigate(String),
    Search(String),
    Internal(&'static str),
    Blocked(String),
}

pub fn classify_omnibox(input: &str) -> OmniboxAction {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed == HOME_URL {
        return OmniboxAction::Internal(HOME_URL);
    }
    if trimmed == GAMES_URL {
        return OmniboxAction::Internal(GAMES_URL);
    }
    let lower = trimmed.to_ascii_lowercase();
    for bad in ["javascript:", "vbscript:", "data:", "file:", "blob:"] {
        if lower.starts_with(bad) {
            return OmniboxAction::Blocked(format!("Blocked unsafe scheme '{bad}'"));
        }
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let safety = inspect_url_safety(trimmed);
        if !safety.safe_to_open {
            return OmniboxAction::Blocked(
                safety.warning.unwrap_or_else(|| "Blocked unsafe URL".to_string()),
            );
        }
        return OmniboxAction::Navigate(trimmed.to_string());
    }
    if !trimmed.contains(' ') && trimmed.contains('.') && !trimmed.starts_with('!') {
        let candidate = format!("https://{trimmed}");
        if let Ok(u) = ParsedUrl::parse(&candidate)
            && u.host.split('.').next_back().is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        {
            return OmniboxAction::Navigate(candidate);
        }
    }
    OmniboxAction::Search(trimmed.to_string())
}

/// Strip common analytics/tracking query parameters while preserving `#fragments`,
/// original parameter order, and path slashes (so SPAs and redirect URLs keep working).
fn strip_tracking_params_preserving_url(url: &str) -> String {
    let (without_frag, frag) = match url.split_once('#') {
        Some((before, f)) => (before, Some(f)),
        None => (url, None),
    };
    let (base, query_opt) = match without_frag.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (without_frag, None),
    };
    let mut out = base.to_string();
    if let Some(q) = query_opt {
        let kept: Vec<&str> = q
            .split('&')
            .filter(|pair| !pair.is_empty())
            .filter(|pair| {
                let key = pair
                    .split_once('=')
                    .map(|(k, _)| k)
                    .unwrap_or(*pair)
                    .to_ascii_lowercase();
                !(key.starts_with("utm_")
                    || matches!(
                        key.as_str(),
                        "fbclid" | "gclid" | "msclkid" | "mc_cid" | "mc_eid" | "ref_src"
                    ))
            })
            .collect();
        if !kept.is_empty() {
            out.push('?');
            out.push_str(&kept.join("&"));
        }
    }
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// Validate a URL with `inspect_url_safety`, optionally upgrade `http://` -> `https://` (except loopback),
/// and optionally strip tracking query parameters while keeping `#fragments` and query order intact.
/// Returns `Ok((safe_url, optional_warning))` or `Err(block_reason)`.
pub fn apply_navigation_safety(
    raw: &str,
    https_only: bool,
    strip_tracking: bool,
) -> Result<(String, Option<String>), String> {
    let trimmed = raw.trim();
    let safety = inspect_url_safety(trimmed);
    if !safety.safe_to_open {
        return Err(safety.warning.unwrap_or_else(|| "Blocked unsafe URL".to_string()));
    }
    let parsed = ParsedUrl::parse(trimmed)?;
    let is_loopback = matches!(parsed.host.as_str(), "localhost" | "127.0.0.1" | "[::1]");
    let mut candidate = trimmed.to_string();

    if https_only
        && parsed.scheme == "http"
        && !is_loopback
        && let Some(rest) = trimmed.get(7..)
    {
        candidate = format!("https://{rest}");
    }

    let final_url = if strip_tracking {
        strip_tracking_params_preserving_url(&candidate)
    } else {
        candidate
    };
    Ok((final_url, safety.warning))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omnibox_routes_urls_queries_and_blocks_unsafe_schemes() {
        assert!(matches!(
            classify_omnibox("https://play2048.co/"),
            OmniboxAction::Navigate(_)
        ));
        assert!(matches!(
            classify_omnibox("lichess.org"),
            OmniboxAction::Navigate(_)
        ));
        assert!(matches!(
            classify_omnibox("rust async search engine"),
            OmniboxAction::Search(_)
        ));
        assert!(matches!(
            classify_omnibox("!ddg rust.org"),
            OmniboxAction::Search(_)
        ));
        assert!(matches!(
            classify_omnibox("cairn://games"),
            OmniboxAction::Internal(GAMES_URL)
        ));
        assert!(matches!(
            classify_omnibox("javascript:alert(1)"),
            OmniboxAction::Blocked(_)
        ));
        assert!(matches!(
            classify_omnibox("file:///etc/passwd"),
            OmniboxAction::Blocked(_)
        ));
        assert!(matches!(
            classify_omnibox("data:text/html,hi"),
            OmniboxAction::Blocked(_)
        ));
    }

    #[test]
    fn navigation_safety_upgrades_https_strips_tracking_and_warns_punycode() {
        let (u, warn) = apply_navigation_safety(
            "http://example.com/page?utm_source=ads&id=42#section-2",
            true,
            true,
        )
        .unwrap();
        assert_eq!(u, "https://example.com/page?id=42#section-2");
        assert!(warn.is_none());

        let (kept, _) = apply_navigation_safety(
            "http://example.com/page?utm_source=ads&id=42",
            true,
            false,
        )
        .unwrap();
        assert_eq!(kept, "https://example.com/page?utm_source=ads&id=42");

        let (ordered, _) = apply_navigation_safety(
            "https://example.com/redirect/https://other.test?z=1&utm_campaign=x&a=2#top",
            true,
            true,
        )
        .unwrap();
        assert_eq!(ordered, "https://example.com/redirect/https://other.test?z=1&a=2#top");

        let (local, _) = apply_navigation_safety("http://127.0.0.1:8080/api", true, true).unwrap();
        assert_eq!(local, "http://127.0.0.1:8080/api");

        let (_, puny_warn) =
            apply_navigation_safety("https://xn--pple-43d.com/", true, true).unwrap();
        assert!(puny_warn.is_some());

        assert!(apply_navigation_safety("javascript:alert(1)", true, true).is_err());
    }

    #[test]
    fn tab_history_private_tabs_and_closing() {
        let mut st = BrowserState::new(PathBuf::from("/tmp"));
        let p = st.open_private_tab();
        assert!(st.active().is_private);
        st.push_recent_search("secret query");
        assert!(st.recent_searches.is_empty());
        let removed = st.close_private_tabs();
        assert_eq!(removed, vec![p]);

        let t2 = st.open_tab("https://example.com", "Example");
        assert_eq!(st.tabs.len(), 2);
        st.active_mut()
            .navigate("https://lichess.org".to_string(), Some("Lichess".to_string()));
        assert_eq!(st.active_mut().go_back().as_deref(), Some("https://example.com"));
        // Trailing slash callback must NOT wipe forward history!
        st.active_mut().sync_url("https://example.com/".to_string());
        assert!(st.active().can_go_forward());
        assert_eq!(st.active_mut().go_forward().as_deref(), Some("https://lichess.org"));
        // YouTube m./www. swaps and consent bounce pages must not duplicate history.
        st.active_mut()
            .navigate("https://www.youtube.com/watch?v=abc".to_string(), None);
        let hist_len = st.active().history.len();
        st.active_mut()
            .sync_url("https://m.youtube.com/watch?v=abc/".to_string());
        st.active_mut()
            .sync_url("https://consent.youtube.com/m?continue=https://m.youtube.com".to_string());
        assert_eq!(st.active().history.len(), hist_len);
        assert!(st.close_tab(t2));
        assert_eq!(st.tabs.len(), 1);
    }
}
