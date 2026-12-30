//! Persistent Web Gaming Hub & Game Mode manager.
//!
//! Preserves all 9 preconfigured browser games (with exact URLs and StradaGame +
//! its alternative URL as separate entries), fetches official logos safely from
//! HTML/OG/Twitter/manifest/favicon metadata without executing website scripts,
//! caches logos locally with orphan cleanup, blocks localhost/private-network/unsafe
//! URLs, supports confirmed removal with rollback-on-save-failure, undo, and
//! non-destructive Restore Default Games, and tracks real performance telemetry.

use std::collections::VecDeque;
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cairn_search::html::decode_entities;
use cairn_search::http_client::{HttpConfig, fetch, is_private_or_local_ip};
use cairn_search::json::Json;
use cairn_search::text::fnv1a_64;
use cairn_search::url::ParsedUrl;

const MAX_LOGO_BYTES: usize = 2 * 1024 * 1024;
const MAX_METADATA_BYTES: usize = 512 * 1024;
const PERF_HISTORY_CAP: usize = 240;

/// Per-game rendering/scheduling profile (never fabricates unsupported GPU modes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PerfProfile {
    BatterySaver,
    #[default]
    Balanced,
    HighPerformance,
}

impl PerfProfile {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BatterySaver => "battery_saver",
            Self::Balanced => "balanced",
            Self::HighPerformance => "high_performance",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "battery_saver" => Self::BatterySaver,
            "high_performance" => Self::HighPerformance,
            _ => Self::Balanced,
        }
    }
}

/// Preconfigured game seed preserving exact URLs requested for Cairn Gaming Hub.
#[derive(Debug, Clone, Copy)]
pub struct DefaultGameSpec {
    pub title: &'static str,
    pub url: &'static str,
    pub description: &'static str,
    pub category: &'static str,
    pub desktop_first: bool,
    pub mobile_compat: &'static str,
}

pub const DEFAULT_GAMES: &[DefaultGameSpec] = &[
    DefaultGameSpec {
        title: "StradaGame — Strada Passo Sera",
        url: "https://stradagame.com/",
        description: "Official StradaGame alpine driving experience.",
        category: "Racing",
        desktop_first: false,
        mobile_compat: "unverified",
    },
    DefaultGameSpec {
        title: "Strada Passo Sera Alternative",
        url: "https://strada-passo-sera.lexn8.chatgpt.site/",
        description: "Alternative mirror URL for Strada Passo Sera (separate entry).",
        category: "Racing",
        desktop_first: false,
        mobile_compat: "unverified",
    },
    DefaultGameSpec {
        title: "Highvale",
        url: "https://highvalegame.com/",
        description: "Web-based adventure game hosted on highvalegame.com.",
        category: "Adventure",
        desktop_first: false,
        mobile_compat: "unverified",
    },
    DefaultGameSpec {
        title: "Vale Free Drive",
        url: "https://suikagameja.com/en/vale-free-drive",
        description: "Free-roam driving game in the browser.",
        category: "Racing",
        desktop_first: false,
        mobile_compat: "unverified",
    },
    DefaultGameSpec {
        title: "Swingverse",
        url: "https://swingverse.app/",
        description: "Interactive physics swinging game in the browser.",
        category: "Action",
        desktop_first: false,
        mobile_compat: "unverified",
    },
    DefaultGameSpec {
        title: "Browser GP",
        url: "https://browsergp.com/",
        description: "Grand Prix browser racing game.",
        category: "Racing",
        desktop_first: false,
        mobile_compat: "unverified",
    },
    DefaultGameSpec {
        title: "Gali Gali Market",
        url: "https://gali-gali-market.vercel.app/",
        description: "Market-themed web game hosted on Vercel.",
        category: "Arcade",
        desktop_first: false,
        mobile_compat: "unverified",
    },
    DefaultGameSpec {
        title: "Bharat Express",
        url: "https://bumshi.com/play/bharat-express/",
        description: "Train and route web game on Bumshi.",
        category: "Sim",
        desktop_first: false,
        mobile_compat: "unverified",
    },
    DefaultGameSpec {
        title: "Cinderglass — Doctor Doom 3D",
        url: "https://cinderglass-omega.vercel.app/",
        description: "Desktop-first 3D web game. Mobile compatibility is unverified.",
        category: "Action",
        desktop_first: true,
        mobile_compat: "unverified",
    },
];

/// Single game entry rendered in Cairn's Web Gaming Hub & Game Mode.
#[derive(Debug, Clone)]
pub struct GameEntry {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub domain: String,
    pub description: String,
    pub category: String,
    pub monogram: String,
    pub accent_primary: String,
    pub accent_secondary: String,
    pub logo_url: Option<String>,
    pub logo_cache_file: Option<String>,
    pub custom_logo_override: Option<String>,
    pub is_default: bool,
    pub desktop_first: bool,
    pub mobile_compat: String,
    pub perf_profile: PerfProfile,
    /// User-controlled per-game adblock exception (always defaults to `false`).
    pub allow_adblock_exception: bool,
    pub favorite: bool,
    pub play_count: u32,
    pub last_played: u64,
    pub total_play_secs: u64,
}

/// Metadata preview produced before committing a user-pasted game URL.
#[derive(Debug, Clone)]
pub struct GamePreview {
    pub canonical_url: String,
    pub title: String,
    pub description: String,
    pub logo_url: Option<String>,
    pub is_duplicate: bool,
    pub duplicate_id: Option<u64>,
}

/// Confirmation summary shown before deleting a game entry.
#[derive(Debug, Clone)]
pub struct RemovalConfirmation {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub is_default: bool,
    pub removes_cached_logo: bool,
    pub message: String,
}

/// Record retained in memory to support immediate Undo after removing a game.
#[derive(Debug, Clone)]
pub struct RemovedGameRecord {
    pub entry: GameEntry,
    pub index: usize,
    pub was_default_marked_removed: bool,
}

