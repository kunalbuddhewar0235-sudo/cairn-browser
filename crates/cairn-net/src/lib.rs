//! Independent browser networking & security layer:
//! HTTP/1.1, rustls TLS 1.2/1.3 (strict cert validation), gzip/deflate/brotli decompression,
//! CookieJar (SameSite/Secure/HttpOnly), CORS, CSP, mixed-content blocking, Referrer-Policy,
//! Cache-Control/ETag/304 cache, Range requests, redirects, and RFC 6455 WebSockets.

#![forbid(unsafe_code)]

pub mod cache;
pub mod cookies;
pub mod security;
pub mod ws;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use cairn_search::inspect_url_safety;
use cairn_search::url::ParsedUrl;
use flate2::read::{DeflateDecoder, GzDecoder};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use rustls_pki_types::ServerName;

pub use cache::{CachedResponse, HttpCache};
pub use cookies::{Cookie, CookieJar, SameSite};
pub use security::{
    CspPolicy, ReferrerPolicy, canonical_origin, is_mixed_content, is_same_origin,
    validate_cors_preflight, validate_cors_response,
};
pub use ws::{WsFrame, WsOpcode, build_handshake_request, decode_frame, encode_client_frame};

const DNS_CACHE_TTL: Duration = Duration::from_secs(300);
const DNS_CACHE_MAX: usize = 512;
const POOL_IDLE_TTL: Duration = Duration::from_secs(25);
const POOL_MAX_PER_ORIGIN: usize = 4;
const POOL_MAX_TOTAL: usize = 32;
const HTTP_CACHE_BUDGET_BYTES: usize = 24 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;

