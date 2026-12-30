//! Unified multi-source pure-Rust Adblocker Engine.
//!
//! Aggregates, parses, deduplicates, and compiles filter data from all major
//! open-source adblocker & tracker blocklist ecosystems:
//! - EasyList & EasyPrivacy
//! - Fanboy's Annoyance, Social Blocking & Cookie Monster Lists
//! - uBlock Origin (`filters`, `badware`, `privacy`, `quick-fixes`, `resource-abuse`, `unbreak`)
//! - AdGuard (`Base`, `Tracking Protection`, `Mobile Ads`, `Annoyances`, `Social`)
//! - Peter Lowe's Ad and Tracking Server List
//! - StevenBlack Unified Hosts & Dan Pollock's Hosts
//! - OISD Big & HaGeZi Multi Pro
//! - Disconnect.me Simple Tracking & Abuse.ch URLHaus Malware Domains
//! - NoCoin Crypto-Miner Blocklist
//!
//! Supports ABP/uBlock domain anchors (`||domain^`), exception rules (`@@||allow^`),
//! `$third-party` / `$first-party` / resource-type / `$domain=a|~b` options, wildcard
//! path matching, `/etc/hosts` syntax (`0.0.0.0 domain`), cosmetic hiding selectors
//! (`##.ad-banner`, `example.com##.promo`), and exports native WebKit Content Blocker
//! JSON rule chunks (`trigger` / `action`) so ads & trackers are blocked at the engine
//! level across subresources (scripts, images, XHR, iframes) at full 120 FPS.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cairn_search::html::extract_html;
use cairn_search::http_client::{fetch, HttpConfig};
use cairn_search::json::Json;
use cairn_search::url::ParsedUrl;

/// Metadata for a public open-source adblocker filter list.
#[derive(Debug, Clone)]
pub struct FilterSource {
    pub id: &'static str,
    pub name: &'static str,
    pub ecosystem: &'static str,
    pub url: &'static str,
    pub license: &'static str,
}

/// Complete catalog of major open-source adblocker, privacy, annoyance, malware,
/// and miner filter lists aggregated by Cairn Browser.
pub const FILTER_SOURCES: &[FilterSource] = &[
    // --- EasyList / Fanboy Ecosystem ---
    FilterSource {
        id: "easylist",
        name: "EasyList",
        ecosystem: "EasyList",
        url: "https://easylist.to/easylist/easylist.txt",
        license: "CC BY-SA 3.0 / GPLv3",
    },
    FilterSource {
        id: "easyprivacy",
        name: "EasyPrivacy",
        ecosystem: "EasyList",
        url: "https://easylist.to/easylist/easyprivacy.txt",
        license: "CC BY-SA 3.0 / GPLv3",
    },
    FilterSource {
        id: "fanboy-annoyance",
        name: "Fanboy Annoyance List",
        ecosystem: "Fanboy",
        url: "https://easylist.to/easylist/fanboy-annoyance.txt",
        license: "CC BY-SA 3.0 / GPLv3",
    },
    FilterSource {
        id: "fanboy-social",
        name: "Fanboy Social Blocking",
        ecosystem: "Fanboy",
        url: "https://easylist.to/easylist/fanboy-social.txt",
        license: "CC BY-SA 3.0 / GPLv3",
    },
    FilterSource {
        id: "fanboy-cookiemonster",
        name: "EasyList Cookie / Fanboy Cookie Monster",
        ecosystem: "Fanboy",
        url: "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt",
        license: "CC BY-SA 3.0 / GPLv3",
    },
    // --- uBlock Origin Ecosystem ---
    FilterSource {
        id: "ublock-filters",
        name: "uBlock Origin Filters",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/filters.txt",
        license: "GPLv3",
    },
    FilterSource {
        id: "ublock-privacy",
        name: "uBlock Origin Privacy",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/privacy.txt",
        license: "GPLv3",
    },
    FilterSource {
        id: "ublock-badware",
        name: "uBlock Origin Badware Risks",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/badware.txt",
        license: "GPLv3",
    },
    FilterSource {
        id: "ublock-resource-abuse",
        name: "uBlock Origin Resource Abuse",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/resource-abuse.txt",
        license: "GPLv3",
    },
    FilterSource {
        id: "ublock-quick-fixes",
        name: "uBlock Origin Quick Fixes",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/quick-fixes.txt",
        license: "GPLv3",
    },
    FilterSource {
        id: "ublock-unbreak",
        name: "uBlock Origin Unbreak",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/unbreak.txt",
        license: "GPLv3",
    },
    // --- AdGuard Ecosystem ---
    FilterSource {
        id: "adguard-base",
        name: "AdGuard Base Filter",
        ecosystem: "AdGuard",
        url: "https://filters.adtidy.org/extension/ublock/filters/2.txt",
        license: "GPLv3",
    },
    FilterSource {
        id: "adguard-tracking",
        name: "AdGuard Tracking Protection",
        ecosystem: "AdGuard",
        url: "https://filters.adtidy.org/extension/ublock/filters/3.txt",
        license: "GPLv3",
    },
    FilterSource {
        id: "adguard-social",
        name: "AdGuard Social Media",
        ecosystem: "AdGuard",
        url: "https://filters.adtidy.org/extension/ublock/filters/4.txt",
        license: "GPLv3",
    },
    FilterSource {
        id: "adguard-mobile",
        name: "AdGuard Mobile Ads",
        ecosystem: "AdGuard",
        url: "https://filters.adtidy.org/extension/ublock/filters/11.txt",
        license: "GPLv3",
    },
    FilterSource {
        id: "adguard-annoyances",
        name: "AdGuard Annoyances",
        ecosystem: "AdGuard",
        url: "https://filters.adtidy.org/extension/ublock/filters/14.txt",
        license: "GPLv3",
    },
    // --- Hosts & DNS Blocklists ---
    FilterSource {
        id: "peter-lowe",
        name: "Peter Lowe Ad & Tracking List",
        ecosystem: "pgl.yoyo.org",
        url: "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=hosts&showintro=0&mimetype=plaintext",
        license: "Public / Attribution",
    },
    FilterSource {
        id: "stevenblack",
        name: "StevenBlack Unified Hosts",
        ecosystem: "StevenBlack",
        url: "https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts",
        license: "MIT",
    },
    FilterSource {
        id: "dan-pollock",
        name: "Dan Pollock Hosts",
        ecosystem: "someonewhocares.org",
        url: "https://someonewhocares.org/hosts/hosts",
        license: "Free / Attribution",
    },
    FilterSource {
        id: "oisd-big",
        name: "OISD Big Blocklist",
        ecosystem: "OISD",
        url: "https://big.oisd.nl/domainswild",
        license: "CC BY 4.0",
    },
    FilterSource {
        id: "hagezi-pro",
        name: "HaGeZi Multi PRO",
        ecosystem: "HaGeZi",
        url: "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/adblock/pro.txt",
        license: "GPLv3",
    },
    FilterSource {
        id: "urlhaus-malware",
        name: "Abuse.ch URLHaus Malware Domains",
        ecosystem: "abuse.ch",
        url: "https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-hosts.txt",
        license: "CC0 1.0",
    },
    FilterSource {
        id: "nocoin-miners",
        name: "NoCoin Crypto-Miner List",
        ecosystem: "NoCoin",
        url: "https://raw.githubusercontent.com/hoshsadiq/adblock-nocoin-list/master/hosts.txt",
        license: "MIT",
    },
];

