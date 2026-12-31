//! Persistent bookmarks store (`bookmarks.json`) with URL safety validation.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use cairn_search::inspect_url_safety;
use cairn_search::json::Json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub folder: String,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct BookmarkStore {
    pub next_id: u64,
    pub items: Vec<Bookmark>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl BookmarkStore {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            items: Vec::new(),
        }
    }

    pub fn add(&mut self, url: &str, title: &str, folder: &str) -> Result<Bookmark, String> {
        let trimmed = url.trim();
        let safety = inspect_url_safety(trimmed);
        if !safety.safe_to_open {
            return Err(format!(
                "unsafe bookmark URL: {}",
                safety.warning.unwrap_or_else(|| "blocked".to_string())
            ));
        }
        if let Some(existing) = self.items.iter().find(|b| b.url == trimmed) {
            return Ok(existing.clone());
        }
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        let entry = Bookmark {
            id,
            url: trimmed.to_string(),
            title: if title.trim().is_empty() {
                trimmed.to_string()
            } else {
                title.trim().to_string()
            },
            folder: if folder.trim().is_empty() {
                "General".to_string()
            } else {
                folder.trim().to_string()
            },
            created_at_ms: now_ms(),
        };
        self.items.push(entry.clone());
        Ok(entry)
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|b| b.id != id);
        self.items.len() != before
    }

    pub fn list(&self) -> &[Bookmark] {
        &self.items
    }

    pub fn search(&self, query: &str) -> Vec<&Bookmark> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.items.iter().collect();
        }
        self.items
            .iter()
            .filter(|b| {
                b.title.to_ascii_lowercase().contains(&q)
                    || b.url.to_ascii_lowercase().contains(&q)
                    || b.folder.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn to_json(&self) -> Json {
        let arr: Vec<Json> = self
            .items
            .iter()
            .map(|b| {
                Json::Object(BTreeMap::from([
                    ("id".to_string(), Json::Number(b.id as f64)),
                    ("url".to_string(), Json::String(b.url.clone())),
                    ("title".to_string(), Json::String(b.title.clone())),
                    ("folder".to_string(), Json::String(b.folder.clone())),
                    (
                        "created_at_ms".to_string(),
                        Json::Number(b.created_at_ms as f64),
                    ),
                ]))
            })
            .collect();
        Json::Object(BTreeMap::from([
            (
                "next_id".to_string(),
                Json::Number(self.next_id.max(1) as f64),
            ),
            ("items".to_string(), Json::Array(arr)),
        ]))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("bm.tmp");
        let data = self.to_json().to_string();
        {
            use std::io::Write;
            let mut f = fs::File::create(&tmp).map_err(|e| format!("save bookmarks: {e}"))?;
            f.write_all(data.as_bytes())
                .map_err(|e| format!("save bookmarks: {e}"))?;
            f.sync_all().map_err(|e| format!("sync bookmarks: {e}"))?;
        }
        fs::rename(&tmp, path).map_err(|e| format!("rename bookmarks: {e}"))
    }

    pub fn load(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::new();
        };
        Self::load_json(&raw)
    }

    pub fn load_json(raw: &str) -> Self {
        let Ok(Json::Object(entries)) = Json::parse(raw) else {
            return Self::new();
        };
        let next_id = entries
            .get("next_id")
            .and_then(Json::as_u64)
            .unwrap_or(1)
            .max(1);
        let mut items = Vec::new();
        if let Some(Json::Array(arr)) = entries.get("items") {
            for item in arr {
                if let Json::Object(fields) = item
                    && let (Some(id), Some(url)) = (
                        fields.get("id").and_then(Json::as_u64),
                        fields.get("url").and_then(Json::as_str),
                    )
                {
                    items.push(Bookmark {
                        id,
                        url: url.to_string(),
                        title: fields
                            .get("title")
                            .and_then(Json::as_str)
                            .unwrap_or(url)
                            .to_string(),
                        folder: fields
                            .get("folder")
                            .and_then(Json::as_str)
                            .unwrap_or("General")
                            .to_string(),
                        created_at_ms: fields
                            .get("created_at_ms")
                            .and_then(Json::as_u64)
                            .unwrap_or(0),
                    });
                }
            }
        }
        Self { next_id, items }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmarks_add_dedup_search_and_reject_unsafe() {
        let mut store = BookmarkStore::new();
        let b1 = store.add("https://rust-lang.org/", "Rust", "Dev").unwrap();
        let b2 = store
            .add("https://rust-lang.org/", "Rust dup", "Dev")
            .unwrap();
        assert_eq!(b1.id, b2.id);
        assert!(store.add("javascript:alert(1)", "bad", "Dev").is_err());
        assert_eq!(store.search("rust").len(), 1);
        assert!(store.remove(b1.id));
        assert!(store.list().is_empty());
    }
}