enum PooledStream {
    Http(TcpStream),
    Https(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl PooledStream {
    fn set_timeouts(&self, timeout: Duration) {
        let tcp = match self {
            Self::Http(s) => s,
            Self::Https(tls) => &tls.sock,
        };
        let _ = tcp.set_read_timeout(Some(timeout));
        let _ = tcp.set_write_timeout(Some(timeout));
    }
}

/// Cross-tab, cross-load shared DNS cache, HTTP cache, HSTS table, and HTTP/1.1 keep-alive pool.
///
/// Strictly partitioned: private/incognito tabs MUST construct their own isolated instance via
/// `SharedNetworkState::new()` so zero DNS/cache/socket state leaks across privacy boundaries.
pub struct SharedNetworkState {
    dns_cache: Mutex<HashMap<String, (SocketAddr, Instant)>>,
    http_cache: Mutex<HttpCache>,
    hsts: Mutex<HashMap<String, (Instant, bool)>>,
    idle_pool: Mutex<HashMap<String, Vec<(PooledStream, Instant)>>>,
}

impl Default for SharedNetworkState {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedNetworkState {
    pub fn new() -> Self {
        Self {
            dns_cache: Mutex::new(HashMap::new()),
            http_cache: Mutex::new(HttpCache::new(HTTP_CACHE_BUDGET_BYTES)),
            hsts: Mutex::new(HashMap::new()),
            idle_pool: Mutex::new(HashMap::new()),
        }
    }

    pub fn clear_ephemeral(&self) {
        if let Ok(mut d) = self.dns_cache.lock() {
            d.clear();
        }
        if let Ok(mut c) = self.http_cache.lock() {
            c.prune_expired();
        }
        if let Ok(mut pool) = self.idle_pool.lock() {
            pool.retain(|_, v| {
                v.retain(|(_, ts)| ts.elapsed() < POOL_IDLE_TTL);
                !v.is_empty()
            });
        }
    }

    pub fn clear_all(&self) {
        if let Ok(mut d) = self.dns_cache.lock() {
            d.clear();
        }
        if let Ok(mut c) = self.http_cache.lock() {
            c.clear();
        }
        if let Ok(mut pool) = self.idle_pool.lock() {
            pool.clear();
        }
    }

    pub fn cache_bytes(&self) -> usize {
        self.http_cache.lock().map(|c| c.total_bytes()).unwrap_or(0)
    }

    fn take_idle(&self, key: &str) -> Option<PooledStream> {
        let mut pool = self.idle_pool.lock().ok()?;
        let list = pool.get_mut(key)?;
        while let Some((stream, ts)) = list.pop() {
            if ts.elapsed() < POOL_IDLE_TTL {
                return Some(stream);
            }
        }
        pool.remove(key);
        None
    }

    fn return_idle(&self, key: String, stream: PooledStream) {
        let Ok(mut pool) = self.idle_pool.lock() else {
            return;
        };
        let total: usize = pool.values().map(Vec::len).sum();
        if total >= POOL_MAX_TOTAL {
            pool.retain(|_, v| {
                v.retain(|(_, ts)| ts.elapsed() < POOL_IDLE_TTL);
                !v.is_empty()
            });
            let total2: usize = pool.values().map(Vec::len).sum();
            if total2 >= POOL_MAX_TOTAL {
                return;
            }
        }
        let list = pool.entry(key).or_default();
        if list.len() < POOL_MAX_PER_ORIGIN {
            list.push((stream, Instant::now()));
        }
    }
}

pub type RawHttpResponse = (u16, Vec<(String, String)>, Vec<u8>);

#[derive(Debug, Clone)]
pub struct NetworkRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub referrer: Option<String>,
    pub range: Option<String>,
    pub is_top_level_nav: bool,
    pub with_credentials: bool,
}

impl NetworkRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            method: "GET".to_string(),
            headers: Vec::new(),
            body: None,
            referrer: None,
            range: None,
            is_top_level_nav: true,
            with_credentials: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NetworkResponse {
    pub final_url: String,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub from_cache: bool,
    pub tls_used: bool,
    pub csp: Option<CspPolicy>,
}

impl NetworkResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn text_lossy(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn is_cors_preflight_method(method: &str) -> bool {
    !matches!(method, "GET" | "HEAD" | "POST")
}

fn shared_tls_config() -> Arc<ClientConfig> {
    static CFG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    Arc::clone(CFG.get_or_init(|| {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let cfg = ClientConfig::builder_with_provider(
            rustls::crypto::aws_lc_rs::default_provider().into(),
        )
        .with_safe_default_protocol_versions()
        .expect("rustls default protocol versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
        Arc::new(cfg)
    }))
}

pub struct BrowserNetworkClient {
    pub cookies: CookieJar,
    shared: Arc<SharedNetworkState>,
    pub hsts_upgrades: usize,
    pub user_agent: String,
    pub client_hints: Vec<(String, String)>,
    pub referrer_policy: ReferrerPolicy,
    pub https_only: bool,
    pub send_gpc_dnt: bool,
    pub timeout: Duration,
    pub max_body_bytes: usize,
    pub max_redirects: usize,
}

impl BrowserNetworkClient {
    pub fn new(
        user_agent: impl Into<String>,
        reject_third_party_cookies: bool,
        ephemeral: bool,
    ) -> Self {
        Self::new_with_shared(
            user_agent,
            reject_third_party_cookies,
            ephemeral,
            Arc::new(SharedNetworkState::new()),
        )
    }

    pub fn new_with_shared(
        user_agent: impl Into<String>,
        reject_third_party_cookies: bool,
        ephemeral: bool,
        shared: Arc<SharedNetworkState>,
    ) -> Self {
        Self {
            cookies: CookieJar::new(reject_third_party_cookies, ephemeral),
            shared,
            hsts_upgrades: 0,
            user_agent: user_agent.into(),
            client_hints: Vec::new(),
            referrer_policy: ReferrerPolicy::StrictOriginWhenCrossOrigin,
            https_only: false,
            send_gpc_dnt: true,
            timeout: Duration::from_secs(10),
            max_body_bytes: 8 * 1024 * 1024,
            max_redirects: 8,
        }
    }

    /// Lightweight worker sharing DNS/HTTP/HSTS/keep-alive pool with an isolated empty CookieJar
    /// for parallel credential-less subresource fetching (CSS, JS, images).
    pub fn subresource_worker(&self, timeout: Duration) -> Self {
        Self {
            cookies: CookieJar::new(true, true),
            shared: Arc::clone(&self.shared),
            hsts_upgrades: 0,
            user_agent: self.user_agent.clone(),
            client_hints: self.client_hints.clone(),
            referrer_policy: self.referrer_policy,
            https_only: self.https_only,
            send_gpc_dnt: self.send_gpc_dnt,
            timeout,
            max_body_bytes: self.max_body_bytes,
            max_redirects: self.max_redirects,
        }
    }

    pub fn shared_state(&self) -> Arc<SharedNetworkState> {
        Arc::clone(&self.shared)
    }

    pub fn set_client_hints(&mut self, hints: Vec<(&str, String)>) {
        self.client_hints = hints.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    }

    pub fn record_hsts_header(&mut self, host: &str, header_val: &str) {
        let mut max_age: Option<u64> = None;
        let mut include_sub = false;
        for part in header_val.split(';') {
            let p = part.trim();
            if p.eq_ignore_ascii_case("includesubdomains") {
                include_sub = true;
            } else if let Some((k, v)) = p.split_once('=')
                && k.trim().eq_ignore_ascii_case("max-age")
                && let Ok(secs) = v.trim().trim_matches('"').parse::<u64>()
            {
                max_age = Some(secs.min(63_072_000)); // Cap at 2 years.
            }
        }
        let h = host.to_ascii_lowercase();
        let Some(secs) = max_age else { return };
        let Ok(mut hsts) = self.shared.hsts.lock() else {
            return;
        };
        if secs == 0 {
            hsts.remove(&h);
            return;
        }
        if hsts.len() >= 1024 {
            let now = Instant::now();
            hsts.retain(|_, (exp, _)| *exp > now);
            if hsts.len() >= 1024 {
                hsts.clear();
            }
        }
        hsts.insert(h, (Instant::now() + Duration::from_secs(secs), include_sub));
    }

    pub fn should_upgrade_hsts(&self, host: &str) -> bool {
        let h = host.to_ascii_lowercase();
        let now = Instant::now();
        let Ok(hsts) = self.shared.hsts.lock() else {
            return false;
        };
        if let Some((exp, _)) = hsts.get(&h)
            && *exp > now
        {
            return true;
        }
        let mut rest = h.as_str();
        while let Some((_first, parent)) = rest.split_once('.') {
            if let Some((exp, true)) = hsts.get(parent)
                && *exp > now
            {
                return true;
            }
            rest = parent;
        }
        false
    }

    pub fn clear_for_origin(&mut self, host: &str) {
        self.cookies.clear_for_origin(host);
        if let Ok(mut hsts) = self.shared.hsts.lock() {
            hsts.remove(&host.to_ascii_lowercase());
        }
    }

    pub fn clear_ephemeral_caches(&mut self) {
        self.shared.clear_ephemeral();
    }

    pub fn clear_all_caches(&mut self) {
        self.shared.clear_all();
    }

    fn resolve_cached(&self, host: &str, port: u16) -> Result<SocketAddr, String> {
        let key = format!("{host}:{port}");
        if let Ok(cache) = self.shared.dns_cache.lock()
            && let Some(&(addr, ts)) = cache.get(&key)
            && ts.elapsed() < DNS_CACHE_TTL
        {
            return Ok(addr);
        }
        let sock_addr = key
            .to_socket_addrs()
            .map_err(|e| format!("dns failed for {host}: {e}"))?
            .next()
            .ok_or_else(|| format!("no address for {host}"))?;
        if let Ok(mut cache) = self.shared.dns_cache.lock() {
            if cache.len() >= DNS_CACHE_MAX {
                cache.retain(|_, (_, ts)| ts.elapsed() < DNS_CACHE_TTL);
                if cache.len() >= DNS_CACHE_MAX {
                    cache.clear();
                }
            }
            cache.insert(key, (sock_addr, Instant::now()));
        }
        Ok(sock_addr)
    }

    pub fn fetch(&mut self, req: &NetworkRequest) -> Result<NetworkResponse, String> {
        let mut cur_url = req.url.clone();
        let mut cur_method = req.method.to_ascii_uppercase();
        let mut cur_body = req.body.clone();
        let mut custom_hdrs = req.headers.clone();
        let origin_parsed = req
            .referrer
            .as_deref()
            .and_then(|r| ParsedUrl::parse(r).ok());
        let request_origin = origin_parsed.as_ref().map(canonical_origin);

        for hop in 0..=self.max_redirects {
            if !inspect_url_safety(&cur_url).safe_to_open {
                return Err(format!("blocked unsafe URL: {cur_url}"));
            }
            let mut parsed = ParsedUrl::parse(&cur_url)?;
            if (self.https_only || self.should_upgrade_hsts(&parsed.host))
                && parsed.scheme.eq_ignore_ascii_case("http")
            {
                parsed.scheme = "https".to_string();
                parsed.port = 443;
                cur_url = parsed.canonical();
                self.hsts_upgrades = self.hsts_upgrades.saturating_add(1);
            }

            if let Some(page) = &origin_parsed
                && !req.is_top_level_nav
                && is_mixed_content(page, &parsed)
            {
                return Err(format!("blocked mixed content: {cur_url}"));
            }

            let is_cross_origin = origin_parsed
                .as_ref()
                .is_some_and(|origin| !req.is_top_level_nav && !is_same_origin(origin, &parsed));
            if is_cross_origin && is_cors_preflight_method(&cur_method) {
                let origin = request_origin
                    .as_deref()
                    .ok_or_else(|| "cross-origin request missing page origin".to_string())?;
                let sock_addr = self.resolve_cached(&parsed.host, parsed.port)?;
                if is_non_public_ip(&sock_addr.ip().to_string()) {
                    return Err(format!(
                        "blocked request to non-public address {}",
                        sock_addr.ip()
                    ));
                }
                let mut preflight_headers = vec![
                    ("Origin".to_string(), origin.to_string()),
                    (
                        "Access-Control-Request-Method".to_string(),
                        cur_method.clone(),
                    ),
                ];
                preflight_headers.push(("User-Agent".to_string(), self.user_agent.clone()));
                let (status, headers, _) = send_http1_pooled(
                    &self.shared,
                    &parsed,
                    sock_addr,
                    "OPTIONS",
                    &preflight_headers,
                    None,
                    self.timeout,
                    self.max_body_bytes,
                )?;
                validate_cors_preflight(
                    origin,
                    &cur_method,
                    req.with_credentials,
                    &headers,
                    status,
                )?;
            }

            let cache_key = match &request_origin {
                Some(origin) => {
                    format!("{origin}|credentials={}|{}", req.with_credentials, cur_url)
                }
                None => cur_url.clone(),
            };

            // Serve fresh cache entry on GET requests without Range override (LRU updated).
            let fresh_cached = if cur_method == "GET" && req.range.is_none() {
                self.shared
                    .http_cache
                    .lock()
                    .ok()
                    .and_then(|mut c| c.get_fresh_lru(&cache_key).cloned())
            } else {
                None
            };
            if let Some(cached) = fresh_cached {
                if is_cross_origin {
                    let origin = request_origin
                        .as_deref()
                        .ok_or_else(|| "cross-origin cache hit missing page origin".to_string())?;
                    validate_cors_response(origin, req.with_credentials, &cached.headers)?;
                }
                let csp =
                    find_hdr(&cached.headers, "content-security-policy").map(CspPolicy::parse);
                return Ok(NetworkResponse {
                    final_url: cached.url.clone(),
                    status: cached.status,
                    headers: cached.headers.clone(),
                    body: cached.body.clone(),
                    from_cache: true,
                    tls_used: parsed.scheme.eq_ignore_ascii_case("https"),
                    csp,
                });
            }

            let same_site = origin_parsed
                .as_ref()
                .is_none_or(|p| is_same_origin(p, &parsed));
            let is_third_party = !same_site;

            let mut hdrs = custom_hdrs.clone();
            if is_cross_origin && let Some(origin) = &request_origin {
                hdrs.push(("Origin".to_string(), origin.clone()));
            }
            hdrs.push(("User-Agent".to_string(), self.user_agent.clone()));
            for (k, v) in &self.client_hints {
                hdrs.push((k.clone(), v.clone()));
            }
            hdrs.push((
                "Accept".to_string(),
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8".to_string(),
            ));
            hdrs.push(("Accept-Language".to_string(), "en-US,en;q=0.9".to_string()));
            hdrs.push((
                "Accept-Encoding".to_string(),
                "gzip, deflate, br".to_string(),
            ));
            hdrs.push(("Connection".to_string(), "keep-alive".to_string()));
            if self.send_gpc_dnt {
                hdrs.push(("DNT".to_string(), "1".to_string()));
                hdrs.push(("Sec-GPC".to_string(), "1".to_string()));
            }
            if let Some(r) = &req.range {
                hdrs.push(("Range".to_string(), r.clone()));
            }
            if let Some(page) = &origin_parsed
                && let Some(ref_val) = self.referrer_policy.header_value(page, &parsed)
            {
                hdrs.push(("Referer".to_string(), ref_val));
            }
            if req.with_credentials
                && let Some(ck) = self.cookies.cookie_header_for_request(
                    &parsed,
                    same_site,
                    req.is_top_level_nav,
                    false,
                )
            {
                hdrs.push(("Cookie".to_string(), ck));
            }
            if cur_method == "GET"
                && req.range.is_none()
                && let Ok(cache) = self.shared.http_cache.lock()
                && let Some(stale) = cache.get_any(&cache_key)
            {
                if let Some(etag) = &stale.etag {
                    hdrs.push(("If-None-Match".to_string(), etag.clone()));
                }
                if let Some(lm) = &stale.last_modified {
                    hdrs.push(("If-Modified-Since".to_string(), lm.clone()));
                }
            }

            let sock_addr = self.resolve_cached(&parsed.host, parsed.port)?;
            if is_non_public_ip(&sock_addr.ip().to_string()) {
                return Err(format!(
                    "blocked request to non-public address {}",
                    sock_addr.ip()
                ));
            }
            let (status, resp_headers, raw_body) = send_http1_pooled(
                &self.shared,
                &parsed,
                sock_addr,
                &cur_method,
                &hdrs,
                cur_body.as_deref(),
                self.timeout,
                self.max_body_bytes,
            )?;

            if parsed.scheme.eq_ignore_ascii_case("https")
                && let Some(hsts_val) = find_hdr(&resp_headers, "strict-transport-security")
            {
                self.record_hsts_header(&parsed.host, hsts_val);
            }

            for (k, v) in &resp_headers {
                if k.eq_ignore_ascii_case("set-cookie") {
                    self.cookies.store_set_cookie(&parsed, v, is_third_party);
                }
            }

            // Conditional 304 revalidation
            let prev_304 = if status == 304 && cur_method == "GET" {
                self.shared
                    .http_cache
                    .lock()
                    .ok()
                    .and_then(|c| c.get_any(&cache_key).cloned())
            } else {
                None
            };
            if let Some(prev) = prev_304 {
                if is_cross_origin {
                    let origin = request_origin
                        .as_deref()
                        .ok_or_else(|| "cross-origin 304 missing page origin".to_string())?;
                    validate_cors_response(origin, req.with_credentials, &prev.headers)?;
                    if resp_headers
                        .iter()
                        .any(|(k, _)| k.eq_ignore_ascii_case("access-control-allow-origin"))
                    {
                        validate_cors_response(origin, req.with_credentials, &resp_headers)?;
                    }
                }
                let csp = find_hdr(&prev.headers, "content-security-policy").map(CspPolicy::parse);
                return Ok(NetworkResponse {
                    final_url: cur_url,
                    status: 200,
                    headers: prev.headers.clone(),
                    body: prev.body.clone(),
                    from_cache: true,
                    tls_used: parsed.scheme.eq_ignore_ascii_case("https"),
                    csp,
                });
            }

            // Redirect handling (301/302/303/307/308)
            if matches!(status, 301 | 302 | 303 | 307 | 308)
                && let Some(loc) = find_hdr(&resp_headers, "location")
            {
                if hop >= self.max_redirects {
                    return Err("too many redirects".to_string());
                }
                let next = parsed
                    .resolve(loc)
                    .ok_or_else(|| format!("invalid redirect Location: {loc}"))?;
                if !is_same_origin(&parsed, &next) {
                    // Never forward credentials across origins on redirect.
                    custom_hdrs.retain(|(k, _)| {
                        !k.eq_ignore_ascii_case("authorization")
                            && !k.eq_ignore_ascii_case("proxy-authorization")
                            && !k.eq_ignore_ascii_case("cookie")
                    });
                }
                cur_url = next.canonical();
                if status == 303 || ((status == 301 || status == 302) && cur_method == "POST") {
                    cur_method = "GET".to_string();
                    cur_body = None;
                }
                continue;
            }

            let enc = find_hdr(&resp_headers, "content-encoding")
                .unwrap_or("")
                .to_ascii_lowercase();
            let body = decompress_body(&raw_body, &enc, self.max_body_bytes)?;

            if !req.is_top_level_nav
                && let Some(page) = &origin_parsed
                && !is_same_origin(page, &parsed)
            {
                let origin_s = canonical_origin(page);
                validate_cors_response(&origin_s, req.with_credentials, &resp_headers)?;
            }

            if cur_method == "GET"
                && req.range.is_none()
                && let Ok(mut cache) = self.shared.http_cache.lock()
            {
                cache.store(&cache_key, status, &resp_headers, &body);
            }
            let csp = find_hdr(&resp_headers, "content-security-policy").map(CspPolicy::parse);
            return Ok(NetworkResponse {
                final_url: cur_url,
                status,
                headers: resp_headers,
                body,
                from_cache: false,
                tls_used: parsed.scheme.eq_ignore_ascii_case("https"),
                csp,
            });
        }
        Err("redirect loop".to_string())
    }
}

fn is_non_public_ip(host: &str) -> bool {
    let trimmed = host.trim_matches(['[', ']']);
    if trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let Ok(ip) = trimmed.parse::<std::net::IpAddr>() else {
        return false;
    };
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
                    || v4.is_multicast();
            }
            let seg0 = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || (seg0 & 0xfe00) == 0xfc00
                || (seg0 & 0xffc0) == 0xfe80
        }
    }
}

fn is_safe_header_component(s: &str, is_name: bool) -> bool {
    if s.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return false;
    }
    if is_name {
        !s.is_empty() && !s.bytes().any(|b| b <= 0x20 || b == b':' || b >= 0x7f)
    } else {
        true
    }
}

