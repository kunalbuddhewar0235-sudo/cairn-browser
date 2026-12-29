//! Browser tab model, one-handed ergonomics config, pure dark/light theme,
//! and Cairn Search omnibox routing.

use std::fs;
use std::path::{Path, PathBuf};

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

    pub fn push_recent_search(&mut self, q: &str) {
        let trimmed = q.trim();
        if trimmed.is_empty() {
            return;
        }
        self.recent_searches.retain(|s| s != trimmed);
        self.recent_searches.insert(0, trimmed.to_string());
        self.recent_searches.truncate(12);
    }

    pub fn save_prefs(&self, path: &Path) -> Result<(), String> {
        let mut o = Json::object();
        o.insert("theme", Json::String(self.theme.as_str().to_string()));
        o.insert("hand_mode", Json::String(self.hand_mode.as_str().to_string()));
        o.insert("one_hand_bottom_bar", Json::Bool(self.one_hand_bottom_bar));
        o.insert("smooth_120fps", Json::Bool(self.smooth_120fps));
        o.insert(
            "recent_searches",
            Json::Array(
                self.recent_searches
                    .iter()
                    .map(|s| Json::String(s.clone()))
                    .collect(),
            ),
        );
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(path, o.to_pretty_string()).map_err(|e| format!("failed to save prefs: {e}"))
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

/// Classify omnibox input into a direct URL navigation or a Cairn Search query.
pub enum OmniboxAction {
    Navigate(String),
    Search(String),
    Internal(&'static str),
}

pub fn classify_omnibox(input: &str) -> OmniboxAction {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed == HOME_URL {
        return OmniboxAction::Internal(HOME_URL);
    }
    if trimmed == GAMES_URL {
        return OmniboxAction::Internal(GAMES_URL);
    }
    if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && let Ok(u) = ParsedUrl::parse(trimmed)
    {
        return OmniboxAction::Navigate(u.canonical());
    }
    if !trimmed.contains(' ') && trimmed.contains('.') {
        let candidate = format!("https://{trimmed}");
        if let Ok(u) = ParsedUrl::parse(&candidate)
            && u.host.split('.').next_back().is_some_and(|tld| tld.len() >= 2)
        {
            return OmniboxAction::Navigate(u.canonical());
        }
    }
    OmniboxAction::Search(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omnibox_routes_urls_and_queries() {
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
            classify_omnibox("cairn://games"),
            OmniboxAction::Internal(GAMES_URL)
        ));
    }

    #[test]
    fn tab_history_and_closing() {
        let mut st = BrowserState::new(PathBuf::from("/tmp"));
        let t2 = st.open_tab("https://example.com", "Example");
        assert_eq!(st.tabs.len(), 2);
        st.active_mut().navigate("https://lichess.org".to_string(), Some("Lichess".to_string()));
        assert_eq!(st.active_mut().go_back().as_deref(), Some("https://example.com"));
        assert_eq!(st.active_mut().go_forward().as_deref(), Some("https://lichess.org"));
        assert!(st.close_tab(t2));
        assert_eq!(st.tabs.len(), 1);
    }
}
