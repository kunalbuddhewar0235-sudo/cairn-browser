//! Steam-like persistent web game library.
//!
//! Stores user-added web games (URL, title, description, category, cover accent colors,
//! play counts, favorites, last played timestamp) and automatically enriches pasted URLs
//! by fetching page metadata via Cairn's pure-Rust HTTP client.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use cairn_search::json::Json;
use cairn_search::text::fnv1a_64;
use cairn_search::url::ParsedUrl;

use crate::adblock::fetch_page_title_and_desc;

/// Single game entry rendered as a Steam-style capsule tile in Game Mode.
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
    pub favorite: bool,
    pub play_count: u32,
    pub last_played: u64,
    pub total_play_secs: u64,
}

/// Persistent collection of web-based games.
#[derive(Debug, Clone)]
pub struct GameLibrary {
    pub next_id: u64,
    pub games: Vec<GameEntry>,
}

impl Default for GameLibrary {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl GameLibrary {
    /// Pre-populated with well-known free browser games so Game Mode feels alive on first launch.
    pub fn with_defaults() -> Self {
        let mut lib = Self {
            next_id: 1,
            games: Vec::new(),
        };
        let seeds = [
            (
                "2048",
                "https://play2048.co/",
                "Slide numbered tiles and combine them to reach the 2048 tile.",
                "Puzzle",
            ),
            (
                "Lichess",
                "https://lichess.org/",
                "Free, open-source online chess with puzzles, bots, and live games.",
                "Strategy",
            ),
            (
                "Tetris",
                "https://tetris.com/play-tetris",
                "Classic block-stacking arcade challenge playable in fullscreen.",
                "Arcade",
            ),
            (
                "GeoFS",
                "https://www.geo-fs.com/geofs.php",
                "Free browser-based global flight simulator built on WebGL.",
                "Sim",
            ),
            (
                "Krunker",
                "https://krunker.io/",
                "Fast-paced browser FPS arena running natively in WebGL.",
                "Action",
            ),
            (
                "Slither.io",
                "https://slither.io/",
                "Grow the longest glowing serpent across a live multiplayer arena.",
                "Arcade",
            ),
            (
                "Minecraft Classic",
                "https://classic.minecraft.net/",
                "Original browser edition of Minecraft creative sandbox building.",
                "Sim",
            ),
            (
                "Slow Roads",
                "https://slowroads.io/",
                "Endless procedural zen driving game rendered smoothly in 3D.",
                "Sim",
            ),
        ];
        for (title, url, desc, cat) in seeds {
            let _ = lib.add_game_offline(url, Some(title), Some(desc), cat);
        }
        lib
    }

    /// Add a game URL without network metadata lookup (fast, offline-safe).
    pub fn add_game_offline(
        &mut self,
        raw_url: &str,
        custom_title: Option<&str>,
        custom_desc: Option<&str>,
        category: &str,
    ) -> Result<GameEntry, String> {
        let normalized = normalize_safe_game_url(raw_url)?;
        let parsed = ParsedUrl::parse(&normalized)?;
        let canon = parsed.canonical();

        if let Some(existing) = self.games.iter().find(|g| g.url == canon) {
            return Ok(existing.clone());
        }

        let domain = parsed.host.trim_start_matches("www.").to_string();
        let title = custom_title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(48).collect::<String>())
            .unwrap_or_else(|| title_from_domain(&domain));
        let description = custom_desc
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(160).collect::<String>())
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
            url: canon,
            domain,
            description,
            category: cat.to_string(),
            accent_primary,
            accent_secondary,
            favorite: false,
            play_count: 0,
            last_played: 0,
            total_play_secs: 0,
        };
        self.next_id = self.next_id.saturating_add(1);
        self.games.push(entry.clone());
        Ok(entry)
    }

    /// Add a game by pasting a URL/link, automatically fetching `<title>` and `<meta description>`.
    pub fn add_game_from_url(
        &mut self,
        raw_url: &str,
        custom_title: Option<&str>,
        category: &str,
    ) -> Result<GameEntry, String> {
        let normalized = normalize_safe_game_url(raw_url)?;
        let parsed = ParsedUrl::parse(&normalized)?;
        let canon = parsed.canonical();

        let (fetched_title, fetched_desc) = if custom_title.is_none_or(|s| s.trim().is_empty()) {
            fetch_page_title_and_desc(&canon)
        } else {
            (None, fetch_page_title_and_desc(&canon).1)
        };

        let title = custom_title
            .filter(|s| !s.trim().is_empty())
            .or(fetched_title.as_deref());
        self.add_game_offline(&canon, title, fetched_desc.as_deref(), category)
    }

    pub fn remove_game(&mut self, id: u64) -> bool {
        let before = self.games.len();
        self.games.retain(|g| g.id != id);
        self.games.len() != before
    }

    pub fn toggle_favorite(&mut self, id: u64) -> Option<bool> {
        let g = self.games.iter_mut().find(|g| g.id == id)?;
        g.favorite = !g.favorite;
        Some(g.favorite)
    }

    pub fn mark_launched(&mut self, id: u64) -> Option<GameEntry> {
        let g = self.games.iter_mut().find(|g| g.id == id)?;
        g.play_count = g.play_count.saturating_add(1);
        g.last_played = unix_now();
        Some(g.clone())
    }

    pub fn to_json(&self) -> Json {
        let mut root = Json::object();
        root.insert("next_id", Json::Number(self.next_id as f64));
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
            let _ = fs::create_dir_all(parent);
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
                    favorite: item.get("favorite").and_then(Json::as_bool).unwrap_or(false),
                    play_count: item.get("play_count").and_then(Json::as_u64).unwrap_or(0) as u32,
                    last_played: item.get("last_played").and_then(Json::as_u64).unwrap_or(0),
                    total_play_secs: item
                        .get("total_play_secs")
                        .and_then(Json::as_u64)
                        .unwrap_or(0),
                });
            }
        }
        Self { next_id, games }
    }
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

pub fn normalize_safe_game_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    let lower = trimmed.to_ascii_lowercase();
    for bad in ["javascript:", "vbscript:", "data:", "file:", "blob:"] {
        if lower.starts_with(bad) {
            return Err(format!("Blocked unsafe game URL scheme '{bad}'"));
        }
    }
    let normalized = if lower.starts_with("http://") || lower.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let safety = cairn_search::inspect_url_safety(&normalized);
    if !safety.safe_to_open {
        return Err(safety.warning.unwrap_or_else(|| "unsafe game URL".to_string()));
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_favorite_launch_and_remove_game() {
        let mut lib = GameLibrary::with_defaults();
        let start_count = lib.games.len();
        let added = lib
            .add_game_offline("play.example.org/arcade", Some("Star Drift"), None, "Action")
            .unwrap();
        assert_eq!(added.url, "https://play.example.org/arcade");
        assert_eq!(added.monogram, "SD");
        assert_eq!(lib.games.len(), start_count + 1);
        assert_eq!(lib.toggle_favorite(added.id), Some(true));
        let launched = lib.mark_launched(added.id).unwrap();
        assert_eq!(launched.play_count, 1);
        assert!(lib.remove_game(added.id));
        assert_eq!(lib.games.len(), start_count);
        assert!(lib.add_game_offline("javascript:alert(1)", None, None, "Custom").is_err());
        assert!(lib.add_game_offline("file:///etc/passwd", None, None, "Custom").is_err());
    }
}
