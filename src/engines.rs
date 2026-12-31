//! Multi-search-engine registry with built-in privacy/developer engines,
//! custom user-added search engines (`+ Add Engine`), and `!bang` shortcuts.

use std::fs;
use std::path::Path;

use cairn_search::inspect_url_safety;
use cairn_search::json::Json;

/// Single configured search engine definition.
#[derive(Debug, Clone)]
pub struct SearchEngineEntry {
    pub id: String,
    pub name: String,
    pub bang: String,
    /// URL template containing `{query}` placeholder (empty for built-in local Cairn Search).
    pub url_template: String,
    pub builtin: bool,
    pub is_cairn: bool,
}

impl SearchEngineEntry {
    /// Build a safe destination search URL for `query` (returns `None` for local Cairn Search).
    pub fn build_url(&self, query: &str) -> Option<String> {
        if self.is_cairn || self.url_template.is_empty() {
            return None;
        }
        let encoded = percent_encode_query(query.trim());
        Some(self.url_template.replace("{query}", &encoded))
    }
}

/// Persistent collection of available search engines and the active default.
#[derive(Debug, Clone)]
pub struct SearchEngineRegistry {
    pub default_id: String,
    pub engines: Vec<SearchEngineEntry>,
}

impl Default for SearchEngineRegistry {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl SearchEngineRegistry {
    pub fn with_defaults() -> Self {
        let builtins = [
            ("cairn", "Cairn Search", "cairn", "", true),
            (
                "duckduckgo",
                "DuckDuckGo",
                "ddg",
                "https://duckduckgo.com/?q={query}",
                false,
            ),
            (
                "brave",
                "Brave Search",
                "br",
                "https://search.brave.com/search?q={query}",
                false,
            ),
            (
                "startpage",
                "Startpage",
                "sp",
                "https://www.startpage.com/sp/search?query={query}",
                false,
            ),
            (
                "ecosia",
                "Ecosia",
                "ec",
                "https://www.ecosia.org/search?q={query}",
                false,
            ),
            (
                "wikipedia",
                "Wikipedia",
                "w",
                "https://en.wikipedia.org/wiki/Special:Search?search={query}",
                false,
            ),
            (
                "github",
                "GitHub",
                "gh",
                "https://github.com/search?q={query}",
                false,
            ),
            (
                "google",
                "Google",
                "g",
                "https://www.google.com/search?q={query}",
                false,
            ),
            (
                "kagi",
                "Kagi",
                "k",
                "https://kagi.com/search?q={query}",
                false,
            ),
            (
                "bing",
                "Bing",
                "b",
                "https://www.bing.com/search?q={query}",
                false,
            ),
            (
                "mojeek",
                "Mojeek",
                "mj",
                "https://www.mojeek.com/search?q={query}",
                false,
            ),
        ];
        Self {
            default_id: "cairn".to_string(),
            engines: builtins
                .into_iter()
                .map(|(id, name, bang, tpl, is_cairn)| SearchEngineEntry {
                    id: id.to_string(),
                    name: name.to_string(),
                    bang: bang.to_string(),
                    url_template: tpl.to_string(),
                    builtin: true,
                    is_cairn,
                })
                .collect(),
        }
    }

    pub fn active(&self) -> &SearchEngineEntry {
        self.engines
            .iter()
            .find(|e| e.id == self.default_id)
            .unwrap_or(&self.engines[0])
    }

    pub fn set_default(&mut self, id: &str) -> bool {
        if self.engines.iter().any(|e| e.id == id) {
            self.default_id = id.to_string();
            true
        } else {
            false
        }
    }

    /// Add a custom search engine after validating URL safety and `{query}` placeholder.
    pub fn add_custom(
        &mut self,
        name: &str,
        bang: &str,
        raw_template: &str,
    ) -> Result<SearchEngineEntry, String> {
        let clean_name = name.trim();
        let clean_bang = bang.trim().trim_start_matches('!').to_ascii_lowercase();
        let mut tpl = raw_template.trim().to_string();

        if clean_name.is_empty() {
            return Err("engine name must not be empty".to_string());
        }
        if clean_bang.is_empty()
            || !clean_bang
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err("bang keyword must be alphanumeric (e.g. 'so', 'yt', 'mdn')".to_string());
        }
        if !tpl.contains("{query}") {
            return Err("URL template must include '{query}' placeholder".to_string());
        }
        if !tpl.starts_with("https://") && !tpl.starts_with("http://") {
            tpl = format!("https://{tpl}");
        }
        let sample = tpl.replace("{query}", "test");
        let safety = inspect_url_safety(&sample);
        if !safety.safe_to_open {
            return Err(safety
                .warning
                .unwrap_or_else(|| "unsafe URL template".to_string()));
        }