/// Result returned after a confirmed removal attempt.
#[derive(Debug, Clone)]
pub struct RemovalResult {
    pub removed_id: u64,
    pub removed_title: String,
    pub cleanup_warning: Option<String>,
    pub can_undo: bool,
}

/// Persistent collection of web-based games.
#[derive(Debug, Clone)]
pub struct GameLibrary {
    pub next_id: u64,
    pub games: Vec<GameEntry>,
    /// Canonical URLs of preconfigured defaults explicitly removed by the user.
    pub removed_defaults: Vec<String>,
    /// Most recent removed entry for immediate Undo.
    last_removed: Option<RemovedGameRecord>,
}

impl Default for GameLibrary {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl GameLibrary {
    pub fn with_defaults() -> Self {
        let mut lib = Self {
            next_id: 1,
            games: Vec::new(),
            removed_defaults: Vec::new(),
            last_removed: None,
        };
        for spec in DEFAULT_GAMES {
            let _ = lib.insert_default_spec(spec);
        }
        lib
    }

    fn insert_default_spec(&mut self, spec: &DefaultGameSpec) -> Result<GameEntry, String> {
        let canon = canonical_game_key(spec.url)?;
        if let Some(existing) = self
            .games
            .iter()
            .find(|g| canonical_game_key(&g.url).ok().as_deref() == Some(&canon))
        {
            return Ok(existing.clone());
        }
        let mut entry = self.add_game_offline(
            spec.url,
            Some(spec.title),
            Some(spec.description),
            spec.category,
        )?;
        if let Some(slot) = self.games.iter_mut().find(|g| g.id == entry.id) {
            // Preserve the exact requested URL verbatim (e.g., trailing slash).
            slot.url = spec.url.to_string();
            slot.is_default = true;
            slot.desktop_first = spec.desktop_first;
            slot.mobile_compat = spec.mobile_compat.to_string();
            entry = slot.clone();
        }
        Ok(entry)
    }

    /// Add a game URL without network metadata lookup (fast, offline-safe, duplicate-checked).
    pub fn add_game_offline(
        &mut self,
        raw_url: &str,
        custom_title: Option<&str>,
        custom_desc: Option<&str>,
        category: &str,
    ) -> Result<GameEntry, String> {
        let normalized = normalize_safe_game_url(raw_url)?;
        let parsed = ParsedUrl::parse(&normalized)?;
        let canon = canonical_game_key(&normalized)?;

        if let Some(existing) = self
            .games
            .iter()
            .find(|g| canonical_game_key(&g.url).ok().as_deref() == Some(&canon))
        {
            return Ok(existing.clone());
        }

        let domain = parsed.host.trim_start_matches("www.").to_string();
        let title = custom_title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(64).collect::<String>())
            .unwrap_or_else(|| title_from_domain(&domain));
        let description = custom_desc
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(200).collect::<String>())
            .unwrap_or_else(|| format!("Web game hosted on {domain}"));
        let cat = if category.trim().is_empty() {
            "Custom"
        } else {
            category.trim()
        };