fn find_hdr<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

pub fn decompress_body(raw: &[u8], encoding: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    if raw.is_empty() || encoding.is_empty() || encoding == "identity" {
        return Ok(raw.to_vec());
    }
    let mut out = Vec::new();
    let res = if encoding.contains("gzip") {
        GzDecoder::new(Cursor::new(raw))
            .take((max_bytes + 1) as u64)
            .read_to_end(&mut out)
    } else if encoding.contains("deflate") {
        DeflateDecoder::new(Cursor::new(raw))
            .take((max_bytes + 1) as u64)
            .read_to_end(&mut out)
    } else if encoding.contains("br") {
        brotli_decompressor::Decompressor::new(Cursor::new(raw), 16 * 1024)
            .take((max_bytes + 1) as u64)
            .read_to_end(&mut out)
    } else {
        return Ok(raw.to_vec());
    };
    res.map_err(|e| format!("decompress ({encoding}): {e}"))?;
    if out.len() > max_bytes {
        return Err("decompressed response exceeded size budget".to_string());
    }
    Ok(out)
}

fn open_stream(
    url: &ParsedUrl,
    sock_addr: SocketAddr,
    timeout: Duration,
) -> Result<PooledStream, String> {
    let tcp = TcpStream::connect_timeout(&sock_addr, timeout)
        .map_err(|e| format!("connect failed: {e}"))?;
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(timeout));
    let _ = tcp.set_write_timeout(Some(timeout));
    if url.scheme.eq_ignore_ascii_case("https") {
        let sni = ServerName::try_from(url.host.clone())
            .map_err(|_| format!("invalid TLS server name: {}", url.host))?;
        let conn = ClientConnection::new(shared_tls_config(), sni)
            .map_err(|e| format!("tls init failed: {e}"))?;
        Ok(PooledStream::Https(Box::new(StreamOwned::new(conn, tcp))))
    } else {
        Ok(PooledStream::Http(tcp))
    }
}