        let id = format!("custom-{clean_bang}");
        self.engines.retain(|e| e.id != id);
        let entry = SearchEngineEntry {
            id,
            name: clean_name.chars().take(40).collect(),
            bang: clean_bang,
            url_template: tpl,
            builtin: false,
            is_cairn: false,
        };
        self.engines.push(entry.clone());
        Ok(entry)
    }

    pub fn remove_custom(&mut self, id: &str) -> bool {
        let before = self.engines.len();
        self.engines.retain(|e| e.builtin || e.id != id);
        if !self.engines.iter().any(|e| e.id == self.default_id) {
            self.default_id = "cairn".to_string();
        }
        self.engines.len() != before
    }

    /// Resolve a search query against `!bang` prefixes first, otherwise using the default engine.
    /// Returns `(engine_entry, stripped_query)`.
    pub fn resolve_query<'a>(&'a self, raw_query: &'a str) -> (&'a SearchEngineEntry, &'a str) {
        let trimmed = raw_query.trim();
        if let Some(after_bang) = trimmed.strip_prefix('!')
            && let Some((kw, rest)) = after_bang.split_once(char::is_whitespace)
        {
            let kw_low = kw.to_ascii_lowercase();
            if let Some(found) = self.engines.iter().find(|e| e.bang == kw_low) {
                return (found, rest.trim());
            }
        }
        (self.active(), trimmed)
    }

    pub fn to_json(&self) -> Json {
        let mut root = Json::object();
        root.insert("default_id", Json::String(self.default_id.clone()));
        let list: Vec<Json> = self
            .engines
            .iter()
            .map(|e| {
                let mut o = Json::object();
                o.insert("id", Json::String(e.id.clone()));
                o.insert("name", Json::String(e.name.clone()));
                o.insert("bang", Json::String(e.bang.clone()));
                o.insert("url_template", Json::String(e.url_template.clone()));
                o.insert("builtin", Json::Bool(e.builtin));
                o.insert("is_cairn", Json::Bool(e.is_cairn));
                o.insert("is_default", Json::Bool(e.id == self.default_id));
                o
            })
            .collect();
        root.insert("engines", Json::Array(list));
        root
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("eng.tmp");
        fs::write(&tmp, self.to_json().to_pretty_string())
            .map_err(|e| format!("failed to write engines.json: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("failed to commit engines.json: {e}"))?;
        Ok(())
    }

    pub fn load(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::with_defaults();
        };
        Self::load_json(&raw)
    }

    pub fn load_json(raw: &str) -> Self {
        let mut reg = Self::with_defaults();
        let Ok(json) = Json::parse(raw) else {
            return reg;
        };
        if let Some(arr) = json.get("engines").and_then(Json::as_array) {
            for item in arr {
                let builtin = item.get("builtin").and_then(Json::as_bool).unwrap_or(false);
                if builtin {
                    continue;
                }
                if let (Some(name), Some(bang), Some(tpl)) = (
                    item.get("name").and_then(Json::as_str),
                    item.get("bang").and_then(Json::as_str),
                    item.get("url_template").and_then(Json::as_str),
                ) {
                    let _ = reg.add_custom(name, bang, tpl);
                }
            }
        }
        if let Some(def_id) = json.get("default_id").and_then(Json::as_str) {
            reg.set_default(def_id);
        }
        reg
    }
}

pub fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_switch_and_resolve_bangs() {
        let reg = SearchEngineRegistry::with_defaults();
        for required in [
            "cairn",
            "google",
            "bing",
            "duckduckgo",
            "brave",
            "startpage",
            "ecosia",
        ] {
            assert!(
                reg.engines.iter().any(|e| e.id == required),
                "missing builtin engine {required}"
            );
        }
        assert_eq!(reg.active().id, "cairn");
        let mut reg = reg;
        let custom = reg
            .add_custom(
                "MDN Docs",
                "mdn",
                "https://developer.mozilla.org/en-US/search?q={query}",
            )
            .unwrap();
        assert_eq!(custom.bang, "mdn");

        let (eng, q) = reg.resolve_query("!mdn canvas 2d");
        assert_eq!(eng.id, "custom-mdn");
        assert_eq!(q, "canvas 2d");
        assert_eq!(
            eng.build_url(q).as_deref(),
            Some("https://developer.mozilla.org/en-US/search?q=canvas+2d")
        );

        assert!(
            reg.add_custom("Bad", "bad", "javascript:alert({query})")
                .is_err()
        );
        assert!(reg.set_default("duckduckgo"));
        assert_eq!(reg.active().id, "duckduckgo");
        assert!(reg.remove_custom("custom-mdn"));
    }
}