        let (accent_primary, accent_secondary) = tile_palette(&canon);
        let entry = GameEntry {
            id: self.next_id,
            monogram: make_monogram(&title),
            title,
            url: parsed.canonical(),
            domain,
            description,
            category: cat.to_string(),
            accent_primary,
            accent_secondary,
            logo_url: None,
            logo_cache_file: None,
            custom_logo_override: None,
            is_default: false,
            desktop_first: false,
            mobile_compat: "unverified".to_string(),
            perf_profile: PerfProfile::Balanced,
            allow_adblock_exception: false,
            favorite: false,
            play_count: 0,
            last_played: 0,
            total_play_secs: 0,
        };
        self.next_id = self.next_id.saturating_add(1);
        self.removed_defaults.retain(|u| u != &canon);
        self.games.push(entry.clone());
        Ok(entry)
    }

    /// Safely fetch HTML metadata & ranked official logo candidates WITHOUT executing scripts.
    pub fn preview_game_url(&self, raw_url: &str) -> Result<GamePreview, String> {
        let normalized = normalize_safe_game_url(raw_url)?;
        let parsed = ParsedUrl::parse(&normalized)?;
        let canon_key = canonical_game_key(&normalized)?;
        let dup = self
            .games
            .iter()
            .find(|g| canonical_game_key(&g.url).ok().as_deref() == Some(&canon_key));

        let domain = parsed.host.trim_start_matches("www.").to_string();
        let (title, description, logo_url) = match fetch_safe_html(&parsed) {
            Ok(html) => {
                let meta = parse_game_metadata(&html, &normalized);
                let logo = pick_best_logo_url(&meta, &normalized);
                (
                    meta.title.unwrap_or_else(|| title_from_domain(&domain)),
                    meta.description
                        .unwrap_or_else(|| format!("Web game hosted on {domain}")),
                    logo,
                )
            }
            Err(_) => (
                title_from_domain(&domain),
                format!("Web game hosted on {domain}"),
                None,
            ),
        };
        Ok(GamePreview {
            canonical_url: parsed.canonical(),
            title,
            description,
            logo_url,
            is_duplicate: dup.is_some(),
            duplicate_id: dup.map(|g| g.id),
        })
    }

    /// Add a game by URL after safe metadata enrichment (and optional custom overrides).
    pub fn add_game_from_url(
        &mut self,
        raw_url: &str,
        custom_title: Option<&str>,
        category: &str,
    ) -> Result<GameEntry, String> {
        let preview = self.preview_game_url(raw_url)?;
        let title = custom_title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&preview.title);
        let entry = self.add_game_offline(
            &preview.canonical_url,
            Some(title),
            Some(&preview.description),
            category,
        )?;
        if let Some(slot) = self.games.iter_mut().find(|g| g.id == entry.id)
            && slot.logo_url.is_none()
        {
            slot.logo_url = preview.logo_url.clone();
            return Ok(slot.clone());
        }
        Ok(entry)
    }

    /// Find an existing entry by canonical URL (returns None for distinct origins/paths).
    pub fn find_by_url(&self, raw_url: &str) -> Option<&GameEntry> {
        let key = canonical_game_key(raw_url).ok()?;
        self.games
            .iter()
            .find(|g| canonical_game_key(&g.url).ok().as_deref() == Some(&key))
    }

    /// Manually override or replace a game's logo (supports HTTPS URL or local file reference).
    pub fn set_custom_logo(&mut self, id: u64, logo_ref: Option<&str>) -> bool {
        let Some(g) = self.games.iter_mut().find(|g| g.id == id) else {
            return false;
        };
        g.custom_logo_override = logo_ref
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        true
    }

    /// Return the effective logo source or `None` when monogram initials fallback should be used.
    pub fn effective_logo<'a>(&self, entry: &'a GameEntry) -> Option<&'a str> {
        entry
            .custom_logo_override
            .as_deref()
            .or(entry.logo_cache_file.as_deref())
            .or(entry.logo_url.as_deref())
    }

    /// Build the user-facing confirmation prompt before deleting a game entry.
    pub fn removal_confirmation(&self, id: u64) -> Option<RemovalConfirmation> {
        let g = self.games.iter().find(|g| g.id == id)?;
        let removes_cached_logo = g.logo_cache_file.as_ref().is_some_and(|f| {
            self.games
                .iter()
                .filter(|other| other.id != id)
                .all(|other| other.logo_cache_file.as_deref() != Some(f.as_str()))
        });
        let cache_note = if removes_cached_logo {
            "Locally cached logo, metadata, and per-game settings will be removed."
        } else {
            "Local game entry, metadata, and per-game settings will be removed."
        };
        Some(RemovalConfirmation {
            id: g.id,
            title: g.title.clone(),
            url: g.url.clone(),
            is_default: g.is_default,
            removes_cached_logo,
            message: format!(
                "Remove '{}' from Cairn Gaming Hub? {cache_note} The remote website, other games, browsing history, and bookmarks will NOT be deleted.",
                g.title
            ),
        })
    }

    /// Simple in-memory removal helper retained for convenience/tests.
    pub fn remove_game(&mut self, id: u64) -> bool {
        let Some(pos) = self.games.iter().position(|g| g.id == id) else {
            return false;
        };
        let entry = self.games.remove(pos);
        let mut marked = false;
        if entry.is_default
            && let Ok(key) = canonical_game_key(&entry.url)
            && !self.removed_defaults.contains(&key)
        {
            self.removed_defaults.push(key);
            marked = true;
        }
        self.last_removed = Some(RemovedGameRecord {
            entry,
            index: pos,
            was_default_marked_removed: marked,
        });
        true
    }

    /// Confirmed, persistent removal with rollback if saving fails and safe orphan logo cleanup.
    pub fn remove_game_persisted(
        &mut self,
        id: u64,
        confirmed: bool,
        save_path: &Path,
        logo_cache_dir: Option<&Path>,
    ) -> Result<RemovalResult, String> {
        if !confirmed {
            return Err("Removal requires explicit user confirmation".to_string());
        }
        let Some(pos) = self.games.iter().position(|g| g.id == id) else {
            return Err(format!("Game id {id} not found"));
        };
        let removed_entry = self.games.remove(pos);
        let mut marked_key: Option<String> = None;
        if removed_entry.is_default
            && let Ok(key) = canonical_game_key(&removed_entry.url)
            && !self.removed_defaults.contains(&key)
        {
            self.removed_defaults.push(key.clone());
            marked_key = Some(key);
        }

        // Persist FIRST; if saving fails, roll back completely so UI never lies about removal.
        if let Err(save_err) = self.save(save_path) {
            self.games.insert(pos, removed_entry);
            if let Some(k) = marked_key {
                self.removed_defaults.retain(|u| u != &k);
            }
            return Err(format!("Could not save library after removal: {save_err}"));
        }

        let mut cleanup_warning = None;
        if let (Some(dir), Some(fname)) = (logo_cache_dir, removed_entry.logo_cache_file.as_deref())
        {
            let still_used = self
                .games
                .iter()
                .any(|g| g.logo_cache_file.as_deref() == Some(fname));
            if !still_used {
                let target = dir.join(fname);
                if target.exists()
                    && let Err(e) = fs::remove_file(&target)
                {
                    cleanup_warning = Some(format!(
                        "Game removed, but cached logo cleanup failed for {}: {e}",
                        target.display()
                    ));
                }
            }
        }

        let title = removed_entry.title.clone();
        self.last_removed = Some(RemovedGameRecord {
            entry: removed_entry,
            index: pos,
            was_default_marked_removed: marked_key.is_some(),
        });

        Ok(RemovalResult {
            removed_id: id,
            removed_title: title,
            cleanup_warning,
            can_undo: true,
        })
    }

    /// Return the title of the most recently removed game when immediate Undo is available.
    pub fn last_removed_title(&self) -> Option<&str> {
        self.last_removed.as_ref().map(|r| r.entry.title.as_str())
    }

    /// Immediately restore the most recently removed game (does not duplicate if already present).
    pub fn undo_last_remove(&mut self) -> Option<GameEntry> {
        let rec = self.last_removed.take()?;
        let canon = canonical_game_key(&rec.entry.url).ok()?;
        if rec.was_default_marked_removed {
            self.removed_defaults.retain(|u| u != &canon);
        }
        if let Some(existing) = self
            .games
            .iter()
            .find(|g| canonical_game_key(&g.url).ok().as_deref() == Some(&canon))
        {
            return Some(existing.clone());
        }
        let insert_at = rec.index.min(self.games.len());
        let restored = rec.entry.clone();
        self.games.insert(insert_at, rec.entry);
        Some(restored)
    }

    /// Restore the original 9 preconfigured games without duplicating entries or removing custom games.
    pub fn restore_defaults(&mut self) -> usize {
        self.removed_defaults.clear();
        let mut added = 0usize;
        for spec in DEFAULT_GAMES {
            let Ok(key) = canonical_game_key(spec.url) else {
                continue;
            };
            let exists = self
                .games
                .iter()
                .any(|g| canonical_game_key(&g.url).ok().as_deref() == Some(&key));
            if !exists && self.insert_default_spec(spec).is_ok() {
                added += 1;
            }
        }
        added
    }

    pub fn toggle_favorite(&mut self, id: u64) -> Option<bool> {
        let g = self.games.iter_mut().find(|g| g.id == id)?;
        g.favorite = !g.favorite;
        Some(g.favorite)
    }

    pub fn update_game_settings(
        &mut self,
        id: u64,
        perf_profile: PerfProfile,
        allow_adblock_exception: bool,
    ) -> bool {
        let Some(g) = self.games.iter_mut().find(|g| g.id == id) else {
            return false;
        };
        g.perf_profile = perf_profile;
        g.allow_adblock_exception = allow_adblock_exception;
        true
    }

    pub fn mark_launched(&mut self, id: u64) -> Option<GameEntry> {
        let g = self.games.iter_mut().find(|g| g.id == id)?;
        g.play_count = g.play_count.saturating_add(1);
        g.last_played = unix_now();
        Some(g.clone())
    }

    /// Filter and sort games by search text, category, favorite status, and recency.
    pub fn query_games(
        &self,
        query: &str,
        category: Option<&str>,
        favorites_only: bool,
        sort_recent: bool,
    ) -> Vec<&GameEntry> {
        let q = query.trim().to_ascii_lowercase();
        let mut list: Vec<&GameEntry> = self
            .games
            .iter()
            .filter(|g| !favorites_only || g.favorite)
            .filter(|g| category.is_none_or(|c| c.is_empty() || g.category.eq_ignore_ascii_case(c)))
            .filter(|g| {
                q.is_empty()
                    || g.title.to_ascii_lowercase().contains(&q)
                    || g.description.to_ascii_lowercase().contains(&q)
                    || g.domain.to_ascii_lowercase().contains(&q)
                    || g.category.to_ascii_lowercase().contains(&q)
            })
            .collect();
        if sort_recent {
            list.sort_by(|a, b| {
                b.last_played
                    .cmp(&a.last_played)
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
        list
    }

    /// Download and locally cache a game's logo bytes safely (no script execution).
    pub fn cache_game_logo(&mut self, id: u64, logo_cache_dir: &Path) -> Result<PathBuf, String> {
        let Some(logo_url) = self.games.iter().find(|g| g.id == id).and_then(|g| {
            g.custom_logo_override
                .clone()
                .or_else(|| g.logo_url.clone())
        }) else {
            return Err("no logo URL configured".to_string());
        };
        let norm = normalize_safe_game_url(&logo_url)?;
        let parsed = ParsedUrl::parse(&norm)?;
        let cfg = HttpConfig {
            timeout: Duration::from_secs(6),
            max_body_bytes: MAX_LOGO_BYTES,
            max_redirects: 4,
            enable_openssl_tls: true,
            block_private_ips: true,
            ..HttpConfig::default()
        };
        let resp = fetch(&parsed, &cfg)?;
        if !(200..300).contains(&resp.status) {
            return Err(format!("HTTP {} fetching logo", resp.status));
        }
        let ext = detect_image_ext(&resp.body, &resp.content_type)
            .ok_or_else(|| "logo payload is not a supported image".to_string())?;
        fs::create_dir_all(logo_cache_dir)
            .map_err(|e| format!("failed to create logo cache dir: {e}"))?;
        let fname = format!("logo-{:016x}.{ext}", fnv1a_64(norm.as_bytes()));
        let full = logo_cache_dir.join(&fname);
        let tmp = full.with_extension("tmp");
        fs::write(&tmp, &resp.body).map_err(|e| format!("write logo cache: {e}"))?;
        fs::rename(&tmp, &full).map_err(|e| format!("commit logo cache: {e}"))?;
        if let Some(g) = self.games.iter_mut().find(|g| g.id == id) {
            g.logo_cache_file = Some(fname);
        }
        Ok(full)
    }

    pub fn to_json(&self) -> Json {
        let mut root = Json::object();
        root.insert("next_id", Json::Number(self.next_id as f64));
        root.insert(
            "removed_defaults",
            Json::Array(
                self.removed_defaults
                    .iter()
                    .map(|s| Json::String(s.clone()))
                    .collect(),
            ),
        );
        let items: Vec<Json> = self
            .games
            .iter()
            .map(|g| {
                let mut o = Json::object();
                o.insert("id", Json::Number(g.id as f64));
                o.insert("title", Json::String(g.title.clone()));
                o.insert("url", Json::String(g.url.clone()));
                o.insert("domain", Json::String(g.domain.clone()));
                o.insert("description", Json::String(g.description.clone()));
                o.insert("category", Json::String(g.category.clone()));
                o.insert("monogram", Json::String(g.monogram.clone()));
                o.insert("accent_primary", Json::String(g.accent_primary.clone()));
                o.insert("accent_secondary", Json::String(g.accent_secondary.clone()));
                if let Some(l) = &g.logo_url {
                    o.insert("logo_url", Json::String(l.clone()));
                }
                if let Some(f) = &g.logo_cache_file {
                    o.insert("logo_cache_file", Json::String(f.clone()));
                }
                if let Some(c) = &g.custom_logo_override {
                    o.insert("custom_logo_override", Json::String(c.clone()));
                }
                o.insert("is_default", Json::Bool(g.is_default));
                o.insert("desktop_first", Json::Bool(g.desktop_first));
                o.insert("mobile_compat", Json::String(g.mobile_compat.clone()));
                o.insert(
                    "perf_profile",
                    Json::String(g.perf_profile.as_str().to_string()),
                );
                o.insert(
                    "allow_adblock_exception",
                    Json::Bool(g.allow_adblock_exception),
                );
                o.insert("favorite", Json::Bool(g.favorite));
                o.insert("play_count", Json::Number(g.play_count as f64));
                o.insert("last_played", Json::Number(g.last_played as f64));
                o.insert("total_play_secs", Json::Number(g.total_play_secs as f64));
                o
            })
            .collect();
        root.insert("games", Json::Array(items));
        root
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| format!("failed to create games dir: {e}"))?;
        }
        let tmp = path.with_extension("games.tmp");
        fs::write(&tmp, self.to_json().to_pretty_string())
            .map_err(|e| format!("failed to save games: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("failed to commit games file: {e}"))?;
        Ok(())
    }

    pub fn load(path: &Path) -> Self {
        if !path.exists() {
            return Self::with_defaults();
        }
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::with_defaults();
        };
        let Ok(json) = Json::parse(&raw) else {
            return Self::with_defaults();
        };
        let next_id = json.get("next_id").and_then(Json::as_u64).unwrap_or(1);
        let removed_defaults: Vec<String> = json
            .get("removed_defaults")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Json::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let mut games = Vec::new();
        if let Some(arr) = json.get("games").and_then(Json::as_array) {
            for item in arr {
                let (Some(id), Some(title), Some(url)) = (
                    item.get("id").and_then(Json::as_u64),
                    item.get("title").and_then(Json::as_str),
                    item.get("url").and_then(Json::as_str),
                ) else {
                    continue;
                };
                let (ap, as_) = tile_palette(url);
                games.push(GameEntry {
                    id,
                    title: title.to_string(),
                    url: url.to_string(),
                    domain: item
                        .get("domain")
                        .and_then(Json::as_str)
                        .unwrap_or("")
                        .to_string(),
                    description: item
                        .get("description")
                        .and_then(Json::as_str)
                        .unwrap_or("")
                        .to_string(),
                    category: item
                        .get("category")
                        .and_then(Json::as_str)
                        .unwrap_or("Custom")
                        .to_string(),
                    monogram: item
                        .get("monogram")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| make_monogram(title)),
                    accent_primary: item
                        .get("accent_primary")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                        .unwrap_or(ap),
                    accent_secondary: item
                        .get("accent_secondary")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                        .unwrap_or(as_),
                    logo_url: item
                        .get("logo_url")
                        .and_then(Json::as_str)
                        .map(str::to_string),
                    logo_cache_file: item
                        .get("logo_cache_file")
                        .and_then(Json::as_str)
                        .map(str::to_string),
                    custom_logo_override: item
                        .get("custom_logo_override")
                        .and_then(Json::as_str)
                        .map(str::to_string),
                    is_default: item
                        .get("is_default")
                        .and_then(Json::as_bool)
                        .unwrap_or(false),
                    desktop_first: item
                        .get("desktop_first")
                        .and_then(Json::as_bool)
                        .unwrap_or(false),
                    mobile_compat: item
                        .get("mobile_compat")
                        .and_then(Json::as_str)
                        .unwrap_or("unverified")
                        .to_string(),
                    perf_profile: item
                        .get("perf_profile")
                        .and_then(Json::as_str)
                        .map(PerfProfile::parse)
                        .unwrap_or_default(),
                    allow_adblock_exception: item
                        .get("allow_adblock_exception")
                        .and_then(Json::as_bool)
                        .unwrap_or(false),
                    favorite: item
                        .get("favorite")
                        .and_then(Json::as_bool)
                        .unwrap_or(false),
                    play_count: item.get("play_count").and_then(Json::as_u64).unwrap_or(0) as u32,
                    last_played: item.get("last_played").and_then(Json::as_u64).unwrap_or(0),
                    total_play_secs: item
                        .get("total_play_secs")
                        .and_then(Json::as_u64)
                        .unwrap_or(0),
                });
            }
        }
        let mut lib = Self {
            next_id: next_id.max(games.iter().map(|g| g.id + 1).max().unwrap_or(1)),
            games,
            removed_defaults,
            last_removed: None,
        };
        // Non-destructively add any newly introduced default games the user never removed.
        for spec in DEFAULT_GAMES {
            if let Ok(key) = canonical_game_key(spec.url)
                && !lib.removed_defaults.contains(&key)
                && !lib
                    .games
                    .iter()
                    .any(|g| canonical_game_key(&g.url).ok().as_deref() == Some(&key))
            {
                let _ = lib.insert_default_spec(spec);
            }
        }
        lib
    }
}