#[allow(clippy::too_many_arguments)]
fn send_http1_pooled(
    shared: &SharedNetworkState,
    url: &ParsedUrl,
    sock_addr: SocketAddr,
    method: &str,
    headers: &[(String, String)],
    body: Option<&[u8]>,
    timeout: Duration,
    max_bytes: usize,
) -> Result<RawHttpResponse, String> {
    let path_q = match &url.query {
        Some(q) if !q.is_empty() => format!("{}?{q}", url.path),
        _ => url.path.clone(),
    };
    if !is_safe_header_component(&path_q, false) || !is_safe_header_component(method, true) {
        return Err("rejected unsafe HTTP request line characters".to_string());
    }
    let host_hdr =
        if (url.scheme == "https" && url.port == 443) || (url.scheme == "http" && url.port == 80) {
            url.host.clone()
        } else {
            format!("{}:{}", url.host, url.port)
        };
    let mut req_buf = format!("{method} {path_q} HTTP/1.1\r\nHost: {host_hdr}\r\n");
    for (k, v) in headers {
        if !is_safe_header_component(k, true) || !is_safe_header_component(v, false) {
            return Err(format!(
                "rejected unsafe CRLF/control characters in header '{k}'"
            ));
        }
        req_buf.push_str(&format!("{k}: {v}\r\n"));
    }
    if let Some(b) = body {
        req_buf.push_str(&format!("Content-Length: {}\r\n", b.len()));
    }
    req_buf.push_str("\r\n");

    let origin_key = format!("{}://{}:{}", url.scheme, url.host, url.port);
    let idempotent = matches!(method, "GET" | "HEAD");
    let max_attempts = if idempotent { 2 } else { 1 };

    for attempt in 0..max_attempts {
        let pooled = if attempt == 0 {
            shared.take_idle(&origin_key)
        } else {
            None
        };
        let reused = pooled.is_some();
        let mut stream = match pooled {
            Some(s) => {
                s.set_timeouts(timeout);
                s
            }
            None => open_stream(url, sock_addr, timeout)?,
        };

        let exchange = (|| -> Result<(RawHttpResponse, bool), String> {
            match &mut stream {
                PooledStream::Http(s) => {
                    s.write_all(req_buf.as_bytes())
                        .map_err(|e| format!("write: {e}"))?;
                    if let Some(b) = body {
                        s.write_all(b).map_err(|e| format!("write body: {e}"))?;
                    }
                    let _ = s.flush();
                    read_http1_response(s, method == "HEAD", max_bytes)
                }
                PooledStream::Https(tls) => {
                    tls.write_all(req_buf.as_bytes())
                        .map_err(|e| format!("tls write: {e}"))?;
                    if let Some(b) = body {
                        tls.write_all(b)
                            .map_err(|e| format!("tls write body: {e}"))?;
                    }
                    let _ = tls.flush();
                    read_http1_response(tls.as_mut(), method == "HEAD", max_bytes)
                }
            }
        })();

        match exchange {
            Ok((resp, can_reuse)) => {
                if can_reuse {
                    shared.return_idle(origin_key, stream);
                }
                return Ok(resp);
            }
            Err(_e) if reused && idempotent && attempt == 0 => {
                // Stale keep-alive socket closed by peer; retry once on a fresh socket.
                continue;
            }
            Err(e) => return Err(e),
        }
    }
    Err("HTTP request failed after retry".to_string())
}

