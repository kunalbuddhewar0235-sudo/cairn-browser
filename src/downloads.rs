//! Persistent download queue and history shared across desktop and Android.
//!
//! Tracks download metadata (`downloads.json`), enforces URL safety checks
//! (`http://` and `https://` only), sanitizes destination filenames against
//! path traversal and control characters, and drives live progress updates.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use cairn_search::inspect_url_safety;
use cairn_search::json::Json;
use cairn_search::url::ParsedUrl;

const MAX_DOWNLOAD_ITEMS: usize = 200;

/// Lifecycle state for a tracked download item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Paused,
    Completed,
    Failed,
    Canceled,
}

impl DownloadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Downloading => "downloading",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "queued" | "pending" => Self::Queued,
            "downloading" | "running" => Self::Downloading,
            "paused" => Self::Paused,
            "completed" | "done" | "successful" => Self::Completed,
            "failed" | "error" => Self::Failed,
            "canceled" | "cancelled" => Self::Canceled,
            _ => Self::Queued,
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Downloading | Self::Paused)
    }

    pub fn is_finished(self) -> bool {
        !self.is_active()
    }
}

/// Single persisted download record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadEntry {
    pub id: u64,
    pub url: String,
    pub filename: String,
    pub mime_type: String,
    pub local_path: String,
    pub content_uri: String,
    pub android_dm_id: i64,
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub status: DownloadStatus,
    pub error: String,
    pub risk_warning: String,
    pub created_at_ms: u64,
}

/// Persistent collection of active and historical downloads.
#[derive(Debug, Clone)]
pub struct DownloadManagerState {
    pub next_id: u64,
    pub items: Vec<DownloadEntry>,
}

impl Default for DownloadManagerState {
    fn default() -> Self {
        Self {
            next_id: 1,
            items: Vec::new(),
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Validate a download URL (`http://` or `https://` only, safe per Cairn's guard).
pub fn normalize_safe_download_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Download URL cannot be empty".to_string());
    }
    let low = trimmed.to_ascii_lowercase();
    if !low.starts_with("http://") && !low.starts_with("https://") {
        return Err("Only http:// and https:// downloads are supported".to_string());
    }
    let safety = inspect_url_safety(trimmed);
    if !safety.safe_to_open {
        return Err(safety
            .warning
            .unwrap_or_else(|| "Blocked unsafe download URL".to_string()));
    }
    let _ = ParsedUrl::parse(trimmed)?;
    Ok(trimmed.to_string())
}

/// Guess a safe local filename from an optional server/WebView suggestion or URL path.
pub fn sanitize_filename(suggested: Option<&str>, url: &str) -> String {
    let raw = suggested
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| filename_from_url(url));

    // Drop any directory prefix (`/` or `\`) and query/fragment suffixes.
    let base = raw
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("");

    let mut cleaned = String::with_capacity(base.len());
    for ch in base.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let candidate = if trimmed.is_empty() || trimmed == ".." {
        "download".to_string()
    } else {
        trimmed.to_string()
    };

    if candidate.chars().count() <= 120 {
        return candidate;
    }

    // Preserve file extension when truncating long names.
    if let Some((stem, ext)) = candidate.rsplit_once('.')
        && !ext.is_empty()
        && ext.len() <= 12
    {
        let keep_stem = 119usize.saturating_sub(ext.len()).max(1);
        let short: String = stem.chars().take(keep_stem).collect();
        return format!("{short}.{ext}");
    }
    candidate.chars().take(120).collect()
}

fn filename_from_url(url: &str) -> String {
    let without_qf = url.split(['?', '#']).next().unwrap_or(url);
    let last = without_qf
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty() && !s.contains(':'))
        .unwrap_or("download");
    last.to_string()
}