/// Extracted HTML metadata & ranked logo candidates (no JavaScript executed).
#[derive(Debug, Clone, Default)]
pub struct ParsedGameMetadata {
    pub title: Option<String>,
    pub description: Option<String>,
    pub og_image: Option<String>,
    pub twitter_image: Option<String>,
    pub manifest_url: Option<String>,
    pub apple_touch_icon: Option<String>,
    pub favicon: Option<String>,
}

/// Parse `<title>`, `<meta>`, OG/Twitter images, icons, and manifest link without running scripts.
pub fn parse_game_metadata(html: &str, base_url: &str) -> ParsedGameMetadata {
    let mut meta = ParsedGameMetadata::default();
    let lower = html.to_ascii_lowercase();

    if let Some(s) = lower.find("<title")
        && let Some(gt) = lower[s..].find('>')
        && let Some(end) = lower[s + gt + 1..].find("</title>")
    {
        let raw = decode_entities(&html[s + gt + 1..s + gt + 1 + end]);
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            meta.title = Some(trimmed.chars().take(64).collect());
        }
    }

    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find('<') {
        let start = pos + rel;
        let Some(gt_rel) = lower[start..].find('>') else {
            break;
        };
        let tag = &html[start + 1..start + gt_rel];
        let tag_low = &lower[start + 1..start + gt_rel];
        pos = start + gt_rel + 1;

        if tag_low.starts_with("meta") {
            let prop = extract_attr(tag, "property")
                .or_else(|| extract_attr(tag, "name"))
                .unwrap_or_default()
                .to_ascii_lowercase();
            let content = extract_attr(tag, "content").unwrap_or_default();
            if content.is_empty() {
                continue;
            }
            match prop.as_str() {
                "og:title" if meta.title.is_none() => {
                    meta.title = Some(content.chars().take(64).collect());
                }
                "description" | "og:description" | "twitter:description"
                    if meta.description.is_none() =>
                {
                    meta.description = Some(content.chars().take(200).collect());
                }
                "og:image" | "og:image:url" | "og:image:secure_url" if meta.og_image.is_none() => {
                    meta.og_image = resolve_meta_url(base_url, &content);
                }
                "twitter:image" | "twitter:image:src" if meta.twitter_image.is_none() => {
                    meta.twitter_image = resolve_meta_url(base_url, &content);
                }
                _ => {}
            }
        } else if tag_low.starts_with("link") {
            let rel_attr = extract_attr(tag, "rel")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let href = extract_attr(tag, "href").unwrap_or_default();
            if href.is_empty() {
                continue;
            }
            if rel_attr.contains("manifest") && meta.manifest_url.is_none() {
                meta.manifest_url = resolve_meta_url(base_url, &href);
            } else if rel_attr.contains("apple-touch-icon") && meta.apple_touch_icon.is_none() {
                meta.apple_touch_icon = resolve_meta_url(base_url, &href);
            } else if rel_attr.contains("icon") && meta.favicon.is_none() {
                meta.favicon = resolve_meta_url(base_url, &href);
            }
        }
    }
    meta
}