/// Incremental HTTP/1.1 framing reader supporting `Content-Length`, `Transfer-Encoding: chunked`,
/// header-only statuses (`HEAD`/`204`/`304`/`1xx`), and EOF fallback for `Connection: close`.
pub fn read_http1_response<R: Read>(
    reader: &mut R,
    is_head: bool,
    max_bytes: usize,
) -> Result<(RawHttpResponse, bool), String> {
    let mut br = BufReader::with_capacity(8192, reader);
    let mut line = String::new();
    let n = br
        .read_line(&mut line)
        .map_err(|e| format!("read status line: {e}"))?;
    if n == 0 {
        return Err("empty HTTP response (EOF)".to_string());
    }
    let status_line = line.trim_end_matches(['\r', '\n']);
    let is_http10 = status_line.starts_with("HTTP/1.0");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("invalid HTTP status line: {status_line}"))?;

    let mut headers = Vec::new();
    let mut header_bytes = n;
    loop {
        line.clear();
        let m = br
            .read_line(&mut line)
            .map_err(|e| format!("read header: {e}"))?;
        if m == 0 {
            return Err("unexpected EOF while reading HTTP headers".to_string());
        }
        header_bytes = header_bytes.saturating_add(m);
        if header_bytes > MAX_HEADER_BYTES {
            return Err("HTTP headers exceeded limit".to_string());
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }

    let peer_close =
        find_hdr(&headers, "connection").is_some_and(|v| v.to_ascii_lowercase().contains("close"));
    let no_body = is_head || matches!(status, 204 | 304) || (100..200).contains(&status);

    let (body, framed_clean) = if no_body {
        (Vec::new(), true)
    } else if find_hdr(&headers, "transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        read_chunked_stream(&mut br, max_bytes)?
    } else if let Some(cl_s) = find_hdr(&headers, "content-length")
        && let Ok(cl) = cl_s.trim().parse::<usize>()
    {
        let to_read = cl.min(max_bytes);
        let mut buf = vec![0u8; to_read];
        br.read_exact(&mut buf)
            .map_err(|e| format!("read body ({cl} bytes): {e}"))?;
        (buf, cl <= max_bytes)
    } else {
        let mut buf = Vec::new();
        let _ = br
            .take(max_bytes.saturating_add(1) as u64)
            .read_to_end(&mut buf);
        if buf.len() > max_bytes {
            buf.truncate(max_bytes);
        }
        (buf, false)
    };

    let can_reuse = framed_clean && !peer_close && !is_http10;
    Ok(((status, headers, body), can_reuse))
}