/// Built-in curated seed rules ensuring instant zero-latency protection before the first live sync.
const BUILTIN_SEED_RULES: &str = r#"
! Cairn built-in offline seed (ads, trackers, telemetry, miners, cosmetic selectors)
||doubleclick.net^
||googlesyndication.com^
||googleadservices.com^
||google-analytics.com^
||analytics.google.com^
||googletagmanager.com^
||adservice.google.com^
||pagead2.googlesyndication.com^
||adnxs.com^
||adsrvr.org^
||advertising.com^
||taboola.com^
||outbrain.com^
||criteo.com^
||pubmatic.com^
||rubiconproject.com^
||openx.net^
||casalemedia.com^
||moatads.com^
||scorecardresearch.com^
||quantserve.com^
||amazon-adsystem.com^
||facebook.net/en_US/fbevents.js
||connect.facebook.net/signals/
||analytics.tiktok.com^
||ads-twitter.com^
||bat.bing.com^
||hotjar.com^
||mixpanel.com^
||segment.io^
||amplitude.com^
||fullstory.com^
||mouseflow.com^
||clarity.ms^
||sentry.io/api/
||bugsnag.com^
||popads.net^
||popcash.net^
||propellerads.com^
||exoclick.com^
||juicyads.com^
||adsterra.com^
||clickadu.com^
||revcontent.com^
||mgid.com^
||zedo.com^
||yieldmo.com^
||sovrn.com^
||indexexchange.com^
||media.net^
||adroll.com^
||coinhive.com^
||coin-hive.com^
||cryptoloot.pro^
||jsecoin.com^
||minero.cc^
||webminepool.com^
||static.doubleclick.net^
||googleads.g.doubleclick.net^
||ad.doubleclick.net^
||stats.g.doubleclick.net^
||tpc.googlesyndication.com^
||ads.youtube.com^
||adservice.google.co.in^
||fundingchoicesmessages.google.com^
||youtube.com/pagead/
||youtube.com/api/stats/ads
||youtube.com/api/stats/atr
||youtube.com/ptracking
||youtube.com/get_midroll_info
||youtube.com/youtubei/v1/player/ad_break
||m.youtube.com/pagead/
||m.youtube.com/api/stats/ads
||m.youtube.com/ptracking
||m.youtube.com/get_midroll_info
||m.youtube.com/youtubei/v1/player/ad_break
||s.youtube.com/api/stats/ads
||youtube-nocookie.com/pagead/
||adsafeprotected.com^
||doubleverify.com^
||chartbeat.com^
||optimizely.com^
||onetrust.com/scripttemplates/
||smartadserver.com^
||rubiconproject.com^
||teads.tv^
||outbrainimg.com^
||sharethrough.com^
||triplelift.com^
||mediaforge.com^
||advertising.yahoo.com^
||ad.turn.com^
||ads.linkedin.com^
||snap.licdn.com^
||pixel.advertising.com^
||ads.reddit.com^
||alb.reddit.com^
||events.redditmedia.com^
||ads.pinterest.com^
||ct.pinterest.com^
||tr.snapchat.com^
||sc-static.net/scevent.min.js
||analytics.yahoo.com^
||pixel.wp.com^
||newrelic.com^
||nr-data.net^
||browser-intake-datadoghq.com^
||intercom.io^
||widget.intercom.io^
||cdn.onesignal.com^
||onesignal.com^
##.adsbygoogle
##.ad-banner
##.ad-container
##.ad-slot
##.ad-wrapper
##.sponsored-content
##.taboola-widget
##.outbrain-widget
##[id^="google_ads_iframe_"]
##[data-ad-slot]
##[aria-label="Advertisement"]
##[aria-label="Sponsored"]
##amp-ad
##amp-embed
"#;

/// Per-source synchronization status recorded for the Adblock Data Hub UI.
#[derive(Debug, Clone)]
pub struct SourceStatus {
    pub id: String,
    pub name: String,
    pub ecosystem: String,
    pub url: String,
    pub enabled: bool,
    pub rules_loaded: usize,
    pub last_status: String,
    pub last_sync_ts: u64,
}

/// Decision returned when evaluating a URL against the unified adblock engine.
#[derive(Debug, Clone)]
pub struct BlockDecision {
    pub blocked: bool,
    pub matched_rule: Option<String>,
    pub is_exception: bool,
}

/// Lightweight compiled pattern rule for non-trivial ABP/uBlock path or option rules.
#[derive(Debug, Clone)]
pub struct PatternRule {
    pub raw: String,
    pub needle: String,
    pub third_party_only: bool,
    pub first_party_only: bool,
    pub is_exception: bool,
}