/// Prefer official game branding (`og:image`, `twitter:image`, `apple-touch-icon`, then favicon).
pub fn pick_best_logo_url(meta: &ParsedGameMetadata, base_url: &str) -> Option<String> {
    if let Some(m_url) = &meta.manifest_url
        && let Ok(parsed) = ParsedUrl::parse(m_url)
        && let Ok(json_text) = fetch_safe_text(&parsed, 128 * 1024)
        && let Some(icon) = extract_largest_manifest_icon(&json_text, m_url)
    {
        return Some(icon);
    }
    meta.og_image
        .clone()
        .or_else(|| meta.twitter_image.clone())
        .or_else(|| meta.apple_touch_icon.clone())
        .or_else(|| meta.favicon.clone())
        .or_else(|| {
            ParsedUrl::parse(base_url)
                .ok()
                .map(|u| format!("{}/favicon.ico", u.origin()))
        })
}

/// Parse a Web App Manifest JSON `icons` array selecting the largest icon URL.
pub fn extract_largest_manifest_icon(manifest_json: &str, manifest_url: &str) -> Option<String> {
    let parsed = Json::parse(manifest_json).ok()?;
    let icons = parsed.get("icons")?.as_array()?;
    let mut best: Option<(u32, String)> = None;
    for icon in icons {
        let Some(src) = icon.get("src").and_then(Json::as_str) else {
            continue;
        };
        let size = icon
            .get("sizes")
            .and_then(Json::as_str)
            .and_then(|s| s.split('x').next())
            .and_then(|w| w.trim().parse::<u32>().ok())
            .unwrap_or(64);
        if let Some(resolved) = resolve_meta_url(manifest_url, src)
            && best.as_ref().is_none_or(|(bs, _)| size > *bs)
        {
            best = Some((size, resolved));
        }
    }
    best.map(|(_, u)| u)
}

