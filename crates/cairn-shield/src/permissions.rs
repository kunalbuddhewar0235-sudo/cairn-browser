//! Central per-origin website permission dashboard and Android least-privilege manifest audit.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SitePermission {
    Camera,
    Microphone,
    Location,
    Notifications,
    Clipboard,
    Downloads,
    FileUpload,
}

impl SitePermission {
    pub const ALL: &'static [Self] = &[
        Self::Camera,
        Self::Microphone,
        Self::Location,
        Self::Notifications,
        Self::Clipboard,
        Self::Downloads,
        Self::FileUpload,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::Location => "location",
            Self::Notifications => "notifications",
            Self::Clipboard => "clipboard",
            Self::Downloads => "downloads",
            Self::FileUpload => "file_upload",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "camera" => Some(Self::Camera),
            "microphone" | "mic" => Some(Self::Microphone),
            "location" | "geo" => Some(Self::Location),
            "notifications" | "notify" => Some(Self::Notifications),
            "clipboard" => Some(Self::Clipboard),
            "downloads" | "download" => Some(Self::Downloads),
            "file_upload" | "upload" => Some(Self::FileUpload),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionDecision {
    Ask,
    AllowOnce,
    Allow,
    Deny,
}

impl PermissionDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::AllowOnce => "allow_once",
            Self::Allow => "allow",
            Self::Deny => "deny",
        }
    }
}

/// Normalize a URL to `scheme://host[:port]` so permissions cannot leak across origins.
pub fn normalize_origin(raw_url: &str) -> Option<String> {
    let trimmed = raw_url.trim();
    let (scheme, rest) = trimmed.split_once("://")?;
    let sch = scheme.to_ascii_lowercase();
    if sch != "https" && sch != "http" {
        return None;
    }
    let auth = rest.split(['/', '?', '#']).next()?;
    let host_port = auth.rsplit_once('@').map(|(_, h)| h).unwrap_or(auth);
    if host_port.is_empty() {
        return None;
    }
    Some(format!("{sch}://{}", host_port.to_ascii_lowercase()))
}

/// Origin-isolated permission store. Defaults strictly to `Ask` (never auto-grants).
#[derive(Debug, Default, Clone)]
pub struct PermissionStore {
    entries: BTreeMap<(String, SitePermission), PermissionDecision>,
}