fn read_chunked_stream<R: BufRead>(
    br: &mut R,
    max_bytes: usize,
) -> Result<(Vec<u8>, bool), String> {
    let mut out = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        let n = br
            .read_line(&mut line)
            .map_err(|e| format!("read chunk size: {e}"))?;
        if n == 0 {
            return Ok((out, false));
        }
        let size_hex = line
            .trim_end_matches(['\r', '\n'])
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_hex, 16)
            .map_err(|_| format!("invalid chunk size '{size_hex}'"))?;
        if size == 0 {
            // Drain trailing CRLF / optional trailer lines until empty line.
            loop {
                line.clear();
                let m = br.read_line(&mut line).unwrap_or(0);
                if m == 0 || line.trim_end_matches(['\r', '\n']).is_empty() {
                    break;
                }
            }
            return Ok((out, true));
        }
        if out.len().saturating_add(size) > max_bytes {
            return Err("chunked body exceeded max_bytes".to_string());
        }
        let start = out.len();
        out.resize(start + size, 0);
        br.read_exact(&mut out[start..start + size])
            .map_err(|e| format!("read chunk payload: {e}"))?;
        // Consume trailing CRLF after chunk payload.
        let mut crlf = [0u8; 2];
        br.read_exact(&mut crlf)
            .map_err(|e| format!("read chunk CRLF: {e}"))?;
    }
}