/// Real performance telemetry collector (never fabricates unsupported metrics).
#[derive(Debug, Clone)]
pub struct PerfSnapshot {
    pub current_fps: f64,
    pub average_fps: f64,
    pub frame_time_ms: f64,
    pub one_percent_low_fps: f64,
    pub dropped_frames: u64,
    pub load_time_ms: Option<f64>,
    pub rss_bytes: Option<u64>,
    pub gpu_info: String,
}

#[derive(Debug, Clone)]
pub struct PerfMonitor {
    pub enabled: bool,
    frame_times_ms: VecDeque<f64>,
    budget_ms: f64,
    pub dropped_frames: u64,
    pub load_time_ms: Option<f64>,
    pub gpu_info: String,
}

impl Default for PerfMonitor {
    fn default() -> Self {
        Self::new(16.67, "unavailable (software tiny-skia)")
    }
}

impl PerfMonitor {
    pub fn new(budget_ms: f64, gpu_info: impl Into<String>) -> Self {
        Self {
            enabled: false,
            frame_times_ms: VecDeque::with_capacity(PERF_HISTORY_CAP),
            budget_ms: budget_ms.max(4.0),
            dropped_frames: 0,
            load_time_ms: None,
            gpu_info: gpu_info.into(),
        }
    }

    pub fn record_frame(&mut self, frame_ms: f64) {
        if frame_ms <= 0.0 || !frame_ms.is_finite() {
            return;
        }
        if frame_ms > self.budget_ms * 1.15 {
            self.dropped_frames = self.dropped_frames.saturating_add(1);
        }
        if self.frame_times_ms.len() >= PERF_HISTORY_CAP {
            self.frame_times_ms.pop_front();
        }
        self.frame_times_ms.push_back(frame_ms);
    }

    pub fn record_load_ms(&mut self, load_ms: f64) {
        self.load_time_ms = Some(load_ms.max(0.0));
    }

    pub fn snapshot(&self) -> PerfSnapshot {
        if self.frame_times_ms.is_empty() {
            return PerfSnapshot {
                current_fps: 0.0,
                average_fps: 0.0,
                frame_time_ms: 0.0,
                one_percent_low_fps: 0.0,
                dropped_frames: self.dropped_frames,
                load_time_ms: self.load_time_ms,
                rss_bytes: read_process_rss_bytes(),
                gpu_info: self.gpu_info.clone(),
            };
        }
        let last_ms = *self.frame_times_ms.back().unwrap_or(&0.0);
        let avg_ms = self.frame_times_ms.iter().sum::<f64>() / self.frame_times_ms.len() as f64;
        let mut sorted: Vec<f64> = self.frame_times_ms.iter().copied().collect();
        sorted.sort_by(|a, b| b.total_cmp(a));
        let p99_idx = ((sorted.len() as f64) * 0.01).floor() as usize;
        let worst_1pct_ms = sorted[p99_idx.min(sorted.len() - 1)];
        PerfSnapshot {
            current_fps: if last_ms > 0.0 { 1000.0 / last_ms } else { 0.0 },
            average_fps: if avg_ms > 0.0 { 1000.0 / avg_ms } else { 0.0 },
            frame_time_ms: last_ms,
            one_percent_low_fps: if worst_1pct_ms > 0.0 {
                1000.0 / worst_1pct_ms
            } else {
                0.0
            },
            dropped_frames: self.dropped_frames,
            load_time_ms: self.load_time_ms,
            rss_bytes: read_process_rss_bytes(),
            gpu_info: self.gpu_info.clone(),
        }
    }
}

