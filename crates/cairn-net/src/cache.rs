//! Memory-budgeted HTTP response cache with Cache-Control, ETag & Last-Modified revalidation.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct CachedResponse {
    pub url: String,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub expires_at: u64,
}

pub struct HttpCache {
    entries: HashMap<String, CachedResponse>,
    max_bytes: usize,
    total_bytes: usize,
}

impl HttpCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            max_bytes: max_bytes.max(64 * 1024),
            total_bytes: 0,
        }
    }

    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn get_fresh(&self, url: &str) -> Option<&CachedResponse> {
        let e = self.entries.get(url)?;
        if unix_now() <= e.expires_at {
            Some(e)
        } else {
            None
        }
    }

    pub fn get_any(&self, url: &str) -> Option<&CachedResponse> {
        self.entries.get(url)
    }

    pub fn store(&mut self, url: &str, status: u16, headers: &[(String, String)], body: &[u8]) {
        if !(200..300).contains(&status) || body.len() > self.max_bytes / 2 {
            return;
        }
        let cc = find_header(headers, "cache-control").unwrap_or("").to_ascii_lowercase();
        if cc.contains("no-store") {
            return;
        }
        let now = unix_now();
        let max_age = parse_max_age(&cc).unwrap_or(if cc.contains("no-cache") { 0 } else { 60 });
        let etag = find_header(headers, "etag").map(str::to_string);
        let last_modified = find_header(headers, "last-modified").map(str::to_string);

        if let Some(old) = self.entries.remove(url) {
            self.total_bytes = self.total_bytes.saturating_sub(old.body.len());
        }
        while self.total_bytes + body.len() > self.max_bytes && !self.entries.is_empty() {
            let victim = self.entries.keys().next().cloned();
            if let Some(k) = victim
                && let Some(removed) = self.entries.remove(&k)
            {
                self.total_bytes = self.total_bytes.saturating_sub(removed.body.len());
            }
        }
        self.total_bytes += body.len();
        self.entries.insert(
            url.to_string(),
            CachedResponse {
                url: url.to_string(),
                status,
                headers: headers.to_vec(),
                body: body.to_vec(),
                etag,
                last_modified,
                expires_at: now.saturating_add(max_age),
            },
        );
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }
}

fn find_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn parse_max_age(cc: &str) -> Option<u64> {
    for part in cc.split(',') {
        let p = part.trim();
        if let Some(val) = p.strip_prefix("max-age=") {
            return val.trim().parse().ok();
        }
    }
    None
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