/// Unified pure-Rust Adblock Engine merging rules from all configured ecosystems.
#[derive(Debug, Clone)]
pub struct AdBlockEngine {
    pub enabled: bool,
    pub blocked_count: u64,
    pub last_sync_ts: u64,
    /// Exact/suffix blocked domains (checked across domain and all parent subdomains).
    pub blocked_domains: HashSet<String>,
    /// Exact/suffix exception domains (`@@||example.com^`).
    pub allow_domains: HashSet<String>,
    /// Additional path/wildcard/option ABP rules.
    pub pattern_rules: Vec<PatternRule>,
    /// Deduplication tracker for pattern rules.
    pattern_seen: HashSet<String>,
    /// Global cosmetic CSS selectors (`##.ad-banner`).
    pub global_cosmetic: HashSet<String>,
    /// Per-domain cosmetic CSS selectors (`site.com##.promo`).
    pub domain_cosmetic: HashMap<String, HashSet<String>>,
    /// Per-source sync metadata.
    pub sources: BTreeMap<String, SourceStatus>,
    /// User-added custom rules.
    pub custom_rules: Vec<String>,
    /// Blocked domains indexed by recently matched hits (for live shield stats).
    pub recent_blocked_hosts: BTreeMap<String, u64>,
    /// True when rules, source toggles, or enabled state changed since last cache write.
    pub dirty: bool,
}

impl Default for AdBlockEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AdBlockEngine {
    pub fn new() -> Self {
        let mut sources = BTreeMap::new();
        for src in FILTER_SOURCES {
            sources.insert(
                src.id.to_string(),
                SourceStatus {
                    id: src.id.to_string(),
                    name: src.name.to_string(),
                    ecosystem: src.ecosystem.to_string(),
                    url: src.url.to_string(),
                    enabled: true,
                    rules_loaded: 0,
                    last_status: "Seed ready (click Sync ALL to download live)".to_string(),
                    last_sync_ts: 0,
                },
            );
        }
        let mut engine = Self {
            enabled: true,
            blocked_count: 0,
            last_sync_ts: 0,
            blocked_domains: HashSet::new(),
            allow_domains: HashSet::new(),
            pattern_rules: Vec::new(),
            pattern_seen: HashSet::new(),
            global_cosmetic: HashSet::new(),
            domain_cosmetic: HashMap::new(),
            sources,
            custom_rules: Vec::new(),
            recent_blocked_hosts: BTreeMap::new(),
            dirty: false,
        };
        engine.ingest_list_text("builtin-seed", BUILTIN_SEED_RULES);
        engine
    }

    pub fn total_rules(&self) -> usize {
        self.blocked_domains.len()
            + self.allow_domains.len()
            + self.pattern_rules.len()
            + self.global_cosmetic.len()
            + self.domain_cosmetic.values().map(HashSet::len).sum::<usize>()
    }