fn read_process_rss_bytes() -> Option<u64> {
    let raw = fs::read_to_string("/proc/self/statm").ok()?;
    let rss_pages: u64 = raw.split_whitespace().nth(1)?.parse().ok()?;
    Some(rss_pages.saturating_mul(4096))
}

fn extract_attr(tag: &str, name: &str) -> Option<String> {
    let low = tag.to_ascii_lowercase();
    let needle = format!("{name}=");
    let pos = low.find(&needle)?;
    let rest = &tag[pos + needle.len()..];
    let rest = rest.trim_start();
    let val = if let Some(after_q) = rest.strip_prefix('"') {
        after_q.split('"').next()?
    } else if let Some(after_q) = rest.strip_prefix('\'') {
        after_q.split('\'').next()?
    } else {
        rest.split_whitespace().next()?
    };
    Some(decode_entities(val.trim()))
}

fn resolve_meta_url(base_url: &str, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with("data:") {
        return None;
    }
    let resolved = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        ParsedUrl::parse(base_url)
            .ok()?
            .resolve(trimmed)?
            .canonical()
    };
    normalize_safe_game_url(&resolved).ok()
}

fn fetch_safe_html(parsed: &ParsedUrl) -> Result<String, String> {
    fetch_safe_text(parsed, MAX_METADATA_BYTES)
}

fn fetch_safe_text(parsed: &ParsedUrl, max_bytes: usize) -> Result<String, String> {
    let cfg = HttpConfig {
        timeout: Duration::from_secs(6),
        max_body_bytes: max_bytes,
        max_redirects: 4,
        enable_openssl_tls: true,
        block_private_ips: true,
        ..HttpConfig::default()
    };
    let resp = fetch(parsed, &cfg)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("HTTP {}", resp.status));
    }
    Ok(resp.text_lossy())
}

fn detect_image_ext(bytes: &[u8], content_type: &str) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Some("png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("jpg");
    }
    if bytes.starts_with(b"GIF8") {
        return Some("gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        return Some("ico");
    }
    let ct = content_type.to_ascii_lowercase();
    if ct.contains("image/svg") {
        return Some("svg");
    }
    None
}

/// Canonical duplicate-detection key (normalizes root trailing slash while keeping origins & paths distinct).
pub fn canonical_game_key(raw_url: &str) -> Result<String, String> {
    let norm = normalize_safe_game_url(raw_url)?;
    let parsed = ParsedUrl::parse(&norm)?;
    let mut canon = parsed.canonical();
    if canon.ends_with('/') {
        let trimmed = canon.trim_end_matches('/');
        if trimmed.matches('/').count() >= 2 {
            canon = trimmed.to_string();
        }
    }
    Ok(canon.to_ascii_lowercase())
}

fn title_from_domain(domain: &str) -> String {
    let base = domain.split('.').next().unwrap_or(domain);
    let mut chars = base.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Web Game".to_string(),
    }
}

fn make_monogram(title: &str) -> String {
    let words: Vec<&str> = title.split_whitespace().collect();
    if words.len() >= 2 {
        let a = words[0].chars().next().unwrap_or('G');
        let b = words[1].chars().next().unwrap_or('X');
        format!("{}{}", a.to_uppercase(), b.to_uppercase())
    } else {
        title
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .flat_map(char::to_uppercase)
            .collect()
    }
}

