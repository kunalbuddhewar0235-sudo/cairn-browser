//! RFC 6265 CookieJar with Secure, HttpOnly, SameSite, Domain, Path, Max-Age & 3rd-party control.

use std::time::{SystemTime, UNIX_EPOCH};

use cairn_search::url::ParsedUrl;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SameSite {
    Strict,
    Lax,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub host_only: bool,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: SameSite,
    pub expires_at: Option<u64>,
}

#[derive(Debug, Default, Clone)]
pub struct CookieJar {
    cookies: Vec<Cookie>,
    pub reject_third_party: bool,
    pub ephemeral: bool,
}

impl CookieJar {
    pub fn new(reject_third_party: bool, ephemeral: bool) -> Self {
        Self {
            cookies: Vec::new(),
            reject_third_party,
            ephemeral,
        }
    }

    pub fn len(&self) -> usize {
        self.cookies.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cookies.is_empty()
    }

    pub fn store_set_cookie(
        &mut self,
        request_url: &ParsedUrl,
        header_val: &str,
        is_third_party: bool,
    ) -> bool {
        if self.reject_third_party && is_third_party {
            return false;
        }
        let now = unix_now();
        let mut parts = header_val.split(';');
        let Some(pair) = parts.next() else {
            return false;
        };
        let Some((name_raw, val_raw)) = pair.split_once('=') else {
            return false;
        };
        let name = name_raw.trim().to_string();
        if name.is_empty() || has_ctl_or_sep(&name) {
            return false;
        }
        let value = val_raw.trim().to_string();
        if has_ctl_or_sep(&value) {
            return false;
        }
        let req_host = request_url.host.to_ascii_lowercase();
        let mut domain = req_host.clone();
        let mut host_only = true;
        let mut path = default_cookie_path(&request_url.path);
        let mut secure = false;
        let mut http_only = false;
        let mut same_site = SameSite::Lax;
        let mut expires_at: Option<u64> = None;

        for attr in parts {
            let a = attr.trim();
            if a.is_empty() {
                continue;
            }
            let (k, v) = a
                .split_once('=')
                .map(|(k, v)| (k.trim(), v.trim()))
                .unwrap_or((a, ""));
            match k.to_ascii_lowercase().as_str() {
                "domain" => {
                    let d = v.trim_start_matches('.').to_ascii_lowercase();
                    if !d.is_empty() && !is_public_suffix(&d) && domain_matches(&req_host, &d) {
                        domain = d;
                        host_only = false;
                    } else {
                        return false; // Reject cross-domain or public-suffix cookie injection!
                    }
                }
                "path" if v.starts_with('/') && !has_ctl_or_sep(v) => {
                    path = v.to_string();
                }
                "secure" => secure = true,
                "httponly" => http_only = true,
                "samesite" => {
                    same_site = match v.to_ascii_lowercase().as_str() {
                        "strict" => SameSite::Strict,
                        "none" => SameSite::None,
                        _ => SameSite::Lax,
                    };
                }
                "max-age" => {
                    if let Ok(secs) = v.parse::<i64>() {
                        expires_at = if secs <= 0 {
                            Some(0)
                        } else {
                            Some(now.saturating_add(secs as u64))
                        };
                    }
                }
                _ => {}
            }
        }

        // Spec: SameSite=None requires Secure, and Secure cookies require HTTPS origin.
        let is_https = request_url.scheme.eq_ignore_ascii_case("https");
        if same_site == SameSite::None && !secure {
            return false;
        }
        if secure && !is_https {
            return false;
        }
        // RFC 6265bis cookie prefixes.
        if name.starts_with("__Secure-") && (!secure || !is_https) {
            return false;
        }
        if name.starts_with("__Host-") && (!secure || !is_https || !host_only || path != "/") {
            return false;
        }

        // Remove any prior matching cookie.
        self.cookies
            .retain(|c| !(c.name == name && c.domain == domain && c.path == path));
        if expires_at == Some(0) {
            return true;
        }
        if self.cookies.len() >= 1024 {
            self.cookies.remove(0);
        }
        self.cookies.push(Cookie {
            name,
            value,
            domain,
            host_only,
            path,
            secure,
            http_only,
            same_site,
            expires_at,
        });
        true
    }

    pub fn cookie_header_for_request(
        &mut self,
        url: &ParsedUrl,
        is_same_site: bool,
        is_top_level_nav: bool,
        for_js: bool,
    ) -> Option<String> {
        let now = unix_now();
        self.cookies
            .retain(|c| c.expires_at.is_none_or(|e| e > now));
        let host = url.host.to_ascii_lowercase();
        let is_https = url.scheme.eq_ignore_ascii_case("https");

        let pairs: Vec<String> = self
            .cookies
            .iter()
            .filter(|c| {
                if for_js && c.http_only {
                    return false;
                }
                if c.secure && !is_https {
                    return false;
                }
                let dom_ok = if c.host_only {
                    host == c.domain
                } else {
                    domain_matches(&host, &c.domain)
                };
                if !dom_ok || !path_matches(&url.path, &c.path) {
                    return false;
                }
                match c.same_site {
                    SameSite::Strict => is_same_site,
                    SameSite::Lax => is_same_site || is_top_level_nav,
                    SameSite::None => true,
                }
            })
            .map(|c| format!("{}={}", c.name, c.value))
            .collect();
        if pairs.is_empty() {
            None
        } else {
            Some(pairs.join("; "))
        }
    }

    pub fn clear_for_origin(&mut self, host: &str) {
        let h = host.to_ascii_lowercase();
        for c in &mut self.cookies {
            if domain_matches(&h, &c.domain) || c.domain == h {
                // SAFETY-FREE best-effort overwrite before drop.
                let len = c.value.len();
                c.value.replace_range(.., &"\0".repeat(len));
            }
        }
        self.cookies
            .retain(|c| !(domain_matches(&h, &c.domain) || c.domain == h));
    }

    pub fn clear(&mut self) {
        for c in &mut self.cookies {
            let len = c.value.len();
            c.value.replace_range(.., &"\0".repeat(len));
        }
        self.cookies.clear();
    }
}

fn has_ctl_or_sep(s: &str) -> bool {
    s.bytes().any(|b| b < 0x20 || b == 0x7f || b == b';')
}

fn is_public_suffix(domain: &str) -> bool {
    if !domain.contains('.') {
        return true; // Single-label TLD like "com", "org", "localhost".
    }
    matches!(
        domain,
        "co.uk"
            | "org.uk"
            | "gov.uk"
            | "ac.uk"
            | "com.au"
            | "net.au"
            | "org.au"
            | "co.in"
            | "net.in"
            | "org.in"
            | "gov.in"
            | "co.jp"
            | "ne.jp"
            | "or.jp"
            | "com.br"
            | "com.cn"
            | "github.io"
            | "vercel.app"
            | "netlify.app"
            | "pages.dev"
    )
}

fn domain_matches(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

fn path_matches(req_path: &str, cookie_path: &str) -> bool {
    if cookie_path == "/" {
        return req_path.starts_with('/');
    }
    req_path == cookie_path
        || req_path
            .strip_prefix(cookie_path)
            .is_some_and(|rest| cookie_path.ends_with('/') || rest.starts_with('/'))
}

fn default_cookie_path(req_path: &str) -> String {
    if !req_path.starts_with('/') {
        return "/".to_string();
    }
    match req_path.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(idx) => req_path[..idx].to_string(),
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
