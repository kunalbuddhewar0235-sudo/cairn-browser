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

/// Toolbar layout inspired by Safari iOS 26 (Compact / Bottom / Top).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarLayout {
    Compact,
    Bottom,
    Top,
}

impl ToolbarLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Bottom => "bottom",
            Self::Top => "top",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Bottom => "Bottom",
            Self::Top => "Top",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "compact" => Self::Compact,
            "top" => Self::Top,
            _ => Self::Bottom,
        }
    }
}

/// Appearance mode supporting Dark, Light, and System preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
    System,
}

impl ThemeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::System => "System",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "light" => Self::Light,
            "system" => Self::System,
            _ => Self::Dark,
        }
    }

    pub fn resolve_dark(self, system_dark: bool) -> bool {
        match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => system_dark,
        }
    }
}

/// User-selectable accent color presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentColor {
    Emerald,
    Sky,
    Amber,
    Violet,
    Rose,
}

impl AccentColor {
    pub const ALL: [Self; 5] = [
        Self::Emerald,
        Self::Sky,
        Self::Amber,
        Self::Violet,
        Self::Rose,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Emerald => "emerald",
            Self::Sky => "sky",
            Self::Amber => "amber",
            Self::Violet => "violet",
            Self::Rose => "rose",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Emerald => "Emerald",
            Self::Sky => "Sky",
            Self::Amber => "Amber",
            Self::Violet => "Violet",
            Self::Rose => "Rose",
        }
    }

    pub fn hex(self, dark: bool) -> &'static str {
        match (self, dark) {
            (Self::Emerald, true) => "#34d399",
            (Self::Emerald, false) => "#059669",
            (Self::Sky, true) => "#38bdf8",
            (Self::Sky, false) => "#0284c7",
            (Self::Amber, true) => "#fbbf24",
            (Self::Amber, false) => "#d97706",
            (Self::Violet, true) => "#a78bfa",
            (Self::Violet, false) => "#7c3aed",
            (Self::Rose, true) => "#fb7185",
            (Self::Rose, false) => "#e11d48",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "sky" => Self::Sky,
            "amber" => Self::Amber,
            "violet" => Self::Violet,
            "rose" => Self::Rose,
            _ => Self::Emerald,
        }
    }
}

/// Start Page background presets (high contrast, zero expensive real-time blur).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeBgPreset {
    Oled,
    Midnight,
    Slate,
    EmeraldMist,
    PaperLight,
}

impl HomeBgPreset {
    pub const ALL: [Self; 5] = [
        Self::Oled,
        Self::Midnight,
        Self::Slate,
        Self::EmeraldMist,
        Self::PaperLight,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Oled => "oled",
            Self::Midnight => "midnight",
            Self::Slate => "slate",
            Self::EmeraldMist => "emerald_mist",
            Self::PaperLight => "paper_light",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Oled => "Pure OLED",
            Self::Midnight => "Midnight",
            Self::Slate => "Slate",
            Self::EmeraldMist => "Emerald Tint",
            Self::PaperLight => "Paper",
        }
    }

    pub fn bg_hex(self, dark: bool) -> &'static str {
        match (self, dark) {
            (Self::Oled, true) => "#000000",
            (Self::Midnight, true) => "#070d19",
            (Self::Slate, true) => "#0f172a",
            (Self::EmeraldMist, true) => "#041511",
            (Self::PaperLight, true) => "#121316",
            (Self::Oled, false) => "#ffffff",
            (Self::Midnight, false) => "#eff6ff",
            (Self::Slate, false) => "#f1f5f9",
            (Self::EmeraldMist, false) => "#ecfdf5",
            (Self::PaperLight, false) => "#faf8f4",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "midnight" => Self::Midnight,
            "slate" => Self::Slate,
            "emerald_mist" => Self::EmeraldMist,
            "paper_light" => Self::PaperLight,
            _ => Self::Oled,
        }
    }
}

/// Customizable Start Page sections inspired by Safari Start Page + Opera Speed Dial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeSection {
    Favorites,
    FrequentlyVisited,
    ReadingList,
    QuickLinks,
    PrivacyReport,
    Gaming,
    RecentlyClosed,
    Downloads,
}

impl HomeSection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Favorites => "favorites",
            Self::FrequentlyVisited => "frequently_visited",
            Self::ReadingList => "reading_list",
            Self::QuickLinks => "quick_links",
            Self::PrivacyReport => "privacy_report",
            Self::Gaming => "gaming",
            Self::RecentlyClosed => "recently_closed",
            Self::Downloads => "downloads",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Favorites => "Favorites / Speed Dial",
            Self::FrequentlyVisited => "Frequently Visited",
            Self::ReadingList => "Reading List",
            Self::QuickLinks => "Quick Actions",
            Self::PrivacyReport => "Privacy Report",
            Self::Gaming => "Web Gaming Hub",
            Self::RecentlyClosed => "Recently Closed Tabs",
            Self::Downloads => "Downloads",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "favorites" => Some(Self::Favorites),
            "frequently_visited" => Some(Self::FrequentlyVisited),
            "reading_list" => Some(Self::ReadingList),
            "quick_links" => Some(Self::QuickLinks),
            "privacy_report" => Some(Self::PrivacyReport),
            "gaming" => Some(Self::Gaming),
            "recently_closed" => Some(Self::RecentlyClosed),
            "downloads" => Some(Self::Downloads),
            _ => None,
        }
    }

    pub fn default_layout() -> Vec<(Self, bool)> {
        vec![
            (Self::QuickLinks, true),
            (Self::Favorites, true),
            (Self::Gaming, true),
            (Self::PrivacyReport, true),
            (Self::FrequentlyVisited, true),
            (Self::ReadingList, true),
            (Self::RecentlyClosed, true),
            (Self::Downloads, true),
        ]
    }
}