pub fn parse_http_response(raw: &[u8], max_bytes: usize) -> Result<RawHttpResponse, String> {
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response (missing header terminator)".to_string())?;
    let head = String::from_utf8_lossy(&raw[..sep]);
    let mut lines = head.lines();
    let status_line = lines
        .next()
        .ok_or_else(|| "empty HTTP status line".to_string())?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("invalid HTTP status line: {status_line}"))?;
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let body_raw = &raw[sep + 4..];
    let is_chunked = find_hdr(&headers, "transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let mut body = if is_chunked {
        decode_chunked(body_raw, max_bytes)?
    } else {
        body_raw.to_vec()
    };
    if body.len() > max_bytes {
        body.truncate(max_bytes);
    }
    Ok((status, headers, body))
}

fn decode_chunked(input: &[u8], max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < input.len() {
        let Some(rel_end) = input[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = String::from_utf8_lossy(&input[pos..pos + rel_end]);
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_hex, 16)
            .map_err(|_| format!("invalid chunk size '{size_hex}'"))?;
        pos += rel_end + 2;
        if size == 0 {
            break;
        }
        let end = pos.saturating_add(size).min(input.len());
        out.extend_from_slice(&input[pos..end]);
        if out.len() > max_bytes {
            return Err("chunked body exceeded max_bytes".to_string());
        }
        pos = end.saturating_add(2).min(input.len());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;

    #[test]
    fn cookie_jar_enforces_samesite_secure_httponly_and_third_party() {
        let mut jar = CookieJar::new(true, false);
        let https_url = ParsedUrl::parse("https://app.example/login/step1").unwrap();
        assert!(jar.store_set_cookie(
            &https_url,
            "sid=abc; Secure; HttpOnly; SameSite=Strict",
            false
        ));
        assert!(jar.store_set_cookie(&https_url, "theme=dark; SameSite=Lax", false));
        assert!(!jar.store_set_cookie(&https_url, "ad=1; SameSite=None; Secure", true));
        assert!(!jar.store_set_cookie(&https_url, "evil=1; Domain=other.org", false));
        assert!(!jar.store_set_cookie(&https_url, "bad=1; SameSite=None", false));

        // JS cannot see HttpOnly sid cookie.
        let js_ck = jar
            .cookie_header_for_request(&https_url, true, false, true)
            .unwrap();
        assert!(!js_ck.contains("sid="));
        assert!(js_ck.contains("theme=dark"));

        // Cross-site top-level navigation sends Lax but NOT Strict.
        let cross_nav = jar
            .cookie_header_for_request(&https_url, false, true, false)
            .unwrap();
        assert!(!cross_nav.contains("sid="));
        assert!(cross_nav.contains("theme=dark"));
    }

    #[test]
    fn cors_csp_mixed_content_and_referrer_policies() {
        let page = ParsedUrl::parse("https://a.example/page").unwrap();
        let sub_http = ParsedUrl::parse("http://b.example/x.js").unwrap();
        let sub_https = ParsedUrl::parse("https://cdn.a.example/app.js").unwrap();
        assert!(is_mixed_content(&page, &sub_http));
        assert!(!is_mixed_content(&page, &sub_https));

        assert!(
            ReferrerPolicy::StrictOriginWhenCrossOrigin
                .header_value(&page, &sub_http)
                .is_none()
        );
        assert_eq!(
            ReferrerPolicy::StrictOriginWhenCrossOrigin
                .header_value(&page, &sub_https)
                .as_deref(),
            Some("https://a.example")
        );

        let csp = CspPolicy::parse("default-src 'self'; script-src https://*.a.example");
        assert!(csp.allows_resource("script-src", &page, &sub_https));
        assert!(!csp.allows_resource("script-src", &page, &sub_http));
        assert!(!csp.allows_inline_script());

        let hdrs = vec![("Access-Control-Allow-Origin".into(), "*".into())];
        assert!(validate_cors_response("https://a.example", false, &hdrs).is_ok());
        assert!(validate_cors_response("https://a.example", true, &hdrs).is_err());
        let port_page = ParsedUrl::parse("https://a.example:8443/page").unwrap();
        assert_eq!(canonical_origin(&port_page), "https://a.example:8443");
        let port_hdrs = vec![(
            "Access-Control-Allow-Origin".into(),
            "https://a.example:8443".into(),
        )];
        assert!(validate_cors_response("https://a.example:8443", false, &port_hdrs).is_ok());
        let preflight_hdrs = vec![
            (
                "Access-Control-Allow-Origin".into(),
                "https://a.example".into(),
            ),
            ("Access-Control-Allow-Methods".into(), "GET, DELETE".into()),
            ("Access-Control-Allow-Credentials".into(), "true".into()),
        ];
        assert!(
            validate_cors_preflight("https://a.example", "DELETE", true, &preflight_hdrs, 204)
                .is_ok()
        );
        assert!(is_non_public_ip("127.0.0.1"));
        assert!(is_non_public_ip("::ffff:127.0.0.1"));
        assert!(!is_non_public_ip("93.184.216.34"));
    }

    #[test]
    fn gzip_cache_and_websocket_roundtrip() {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(b"hello compressed cairn").unwrap();
        let gz = enc.finish().unwrap();
        let dec = decompress_body(&gz, "gzip", 1024).unwrap();
        assert_eq!(dec, b"hello compressed cairn");

        let mut cache = HttpCache::new(128 * 1024);
        cache.store(
            "https://example.com/",
            200,
            &[
                ("Cache-Control".into(), "max-age=60".into()),
                ("ETag".into(), "\"v1\"".into()),
            ],
            b"ok",
        );
        assert!(cache.get_fresh("https://example.com/").is_some());
        cache.store(
            "https://private.example/",
            200,
            &[("Cache-Control".into(), "private, max-age=60".into())],
            b"personal",
        );
        assert!(cache.get_fresh("https://private.example/").is_none());
        cache.store(
            "https://authenticated.example/",
            200,
            &[("Set-Cookie".into(), "sid=secret; Secure".into())],
            b"personal",
        );
        assert!(cache.get_fresh("https://authenticated.example/").is_none());

        let framed = encode_client_frame(WsOpcode::Text, b"ping cairn", [1, 2, 3, 4]);
        let (decoded, consumed) = decode_frame(&framed).unwrap();
        assert_eq!(consumed, framed.len());
        assert_eq!(decoded.opcode, WsOpcode::Text);
        assert_eq!(decoded.payload, b"ping cairn");
    }

    #[test]
    fn hsts_cookie_prefixes_public_suffix_crlf_and_ssrf_guards() {
        let mut client = BrowserNetworkClient::new("CairnTest/0.16", true, false);
        client.record_hsts_header("bank.example", "max-age=31536000; includeSubDomains");
        assert!(client.should_upgrade_hsts("bank.example"));
        assert!(client.should_upgrade_hsts("login.bank.example"));
        assert!(!client.should_upgrade_hsts("other.example"));
        client.record_hsts_header("bank.example", "max-age=0");
        assert!(!client.should_upgrade_hsts("bank.example"));

        let mut jar = CookieJar::new(true, false);
        let https = ParsedUrl::parse("https://app.example/account").unwrap();
        let http = ParsedUrl::parse("http://app.example/account").unwrap();
        assert!(!jar.store_set_cookie(&https, "__Secure-sid=1", false));
        assert!(jar.store_set_cookie(&https, "__Secure-sid=1; Secure", false));
        assert!(!jar.store_set_cookie(&https, "__Host-id=1; Secure; Path=/account", false));
        assert!(!jar.store_set_cookie(
            &https,
            "__Host-id=1; Secure; Domain=app.example; Path=/",
            false
        ));
        assert!(jar.store_set_cookie(&https, "__Host-id=1; Secure; Path=/", false));
        assert!(!jar.store_set_cookie(&https, "x=1; Domain=com", false));
        assert!(!jar.store_set_cookie(&https, "x=1; Domain=vercel.app", false));
        assert!(!jar.store_set_cookie(&https, "bad\r\nname=1", false));
        assert!(!jar.store_set_cookie(&http, "__Secure-sid=2; Secure", false));
        jar.clear_for_origin("app.example");
        assert!(jar.is_empty());

        assert!(!is_safe_header_component("X-Foo\r\nBar", true));
        assert!(!is_safe_header_component("val\r\nInjected: 1", false));
        assert!(is_non_public_ip("127.0.0.1"));
        assert!(is_non_public_ip("169.254.169.254"));
        assert!(is_non_public_ip("10.0.0.1"));
        assert!(is_non_public_ip("192.168.1.5"));
        assert!(is_non_public_ip("::1"));
        assert!(is_non_public_ip("localhost"));
        assert!(!is_non_public_ip("93.184.216.34"));
    }

    #[test]
    fn http1_framing_handles_keepalive_chunked_and_shared_pool_isolation() {
        let raw_cl = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello";
        let ((status, _, body), reuse) =
            read_http1_response(&mut Cursor::new(&raw_cl[..]), false, 1024).unwrap();
        assert_eq!(status, 200);
        assert_eq!(body, b"hello");
        assert!(reuse);

        let raw_close = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
        let (_, reuse_close) =
            read_http1_response(&mut Cursor::new(&raw_close[..]), false, 1024).unwrap();
        assert!(!reuse_close);

        let raw_chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let ((st, _, cb), reuse_ch) =
            read_http1_response(&mut Cursor::new(&raw_chunked[..]), false, 1024).unwrap();
        assert_eq!(st, 200);
        assert_eq!(cb, b"hello world");
        assert!(reuse_ch);

        let raw_204 = b"HTTP/1.1 204 No Content\r\n\r\n";
        let ((st204, _, b204), reuse_204) =
            read_http1_response(&mut Cursor::new(&raw_204[..]), false, 1024).unwrap();
        assert_eq!(st204, 204);
        assert!(b204.is_empty());
        assert!(reuse_204);

        let shared_normal = Arc::new(SharedNetworkState::new());
        let private_isolated = Arc::new(SharedNetworkState::new());
        assert!(!Arc::ptr_eq(&shared_normal, &private_isolated));
        let mut c1 = BrowserNetworkClient::new_with_shared(
            "Cairn/0.21",
            true,
            false,
            Arc::clone(&shared_normal),
        );
        c1.record_hsts_header("site.example", "max-age=3600");
        let c2 = c1.subresource_worker(Duration::from_secs(5));
        assert!(c2.should_upgrade_hsts("site.example"));
        let p1 = BrowserNetworkClient::new_with_shared("Cairn/0.21", true, true, private_isolated);
        assert!(!p1.should_upgrade_hsts("site.example"));
    }
}