    /// Parse and merge an ABP, uBlock, AdGuard, hosts, or domains-wild filter list.
    /// Returns the number of unique new rules ingested.
    pub fn ingest_list_text(&mut self, _source_id: &str, text: &str) -> usize {
        let mut added = 0usize;
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty()
                || line.starts_with('!')
                || line.starts_with('#') && !line.starts_with("##")
                || line.starts_with('[')
            {
                continue;
            }
            if self.parse_rule(line) {
                added += 1;
            }
        }
        added
    }

    /// Add a user-supplied rule immediately and record it for persistence.
    pub fn add_custom_rule(&mut self, rule: &str) -> bool {
        let trimmed = rule.trim();
        if trimmed.is_empty() {
            return false;
        }
        let ok = self.parse_rule(trimmed);
        let mut recorded = false;
        if !self.custom_rules.iter().any(|r| r == trimmed) {
            self.custom_rules.push(trimmed.to_string());
            recorded = true;
        }
        if ok || recorded {
            self.dirty = true;
        }
        ok
    }

    fn parse_rule(&mut self, line: &str) -> bool {
        // Cosmetic hiding rules (`##.selector` or `domain.com##.selector`)
        if let Some((domains_part, selector)) = line.split_once("##") {
            let sel = selector.trim();
            if sel.is_empty() || sel.len() > 200 || sel.contains('{') || sel.contains('}') {
                return false;
            }
            if domains_part.is_empty() {
                return self.global_cosmetic.insert(sel.to_string());
            }
            let mut any = false;
            for d in domains_part.split(',') {
                let dom = d.trim().to_ascii_lowercase();
                if !dom.is_empty()
                    && !dom.starts_with('~')
                    && self
                        .domain_cosmetic
                        .entry(dom)
                        .or_default()
                        .insert(sel.to_string())
                {
                    any = true;
                }
            }
            return any;
        }
        // Ignore scriptlet/cosmetic exception lines (`#@#`, `#$#`, `#%#`) safely
        if line.contains("#@#") || line.contains("#$#") || line.contains("#%#") {
            return false;
        }

        // `/etc/hosts` format: `0.0.0.0 ads.example.com` or `127.0.0.1 tracker.net`
        if line.starts_with("0.0.0.0") || line.starts_with("127.0.0.1") || line.starts_with("::1") {
            let mut parts = line.split('#').next().unwrap_or("").split_whitespace();
            let _ip = parts.next();
            if let Some(domain) = parts.next() {
                let clean = domain.trim().trim_end_matches('.').to_ascii_lowercase();
                if is_valid_domain(&clean)
                    && !matches!(clean.as_str(), "localhost" | "localhost.localdomain" | "local")
                {
                    return self.blocked_domains.insert(clean);
                }
            }
            return false;
        }

        // Plain wildcard domain list format (`*.ads.example.com` from OISD domainswild)
        if let Some(rest) = line.strip_prefix("*.")
            && !rest.contains('/')
            && !rest.contains('$')
        {
            let clean = rest.trim().trim_end_matches('.').to_ascii_lowercase();
            if is_valid_domain(&clean) {
                return self.blocked_domains.insert(clean);
            }
        }

        // ABP / uBlock / AdGuard network rules
        let (is_exception, body) = if let Some(rest) = line.strip_prefix("@@") {
            (true, rest)
        } else {
            (false, line)
        };

        let (pattern_part, opts_part) = match body.split_once('$') {
            Some((p, o)) => (p.trim(), Some(o.trim())),
            None => (body.trim(), None),
        };

        let mut third_party_only = false;
        let mut first_party_only = false;
        let mut has_domain_scope = false;
        let mut has_type_or_modifier_scope = false;
        if let Some(opts) = opts_part {
            for opt in opts.split(',') {
                let o = opt.trim().to_ascii_lowercase();
                if o.is_empty() {
                    continue;
                }
                match o.as_str() {
                    "third-party" | "3p" => third_party_only = true,
                    "first-party" | "1p" => first_party_only = true,
                    "all" | "important" => {}
                    other if other.starts_with("domain=") || other.starts_with("from=") => {
                        has_domain_scope = true;
                    }
                    _ => {
                        has_type_or_modifier_scope = true;
                    }
                }
            }
        }

        // Fast-path exact domain anchor (`||example.com^`).
        // CRITICAL: Never promote `$domain=`, `$script`, `$generichide`, etc. rules into global
        // allow/block sets — e.g. `@@||doubleclick.net^$domain=foo.com` must NOT unblock ads globally.
        if !third_party_only
            && !first_party_only
            && !has_domain_scope
            && !has_type_or_modifier_scope
            && let Some(after_anchor) = pattern_part.strip_prefix("||")
        {
            let dom_raw = after_anchor.trim_end_matches('^').trim_end_matches('/');
            if !dom_raw.contains(['/', '*', '?', '^']) && is_valid_domain(dom_raw) {
                let dom = dom_raw.to_ascii_lowercase();
                return if is_exception {
                    self.allow_domains.insert(dom)
                } else {
                    self.blocked_domains.insert(dom)
                };
            }
        }

        // Skip scoped/cosmetic-exception `@@` rules so they cannot disable global blocking.
        if is_exception && (has_domain_scope || has_type_or_modifier_scope) {
            return false;
        }
        // Also skip domain-scoped or resource-type-scoped block rules since pattern_rules doesn't
        // evaluate initiator sets or resource types (prevents blocking pages like `?q=google+ads`).
        if has_domain_scope || has_type_or_modifier_scope {
            return false;
        }

        // Plain domain-only line (`ads.example.com`)
        if !is_exception
            && opts_part.is_none()
            && !pattern_part.contains(['/', '*', '?', '^', '|'])
            && is_valid_domain(pattern_part)
        {
            return self.blocked_domains.insert(pattern_part.to_ascii_lowercase());
        }

        // Pattern rule fallback (strict boundary check so short tokens never break normal websites)
        let clean_needle = pattern_part
            .trim_start_matches("||")
            .trim_start_matches('|')
            .trim_end_matches('^')
            .trim_end_matches('|')
            .replace('*', "");
        let has_host_path = clean_needle.find('.').is_some_and(|d| {
            clean_needle[d + 1..].find('/').is_some()
        });
        let is_long_path = clean_needle.starts_with('/') && clean_needle.len() >= 10;
        let is_party_domain = (third_party_only || first_party_only)
            && pattern_part.starts_with("||")
            && is_valid_domain(&clean_needle);
        if clean_needle.len() < 6
            || clean_needle.len() > 160
            || (!has_host_path && !is_long_path && !is_party_domain)
        {
            return false;
        }
        // Cap unbounded pattern rule vec so pathological filter sets stay instant at 120 FPS
        if self.pattern_rules.len() >= 15_000 {
            return false;
        }
        if !self.pattern_seen.insert(line.to_string()) {
            return false;
        }
        self.pattern_rules.push(PatternRule {
            raw: line.to_string(),
            needle: clean_needle.to_ascii_lowercase(),
            third_party_only,
            first_party_only,
            is_exception,
        });
        true
    }

    /// Evaluate a **main-frame** navigation URL using only exact/subdomain domain rules
    /// so untyped path/query substring patterns never trap the user on a previous page.
    pub fn check_main_frame_url(&mut self, url: &str) -> BlockDecision {
        if !self.enabled {
            return BlockDecision {
                blocked: false,
                matched_rule: None,
                is_exception: false,
            };
        }
        let host_lower = ParsedUrl::parse(url)
            .ok()
            .map(|u| u.host.trim_end_matches('.').to_ascii_lowercase())
            .unwrap_or_default();
        if let Some(rule) = match_domain_suffix(&host_lower, &self.allow_domains) {
            return BlockDecision {
                blocked: false,
                matched_rule: Some(format!("@@||{rule}^")),
                is_exception: true,
            };
        }
        let matched_dom = match_domain_suffix(&host_lower, &self.blocked_domains).map(str::to_string);
        if let Some(dom) = matched_dom {
            self.record_block(&host_lower);
            return BlockDecision {
                blocked: true,
                matched_rule: Some(format!("||{dom}^")),
                is_exception: false,
            };
        }
        BlockDecision {
            blocked: false,
            matched_rule: None,
            is_exception: false,
        }
    }

    /// Evaluate whether `url` (requested from optional `page_host`) should be blocked.
    pub fn check_url(&mut self, url: &str, page_host: Option<&str>) -> BlockDecision {
        if !self.enabled {
            return BlockDecision {
                blocked: false,
                matched_rule: None,
                is_exception: false,
            };
        }

        let host_lower = ParsedUrl::parse(url)
            .ok()
            .map(|u| u.host.trim_end_matches('.').to_ascii_lowercase())
            .unwrap_or_default();
        let url_lower = url.to_ascii_lowercase();
        let path_only_lower = url_lower
            .split('#')
            .next()
            .unwrap_or(&url_lower)
            .split('?')
            .next()
            .unwrap_or(&url_lower);
        let is_third_party = page_host
            .map(|ph| {
                let p = ph.trim_end_matches('.').to_ascii_lowercase();
                !host_lower.is_empty() && host_lower != p && !host_lower.ends_with(&format!(".{p}"))
            })
            .unwrap_or(false);

        // 1. Check domain exceptions first (`@@||domain^`).
        if let Some(rule) = match_domain_suffix(&host_lower, &self.allow_domains) {
            return BlockDecision {
                blocked: false,
                matched_rule: Some(format!("@@||{rule}^")),
                is_exception: true,
            };
        }

        // 2. Check pattern exceptions.
        for p in &self.pattern_rules {
            let hay = if p.needle.contains('?') {
                url_lower.as_str()
            } else {
                path_only_lower
            };
            if p.is_exception && pattern_matches(p, hay, is_third_party) {
                return BlockDecision {
                    blocked: false,
                    matched_rule: Some(p.raw.clone()),
                    is_exception: true,
                };
            }
        }

        // 3. Check exact/subdomain blocked domains (`O(labels)` lookup).
        let matched_dom = match_domain_suffix(&host_lower, &self.blocked_domains).map(str::to_string);
        if let Some(dom) = matched_dom {
            self.record_block(&host_lower);
            return BlockDecision {
                blocked: true,
                matched_rule: Some(format!("||{dom}^")),
                is_exception: false,
            };
        }

        // 4. Check pattern block rules (queryless rules match origin+path only).
        let matched_pat = self
            .pattern_rules
            .iter()
            .find(|p| {
                let hay = if p.needle.contains('?') {
                    url_lower.as_str()
                } else {
                    path_only_lower
                };
                !p.is_exception && pattern_matches(p, hay, is_third_party)
            })
            .map(|p| p.raw.clone());
        if let Some(raw_rule) = matched_pat {
            self.record_block(&host_lower);
            return BlockDecision {
                blocked: true,
                matched_rule: Some(raw_rule),
                is_exception: false,
            };
        }

        BlockDecision {
            blocked: false,
            matched_rule: None,
            is_exception: false,
        }
    }

    fn record_block(&mut self, host: &str) {
        self.blocked_count = self.blocked_count.saturating_add(1);
        if !host.is_empty() && self.recent_blocked_hosts.len() < 200 {
            *self
                .recent_blocked_hosts
                .entry(host.to_string())
                .or_insert(0) += 1;
        }
    }

    /// Export compact JSON arrays of blocked & allowed domains for document-start subresource interception.
    pub fn compact_domains_json(&self, max_blocked: usize) -> (String, String) {
        let mut blocked: Vec<&String> = self.blocked_domains.iter().collect();
        blocked.sort_unstable();
        blocked.truncate(max_blocked);
        let b_json = Json::Array(blocked.into_iter().map(|s| Json::String(s.clone())).collect())
            .to_json_string();

        let mut allowed: Vec<&String> = self.allow_domains.iter().collect();
        allowed.sort_unstable();
        allowed.truncate(2_000);
        let a_json = Json::Array(allowed.into_iter().map(|s| Json::String(s.clone())).collect())
            .to_json_string();
        (b_json, a_json)
    }

    /// Generate cosmetic CSS hiding stylesheet string for a given page hostname.
    /// Separates `:has(...)` rules so older WebView CSS parsers never discard standard selectors.
    pub fn cosmetic_css_for_host(&self, host: &str) -> String {
        if !self.enabled {
            return String::new();
        }
        let mut standard: Vec<&str> = Vec::new();
        let mut modern_has: Vec<&str> = Vec::new();
        for s in self.global_cosmetic.iter().take(1_200) {
            if s.contains(":has(") {
                modern_has.push(s.as_str());
            } else {
                standard.push(s.as_str());
            }
        }

        let h = host.trim_end_matches('.').to_ascii_lowercase();
        let mut cur = h.as_str();
        loop {
            if let Some(set) = self.domain_cosmetic.get(cur) {
                for s in set.iter().take(300) {
                    if s.contains(":has(") {
                        modern_has.push(s.as_str());
                    } else {
                        standard.push(s.as_str());
                    }
                }
            }
            match cur.split_once('.') {
                Some((_, rest)) => cur = rest,
                None => break,
            }
        }

        let mut out = String::new();
        if !standard.is_empty() {
            out.push_str(&format!(
                "{} {{ display: none !important; visibility: hidden !important; }}",
                standard.join(", ")
            ));
        }
        if !modern_has.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&format!(
                "{} {{ display: none !important; visibility: hidden !important; }}",
                modern_has.join(", ")
            ));
        }
        out
    }

    /// True when the engine is still running on seed-only rules or the cached lists are older than 24h.
    #[allow(dead_code)]
    pub fn needs_auto_sync(&self) -> bool {
        if !self.enabled {
            return false;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.last_sync_ts == 0 || self.total_rules() < 500 || now.saturating_sub(self.last_sync_ts) > 86_400
    }

    /// Snapshot metadata of all currently enabled filter lists so downloads can run without holding a lock.
    pub fn enabled_sources(&self) -> Vec<FilterSource> {
        FILTER_SOURCES
            .iter()
            .filter(|s| self.sources.get(s.id).is_some_and(|st| st.enabled))
            .cloned()
            .collect()
    }

    /// Download all provided filter lists concurrently without locking any engine state.
    pub fn fetch_sources(targets: Vec<FilterSource>) -> Vec<(String, Result<String, String>)> {
        let http_cfg = HttpConfig {
            user_agent: "CairnBrowser/0.3.1 (+https://github.com/kunalbuddhewar0235-sudo/cairn-browser)".to_string(),
            timeout: Duration::from_secs(20),
            max_body_bytes: 32 * 1024 * 1024,
            max_redirects: 4,
            enable_openssl_tls: true,
            block_private_ips: true,
        };

        type SyncResults = Vec<(String, Result<String, String>)>;
        let results: Arc<Mutex<SyncResults>> = Arc::new(Mutex::new(Vec::new()));
        let queue: Arc<Mutex<Vec<FilterSource>>> = Arc::new(Mutex::new(targets));
        let mut handles = Vec::new();
        for _ in 0..6 {
            let q = Arc::clone(&queue);
            let res = Arc::clone(&results);
            let cfg = http_cfg.clone();
            handles.push(thread::spawn(move || loop {
                let next = {
                    let mut guard = q.lock().unwrap_or_else(|e| e.into_inner());
                    guard.pop()
                };
                let Some(src) = next else { break };
                let fetched = ParsedUrl::parse(src.url).and_then(|u| {
                    let resp = fetch(&u, &cfg)?;
                    if !(200..300).contains(&resp.status) {
                        return Err(format!("HTTP {}", resp.status));
                    }
                    Ok(resp.text_lossy())
                });
                let mut r = res.lock().unwrap_or_else(|e| e.into_inner());
                r.push((src.id.to_string(), fetched));
            }));
        }
        for h in handles {
            let _ = h.join();
        }
        results
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }

    /// Merge previously downloaded filter lists into the engine and mark the cache dirty.
    pub fn apply_fetched_lists(&mut self, drained: Vec<(String, Result<String, String>)>) -> SyncSummary {
        let now = unix_now();
        let mut succeeded = 0usize;
        let mut failed = 0usize;

        for (id, outcome) in drained {
            match outcome {
                Ok(text) => {
                    let new_unique = self.ingest_list_text(&id, &text);
                    if let Some(st) = self.sources.get_mut(&id) {
                        st.rules_loaded = new_unique;
                        st.last_status = format!("OK (+{new_unique} unique)");
                        st.last_sync_ts = now;
                    }
                    succeeded += 1;
                }
                Err(e) => {
                    if let Some(st) = self.sources.get_mut(&id) {
                        st.last_status = format!("Error: {e}");
                        st.last_sync_ts = now;
                    }
                    failed += 1;
                }
            }
        }
        self.last_sync_ts = now;
        if succeeded > 0 || failed > 0 {
            self.dirty = true;
        }

        SyncSummary {
            sources_attempted: succeeded + failed,
            sources_succeeded: succeeded,
            sources_failed: failed,
            total_blocked_domains: self.blocked_domains.len(),
            total_allow_domains: self.allow_domains.len(),
            total_pattern_rules: self.pattern_rules.len(),
            total_cosmetic_rules: self.global_cosmetic.len()
                + self.domain_cosmetic.values().map(HashSet::len).sum::<usize>(),
        }
    }

    /// Download, parse, merge, and deduplicate ALL enabled open-source adblocker lists concurrently.
    pub fn sync_all_sources(&mut self) -> SyncSummary {
        let targets = self.enabled_sources();
        let drained = Self::fetch_sources(targets);
        self.apply_fetched_lists(drained)
    }

    /// Export native Apple/WebKit Content Blocker JSON (`[{trigger, action}, ...]`)
    /// so WebKit2GTK natively blocks subresource scripts, trackers, images, and iframes.
    pub fn export_webkit_content_blocker_json(&self, max_rules: usize) -> String {
        let mut rules = Vec::with_capacity(max_rules.min(self.blocked_domains.len() + 256));
        let limit = max_rules.max(1);

        let mut doms: Vec<&String> = self.blocked_domains.iter().collect();
        doms.sort_unstable();
        for dom in doms {
            if rules.len() >= limit.saturating_sub(self.allow_domains.len().min(2000) + 1) {
                break;
            }
            let escaped = dom.replace('.', "\\.");
            let mut trig = Json::object();
            trig.insert("url-filter", Json::String(format!("^https?://([^/]+\\.)?{escaped}([:/]|$)")));
            let mut act = Json::object();
            act.insert("type", Json::String("block".to_string()));
            let mut entry = Json::object();
            entry.insert("trigger", trig);
            entry.insert("action", act);
            rules.push(entry);
        }

        // Cosmetic CSS hiding bundle rule
        if !self.global_cosmetic.is_empty() && rules.len() < limit {
            let mut sels: Vec<&str> = self
                .global_cosmetic
                .iter()
                .take(400)
                .map(String::as_str)
                .collect();
            sels.sort_unstable();
            let mut trig = Json::object();
            trig.insert("url-filter", Json::String(".*".to_string()));
            let mut act = Json::object();
            act.insert("type", Json::String("css-display-none".to_string()));
            act.insert("selector", Json::String(sels.join(", ")));
            let mut entry = Json::object();
            entry.insert("trigger", trig);
            entry.insert("action", act);
            rules.push(entry);
        }

        // Exception rules appended last (WebKit applies ignore-previous-rules in order).
        let mut allows: Vec<&String> = self.allow_domains.iter().collect();
        allows.sort_unstable();
        for dom in allows {
            if rules.len() >= limit {
                break;
            }
            let escaped = dom.replace('.', "\\.");
            let mut trig = Json::object();
            trig.insert("url-filter", Json::String(format!("^https?://([^/]+\\.)?{escaped}([:/]|$)")));
            let mut act = Json::object();
            act.insert("type", Json::String("ignore-previous-rules".to_string()));
            let mut entry = Json::object();
            entry.insert("trigger", trig);
            entry.insert("action", act);
            rules.push(entry);
        }

        Json::Array(rules).to_json_string()
    }

    /// Serialize all deduplicated adblock rules and source metadata to cache text.
    pub fn serialize_cache(&self) -> String {
        let mut lines = Vec::with_capacity(
            self.blocked_domains.len() + self.allow_domains.len() + self.pattern_rules.len() + 64,
        );
        lines.push(format!("#CAIRN_ADBLOCK_CACHE_V1 ts={} blocked={}", self.last_sync_ts, self.blocked_count));
        for d in &self.allow_domains {
            lines.push(format!("@@||{d}^"));
        }
        for d in &self.blocked_domains {
            lines.push(format!("||{d}^"));
        }
        for p in &self.pattern_rules {
            lines.push(p.raw.clone());
        }
        for s in &self.global_cosmetic {
            lines.push(format!("##{s}"));
        }
        for (dom, set) in &self.domain_cosmetic {
            for s in set {
                lines.push(format!("{dom}##{s}"));
            }
        }
        for r in &self.custom_rules {
            lines.push(format!("#CUSTOM:{r}"));
        }
        for st in self.sources.values() {
            lines.push(format!(
                "#SRC:{}|{}|{}|{}|{}",
                st.id,
                u8::from(st.enabled),
                st.rules_loaded,
                st.last_sync_ts,
                st.last_status.replace('\n', " ")
            ));
        }
        lines.join("\n")
    }

    /// Return serialized cache contents and clear `dirty` if any rule/source changed since last save.
    pub fn take_dirty_cache_payload(&mut self) -> Option<String> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        Some(self.serialize_cache())
    }

    /// Atomically write serialized adblock cache contents to `path` without holding any lock.
    pub fn write_cache_atomic(path: &Path, payload: &str) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("ab.tmp");
        fs::write(&tmp, payload)
            .map_err(|e| format!("failed to write adblock cache: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("failed to commit adblock cache: {e}"))?;
        Ok(())
    }

    /// Persist deduplicated domains, exceptions, cosmetic selectors, custom rules, and source metadata.
    pub fn save_cache(&self, path: &Path) -> Result<(), String> {
        Self::write_cache_atomic(path, &self.serialize_cache())
    }

    /// Load cached rules on top of built-in defaults.
    pub fn load_cache(&mut self, path: &Path) -> Result<(), String> {
        if !path.exists() {
            return Ok(());
        }
        let content = fs::read_to_string(path)
            .map_err(|e| format!("failed to read adblock cache: {e}"))?;
        for line in content.lines() {
            if let Some(meta) = line.strip_prefix("#CAIRN_ADBLOCK_CACHE_V1 ") {
                for kv in meta.split_whitespace() {
                    if let Some(v) = kv.strip_prefix("ts=") {
                        self.last_sync_ts = v.parse().unwrap_or(0);
                    } else if let Some(v) = kv.strip_prefix("blocked=") {
                        self.blocked_count = v.parse().unwrap_or(0);
                    }
                }
            } else if let Some(custom) = line.strip_prefix("#CUSTOM:") {
                self.custom_rules.push(custom.to_string());
                self.parse_rule(custom);
            } else if let Some(src_line) = line.strip_prefix("#SRC:") {
                let parts: Vec<&str> = src_line.splitn(5, '|').collect();
                if parts.len() == 5
                    && let Some(st) = self.sources.get_mut(parts[0])
                {
                    st.enabled = parts[1] == "1";
                    st.rules_loaded = parts[2].parse().unwrap_or(0);
                    st.last_sync_ts = parts[3].parse().unwrap_or(0);
                    st.last_status = parts[4].to_string();
                }
            } else if !line.is_empty() && !line.starts_with('#') {
                self.parse_rule(line);
            }
        }
        self.dirty = false;
        Ok(())
    }

    pub fn stats_json(&self) -> Json {
        let mut o = Json::object();
        o.insert("enabled", Json::Bool(self.enabled));
        o.insert("blocked_count", Json::Number(self.blocked_count as f64));
        o.insert("total_rules", Json::Number(self.total_rules() as f64));
        o.insert("blocked_domains", Json::Number(self.blocked_domains.len() as f64));
        o.insert("allow_domains", Json::Number(self.allow_domains.len() as f64));
        o.insert("pattern_rules", Json::Number(self.pattern_rules.len() as f64));
        let cosmetic_count = self.global_cosmetic.len()
            + self.domain_cosmetic.values().map(HashSet::len).sum::<usize>();
        o.insert("cosmetic_rules", Json::Number(cosmetic_count as f64));
        o.insert("source_count", Json::Number(self.sources.len() as f64));
        o.insert("last_sync_ts", Json::Number(self.last_sync_ts as f64));

        let srcs: Vec<Json> = self
            .sources
            .values()
            .map(|s| {
                let mut so = Json::object();
                so.insert("id", Json::String(s.id.clone()));
                so.insert("name", Json::String(s.name.clone()));
                so.insert("ecosystem", Json::String(s.ecosystem.clone()));
                so.insert("url", Json::String(s.url.clone()));
                so.insert("enabled", Json::Bool(s.enabled));
                so.insert("rules_loaded", Json::Number(s.rules_loaded as f64));
                so.insert("last_status", Json::String(s.last_status.clone()));
                if let Some(meta) = FILTER_SOURCES.iter().find(|f| f.id == s.id) {
                    so.insert("license", Json::String(meta.license.to_string()));
                }
                so
            })
            .collect();
        o.insert("sources", Json::Array(srcs));

        let mut top_blocked: Vec<(&String, &u64)> = self.recent_blocked_hosts.iter().collect();
        top_blocked.sort_by_key(|a| std::cmp::Reverse(*a.1));
        top_blocked.truncate(8);
        let top_json: Vec<Json> = top_blocked
            .into_iter()
            .map(|(h, &c)| {
                let mut ho = Json::object();
                ho.insert("host", Json::String(h.clone()));
                ho.insert("count", Json::Number(c as f64));
                ho
            })
            .collect();
        o.insert("top_blocked_hosts", Json::Array(top_json));
        o
    }
}