impl PermissionStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(
        &mut self,
        origin_or_url: &str,
        perm: SitePermission,
        decision: PermissionDecision,
    ) -> bool {
        let Some(origin) = normalize_origin(origin_or_url) else {
            return false;
        };
        if decision == PermissionDecision::Ask {
            self.entries.remove(&(origin, perm));
        } else {
            self.entries.insert((origin, perm), decision);
        }
        true
    }

    pub fn query(&self, origin_or_url: &str, perm: SitePermission) -> PermissionDecision {
        let Some(origin) = normalize_origin(origin_or_url) else {
            return PermissionDecision::Deny;
        };
        self.entries
            .get(&(origin, perm))
            .copied()
            .unwrap_or(PermissionDecision::Ask)
    }

    /// Check permission and immediately consume `AllowOnce` so temporary grants cannot persist.
    pub fn check_and_consume(
        &mut self,
        origin_or_url: &str,
        perm: SitePermission,
    ) -> PermissionDecision {
        let Some(origin) = normalize_origin(origin_or_url) else {
            return PermissionDecision::Deny;
        };
        let key = (origin, perm);
        match self.entries.get(&key).copied() {
            Some(PermissionDecision::AllowOnce) => {
                self.entries.remove(&key);
                PermissionDecision::AllowOnce
            }
            Some(other) => other,
            None => PermissionDecision::Ask,
        }
    }

    pub fn revoke(&mut self, origin_or_url: &str, perm: SitePermission) {
        if let Some(origin) = normalize_origin(origin_or_url) {
            self.entries.remove(&(origin, perm));
        }
    }

    pub fn revoke_all_for_origin(&mut self, origin_or_url: &str) {
        if let Some(origin) = normalize_origin(origin_or_url) {
            self.entries.retain(|(o, _), _| o != &origin);
        }
    }

    pub fn clear_all(&mut self) {
        self.entries.clear();
    }

    pub fn list(&self) -> Vec<(&str, SitePermission, PermissionDecision)> {
        self.entries
            .iter()
            .map(|((o, p), d)| (o.as_str(), *p, *d))
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeastPrivilegeAudit {
    pub declared_permissions: Vec<String>,
    pub forbidden_found: Vec<String>,
    pub allow_backup_disabled: bool,
    pub cleartext_disabled: bool,
    pub has_code_false: bool,
    pub pass: bool,
}

const FORBIDDEN_ANDROID_PERMS: &[&str] = &[
    "MANAGE_EXTERNAL_STORAGE",
    "READ_EXTERNAL_STORAGE",
    "WRITE_EXTERNAL_STORAGE",
    "READ_CONTACTS",
    "READ_SMS",
    "READ_CALL_LOG",
    "READ_PHONE_STATE",
    "READ_PHONE_NUMBERS",
    "QUERY_ALL_PACKAGES",
    "READ_CALENDAR",
    "ACCESS_FINE_LOCATION",
    "ACCESS_COARSE_LOCATION",
    "CAMERA",
    "RECORD_AUDIO",
    "BIND_ACCESSIBILITY_SERVICE",
];

/// Audit an `AndroidManifest.xml` string against least-privilege browser requirements.
pub fn audit_android_manifest_xml(manifest_xml: &str) -> LeastPrivilegeAudit {
    let mut declared_permissions = Vec::new();
    let mut forbidden_found = Vec::new();
    for line in manifest_xml.lines() {
        let t = line.trim();
        if t.contains("<uses-permission")
            && let Some(start) = t.find("android:name=\"")
        {
            let rest = &t[start + 14..];
            if let Some(end) = rest.find('"') {
                let perm = rest[..end].to_string();
                if FORBIDDEN_ANDROID_PERMS.iter().any(|f| perm.ends_with(f)) {
                    forbidden_found.push(perm.clone());
                }
                declared_permissions.push(perm);
            }
        }
    }
    let allow_backup_disabled = manifest_xml.contains("android:allowBackup=\"false\"");
    let cleartext_disabled = manifest_xml.contains("android:usesCleartextTraffic=\"false\"");
    let has_code_false = manifest_xml.contains("android:hasCode=\"false\"");
    let pass =
        forbidden_found.is_empty() && allow_backup_disabled && cleartext_disabled && has_code_false;
    LeastPrivilegeAudit {
        declared_permissions,
        forbidden_found,
        allow_backup_disabled,
        cleartext_disabled,
        has_code_false,
        pass,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_are_origin_isolated_and_allow_once_expires() {
        let mut store = PermissionStore::new();
        assert_eq!(
            store.query("https://a.example/page", SitePermission::Camera),
            PermissionDecision::Ask
        );
        assert!(store.set(
            "https://a.example/foo",
            SitePermission::Camera,
            PermissionDecision::AllowOnce
        ));
        // Unrelated origin must NOT inherit permission.
        assert_eq!(
            store.query("https://b.example/", SitePermission::Camera),
            PermissionDecision::Ask
        );
        assert_eq!(
            store.query("http://a.example/", SitePermission::Camera),
            PermissionDecision::Ask
        );
        assert_eq!(
            store.check_and_consume("https://a.example/bar", SitePermission::Camera),
            PermissionDecision::AllowOnce
        );
        // Second call reverts to Ask.
        assert_eq!(
            store.query("https://a.example/bar", SitePermission::Camera),
            PermissionDecision::Ask
        );
        store.set(
            "https://a.example",
            SitePermission::Downloads,
            PermissionDecision::Allow,
        );
        store.revoke_all_for_origin("https://a.example/");
        assert_eq!(
            store.query("https://a.example/", SitePermission::Downloads),
            PermissionDecision::Ask
        );
    }
}