impl DownloadManagerState {
    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        Self::load_json(&text)
    }

    pub fn load_json(text: &str) -> Self {
        let Ok(root) = Json::parse(text) else {
            return Self::default();
        };
        let mut state = Self::default();
        if let Some(next) = root.get("next_id").and_then(Json::as_u64) {
            state.next_id = next.max(1);
        }
        if let Some(arr) = root.get("items").and_then(Json::as_array) {
            for item in arr {
                let Some(url) = item.get("url").and_then(Json::as_str) else {
                    continue;
                };
                let id = item
                    .get("id")
                    .and_then(Json::as_u64)
                    .unwrap_or(state.next_id);
                state.next_id = state.next_id.max(id.saturating_add(1));
                let filename = item
                    .get("filename")
                    .and_then(Json::as_str)
                    .map(|s| sanitize_filename(Some(s), url))
                    .unwrap_or_else(|| sanitize_filename(None, url));
                let mime_type = item
                    .get("mime_type")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string();
                let risk_warning = item
                    .get("risk_warning")
                    .and_then(Json::as_str)
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| {
                        cairn_shield::inspect_download(&filename, &mime_type, &[])
                            .warning
                            .unwrap_or_default()
                    });
                let entry = DownloadEntry {
                    id,
                    url: url.to_string(),
                    filename,
                    mime_type,
                    local_path: item
                        .get("local_path")
                        .and_then(Json::as_str)
                        .unwrap_or("")
                        .to_string(),
                    content_uri: item
                        .get("content_uri")
                        .and_then(Json::as_str)
                        .unwrap_or("")
                        .to_string(),
                    android_dm_id: item
                        .get("android_dm_id")
                        .and_then(Json::as_i64)
                        .unwrap_or(-1),
                    total_bytes: item.get("total_bytes").and_then(Json::as_u64).unwrap_or(0),
                    downloaded_bytes: item
                        .get("downloaded_bytes")
                        .and_then(Json::as_u64)
                        .unwrap_or(0),
                    status: DownloadStatus::parse(
                        item.get("status")
                            .and_then(Json::as_str)
                            .unwrap_or("queued"),
                    ),
                    error: item
                        .get("error")
                        .and_then(Json::as_str)
                        .unwrap_or("")
                        .to_string(),
                    risk_warning,
                    created_at_ms: item
                        .get("created_at_ms")
                        .and_then(Json::as_u64)
                        .unwrap_or(0),
                };
                state.items.push(entry);
            }
        }
        state.prune_overflow();
        state
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("dl.tmp");
        let body = self.to_json().to_pretty_string();
        {
            use std::io::Write;
            let mut f =
                fs::File::create(&tmp).map_err(|e| format!("write {}: {e}", tmp.display()))?;
            f.write_all(body.as_bytes())
                .map_err(|e| format!("write {}: {e}", tmp.display()))?;
            f.sync_all()
                .map_err(|e| format!("sync {}: {e}", tmp.display()))?;
        }
        fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))?;
        Ok(())
    }

    pub fn enqueue(
        &mut self,
        raw_url: &str,
        suggested_name: Option<&str>,
        mime_type: &str,
    ) -> Result<DownloadEntry, String> {
        let url = normalize_safe_download_url(raw_url)?;
        let sanitized = sanitize_filename(suggested_name, &url);
        let existing: std::collections::HashSet<String> =
            self.items.iter().map(|i| i.filename.clone()).collect();
        let filename = cairn_shield::dedup_filename(&sanitized, &existing);
        let risk_warning = cairn_shield::inspect_download(&filename, mime_type, &[])
            .warning
            .unwrap_or_default();
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let entry = DownloadEntry {
            id,
            url,
            filename,
            mime_type: mime_type.trim().to_string(),
            local_path: String::new(),
            content_uri: String::new(),
            android_dm_id: -1,
            total_bytes: 0,
            downloaded_bytes: 0,
            status: DownloadStatus::Queued,
            error: String::new(),
            risk_warning,
            created_at_ms: now_ms(),
        };
        self.items.insert(0, entry.clone());
        self.prune_overflow();
        Ok(entry)
    }

    #[allow(dead_code)]
    pub fn attach_android_dm_id(&mut self, id: u64, dm_id: i64) -> bool {
        if let Some(item) = self.items.iter_mut().find(|e| e.id == id)
            && item.android_dm_id != dm_id
        {
            item.android_dm_id = dm_id;
            return true;
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_progress(
        &mut self,
        id: u64,
        dm_id: i64,
        status: DownloadStatus,
        downloaded_bytes: u64,
        total_bytes: u64,
        local_path: &str,
        content_uri: &str,
        error: &str,
    ) -> bool {
        let Some(item) = self
            .items
            .iter_mut()
            .find(|e| (id > 0 && e.id == id) || (dm_id >= 0 && e.android_dm_id == dm_id))
        else {
            return false;
        };
        let mut changed = false;
        if item.status != status {
            item.status = status;
            changed = true;
        }
        if item.downloaded_bytes != downloaded_bytes {
            item.downloaded_bytes = downloaded_bytes;
            changed = true;
        }
        if total_bytes > 0 && item.total_bytes != total_bytes {
            item.total_bytes = total_bytes;
            changed = true;
        }
        if !local_path.is_empty() && item.local_path != local_path {
            item.local_path = local_path.to_string();
            changed = true;
        }
        if !content_uri.is_empty() && item.content_uri != content_uri {
            item.content_uri = content_uri.to_string();
            changed = true;
        }
        if item.error != error {
            item.error = error.to_string();
            changed = true;
        }
        changed
    }

    pub fn cancel(&mut self, id: u64) -> Option<i64> {
        let item = self.items.iter_mut().find(|e| e.id == id)?;
        if item.status.is_active() {
            item.status = DownloadStatus::Canceled;
            item.error.clear();
        }
        (item.android_dm_id >= 0).then_some(item.android_dm_id)
    }

    pub fn pause(&mut self, id: u64) -> bool {
        let Some(item) = self.items.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        if matches!(
            item.status,
            DownloadStatus::Queued | DownloadStatus::Downloading
        ) {
            item.status = DownloadStatus::Paused;
            return true;
        }
        false
    }

    pub fn resume(&mut self, id: u64) -> bool {
        let Some(item) = self.items.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        if item.status == DownloadStatus::Paused {
            item.status = DownloadStatus::Downloading;
            return true;
        }
        false
    }

    pub fn remove(&mut self, id: u64) -> Option<i64> {
        let idx = self.items.iter().position(|e| e.id == id)?;
        let removed = self.items.remove(idx);
        (removed.android_dm_id >= 0).then_some(removed.android_dm_id)
    }

    pub fn reset_for_retry(&mut self, id: u64) -> Option<DownloadEntry> {
        let item = self.items.iter_mut().find(|e| e.id == id)?;
        if item.status.is_active() {
            return None;
        }
        item.status = DownloadStatus::Queued;
        item.downloaded_bytes = 0;
        item.error.clear();
        item.android_dm_id = -1;
        item.content_uri.clear();
        Some(item.clone())
    }

    pub fn clear_finished(&mut self) -> usize {
        let before = self.items.len();
        self.items.retain(|e| e.status.is_active());
        before.saturating_sub(self.items.len())
    }

    pub fn active_count(&self) -> usize {
        self.items.iter().filter(|e| e.status.is_active()).count()
    }

    pub fn find(&self, id: u64) -> Option<&DownloadEntry> {
        self.items.iter().find(|e| e.id == id)
    }

    fn prune_overflow(&mut self) {
        while self.items.len() > MAX_DOWNLOAD_ITEMS {
            if let Some(pos) = self.items.iter().rposition(|e| e.status.is_finished()) {
                self.items.remove(pos);
            } else {
                self.items.pop();
            }
        }
    }

    pub fn to_json(&self) -> Json {
        let mut root = Json::object();
        root.insert("next_id", Json::Number(self.next_id as f64));
        root.insert("active_count", Json::Number(self.active_count() as f64));
        let arr = self
            .items
            .iter()
            .map(|e| {
                let mut o = Json::object();
                o.insert("id", Json::Number(e.id as f64));
                o.insert("url", Json::String(e.url.clone()));
                o.insert("filename", Json::String(e.filename.clone()));
                o.insert("mime_type", Json::String(e.mime_type.clone()));
                o.insert("local_path", Json::String(e.local_path.clone()));
                o.insert("content_uri", Json::String(e.content_uri.clone()));
                o.insert("android_dm_id", Json::Number(e.android_dm_id as f64));
                o.insert("total_bytes", Json::Number(e.total_bytes as f64));
                o.insert("downloaded_bytes", Json::Number(e.downloaded_bytes as f64));
                o.insert("status", Json::String(e.status.as_str().to_string()));
                o.insert("error", Json::String(e.error.clone()));
                o.insert("risk_warning", Json::String(e.risk_warning.clone()));
                o.insert("created_at_ms", Json::Number(e.created_at_ms as f64));
                o
            })
            .collect();
        root.insert("items", Json::Array(arr));
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_traversal_and_special_chars() {
        assert_eq!(
            sanitize_filename(Some("../../evil:name?.apk"), "https://example.com/a"),
            "evil_name"
        );
        assert_eq!(
            sanitize_filename(Some("../dir/file*.zip"), "https://example.com/x"),
            "file_.zip"
        );
        assert_eq!(
            sanitize_filename(None, "https://example.com/dl/app-v0.6.0.apk?token=123#top"),
            "app-v0.6.0.apk"
        );
        assert_eq!(
            sanitize_filename(Some("   "), "https://example.com/"),
            "download"
        );
        let long = format!("{}.apk", "a".repeat(160));
        let truncated = sanitize_filename(Some(&long), "https://example.com/a");
        assert!(truncated.len() <= 120 && truncated.ends_with(".apk"));
    }

    #[test]
    fn enqueue_blocks_unsafe_schemes_and_tracks_lifecycle() {
        let mut st = DownloadManagerState::default();
        assert!(st.enqueue("javascript:alert(1)", None, "").is_err());
        assert!(st.enqueue("data:text/plain,hi", None, "").is_err());
        assert!(
            st.enqueue("blob:https://example.com/123", None, "")
                .is_err()
        );

        let item = st
            .enqueue(
                "https://example.com/files/cairn.apk",
                Some("cairn.apk"),
                "application/vnd.android.package-archive",
            )
            .expect("valid https download");
        assert_eq!(item.status, DownloadStatus::Queued);
        assert!(!item.risk_warning.is_empty());
        let dup = st
            .enqueue(
                "https://example.com/files/cairn.apk",
                Some("cairn.apk"),
                "application/vnd.android.package-archive",
            )
            .unwrap();
        assert_eq!(dup.filename, "cairn (1).apk");
        assert_eq!(st.remove(dup.id), None);
        assert_eq!(st.active_count(), 1);
        assert!(st.attach_android_dm_id(item.id, 42));
        assert!(st.update_progress(0, 42, DownloadStatus::Downloading, 512, 1024, "", "", ""));
        assert!(!st.update_progress(0, 42, DownloadStatus::Downloading, 512, 1024, "", "", ""));
        assert!(st.pause(item.id));
        assert_eq!(st.find(item.id).unwrap().status, DownloadStatus::Paused);
        assert!(st.resume(item.id));
        assert_eq!(
            st.find(item.id).unwrap().status,
            DownloadStatus::Downloading
        );
        assert_eq!(st.cancel(item.id), Some(42));
        assert_eq!(st.active_count(), 0);
        let retried = st
            .reset_for_retry(item.id)
            .expect("retry canceled download");
        assert_eq!(retried.status, DownloadStatus::Queued);
        assert_eq!(retried.android_dm_id, -1);
        assert!(st.update_progress(
            item.id,
            -1,
            DownloadStatus::Completed,
            1024,
            1024,
            "/sdcard/Download/cairn.apk",
            "content://downloads/42",
            ""
        ));
        assert_eq!(st.clear_finished(), 1);
        assert!(st.items.is_empty());
    }
}