pub const DEFAULT_MENU_PINS: [&str; 6] = [
    "reader",
    "bookmark",
    "reading_list",
    "compat",
    "shield",
    "video_assistant",
];

pub const ALL_MENU_ACTIONS: [(&str, &str, &str); 13] = [
    ("find", "Find in Page", "cairn://find"),
    ("share", "Share / Copy URL", "cairn://share"),
    ("reader", "Reader Mode", "cairn://reader"),
    ("zoom_out", "Zoom Out -", "cairn://zoom/out"),
    ("zoom_in", "Zoom In +", "cairn://zoom/in"),
    ("bookmark", "Bookmark Page", "cairn://bookmark-current"),
    (
        "reading_list",
        "Save to Reading List",
        "cairn://reading-add",
    ),
    ("favorite", "Add to Favorites", "cairn://favorite-current"),
    (
        "video_assistant",
        "Video Assistant",
        "cairn://video-assistant",
    ),
    ("shield", "Ad & Tracker Shield", "cairn://shield"),
    ("pin_tab", "Pin / Unpin Tab", "cairn://pin-active-tab"),
    ("dup_tab", "Duplicate Tab", "cairn://dup-active-tab"),
    ("compat", "Page Diagnostics", "cairn://compat"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingListItem {
    pub id: u64,
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedTabRecord {
    pub url: String,
    pub title: String,
    pub group: String,
    pub is_game: bool,
    pub game_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FavoriteSite {
    pub url: String,
    pub title: String,
    pub monogram: String,
}

impl FavoriteSite {
    pub fn defaults() -> Vec<Self> {
        vec![
            Self {
                url: "https://stradagame.com/".to_string(),
                title: "StradaGame".to_string(),
                monogram: "SG".to_string(),
            },
            Self {
                url: "https://en.wikipedia.org/".to_string(),
                title: "Wikipedia".to_string(),
                monogram: "W".to_string(),
            },
            Self {
                url: "https://github.com/".to_string(),
                title: "GitHub".to_string(),
                monogram: "GH".to_string(),
            },
            Self {
                url: "https://m.youtube.com/".to_string(),
                title: "YouTube".to_string(),
                monogram: "YT".to_string(),
            },
        ]
    }
}

/// Browser tab state with per-tab navigation history and stale-callback sequence tracking.
#[derive(Debug, Clone)]
pub struct Tab {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub history: Vec<String>,
    pub history_index: usize,
    pub group: String,
    pub pinned: bool,
    pub locked: bool,
    pub is_game: bool,
    pub game_id: Option<u64>,
    pub is_private: bool,
    pub loading: bool,
    /// Preserved Cairn Search query when opening a result so Back restores search cleanly.
    pub saved_search_query: Option<String>,
    /// Monotonic per-tab navigation sequence invalidating stale async callbacks.
    pub nav_seq: u64,
}

impl Tab {
    pub fn new(id: u64, url: impl Into<String>, title: impl Into<String>) -> Self {
        let u = url.into();
        Self {
            id,
            title: title.into(),
            history: vec![u.clone()],
            history_index: 0,
            group: "Default".to_string(),
            pinned: false,
            locked: false,
            url: u,
            is_game: false,
            game_id: None,
            is_private: false,
            loading: false,
            saved_search_query: None,
            nav_seq: 1,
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

    pub fn bump_nav_seq(&mut self) -> u64 {
        self.nav_seq = self.nav_seq.saturating_add(1);
        self.nav_seq
    }

    pub fn is_stale_nav(&self, seq: u64) -> bool {
        seq != self.nav_seq
    }

    /// Explicit Home action strictly separate from Back:
    /// opens `cairn://home` immediately and resets ONLY this tab's history stack.
    pub fn go_home(&mut self) {
        self.url = HOME_URL.to_string();
        self.title = "Cairn Home".to_string();
        self.history.clear();
        self.history.push(HOME_URL.to_string());
        self.history_index = 0;
        self.is_game = false;
        self.game_id = None;
        self.loading = false;
        self.saved_search_query = None;
        self.bump_nav_seq();
    }

    pub fn navigate(&mut self, url: String, title: Option<String>) {
        if self.history_index + 1 < self.history.len() {
            self.history.truncate(self.history_index + 1);
        }
        if self.url != url {
            self.history.push(url.clone());
            self.history_index = self.history.len() - 1;
        }
        self.url = url.clone();
        if let Some(q) = url.strip_prefix("cairn://search?q=") {
            self.saved_search_query = Some(q.replace('+', " "));
        } else if url == HOME_URL {
            self.saved_search_query = None;
        }
        if let Some(t) = title {
            self.title = t;
        }
        self.bump_nav_seq();
    }

    /// Sync the tab URL reported by navigation callbacks without wiping forward history
    /// on trailing-slash/duplicate updates. Ignores callbacks carrying a stale `seq`.
    pub fn sync_url_if_current(&mut self, url: String, seq: u64) -> bool {
        if self.is_stale_nav(seq) {
            return false;
        }
        self.sync_url(url);
        true
    }

    /// Sync the tab URL reported by navigation callbacks without wiping forward history
    /// on trailing-slash/duplicate updates.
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
        // If callback reported previous or next history entry (e.g. swipe / OS back),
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
            self.bump_nav_seq();
            Some(self.url.clone())
        } else {
            None
        }
    }

    pub fn go_forward(&mut self) -> Option<String> {
        if self.can_go_forward() {
            self.history_index += 1;
            self.url = self.history[self.history_index].clone();
            self.bump_nav_seq();
            Some(self.url.clone())
        } else {
            None
        }
    }
}

/// Unified outcome of a Back action shared across desktop & Android runtimes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackOutcome {
    CloseOverlay,
    ExitFullscreen,
    NavigateHistory(String),
    RestoreSearch(String),
    AlreadyAtRoot,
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
    pub theme_mode: ThemeMode,
    pub accent: AccentColor,
    pub toolbar_layout: ToolbarLayout,
    pub auto_hide_toolbar: bool,
    pub translucent_chrome: bool,
    pub home_bg: HomeBgPreset,
    pub home_sections: Vec<(HomeSection, bool)>,
    pub menu_pins: Vec<String>,
    pub page_zoom_pct: u16,
    pub tab_grid_view: bool,
    pub hand_mode: HandMode,
    pub one_hand_bottom_bar: bool,
    pub smooth_120fps: bool,
    pub https_only: bool,
    pub strip_tracking: bool,
    pub anti_fingerprint: bool,
    pub reject_cookies: bool,
    pub hide_newsletters: bool,
    pub game_mode_open: bool,
    pub fullscreen: bool,
    pub recent_searches: Vec<String>,
    pub history_log: Vec<HistoryEntry>,
    pub reading_list: Vec<ReadingListItem>,
    pub next_reading_id: u64,
    pub favorites: Vec<FavoriteSite>,
    pub closed_tabs: Vec<ClosedTabRecord>,
    pub tab_groups: Vec<String>,
    /// Optional user-supplied Brave Search API key (encrypted via Cairn Shield in prefs.cairn.enc).
    pub brave_api_key: String,
    /// Optional user-supplied Google Programmable Search API key (encrypted in prefs.cairn.enc).
    pub google_api_key: String,
    /// Optional user-supplied Google Programmable Search Engine CX ID (encrypted in prefs.cairn.enc).
    pub google_cx: String,
}

impl BrowserState {
    pub fn new(_data_dir: PathBuf) -> Self {
        let initial = Tab::new(1, HOME_URL, "Cairn Home");
        Self {
            next_tab_id: 2,
            tabs: vec![initial],
            active_tab: 0,
            theme: Theme::PureDark,
            theme_mode: ThemeMode::Dark,
            accent: AccentColor::Emerald,
            toolbar_layout: ToolbarLayout::Bottom,
            auto_hide_toolbar: true,
            translucent_chrome: true,
            home_bg: HomeBgPreset::Oled,
            home_sections: HomeSection::default_layout(),
            menu_pins: DEFAULT_MENU_PINS.iter().map(|s| s.to_string()).collect(),
            page_zoom_pct: 100,
            tab_grid_view: true,
            hand_mode: HandMode::Right,
            one_hand_bottom_bar: true,
            smooth_120fps: true,
            https_only: true,
            strip_tracking: true,
            anti_fingerprint: true,
            reject_cookies: true,
            hide_newsletters: true,
            game_mode_open: false,
            fullscreen: false,
            recent_searches: Vec::new(),
            history_log: Vec::new(),
            reading_list: Vec::new(),
            next_reading_id: 1,
            favorites: FavoriteSite::defaults(),
            closed_tabs: Vec::new(),
            tab_groups: vec![
                "Default".to_string(),
                "Gaming".to_string(),
                "Work".to_string(),
                "Reading".to_string(),
            ],
            brave_api_key: String::new(),
            google_api_key: String::new(),
            google_cx: String::new(),
        }
    }

    pub fn active(&self) -> &Tab {
        &self.tabs[self.active_tab.min(self.tabs.len() - 1)]
    }

    pub fn active_mut(&mut self) -> &mut Tab {
        let idx = self.active_tab.min(self.tabs.len() - 1);
        &mut self.tabs[idx]
    }

    /// Explicit Home action separate from Back: resets ONLY the active tab to `cairn://home`
    /// without closing other tabs or touching browsing data/history of other tabs.
    pub fn go_home_active(&mut self) {
        self.game_mode_open = false;
        self.fullscreen = false;
        self.active_mut().go_home();
    }

    /// Deterministic Back behavior shared by desktop & Android:
    /// 1. close open modal/overlay, 2. exit fullscreen, 3. exit game mode,
    /// 4. navigate tab history (preserving Cairn Search results when stepping back),
    /// 5. report root when at Home.
    pub fn back_action(&mut self, overlay_open: bool) -> BackOutcome {
        if overlay_open {
            return BackOutcome::CloseOverlay;
        }
        if self.fullscreen {
            self.fullscreen = false;
            return BackOutcome::ExitFullscreen;
        }
        if self.game_mode_open {
            self.game_mode_open = false;
            return BackOutcome::CloseOverlay;
        }
        if let Some(prev) = self.active_mut().go_back() {
            if let Some(q) = prev.strip_prefix("cairn://search?q=") {
                return BackOutcome::RestoreSearch(q.replace('+', " "));
            }
            return BackOutcome::NavigateHistory(prev);
        }
        if let Some(q) = self.active().saved_search_query.clone() {
            self.active_mut().navigate(
                format!("cairn://search?q={}", q.replace(' ', "+")),
                Some(format!("Search: {q}")),
            );
            return BackOutcome::RestoreSearch(q);
        }
        BackOutcome::AlreadyAtRoot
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
        if self.tabs[idx].locked {
            return false;
        }
        let closing = &self.tabs[idx];
        if !closing.is_private && closing.url != HOME_URL {
            self.push_closed_tab(ClosedTabRecord {
                url: closing.url.clone(),
                title: closing.title.clone(),
                group: closing.group.clone(),
                is_game: closing.is_game,
                game_id: closing.game_id,
            });
        }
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

    pub fn push_closed_tab(&mut self, rec: ClosedTabRecord) {
        self.closed_tabs.retain(|c| c.url != rec.url);
        self.closed_tabs.insert(0, rec);
        self.closed_tabs.truncate(16);
    }

    pub fn restore_last_closed_tab(&mut self) -> Option<u64> {
        let rec = self.closed_tabs.first()?.clone();
        self.closed_tabs.remove(0);
        let id = self.open_tab(rec.url, rec.title);
        let t = self.active_mut();
        t.group = rec.group;
        t.is_game = rec.is_game;
        t.game_id = rec.game_id;
        Some(id)
    }

    pub fn duplicate_active_tab(&mut self) -> u64 {
        let src = self.active().clone();
        let id = self.open_tab(src.url, src.title);
        let t = self.active_mut();
        t.history = src.history;
        t.history_index = src.history_index;
        t.group = src.group;
        t.is_private = src.is_private;
        t.is_game = src.is_game;
        t.game_id = src.game_id;
        id
    }

    pub fn toggle_pin_tab(&mut self, tab_id: u64) -> Option<bool> {
        let t = self.tabs.iter_mut().find(|t| t.id == tab_id)?;
        t.pinned = !t.pinned;
        Some(t.pinned)
    }

    pub fn toggle_lock_tab(&mut self, tab_id: u64) -> Option<bool> {
        let t = self.tabs.iter_mut().find(|t| t.id == tab_id)?;
        t.locked = !t.locked;
        Some(t.locked)
    }

    pub fn close_other_tabs(&mut self) -> usize {
        let keep_id = self.active().id;
        let before = self.tabs.len();
        let closed: Vec<ClosedTabRecord> = self
            .tabs
            .iter()
            .filter(|t| t.id != keep_id && !t.pinned && !t.locked && !t.is_private)
            .filter(|t| t.url != HOME_URL)
            .map(|t| ClosedTabRecord {
                url: t.url.clone(),
                title: t.title.clone(),
                group: t.group.clone(),
                is_game: t.is_game,
                game_id: t.game_id,
            })
            .collect();
        for rec in closed {
            self.push_closed_tab(rec);
        }
        self.tabs
            .retain(|t| t.id == keep_id || t.pinned || t.locked);
        self.active_tab = self.tabs.iter().position(|t| t.id == keep_id).unwrap_or(0);
        before.saturating_sub(self.tabs.len())
    }

    pub fn close_all_unlocked_tabs(&mut self) -> usize {
        let before = self.tabs.len();
        self.tabs.retain(|t| t.pinned || t.locked);
        if self.tabs.is_empty() {
            let id = self.next_tab_id;
            self.next_tab_id = self.next_tab_id.saturating_add(1);
            self.tabs.push(Tab::new(id, HOME_URL, "Cairn Home"));
        }
        self.active_tab = self.active_tab.min(self.tabs.len() - 1);
        before.saturating_sub(self.tabs.len())
    }

    pub fn ensure_tab_group(&mut self, name: &str) {
        let trimmed = name.trim();
        if !trimmed.is_empty()
            && !self
                .tab_groups
                .iter()
                .any(|g| g.eq_ignore_ascii_case(trimmed))
        {
            self.tab_groups.push(trimmed.to_string());
        }
    }

    pub fn record_history(&mut self, url: &str, title: &str) {
        if self.active().is_private || url.starts_with("cairn://") {
            return;
        }
        if let Some(idx) = self.history_log.iter().position(|h| h.url == url) {
            let mut item = self.history_log.remove(idx);
            item.visits = item.visits.saturating_add(1);
            if !title.trim().is_empty() {
                item.title = title.trim().to_string();
            }
            self.history_log.insert(0, item);
        } else {
            self.history_log.insert(
                0,
                HistoryEntry {
                    url: url.to_string(),
                    title: if title.trim().is_empty() {
                        url.to_string()
                    } else {
                        title.trim().to_string()
                    },
                    visits: 1,
                },
            );
        }
        self.history_log.truncate(60);
    }

    pub fn frequently_visited(&self, limit: usize) -> Vec<&HistoryEntry> {
        let mut items: Vec<&HistoryEntry> = self.history_log.iter().collect();
        items.sort_by_key(|e| std::cmp::Reverse(e.visits));
        items.truncate(limit);
        items
    }

    pub fn add_reading_list(&mut self, url: &str, title: &str) -> bool {
        if self.active().is_private || !url.starts_with("http") {
            return false;
        }
        if self.reading_list.iter().any(|r| r.url == url) {
            return false;
        }
        let id = self.next_reading_id;
        self.next_reading_id = self.next_reading_id.saturating_add(1);
        self.reading_list.insert(
            0,
            ReadingListItem {
                id,
                url: url.to_string(),
                title: if title.trim().is_empty() {
                    url.to_string()
                } else {
                    title.trim().to_string()
                },
            },
        );
        self.reading_list.truncate(40);
        true
    }

    pub fn remove_reading_list(&mut self, id: u64) -> bool {
        let before = self.reading_list.len();
        self.reading_list.retain(|r| r.id != id);
        self.reading_list.len() < before
    }

    pub fn toggle_favorite_site(&mut self, url: &str, title: &str) -> bool {
        if let Some(pos) = self.favorites.iter().position(|f| f.url == url) {
            self.favorites.remove(pos);
            return false;
        }
        let mono: String = title
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_ascii_uppercase();
        self.favorites.push(FavoriteSite {
            url: url.to_string(),
            title: title.trim().to_string(),
            monogram: if mono.is_empty() {
                "S".to_string()
            } else {
                mono
            },
        });
        true
    }

    pub fn toggle_home_section(&mut self, section: HomeSection) {
        if let Some((_, vis)) = self.home_sections.iter_mut().find(|(s, _)| *s == section) {
            *vis = !*vis;
        }
    }

    pub fn move_home_section(&mut self, idx: usize, up: bool) {
        if up && idx > 0 && idx < self.home_sections.len() {
            self.home_sections.swap(idx, idx - 1);
        } else if !up && idx + 1 < self.home_sections.len() {
            self.home_sections.swap(idx, idx + 1);
        }
    }

    pub fn toggle_menu_pin(&mut self, id: &str) {
        if let Some(pos) = self.menu_pins.iter().position(|p| p == id) {
            self.menu_pins.remove(pos);
        } else if ALL_MENU_ACTIONS.iter().any(|(aid, _, _)| *aid == id) {
            self.menu_pins.push(id.to_string());
        }
    }

    pub fn adjust_zoom(&mut self, delta: i16) -> u16 {
        let next = (self.page_zoom_pct as i16 + delta).clamp(80, 160);
        self.page_zoom_pct = next as u16;
        self.page_zoom_pct
    }

    pub fn clear_browsing_history(&mut self) {
        self.history_log.clear();
        self.recent_searches.clear();
        self.closed_tabs.clear();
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
        o.insert(
            "theme_mode",
            Json::String(self.theme_mode.as_str().to_string()),
        );
        o.insert("accent", Json::String(self.accent.as_str().to_string()));
        o.insert(
            "toolbar_layout",
            Json::String(self.toolbar_layout.as_str().to_string()),
        );
        o.insert("auto_hide_toolbar", Json::Bool(self.auto_hide_toolbar));
        o.insert("translucent_chrome", Json::Bool(self.translucent_chrome));
        o.insert("home_bg", Json::String(self.home_bg.as_str().to_string()));
        o.insert(
            "home_sections",
            Json::Array(
                self.home_sections
                    .iter()
                    .map(|(s, vis)| {
                        let mut so = Json::object();
                        so.insert("id", Json::String(s.as_str().to_string()));
                        so.insert("visible", Json::Bool(*vis));
                        so
                    })
                    .collect(),
            ),
        );
        o.insert(
            "menu_pins",
            Json::Array(
                self.menu_pins
                    .iter()
                    .map(|p| Json::String(p.clone()))
                    .collect(),
            ),
        );
        o.insert("page_zoom_pct", Json::Number(self.page_zoom_pct as f64));
        o.insert("tab_grid_view", Json::Bool(self.tab_grid_view));
        o.insert(
            "hand_mode",
            Json::String(self.hand_mode.as_str().to_string()),
        );
        o.insert("one_hand_bottom_bar", Json::Bool(self.one_hand_bottom_bar));
        o.insert("smooth_120fps", Json::Bool(self.smooth_120fps));
        o.insert("https_only", Json::Bool(self.https_only));
        o.insert("strip_tracking", Json::Bool(self.strip_tracking));
        o.insert("anti_fingerprint", Json::Bool(self.anti_fingerprint));
        o.insert("reject_cookies", Json::Bool(self.reject_cookies));
        o.insert("hide_newsletters", Json::Bool(self.hide_newsletters));
        o.insert("brave_api_key", Json::String(self.brave_api_key.clone()));
        o.insert("google_api_key", Json::String(self.google_api_key.clone()));
        o.insert("google_cx", Json::String(self.google_cx.clone()));
        o.insert(
            "recent_searches",
            Json::Array(
                self.recent_searches
                    .iter()
                    .map(|s| Json::String(s.clone()))
                    .collect(),
            ),
        );
        o.insert(
            "history_log",
            Json::Array(
                self.history_log
                    .iter()
                    .map(|h| {
                        let mut ho = Json::object();
                        ho.insert("url", Json::String(h.url.clone()));
                        ho.insert("title", Json::String(h.title.clone()));
                        ho.insert("visits", Json::Number(h.visits as f64));
                        ho
                    })
                    .collect(),
            ),
        );
        o.insert(
            "reading_list",
            Json::Array(
                self.reading_list
                    .iter()
                    .map(|r| {
                        let mut ro = Json::object();
                        ro.insert("id", Json::Number(r.id as f64));
                        ro.insert("url", Json::String(r.url.clone()));
                        ro.insert("title", Json::String(r.title.clone()));
                        ro
                    })
                    .collect(),
            ),
        );
        o.insert(
            "favorites",
            Json::Array(
                self.favorites
                    .iter()
                    .map(|f| {
                        let mut fo = Json::object();
                        fo.insert("url", Json::String(f.url.clone()));
                        fo.insert("title", Json::String(f.title.clone()));
                        fo.insert("monogram", Json::String(f.monogram.clone()));
                        fo
                    })
                    .collect(),
            ),
        );
        o.insert(
            "tab_groups",
            Json::Array(
                self.tab_groups
                    .iter()
                    .map(|g| Json::String(g.clone()))
                    .collect(),
            ),
        );
        o.to_pretty_string()
    }

    pub fn save_prefs(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("prefs.tmp");
        let data = self.prefs_json_string();
        {
            use std::io::Write;
            let mut f = fs::File::create(&tmp).map_err(|e| format!("failed to save prefs: {e}"))?;
            f.write_all(data.as_bytes())
                .map_err(|e| format!("failed to save prefs: {e}"))?;
            f.sync_all()
                .map_err(|e| format!("failed to sync prefs: {e}"))?;
        }
        fs::rename(&tmp, path).map_err(|e| format!("failed to rename prefs: {e}"))
    }

    pub fn load_prefs(&mut self, path: &Path) {
        let Ok(raw) = fs::read_to_string(path) else {
            return;
        };
        self.load_prefs_json(&raw);
    }

    pub fn load_prefs_json(&mut self, raw: &str) {
        let Ok(json) = Json::parse(raw) else {
            return;
        };
        if let Some(t) = json.get("theme").and_then(Json::as_str) {
            self.theme = if t == "light" {
                Theme::PureLight
            } else {
                Theme::PureDark
            };
        }
        if let Some(tm) = json.get("theme_mode").and_then(Json::as_str) {
            self.theme_mode = ThemeMode::parse(tm);
        }
        if let Some(ac) = json.get("accent").and_then(Json::as_str) {
            self.accent = AccentColor::parse(ac);
        }
        if let Some(tl) = json.get("toolbar_layout").and_then(Json::as_str) {
            self.toolbar_layout = ToolbarLayout::parse(tl);
        }
        if let Some(v) = json.get("auto_hide_toolbar").and_then(Json::as_bool) {
            self.auto_hide_toolbar = v;
        }
        if let Some(v) = json.get("translucent_chrome").and_then(Json::as_bool) {
            self.translucent_chrome = v;
        }
        if let Some(bg) = json.get("home_bg").and_then(Json::as_str) {
            self.home_bg = HomeBgPreset::parse(bg);
        }
        if let Some(arr) = json.get("home_sections").and_then(Json::as_array) {
            let mut loaded = Vec::new();
            for item in arr {
                if let Some(id) = item.get("id").and_then(Json::as_str)
                    && let Some(sec) = HomeSection::parse(id)
                {
                    let vis = item.get("visible").and_then(Json::as_bool).unwrap_or(true);
                    if !loaded.iter().any(|(s, _)| *s == sec) {
                        loaded.push((sec, vis));
                    }
                }
            }
            for (sec, vis) in HomeSection::default_layout() {
                if !loaded.iter().any(|(s, _)| *s == sec) {
                    loaded.push((sec, vis));
                }
            }
            self.home_sections = loaded;
        }
        if let Some(arr) = json.get("menu_pins").and_then(Json::as_array) {
            self.menu_pins = arr
                .iter()
                .filter_map(Json::as_str)
                .filter(|id| ALL_MENU_ACTIONS.iter().any(|(aid, _, _)| aid == id))
                .map(str::to_string)
                .collect();
        }
        if let Some(z) = json.get("page_zoom_pct").and_then(Json::as_f64) {
            self.page_zoom_pct = (z.round() as u16).clamp(80, 160);
        }
        if let Some(v) = json.get("tab_grid_view").and_then(Json::as_bool) {
            self.tab_grid_view = v;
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
        if let Some(v) = json.get("hide_newsletters").and_then(Json::as_bool) {
            self.hide_newsletters = v;
        }
        if let Some(arr) = json.get("recent_searches").and_then(Json::as_array) {
            self.recent_searches = arr
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_string)
                .take(12)
                .collect();
        }
        if let Some(arr) = json.get("history_log").and_then(Json::as_array) {
            self.history_log = arr
                .iter()
                .filter_map(|item| {
                    let url = item.get("url").and_then(Json::as_str)?.to_string();
                    let title = item
                        .get("title")
                        .and_then(Json::as_str)
                        .unwrap_or(&url)
                        .to_string();
                    let visits = item
                        .get("visits")
                        .and_then(Json::as_f64)
                        .unwrap_or(1.0)
                        .max(1.0) as u32;
                    Some(HistoryEntry { url, title, visits })
                })
                .take(60)
                .collect();
        }
        if let Some(arr) = json.get("reading_list").and_then(Json::as_array) {
            let mut max_id = 0u64;
            self.reading_list = arr
                .iter()
                .filter_map(|item| {
                    let id = item.get("id").and_then(Json::as_f64).unwrap_or(1.0) as u64;
                    max_id = max_id.max(id);
                    let url = item.get("url").and_then(Json::as_str)?.to_string();
                    let title = item
                        .get("title")
                        .and_then(Json::as_str)
                        .unwrap_or(&url)
                        .to_string();
                    Some(ReadingListItem { id, url, title })
                })
                .take(40)
                .collect();
            self.next_reading_id = max_id.saturating_add(1);
        }
        if let Some(arr) = json.get("favorites").and_then(Json::as_array) {
            let loaded: Vec<FavoriteSite> = arr
                .iter()
                .filter_map(|item| {
                    let url = item.get("url").and_then(Json::as_str)?.to_string();
                    let title = item
                        .get("title")
                        .and_then(Json::as_str)
                        .unwrap_or(&url)
                        .to_string();
                    let monogram = item
                        .get("monogram")
                        .and_then(Json::as_str)
                        .unwrap_or("S")
                        .to_string();
                    Some(FavoriteSite {
                        url,
                        title,
                        monogram,
                    })
                })
                .collect();
            if !loaded.is_empty() {
                self.favorites = loaded;
            }
        }
        if let Some(v) = json.get("brave_api_key").and_then(Json::as_str) {
            self.brave_api_key = v.trim().to_string();
        }
        if let Some(v) = json.get("google_api_key").and_then(Json::as_str) {
            self.google_api_key = v.trim().to_string();
        }
        if let Some(v) = json.get("google_cx").and_then(Json::as_str) {
            self.google_cx = v.trim().to_string();
        }
        if let Some(arr) = json.get("tab_groups").and_then(Json::as_array) {
            for g in arr.iter().filter_map(Json::as_str) {
                self.ensure_tab_group(g);
            }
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
                    o.insert("group", Json::String(t.group.clone()));
                    o.insert("pinned", Json::Bool(t.pinned));
                    o.insert("locked", Json::Bool(t.locked));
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
                safety
                    .warning
                    .unwrap_or_else(|| "Blocked unsafe URL".to_string()),
            );
        }
        return OmniboxAction::Navigate(trimmed.to_string());
    }
    if !trimmed.contains(' ') && trimmed.contains('.') && !trimmed.starts_with('!') {
        let candidate = format!("https://{trimmed}");
        if let Ok(u) = ParsedUrl::parse(&candidate)
            && u.host.split('.').next_back().is_some_and(|tld| {
                tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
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
        return Err(safety
            .warning
            .unwrap_or_else(|| "Blocked unsafe URL".to_string()));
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

        let (kept, _) =
            apply_navigation_safety("http://example.com/page?utm_source=ads&id=42", true, false)
                .unwrap();
        assert_eq!(kept, "https://example.com/page?utm_source=ads&id=42");

        let (ordered, _) = apply_navigation_safety(
            "https://example.com/redirect/https://other.test?z=1&utm_campaign=x&a=2#top",
            true,
            true,
        )
        .unwrap();
        assert_eq!(
            ordered,
            "https://example.com/redirect/https://other.test?z=1&a=2#top"
        );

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
        st.active_mut().navigate(
            "https://lichess.org".to_string(),
            Some("Lichess".to_string()),
        );
        assert_eq!(
            st.active_mut().go_back().as_deref(),
            Some("https://example.com")
        );
        // Trailing slash callback must NOT wipe forward history!
        st.active_mut().sync_url("https://example.com/".to_string());
        assert!(st.active().can_go_forward());
        assert_eq!(
            st.active_mut().go_forward().as_deref(),
            Some("https://lichess.org")
        );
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

    #[test]
    fn navigation_home_back_multitab_and_stale_callback_isolation() {
        let mut st = BrowserState::new(PathBuf::from("/tmp"));
        // Tab 1: search -> open result -> visit another page
        st.active_mut().navigate(
            "cairn://search?q=rust+engine".to_string(),
            Some("Search: rust engine".to_string()),
        );
        st.active_mut().navigate(
            "https://rust-lang.org/".to_string(),
            Some("Rust".to_string()),
        );
        let seq_before = st.active().nav_seq;
        st.active_mut().navigate(
            "https://doc.rust-lang.org/book/".to_string(),
            Some("Book".to_string()),
        );
        // Stale async callback from previous navigation must be ignored.
        assert!(
            !st.active_mut()
                .sync_url_if_current("https://stale.example/".to_string(), seq_before)
        );
        assert_eq!(st.active().url, "https://doc.rust-lang.org/book/");

        // Tab 2: independent browsing session
        let tab2 = st.open_tab("https://example.org/", "Example Org");
        st.active_mut().navigate(
            "https://example.net/page".to_string(),
            Some("Net".to_string()),
        );
        assert_eq!(st.tabs.len(), 2);

        // Explicit Home on Tab 2 resets ONLY Tab 2 history; Tab 1 untouched.
        st.go_home_active();
        assert_eq!(st.active().url, HOME_URL);
        assert_eq!(st.active().history, vec![HOME_URL.to_string()]);
        assert_eq!(st.active().history_index, 0);
        assert!(!st.active().can_go_back());

        // Switching back to Tab 1 preserves full history and Back restores search results.
        let tab1_id = st.tabs[0].id;
        assert_eq!(st.switch_tab(tab1_id), Some(0));
        assert_eq!(st.active().url, "https://doc.rust-lang.org/book/");
        assert_eq!(
            st.back_action(false),
            BackOutcome::NavigateHistory("https://rust-lang.org/".to_string())
        );
        assert_eq!(
            st.back_action(false),
            BackOutcome::RestoreSearch("rust engine".to_string())
        );
        // Overlay closes before navigating history.
        assert_eq!(st.back_action(true), BackOutcome::CloseOverlay);
        assert_eq!(st.active().url, "cairn://search?q=rust+engine");
        // Fullscreen exits before navigating history.
        st.fullscreen = true;
        assert_eq!(st.back_action(false), BackOutcome::ExitFullscreen);
        assert!(!st.fullscreen);
        assert!(st.tabs.iter().any(|t| t.id == tab2 && t.url == HOME_URL));
    }

    #[test]
    fn safari_layout_tabs_home_reading_list_and_persistence() {
        let mut st = BrowserState::new(PathBuf::from("/tmp"));
        st.toolbar_layout = ToolbarLayout::Compact;
        st.accent = AccentColor::Sky;
        st.theme_mode = ThemeMode::System;
        st.home_bg = HomeBgPreset::Midnight;
        st.adjust_zoom(15);
        assert_eq!(st.page_zoom_pct, 115);
        st.toggle_home_section(HomeSection::Downloads);
        st.move_home_section(2, true);
        st.toggle_menu_pin("zoom_in");
        st.ensure_tab_group("Research");

        let t2 = st.open_tab("https://example.org/article", "Article");
        st.active_mut().group = "Research".to_string();
        st.record_history("https://example.org/article", "Article");
        st.record_history("https://example.org/article", "Article");
        assert_eq!(st.frequently_visited(1)[0].visits, 2);
        assert!(st.add_reading_list("https://example.org/article", "Article"));
        assert!(!st.add_reading_list("https://example.org/article", "Article"));

        // Locked tab cannot be accidentally closed.
        assert_eq!(st.toggle_lock_tab(t2), Some(true));
        assert!(!st.close_tab(t2));
        assert_eq!(st.toggle_lock_tab(t2), Some(false));
        let dup = st.duplicate_active_tab();
        assert_eq!(st.tabs.len(), 3);
        assert!(st.close_tab(dup));
        assert_eq!(st.closed_tabs.len(), 1);
        assert!(st.restore_last_closed_tab().is_some());
        assert_eq!(st.tabs.len(), 3);
        assert_eq!(st.close_other_tabs(), 2);

        // Private tabs never record history or reading list.
        let _ = st.open_private_tab();
        st.record_history("https://secret.test/", "Secret");
        assert!(!st.add_reading_list("https://secret.test/", "Secret"));
        assert!(
            !st.history_log
                .iter()
                .any(|h| h.url == "https://secret.test/")
        );

        // Round-trip persistence check.
        let tmp = std::env::temp_dir().join("cairn_state_v15_test.json");
        st.save_prefs(&tmp).unwrap();
        let mut st2 = BrowserState::new(PathBuf::from("/tmp"));
        st2.load_prefs(&tmp);
        let _ = fs::remove_file(&tmp);
        assert_eq!(st2.toolbar_layout, ToolbarLayout::Compact);
        assert_eq!(st2.accent, AccentColor::Sky);
        assert_eq!(st2.theme_mode, ThemeMode::System);
        assert_eq!(st2.home_bg, HomeBgPreset::Midnight);
        assert_eq!(st2.page_zoom_pct, 115);
        assert_eq!(st2.reading_list.len(), 1);
        assert!(st2.tab_groups.iter().any(|g| g == "Research"));
        assert!(st2.menu_pins.iter().any(|p| p == "zoom_in"));
    }
}