fn tile_palette(seed: &str) -> (String, String) {
    let palettes = [
        ("#1d4ed8", "#0f172a"),
        ("#0f766e", "#111827"),
        ("#7c3aed", "#1e1b4b"),
        ("#b91c1c", "#18181b"),
        ("#c2410c", "#1c1917"),
        ("#0369a1", "#0c4a6e"),
        ("#15803d", "#052e16"),
        ("#a21caf", "#2e1065"),
    ];
    let idx = (fnv1a_64(seed.as_bytes()) as usize) % palettes.len();
    (palettes[idx].0.to_string(), palettes[idx].1.to_string())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Strictly validate a game URL: allow only HTTP(S), block unsafe schemes, localhost,
/// private networks, link-local, and loopback/internal hosts.
pub fn normalize_safe_game_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("Game URL cannot be empty".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    for bad in [
        "javascript:",
        "vbscript:",
        "data:",
        "file:",
        "blob:",
        "ftp:",
        "cairn:",
        "about:",
    ] {
        if lower.starts_with(bad) {
            return Err(format!("Blocked unsafe game URL scheme '{bad}'"));
        }
    }
    let normalized = if lower.starts_with("http://") || lower.starts_with("https://") {
        trimmed.to_string()
    } else if lower.contains("://") {
        return Err("Only http:// and https:// game URLs are allowed".to_string());
    } else {
        format!("https://{trimmed}")
    };
    let parsed = ParsedUrl::parse(&normalized)?;
    let host = parsed
        .host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host == "cairn.local"
    {
        return Err(format!("Blocked private/local game destination '{host}'"));
    }
    if let Ok(ip) = host.parse::<IpAddr>()
        && is_private_or_local_ip(ip)
    {
        return Err(format!(
            "Blocked private-network IP game destination '{ip}'"
        ));
    }
    let safety = cairn_search::inspect_url_safety(&normalized);
    if !safety.safe_to_open {
        return Err(safety
            .warning
            .unwrap_or_else(|| "unsafe game URL".to_string()));
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_library_contains_all_nine_exact_urls_and_keeps_strada_separate() {
        let lib = GameLibrary::with_defaults();
        assert_eq!(lib.games.len(), 9);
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
        for url in expected {
            assert!(
                lib.games.iter().any(|g| g.url == url),
                "missing exact default URL: {url}"
            );
        }
        let cinderglass = lib
            .games
            .iter()
            .find(|g| g.url == "https://cinderglass-omega.vercel.app/")
            .unwrap();
        assert!(cinderglass.desktop_first);
        assert_eq!(cinderglass.mobile_compat, "unverified");
        assert!(!cinderglass.allow_adblock_exception);
    }

    #[test]
    fn blocks_unsafe_schemes_localhost_and_private_networks() {
        assert!(normalize_safe_game_url("javascript:alert(1)").is_err());
        assert!(normalize_safe_game_url("file:///etc/passwd").is_err());
        assert!(normalize_safe_game_url("ftp://example.com/game").is_err());
        assert!(normalize_safe_game_url("http://localhost:8080/game").is_err());
        assert!(normalize_safe_game_url("http://127.0.0.1/game").is_err());
        assert!(normalize_safe_game_url("http://192.168.1.5/game").is_err());
        assert!(normalize_safe_game_url("http://10.0.0.1/game").is_err());
        assert!(normalize_safe_game_url("https://cairn.local/").is_err());
    }

    #[test]
    fn parses_official_metadata_logo_and_manifest_without_scripts() {
        let html = r#"<!doctype html><html><head>
          <title>Alpine Racer</title>
          <meta name="description" content="Fast mountain driving.">
          <meta property="og:image" content="/assets/official-logo.png">
          <link rel="icon" href="/favicon.ico">
          <script>window.hacked = true;</script>
        </head></html>"#;
        let meta = parse_game_metadata(html, "https://racer.example/");
        assert_eq!(meta.title.as_deref(), Some("Alpine Racer"));
        assert_eq!(
            meta.og_image.as_deref(),
            Some("https://racer.example/assets/official-logo.png")
        );
        assert_eq!(
            pick_best_logo_url(&meta, "https://racer.example/").as_deref(),
            Some("https://racer.example/assets/official-logo.png")
        );
        let manifest = r#"{"icons":[{"src":"/i64.png","sizes":"64x64"},{"src":"/i512.png","sizes":"512x512"}]}"#;
        assert_eq!(
            extract_largest_manifest_icon(manifest, "https://racer.example/manifest.json")
                .as_deref(),
            Some("https://racer.example/i512.png")
        );
    }

    #[test]
    fn remove_confirm_undo_restore_defaults_persistence_and_failure_rollback() {
        let dir = std::env::temp_dir().join(format!("cairn_games_test_{}", std::process::id()));
        let logos = dir.join("logos");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&logos).unwrap();
        let save_path = dir.join("games.json");

        let mut lib = GameLibrary::with_defaults();
        let custom = lib
            .add_game_offline(
                "https://play.example.org/arcade/",
                Some("Star Drift"),
                None,
                "Action",
            )
            .unwrap();
        // Duplicate canonical URL does not add another entry.
        let dup = lib
            .add_game_offline(
                "https://play.example.org/arcade",
                Some("Star Drift 2"),
                None,
                "Action",
            )
            .unwrap();
        assert_eq!(dup.id, custom.id);
        assert_eq!(lib.games.len(), 10);

        // Attach a fake cached logo file to verify orphan cleanup.
        let logo_file = logos.join("logo-custom.png");
        fs::write(&logo_file, b"\x89PNG\r\n\x1a\n").unwrap();
        lib.games
            .iter_mut()
            .find(|g| g.id == custom.id)
            .unwrap()
            .logo_cache_file = Some("logo-custom.png".to_string());

        // Require explicit confirmation.
        let conf = lib.removal_confirmation(custom.id).unwrap();
        assert!(conf.removes_cached_logo);
        assert!(
            lib.remove_game_persisted(custom.id, false, &save_path, Some(&logos))
                .is_err()
        );
        assert_eq!(lib.games.len(), 10);

        // Confirmed removal deletes custom game + orphaned logo and persists.
        let res = lib
            .remove_game_persisted(custom.id, true, &save_path, Some(&logos))
            .unwrap();
        assert!(res.can_undo);
        assert!(!logo_file.exists());
        assert_eq!(lib.games.len(), 9);

        // Undo brings custom game back cleanly.
        assert!(lib.undo_last_remove().is_some());
        assert_eq!(lib.games.len(), 10);

        // Remove a preconfigured default game -> persists across reload!
        let strada_id = lib.find_by_url("https://stradagame.com/").unwrap().id;
        lib.remove_game_persisted(strada_id, true, &save_path, Some(&logos))
            .unwrap();
        lib.save(&save_path).unwrap();
        let mut reloaded = GameLibrary::load(&save_path);
        assert!(reloaded.find_by_url("https://stradagame.com/").is_none());
        // Alternative URL remains intact!
        assert!(
            reloaded
                .find_by_url("https://strada-passo-sera.lexn8.chatgpt.site/")
                .is_some()
        );

        // Restore defaults adds StradaGame back without duplicating or removing custom games.
        let restored_count = reloaded.restore_defaults();
        assert_eq!(restored_count, 1);
        assert_eq!(reloaded.games.len(), 10);

        // Persistence failure rolls back removal instead of claiming success.
        let bad_save = dir.join("as_dir");
        fs::create_dir_all(&bad_save).unwrap();
        let before = reloaded.games.len();
        assert!(
            reloaded
                .remove_game_persisted(custom.id, true, &bad_save, Some(&logos))
                .is_err()
        );
        assert_eq!(reloaded.games.len(), before);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn perf_monitor_records_real_frames_and_dropped_count() {
        let mut pm = PerfMonitor::new(16.67, "test_gpu");
        pm.record_frame(10.0);
        pm.record_frame(25.0);
        pm.record_frame(12.0);
        pm.record_load_ms(42.5);
        let snap = pm.snapshot();
        assert_eq!(snap.dropped_frames, 1);
        assert_eq!(snap.load_time_ms, Some(42.5));
        assert!(snap.average_fps > 40.0 && snap.average_fps < 90.0);
        assert!(snap.one_percent_low_fps > 0.0);
    }
}