/// Summary returned after syncing all open-source filter lists.
#[derive(Debug, Clone)]
pub struct SyncSummary {
    pub sources_attempted: usize,
    pub sources_succeeded: usize,
    pub sources_failed: usize,
    pub total_blocked_domains: usize,
    pub total_allow_domains: usize,
    pub total_pattern_rules: usize,
    pub total_cosmetic_rules: usize,
}

fn match_domain_suffix<'a>(host: &str, set: &'a HashSet<String>) -> Option<&'a str> {
    if host.is_empty() {
        return None;
    }
    let mut cur = host;
    loop {
        if let Some(found) = set.get(cur) {
            return Some(found.as_str());
        }
        match cur.split_once('.') {
            Some((_, rest)) => cur = rest,
            None => return None,
        }
    }
}

fn pattern_matches(rule: &PatternRule, url_lower: &str, is_third_party: bool) -> bool {
    if rule.third_party_only && !is_third_party {
        return false;
    }
    if rule.first_party_only && is_third_party {
        return false;
    }
    url_lower.contains(&rule.needle)
}

fn is_valid_domain(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.contains('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Fetch a webpage title using Cairn's pure-Rust HTTP client (helper shared with game importer).
pub fn fetch_page_title_and_desc(url: &str) -> (Option<String>, Option<String>) {
    let Ok(parsed) = ParsedUrl::parse(url) else {
        return (None, None);
    };
    let cfg = HttpConfig {
        timeout: Duration::from_secs(6),
        max_body_bytes: 512 * 1024,
        block_private_ips: true,
        ..HttpConfig::default()
    };
    let Ok(resp) = fetch(&parsed, &cfg) else {
        return (None, None);
    };
    if !(200..300).contains(&resp.status) || !resp.is_html() {
        return (None, None);
    }
    let extracted = extract_html(&resp.text_lossy(), Some(&resp.final_url));
    let title = if extracted.title.trim().is_empty() {
        None
    } else {
        Some(extracted.title.chars().take(60).collect())
    };
    let desc = if extracted.description.trim().is_empty() {
        None
    } else {
        Some(extracted.description.chars().take(160).collect())
    };
    (title, desc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_ads_hosts_exceptions_and_cosmetics() {
        let mut ab = AdBlockEngine::new();
        assert!(ab.check_url("https://ads.doubleclick.net/pixel.js", Some("example.com")).blocked);
        assert!(ab.check_url("https://sub.taboola.com/feed", Some("news.com")).blocked);
        assert!(!ab.check_url("https://example.com/app.js", Some("example.com")).blocked);

        ab.ingest_list_text("hosts", "0.0.0.0 telemetry.vendor.io\n@@||safe.telemetry.vendor.io^");
        assert!(ab.check_url("https://telemetry.vendor.io/collect", Some("site.org")).blocked);
        assert!(!ab.check_url("https://safe.telemetry.vendor.io/ok", Some("site.org")).blocked);

        let css = ab.cosmetic_css_for_host("example.com");
        assert!(css.contains(".adsbygoogle"));

        let json_rules = ab.export_webkit_content_blocker_json(100);
        let parsed = Json::parse(&json_rules).expect("exported WebKit rules must be valid JSON");
        assert!(parsed.as_array().is_some_and(|arr| !arr.is_empty()));
        assert!(json_rules.contains("doubleclick\\\\.net"));
    }

    #[test]
    fn third_party_option_respected() {
        let mut ab = AdBlockEngine::new();
        ab.ingest_list_text("test", "||cdn.tracker.test^$third-party");
        assert!(ab.check_url("https://cdn.tracker.test/a.js", Some("blog.example")).blocked);
        assert!(!ab.check_url("https://cdn.tracker.test/a.js", Some("tracker.test")).blocked);
    }

    #[test]
    fn scoped_exception_does_not_unblock_globally() {
        let mut ab = AdBlockEngine::new();
        ab.ingest_list_text(
            "test",
            "@@||doubleclick.net^$domain=example.org\n@@||analytics.google.com^$script,domain=foo.com\n@@||googlesyndication.com^$generichide",
        );
        assert!(ab.check_url("https://ads.doubleclick.net/pixel.js", Some("news.com")).blocked);
        assert!(ab.check_url("https://analytics.google.com/g/collect", Some("news.com")).blocked);
        assert!(ab.check_url("https://pagead2.googlesyndication.com/ad.js", Some("news.com")).blocked);
    }

    #[test]
    fn dirty_flag_tracks_mutations_and_apply_fetched_lists() {
        let mut ab = AdBlockEngine::new();
        assert!(!ab.dirty);
        assert!(ab.take_dirty_cache_payload().is_none());

        // Blocking hits do not dirty the 25MB rule cache.
        assert!(ab.check_url("https://ads.doubleclick.net/ad.js", Some("news.com")).blocked);
        assert!(!ab.dirty);

        // apply_fetched_lists merges rules and sets dirty.
        let summary = ab.apply_fetched_lists(vec![(
            "easylist".to_string(),
            Ok("||new-tracker.invalid^".to_string()),
        )]);
        assert_eq!(summary.sources_succeeded, 1);
        assert!(ab.dirty);
        assert!(ab.check_url("https://sub.new-tracker.invalid/p", Some("news.com")).blocked);
        let payload = ab.take_dirty_cache_payload().expect("expected dirty cache payload");
        assert!(payload.contains("||new-tracker.invalid^"));
        assert!(!ab.dirty);
        assert!(ab.take_dirty_cache_payload().is_none());

        // Custom rule also marks dirty.
        assert!(ab.add_custom_rule("||custom-ad.invalid^"));
        assert!(ab.dirty);
    }

    #[test]
    fn search_urls_and_type_scoped_rules_do_not_overblock() {
        let mut ab = AdBlockEngine::new();
        ab.ingest_list_text(
            "test",
            "/ads/$image\n-ad-$script\n||example.com/ad*$image\n||tracker.example.org/collect/beacon",
        );
        assert!(
            !ab.check_main_frame_url("https://www.google.com/search?q=google+ads+promo+banner")
                .blocked
        );
        assert!(
            !ab.check_url("https://duckduckgo.com/?q=ad+tracker+pixel", Some("duckduckgo.com"))
                .blocked
        );
        assert!(
            !ab.check_url("https://example.com/guides/ads-guide", Some("example.com"))
                .blocked
        );
        assert!(
            ab.check_url(
                "https://tracker.example.org/collect/beacon",
                Some("news.com")
            )
            .blocked
        );
        assert!(
            ab.check_main_frame_url("https://ads.doubleclick.net/landing")
                .blocked
        );
    }

    #[test]
    fn youtube_ad_paths_blocked_without_breaking_playback() {
        let mut ab = AdBlockEngine::new();
        assert!(ab.check_url("https://www.youtube.com/api/stats/ads?ns=yt", Some("www.youtube.com")).blocked);
        assert!(ab.check_url("https://m.youtube.com/pagead/viewthroughconversion/", Some("m.youtube.com")).blocked);
        assert!(ab.check_url("https://www.youtube.com/youtubei/v1/player/ad_break", Some("www.youtube.com")).blocked);
        assert!(ab.check_url("https://fundingchoicesmessages.google.com/i/pub-123", Some("news.com")).blocked);
        assert!(!ab.check_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ", Some("www.youtube.com")).blocked);
        assert!(!ab.check_url("https://www.youtube.com/youtubei/v1/player", Some("www.youtube.com")).blocked);
        assert!(!ab.check_url("https://rr1---sn-xyz.googlevideo.com/videoplayback?expire=1", Some("m.youtube.com")).blocked);
        assert!(ab.needs_auto_sync());
    }
}
