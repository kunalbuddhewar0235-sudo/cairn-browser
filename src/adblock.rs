//! Unified multi-source pure-Rust Universal Adblocker Engine.
//!
//! Aggregates, validates (SHA-256 + integrity checks), deduplicates, indexes, and
//! compiles filter rules from 25 major open-source adblocker, privacy, annoyance,
//! mobile-ad, social, phishing, malware, and crypto-miner filter ecosystems:
//! - EasyList & EasyPrivacy
//! - Fanboy's Annoyance, Social Blocking & Cookie Monster Lists
//! - uBlock Origin (`filters`, `badware`, `privacy`, `quick-fixes`, `resource-abuse`, `unbreak`)
//! - AdGuard (`Base`, `Tracking Protection`, `Mobile Ads`, `Annoyances`, `Social`)
//! - Peter Lowe's Ad & Tracking List, StevenBlack Unified Hosts, Dan Pollock Hosts
//! - OISD Big, HaGeZi Multi PRO, Disconnect.me Simple Tracking
//! - Abuse.ch URLHaus Malware, Phishing Army Extended, NoCoin Crypto-Miner List
//!
//! Standards-compatible ABP/uBlock engine features:
//! - Anchored/exact/subdomain domain rules (`||domain^`, hosts format, `*.domain`)
//! - Exception rules (`@@||allow^`, pattern exceptions) & `$important` overrides
//! - `$third-party` / `$3p` / `$first-party` / `$1p` via zero-alloc eTLD+1 matching
//! - Resource-type scoping (`$script`, `$image`, `$stylesheet`, `$font`, `$media`,
//!   `$subdocument`/`$frame`, `$xmlhttprequest`/`$xhr`, `$fetch`, `$websocket`,
//!   `$ping`/`$beacon`, `$popup`, `$object`, `$document`, `$other`, plus `~` negations)
//! - Initiator scoping (`$domain=a|~b`, `$from=a|~b`)
//! - Document/cosmetic exceptions (`$document`, `$elemhide`, `$generichide`, `$specifichide`, `#@#`)
//! - Safe built-in `$redirect` / `$redirect-rule` stubs (`noopjs`, `empty`, `1x1.gif`,
//!   `2x2.png`, `noopjson`, `noopcss`, `nooptxt`)
//! - Linear-time Thompson NFA regex matcher (guaranteed zero catastrophic backtracking)
//! - Inverted token index + bounded O(1) decision cache + lock-free read path support
//! - Per-site volatile counters (private tabs never leak to disk or global host lists)
//! - Transparent `UnsupportedStats` tracking (never silently pretends unsupported syntax works)

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cairn_search::html::extract_html;
use cairn_search::http_client::{HttpConfig, fetch};
use cairn_search::json::Json;
use cairn_search::url::ParsedUrl;

pub const CAT_AD: u8 = 1 << 0;
pub const CAT_TRACKER: u8 = 1 << 1;
pub const CAT_MINER: u8 = 1 << 2;
pub const CAT_MALWARE: u8 = 1 << 3;
pub const CAT_ANNOYANCE: u8 = 1 << 4;
pub const CAT_COOKIE: u8 = 1 << 5;
pub const CAT_SOCIAL: u8 = 1 << 6;

const MAX_PATTERN_RULES: usize = 40_000;
const MAX_DECISION_CACHE: usize = 4_096;
const MAX_REGEX_LEN: usize = 128;
const MAX_NFA_STATES: usize = 256;
const MAX_RECENT_HOSTS: usize = 200;

/// Metadata for a public open-source adblocker filter list.
#[derive(Debug, Clone)]
pub struct FilterSource {
    pub id: &'static str,
    pub name: &'static str,
    pub ecosystem: &'static str,
    pub url: &'static str,
    pub license: &'static str,
    pub default_category: u8,
}

/// Complete catalog of 25 major open-source adblocker, privacy, annoyance,
/// social, mobile, phishing, malware, and crypto-miner filter lists.
pub const FILTER_SOURCES: &[FilterSource] = &[
    // --- EasyList / Fanboy Ecosystem ---
    FilterSource {
        id: "easylist",
        name: "EasyList",
        ecosystem: "EasyList",
        url: "https://easylist.to/easylist/easylist.txt",
        license: "CC BY-SA 3.0 / GPLv3",
        default_category: CAT_AD,
    },
    FilterSource {
        id: "easyprivacy",
        name: "EasyPrivacy",
        ecosystem: "EasyList",
        url: "https://easylist.to/easylist/easyprivacy.txt",
        license: "CC BY-SA 3.0 / GPLv3",
        default_category: CAT_TRACKER,
    },
    FilterSource {
        id: "fanboy-annoyance",
        name: "Fanboy Annoyance List",
        ecosystem: "Fanboy",
        url: "https://easylist.to/easylist/fanboy-annoyance.txt",
        license: "CC BY-SA 3.0 / GPLv3",
        default_category: CAT_ANNOYANCE,
    },
    FilterSource {
        id: "fanboy-social",
        name: "Fanboy Social Blocking",
        ecosystem: "Fanboy",
        url: "https://easylist.to/easylist/fanboy-social.txt",
        license: "CC BY-SA 3.0 / GPLv3",
        default_category: CAT_SOCIAL,
    },
    FilterSource {
        id: "fanboy-cookiemonster",
        name: "EasyList Cookie / Fanboy Cookie Monster",
        ecosystem: "Fanboy",
        url: "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt",
        license: "CC BY-SA 3.0 / GPLv3",
        default_category: CAT_COOKIE,
    },
    // --- uBlock Origin Ecosystem ---
    FilterSource {
        id: "ublock-filters",
        name: "uBlock Origin Filters",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/filters.txt",
        license: "GPLv3",
        default_category: CAT_AD,
    },
    FilterSource {
        id: "ublock-privacy",
        name: "uBlock Origin Privacy",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/privacy.txt",
        license: "GPLv3",
        default_category: CAT_TRACKER,
    },
    FilterSource {
        id: "ublock-badware",
        name: "uBlock Origin Badware Risks",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/badware.txt",
        license: "GPLv3",
        default_category: CAT_MALWARE,
    },
    FilterSource {
        id: "ublock-resource-abuse",
        name: "uBlock Origin Resource Abuse",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/resource-abuse.txt",
        license: "GPLv3",
        default_category: CAT_MINER,
    },
    FilterSource {
        id: "ublock-quick-fixes",
        name: "uBlock Origin Quick Fixes",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/quick-fixes.txt",
        license: "GPLv3",
        default_category: CAT_AD,
    },
    FilterSource {
        id: "ublock-unbreak",
        name: "uBlock Origin Unbreak",
        ecosystem: "uBlock Origin",
        url: "https://ublockorigin.github.io/uAssets/filters/unbreak.txt",
        license: "GPLv3",
        default_category: CAT_AD,
    },
    // --- AdGuard Ecosystem ---
    FilterSource {
        id: "adguard-base",
        name: "AdGuard Base Filter",
        ecosystem: "AdGuard",
        url: "https://filters.adtidy.org/extension/ublock/filters/2.txt",
        license: "GPLv3",
        default_category: CAT_AD,
    },
    FilterSource {
        id: "adguard-tracking",
        name: "AdGuard Tracking Protection",
        ecosystem: "AdGuard",
        url: "https://filters.adtidy.org/extension/ublock/filters/3.txt",
        license: "GPLv3",
        default_category: CAT_TRACKER,
    },
    FilterSource {
        id: "adguard-social",
        name: "AdGuard Social Media",
        ecosystem: "AdGuard",
        url: "https://filters.adtidy.org/extension/ublock/filters/4.txt",
        license: "GPLv3",
        default_category: CAT_SOCIAL,
    },
    FilterSource {
        id: "adguard-mobile",
        name: "AdGuard Mobile Ads",
        ecosystem: "AdGuard",
        url: "https://filters.adtidy.org/extension/ublock/filters/11.txt",
        license: "GPLv3",
        default_category: CAT_AD,
    },
    FilterSource {
        id: "adguard-annoyances",
        name: "AdGuard Annoyances",
        ecosystem: "AdGuard",
        url: "https://filters.adtidy.org/extension/ublock/filters/14.txt",
        license: "GPLv3",
        default_category: CAT_ANNOYANCE,
    },
    // --- Hosts, DNS, Malware, Phishing & Miner Blocklists ---
    FilterSource {
        id: "peter-lowe",
        name: "Peter Lowe Ad & Tracking List",
        ecosystem: "pgl.yoyo.org",
        url: "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=hosts&showintro=0&mimetype=plaintext",
        license: "Public / Attribution",
        default_category: CAT_AD | CAT_TRACKER,
    },
    FilterSource {
        id: "stevenblack",
        name: "StevenBlack Unified Hosts",
        ecosystem: "StevenBlack",
        url: "https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts",
        license: "MIT",
        default_category: CAT_AD,
    },
    FilterSource {
        id: "dan-pollock",
        name: "Dan Pollock Hosts",
        ecosystem: "someonewhocares.org",
        url: "https://someonewhocares.org/hosts/hosts",
        license: "Free / Attribution",
        default_category: CAT_AD,
    },
    FilterSource {
        id: "oisd-big",
        name: "OISD Big Blocklist",
        ecosystem: "OISD",
        url: "https://big.oisd.nl/domainswild",
        license: "CC BY 4.0",
        default_category: CAT_AD,
    },
    FilterSource {
        id: "hagezi-pro",
        name: "HaGeZi Multi PRO",
        ecosystem: "HaGeZi",
        url: "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/adblock/pro.txt",
        license: "GPLv3",
        default_category: CAT_AD | CAT_TRACKER,
    },
    FilterSource {
        id: "disconnect-tracking",
        name: "Disconnect.me Simple Tracking",
        ecosystem: "Disconnect",
        url: "https://s3.amazonaws.com/lists.disconnect.me/simple_tracking.txt",
        license: "GPLv3",
        default_category: CAT_TRACKER,
    },
    FilterSource {
        id: "urlhaus-malware",
        name: "Abuse.ch URLHaus Malware Domains",
        ecosystem: "abuse.ch",
        url: "https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-hosts.txt",
        license: "CC0 1.0",
        default_category: CAT_MALWARE,
    },
    FilterSource {
        id: "phishing-army",
        name: "Phishing Army Extended",
        ecosystem: "Phishing Army",
        url: "https://phishing.army/download/phishing_army_blocklist_extended.txt",
        license: "GPLv3",
        default_category: CAT_MALWARE,
    },
    FilterSource {
        id: "nocoin-miners",
        name: "NoCoin Crypto-Miner List",
        ecosystem: "NoCoin",
        url: "https://raw.githubusercontent.com/hoshsadiq/adblock-nocoin-list/master/hosts.txt",
        license: "MIT",
        default_category: CAT_MINER,
    },
];

/// Built-in curated seed rules ensuring instant zero-latency protection before the first live sync.
const BUILTIN_SEED_RULES: &str = r#"
! Cairn built-in offline seed (ads, video ads, trackers, telemetry, fingerprinters, miners, malware, popups, cosmetics)
||doubleclick.net^
||googlesyndication.com^
||googleadservices.com^
||google-analytics.com^
||analytics.google.com^
||googletagmanager.com^
||adservice.google.com^
||adservice.google.co.in^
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
||crypto-loot.com^
||jsecoin.com^
||minero.cc^
||webminepool.com^
||coinimp.com^
||moneroocean.stream^
||static.doubleclick.net^
||googleads.g.doubleclick.net^
||ad.doubleclick.net^
||stats.g.doubleclick.net^
||tpc.googlesyndication.com^
||ads.youtube.com^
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
||imasdk.googleapis.com/js/sdkloader/ima3.js$script,redirect=noopjs
||pubads.g.doubleclick.net/gampad/ads$xmlhttprequest,fetch,media,other
||securepubads.g.doubleclick.net/tag/js/gpt.js$script,redirect=noopjs
||fpnpmcdn.net^$third-party,script
||openfpcdn.io^$third-party,script
||online-metrix.net^$third-party,script
||iovation.com^$third-party,script
##.adsbygoogle
##.ad-banner
##.ad-container
##.ad-slot
##.ad-wrapper
##.ad-leaderboard
##.ad-sidebar
##.sponsored-content
##.sponsored-widget
##.taboola-widget
##.outbrain-widget
##[id^="google_ads_iframe_"]
##[data-ad-slot]
##[aria-label="Advertisement"]
##[aria-label="Sponsored"]
##amp-ad
##amp-embed
##amp-sticky-ad
"#;

/// Network resource type used for `$script`, `$image`, `$media`, `$websocket`, etc. filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum ResourceType {
    Doc = 1 << 0,
    SubDoc = 1 << 1,
    Script = 1 << 2,
    Image = 1 << 3,
    Stylesheet = 1 << 4,
    Font = 1 << 5,
    Media = 1 << 6,
    Xhr = 1 << 7,
    Fetch = 1 << 8,
    WebSocket = 1 << 9,
    Ping = 1 << 10,
    Popup = 1 << 11,
    Object = 1 << 12,
    Other = 1 << 13,
}

impl ResourceType {
    pub fn mask(self) -> u16 {
        self as u16
    }

    pub fn from_option_name(name: &str) -> Option<u16> {
        match name {
            "document" | "doc" | "main_frame" => Some(Self::Doc.mask()),
            "subdocument" | "sub_frame" | "frame" | "iframe" => Some(Self::SubDoc.mask()),
            "script" => Some(Self::Script.mask()),
            "image" | "img" => Some(Self::Image.mask()),
            "stylesheet" | "css" => Some(Self::Stylesheet.mask()),
            "font" => Some(Self::Font.mask()),
            "media" | "video" | "audio" => Some(Self::Media.mask()),
            "xmlhttprequest" | "xhr" => Some(Self::Xhr.mask() | Self::Fetch.mask()),
            "fetch" => Some(Self::Fetch.mask() | Self::Xhr.mask()),
            "websocket" | "ws" => Some(Self::WebSocket.mask()),
            "ping" | "beacon" => Some(Self::Ping.mask()),
            "popup" | "popunder" => Some(Self::Popup.mask()),
            "object" | "embed" => Some(Self::Object.mask()),
            "other" => Some(Self::Other.mask()),
            _ => None,
        }
    }

    pub fn from_wire_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "document" | "doc" | "main_frame" => Self::Doc,
            "subdocument" | "sub_frame" | "frame" | "iframe" => Self::SubDoc,
            "script" | "js" => Self::Script,
            "image" | "img" => Self::Image,
            "stylesheet" | "css" => Self::Stylesheet,
            "font" => Self::Font,
            "media" | "video" | "audio" => Self::Media,
            "xmlhttprequest" | "xhr" => Self::Xhr,
            "fetch" => Self::Fetch,
            "websocket" | "ws" => Self::WebSocket,
            "ping" | "beacon" => Self::Ping,
            "popup" => Self::Popup,
            "object" => Self::Object,
            _ => Self::Other,
        }
    }

    /// Infer resource type from HTTP headers & URL path extension (used by Android `shouldInterceptRequest`).
    pub fn infer(
        url: &str,
        accept: &str,
        sec_fetch_dest: &str,
        x_requested_with: &str,
        is_main_frame: bool,
    ) -> Self {
        if is_main_frame {
            return Self::Doc;
        }
        let dest = sec_fetch_dest.trim().to_ascii_lowercase();
        match dest.as_str() {
            "document" => return Self::Doc,
            "iframe" | "frame" | "embed" | "object" => return Self::SubDoc,
            "script" | "worker" | "sharedworker" | "serviceworker" => return Self::Script,
            "image" => return Self::Image,
            "style" => return Self::Stylesheet,
            "font" => return Self::Font,
            "audio" | "video" | "track" => return Self::Media,
            _ => {}
        }
        let path_low = url
            .split('#')
            .next()
            .unwrap_or(url)
            .split('?')
            .next()
            .unwrap_or(url)
            .to_ascii_lowercase();
        if path_low.starts_with("ws://") || path_low.starts_with("wss://") {
            return Self::WebSocket;
        }
        if path_low.ends_with(".js") || path_low.ends_with(".mjs") {
            return Self::Script;
        }
        if path_low.ends_with(".css") {
            return Self::Stylesheet;
        }
        if path_low.ends_with(".woff2")
            || path_low.ends_with(".woff")
            || path_low.ends_with(".ttf")
            || path_low.ends_with(".otf")
        {
            return Self::Font;
        }
        if path_low.ends_with(".png")
            || path_low.ends_with(".jpg")
            || path_low.ends_with(".jpeg")
            || path_low.ends_with(".webp")
            || path_low.ends_with(".gif")
            || path_low.ends_with(".svg")
            || path_low.ends_with(".avif")
            || path_low.ends_with(".ico")
        {
            return Self::Image;
        }
        if path_low.ends_with(".mp4")
            || path_low.ends_with(".webm")
            || path_low.ends_with(".m3u8")
            || path_low.ends_with(".mpd")
            || path_low.ends_with(".mp3")
            || path_low.ends_with(".ogg")
        {
            return Self::Media;
        }
        if !x_requested_with.is_empty() || path_low.ends_with(".json") {
            return Self::Xhr;
        }
        let acc = accept.to_ascii_lowercase();
        if acc.contains("text/css") {
            return Self::Stylesheet;
        }
        if acc.contains("image/") {
            return Self::Image;
        }
        if acc.contains("font/") {
            return Self::Font;
        }
        if acc.contains("video/") || acc.contains("audio/") {
            return Self::Media;
        }
        if acc.contains("application/javascript") || acc.contains("text/javascript") {
            return Self::Script;
        }
        if acc.contains("application/json") {
            return Self::Fetch;
        }
        if acc.contains("text/html") {
            return Self::SubDoc;
        }
        Self::Other
    }
}

/// Safe built-in stub response for supported `$redirect=` / `$redirect-rule=` modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum RedirectAction {
    Empty = 0,
    NoopJs = 1,
    NoopJson = 2,
    NoopCss = 3,
    Gif1x1 = 4,
    Png2x2 = 5,
    NoopText = 6,
}

impl RedirectAction {
    pub fn from_name(name: &str) -> Option<Self> {
        let low = name.trim().to_ascii_lowercase();
        let base = low.split(':').next().unwrap_or(&low);
        match base {
            "empty" | "none" => Some(Self::Empty),
            "noopjs"
            | "noop.js"
            | "blank-js"
            | "googlesyndication_adsbygoogle.js"
            | "google-analytics_analytics.js"
            | "google-analytics_ga.js"
            | "googletagmanager_gtm.js"
            | "nobab2.js"
            | "scorecardresearch_beacon.js" => Some(Self::NoopJs),
            "noopjson" | "noop.json" => Some(Self::NoopJson),
            "noopcss" | "noop.css" | "blank-css" => Some(Self::NoopCss),
            "1x1.gif" | "1x1-transparent.gif" => Some(Self::Gif1x1),
            "2x2.png" | "2x2-transparent.png" | "3x2.png" => Some(Self::Png2x2),
            "nooptxt" | "noop.txt" | "blank-text" => Some(Self::NoopText),
            _ => None,
        }
    }

    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(c: u8) -> Self {
        match c {
            1 => Self::NoopJs,
            2 => Self::NoopJson,
            3 => Self::NoopCss,
            4 => Self::Gif1x1,
            5 => Self::Png2x2,
            6 => Self::NoopText,
            _ => Self::Empty,
        }
    }
}

/// Transparent counters for syntax that this engine refuses to silently mis-apply.
#[derive(Debug, Clone, Default)]
pub struct UnsupportedStats {
    pub scriptlets: usize,
    pub css_inject: usize,
    pub procedural_cosmetic: usize,
    pub unsafe_regex: usize,
    pub unknown_options: usize,
    pub unsupported_redirects: usize,
}

impl UnsupportedStats {
    pub fn total(&self) -> usize {
        self.scriptlets
            + self.css_inject
            + self.procedural_cosmetic
            + self.unsafe_regex
            + self.unknown_options
            + self.unsupported_redirects
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::object();
        o.insert("total", Json::Number(self.total() as f64));
        o.insert("scriptlets", Json::Number(self.scriptlets as f64));
        o.insert("css_inject", Json::Number(self.css_inject as f64));
        o.insert(
            "procedural_cosmetic",
            Json::Number(self.procedural_cosmetic as f64),
        );
        o.insert("unsafe_regex", Json::Number(self.unsafe_regex as f64));
        o.insert("unknown_options", Json::Number(self.unknown_options as f64));
        o.insert(
            "unsupported_redirects",
            Json::Number(self.unsupported_redirects as f64),
        );
        o
    }
}

/// Per-source synchronization metadata recorded for the Adblock Shield UI.
#[derive(Debug, Clone)]
pub struct SourceStatus {
    pub id: String,
    pub name: String,
    pub ecosystem: String,
    pub url: String,
    pub license: String,
    pub default_category: u8,
    pub enabled: bool,
    pub rules_loaded: usize,
    pub last_status: String,
    pub last_sync_ts: u64,
    pub last_ok_ts: u64,
    pub last_attempt_ts: u64,
    pub sha256: String,
    pub bytes: usize,
}

/// Decision returned when evaluating a URL against the unified adblock engine.
#[derive(Debug, Clone)]
pub struct BlockDecision {
    pub blocked: bool,
    pub matched_rule: Option<String>,
    pub is_exception: bool,
    pub category: u8,
    pub redirect: RedirectAction,
}

impl BlockDecision {
    fn allow(rule: Option<String>, is_exception: bool) -> Self {
        Self {
            blocked: false,
            matched_rule: rule,
            is_exception,
            category: 0,
            redirect: RedirectAction::Empty,
        }
    }

    fn block(rule: String, category: u8, redirect: RedirectAction) -> Self {
        Self {
            blocked: true,
            matched_rule: Some(rule),
            is_exception: false,
            category,
            redirect,
        }
    }

    /// Pack into compact `i32` bitmask for zero-allocation Android `shouldInterceptRequest` hot path:
    /// - bit 0: blocked
    /// - bits 1..=3: `RedirectAction` code (0..=6)
    /// - bit 8: tracker category
    /// - bit 9: miner category
    /// - bit 10: malware/phishing category
    /// - bit 11: ad category
    pub fn pack_jint(&self) -> i32 {
        if !self.blocked {
            return 0;
        }
        let mut bits = 1i32;
        bits |= ((self.redirect.code() & 0x7) as i32) << 1;
        if (self.category & CAT_TRACKER) != 0 {
            bits |= 1 << 8;
        }
        if (self.category & CAT_MINER) != 0 {
            bits |= 1 << 9;
        }
        if (self.category & CAT_MALWARE) != 0 {
            bits |= 1 << 10;
        }
        if (self.category & CAT_AD) != 0 || self.category == 0 {
            bits |= 1 << 11;
        }
        bits
    }
}

/// Compact per-site / per-tab counters kept in memory (private tab entries are wiped on close).
#[derive(Debug, Clone, Default)]
pub struct SiteBlockStats {
    pub ads: u64,
    pub trackers: u64,
    pub miners: u64,
    pub malware: u64,
    pub total: u64,
}

impl SiteBlockStats {
    fn record(&mut self, category: u8) {
        self.total = self.total.saturating_add(1);
        if (category & CAT_MINER) != 0 {
            self.miners = self.miners.saturating_add(1);
        } else if (category & CAT_MALWARE) != 0 {
            self.malware = self.malware.saturating_add(1);
        } else if (category & CAT_TRACKER) != 0 {
            self.trackers = self.trackers.saturating_add(1);
        } else {
            self.ads = self.ads.saturating_add(1);
        }
    }

    fn to_json(&self) -> Json {
        let mut o = Json::object();
        o.insert("ads", Json::Number(self.ads as f64));
        o.insert("trackers", Json::Number(self.trackers as f64));
        o.insert("miners", Json::Number(self.miners as f64));
        o.insert("malware", Json::Number(self.malware as f64));
        o.insert("total", Json::Number(self.total as f64));
        o
    }
}

#[derive(Debug, Clone, Default)]
struct VolatileStats {
    blocked_total: u64,
    ads_total: u64,
    trackers_total: u64,
    miners_total: u64,
    malware_total: u64,
    per_site: HashMap<String, SiteBlockStats>,
    per_tab: HashMap<u64, SiteBlockStats>,
    recent_blocked_hosts: BTreeMap<String, u64>,
    decision_cache: HashMap<u64, (u64, bool, u8, u8)>, // key -> (gen, blocked, cat, redirect_code)
}

impl VolatileStats {
    fn clear_cache_if_stale(&mut self, rules_gen: u64) {
        if self.decision_cache.len() > MAX_DECISION_CACHE {
            self.decision_cache.clear();
        } else if let Some((_, &(g, _, _, _))) = self.decision_cache.iter().next()
            && g != rules_gen
        {
            self.decision_cache.clear();
        }
    }
}

/// Linear-time Thompson NFA regex engine (guarantees O(N*M) time; rejects backtracking hazards).
#[derive(Debug, Clone)]
enum NfaState {
    Char(u8, usize),
    Any(usize),
    Class(Vec<(u8, u8)>, bool, usize),
    Split(usize, usize),
    StartAnchor(usize),
    EndAnchor(usize),
    Match,
}

#[derive(Debug, Clone)]
pub struct SafeRegex {
    states: Vec<NfaState>,
    start: usize,
}

impl SafeRegex {
    pub fn compile(pattern: &str) -> Result<Self, &'static str> {
        if pattern.is_empty() || pattern.len() > MAX_REGEX_LEN {
            return Err("regex length out of bounds");
        }
        // Explicitly reject lookarounds and backreferences so we never pretend unsupported syntax works.
        if pattern.contains("(?=")
            || pattern.contains("(?!")
            || pattern.contains("(?<=")
            || pattern.contains("(?<!")
        {
            return Err("lookaround unsupported");
        }
        let bytes = pattern.as_bytes();
        let mut p = RegexParser {
            bytes,
            pos: 0,
            states: Vec::with_capacity(pattern.len().min(64) * 2),
        };
        let frag = p.parse_alt()?;
        if p.pos != bytes.len() {
            return Err("unexpected token");
        }
        let match_id = p.push(NfaState::Match);
        p.patch(&frag.outs, match_id);
        if p.states.len() > MAX_NFA_STATES {
            return Err("regex exceeds state budget");
        }
        Ok(Self {
            states: p.states,
            start: frag.start,
        })
    }

    pub fn is_match(&self, text: &str) -> bool {
        let bytes = text.as_bytes();
        let n = self.states.len();
        let mut cur = Vec::with_capacity(32);
        let mut next = Vec::with_capacity(32);
        let mut seen = vec![0u32; n];
        let mut step_id = 1u32;

        // Unanchored search: seed start state at every index (still strictly O(N*M)).
        for pos in 0..=bytes.len() {
            step_id = step_id.wrapping_add(1).max(1);
            next.clear();
            self.add_state(
                self.start,
                pos == 0,
                pos == bytes.len(),
                &mut seen,
                step_id,
                &mut next,
            );
            for &s in &cur {
                self.add_state(
                    s,
                    pos == 0,
                    pos == bytes.len(),
                    &mut seen,
                    step_id,
                    &mut next,
                );
            }
            cur.clear();
            for &s in &next {
                match &self.states[s] {
                    NfaState::Match => return true,
                    NfaState::Char(c, out)
                        if pos < bytes.len() && bytes[pos].eq_ignore_ascii_case(c) =>
                    {
                        cur.push(*out);
                    }
                    NfaState::Any(out) if pos < bytes.len() => {
                        cur.push(*out);
                    }
                    NfaState::Class(ranges, neg, out) if pos < bytes.len() => {
                        let b = bytes[pos].to_ascii_lowercase();
                        let matched = ranges.iter().any(|&(lo, hi)| b >= lo && b <= hi);
                        if matched != *neg {
                            cur.push(*out);
                        }
                    }
                    _ => {}
                }
            }
        }
        false
    }

    fn add_state(
        &self,
        mut idx: usize,
        at_start: bool,
        at_end: bool,
        seen: &mut [u32],
        step_id: u32,
        out: &mut Vec<usize>,
    ) {
        let mut stack = vec![idx];
        while let Some(s) = stack.pop() {
            idx = s;
            if idx >= self.states.len() || seen[idx] == step_id {
                continue;
            }
            seen[idx] = step_id;
            match self.states[idx] {
                NfaState::Split(a, b) => {
                    stack.push(a);
                    stack.push(b);
                }
                NfaState::StartAnchor(n) => {
                    if at_start {
                        stack.push(n);
                    }
                }
                NfaState::EndAnchor(n) => {
                    if at_end {
                        stack.push(n);
                    }
                }
                _ => out.push(idx),
            }
        }
    }
}

struct Frag {
    start: usize,
    outs: Vec<usize>,
}

struct RegexParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    states: Vec<NfaState>,
}

impl<'a> RegexParser<'a> {
    fn push(&mut self, st: NfaState) -> usize {
        let id = self.states.len();
        self.states.push(st);
        id
    }

    fn patch(&mut self, outs: &[usize], target: usize) {
        for &id in outs {
            match &mut self.states[id] {
                NfaState::Char(_, o)
                | NfaState::Any(o)
                | NfaState::Class(_, _, o)
                | NfaState::StartAnchor(o)
                | NfaState::EndAnchor(o) => *o = target,
                NfaState::Split(_, b) => *b = target,
                NfaState::Match => {}
            }
        }
    }

    fn parse_alt(&mut self) -> Result<Frag, &'static str> {
        let mut left = self.parse_concat()?;
        while self.pos < self.bytes.len() && self.bytes[self.pos] == b'|' {
            self.pos += 1;
            let right = self.parse_concat()?;
            let sp = self.push(NfaState::Split(left.start, right.start));
            let mut outs = left.outs;
            outs.extend(right.outs);
            left = Frag { start: sp, outs };
        }
        Ok(left)
    }

    fn parse_concat(&mut self) -> Result<Frag, &'static str> {
        let mut cur: Option<Frag> = None;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'|' || b == b')' {
                break;
            }
            let atom = self.parse_quantified()?;
            cur = Some(match cur {
                None => atom,
                Some(prev) => {
                    self.patch(&prev.outs, atom.start);
                    Frag {
                        start: prev.start,
                        outs: atom.outs,
                    }
                }
            });
        }
        Ok(cur.unwrap_or_else(|| {
            let s = self.push(NfaState::Split(usize::MAX, usize::MAX));
            self.states[s] = NfaState::StartAnchor(usize::MAX);
            // Empty epsilon placeholder using Split to self? Better: StartAnchor isn't epsilon;
            // represent empty fragment by removing unused state and returning safe sentinel.
            self.states.pop();
            let sp = self.push(NfaState::Split(
                self.states.len() + 1,
                self.states.len() + 1,
            ));
            Frag {
                start: sp,
                outs: vec![sp],
            }
        }))
    }

    fn parse_quantified(&mut self) -> Result<Frag, &'static str> {
        let atom = self.parse_atom()?;
        if self.states.len() > MAX_NFA_STATES {
            return Err("regex exceeds state budget");
        }
        if self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'?' => {
                    self.pos += 1;
                    let sp = self.push(NfaState::Split(atom.start, usize::MAX));
                    let mut outs = atom.outs;
                    outs.push(sp);
                    return Ok(Frag { start: sp, outs });
                }
                b'*' => {
                    self.pos += 1;
                    let sp = self.push(NfaState::Split(atom.start, usize::MAX));
                    self.patch(&atom.outs, sp);
                    return Ok(Frag {
                        start: sp,
                        outs: vec![sp],
                    });
                }
                b'+' => {
                    self.pos += 1;
                    let sp = self.push(NfaState::Split(atom.start, usize::MAX));
                    self.patch(&atom.outs, sp);
                    return Ok(Frag {
                        start: atom.start,
                        outs: vec![sp],
                    });
                }
                b'{' => {
                    return Err("brace quantifier unsupported");
                }
                _ => {}
            }
        }
        Ok(atom)
    }

    fn parse_atom(&mut self) -> Result<Frag, &'static str> {
        if self.pos >= self.bytes.len() {
            return Err("unexpected end");
        }
        let b = self.bytes[self.pos];
        self.pos += 1;
        match b {
            b'^' => {
                let id = self.push(NfaState::StartAnchor(usize::MAX));
                Ok(Frag {
                    start: id,
                    outs: vec![id],
                })
            }
            b'$' => {
                let id = self.push(NfaState::EndAnchor(usize::MAX));
                Ok(Frag {
                    start: id,
                    outs: vec![id],
                })
            }
            b'.' => {
                let id = self.push(NfaState::Any(usize::MAX));
                Ok(Frag {
                    start: id,
                    outs: vec![id],
                })
            }
            b'(' => {
                if self.pos + 1 < self.bytes.len()
                    && self.bytes[self.pos] == b'?'
                    && self.bytes[self.pos + 1] == b':'
                {
                    self.pos += 2;
                } else if self.pos < self.bytes.len() && self.bytes[self.pos] == b'?' {
                    return Err("unsupported group modifier");
                }
                let inner = self.parse_alt()?;
                if self.pos >= self.bytes.len() || self.bytes[self.pos] != b')' {
                    return Err("unclosed group");
                }
                self.pos += 1;
                Ok(inner)
            }
            b'[' => {
                let neg = if self.pos < self.bytes.len() && self.bytes[self.pos] == b'^' {
                    self.pos += 1;
                    true
                } else {
                    false
                };
                let mut ranges = Vec::new();
                while self.pos < self.bytes.len() && self.bytes[self.pos] != b']' {
                    let lo = self.read_class_char()?;
                    if self.pos + 1 < self.bytes.len()
                        && self.bytes[self.pos] == b'-'
                        && self.bytes[self.pos + 1] != b']'
                    {
                        self.pos += 1;
                        let hi = self.read_class_char()?;
                        ranges.push((lo.to_ascii_lowercase(), hi.to_ascii_lowercase()));
                    } else {
                        let c = lo.to_ascii_lowercase();
                        ranges.push((c, c));
                    }
                }
                if self.pos >= self.bytes.len() {
                    return Err("unclosed char class");
                }
                self.pos += 1;
                let id = self.push(NfaState::Class(ranges, neg, usize::MAX));
                Ok(Frag {
                    start: id,
                    outs: vec![id],
                })
            }
            b'\\' => {
                if self.pos >= self.bytes.len() {
                    return Err("dangling escape");
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'1'..=b'9' => Err("backreference unsupported"),
                    b'd' => {
                        let id = self.push(NfaState::Class(vec![(b'0', b'9')], false, usize::MAX));
                        Ok(Frag {
                            start: id,
                            outs: vec![id],
                        })
                    }
                    b'D' => {
                        let id = self.push(NfaState::Class(vec![(b'0', b'9')], true, usize::MAX));
                        Ok(Frag {
                            start: id,
                            outs: vec![id],
                        })
                    }
                    b'w' => {
                        let id = self.push(NfaState::Class(
                            vec![(b'a', b'z'), (b'0', b'9'), (b'_', b'_')],
                            false,
                            usize::MAX,
                        ));
                        Ok(Frag {
                            start: id,
                            outs: vec![id],
                        })
                    }
                    b's' => {
                        let id = self.push(NfaState::Class(
                            vec![(b' ', b' '), (b'\t', b'\t')],
                            false,
                            usize::MAX,
                        ));
                        Ok(Frag {
                            start: id,
                            outs: vec![id],
                        })
                    }
                    other => {
                        let id = self.push(NfaState::Char(other.to_ascii_lowercase(), usize::MAX));
                        Ok(Frag {
                            start: id,
                            outs: vec![id],
                        })
                    }
                }
            }
            b')' | b'|' | b'*' | b'+' | b'?' => Err("unexpected metachar"),
            lit => {
                let id = self.push(NfaState::Char(lit.to_ascii_lowercase(), usize::MAX));
                Ok(Frag {
                    start: id,
                    outs: vec![id],
                })
            }
        }
    }

    fn read_class_char(&mut self) -> Result<u8, &'static str> {
        if self.pos >= self.bytes.len() {
            return Err("unclosed char class");
        }
        let b = self.bytes[self.pos];
        self.pos += 1;
        if b == b'\\' && self.pos < self.bytes.len() {
            let e = self.bytes[self.pos];
            self.pos += 1;
            Ok(e)
        } else {
            Ok(b)
        }
    }
}

/// Compiled pattern rule supporting anchors, wildcards, `$domain`, resource types,
/// `$important`, `$redirect`, and linear-time safe regex.
#[derive(Debug, Clone)]
pub struct PatternRule {
    pub raw: String,
    pub segments: Vec<String>,
    pub anchor_host: bool,
    pub anchor_start: bool,
    pub anchor_end: bool,
    pub sep_end: bool,
    pub has_query: bool,
    pub regex: Option<SafeRegex>,
    pub third_party_only: bool,
    pub first_party_only: bool,
    pub is_exception: bool,
    pub important: bool,
    pub type_include: u16,
    pub type_exclude: u16,
    pub domains_include: Vec<String>,
    pub domains_exclude: Vec<String>,
    pub category: u8,
    pub redirect: RedirectAction,
}

/// Unified pure-Rust Adblock Engine merging rules from all configured ecosystems.
pub struct AdBlockEngine {
    pub enabled: bool,
    pub hide_newsletters: bool,
    pub blocked_count: u64,
    pub last_sync_ts: u64,
    pub last_compile_us: u64,
    /// Exact/suffix blocked domains -> category bitmask (`CAT_AD | CAT_TRACKER | ...`).
    pub blocked_domains: HashMap<String, u8>,
    /// Exact/suffix global exception domains (`@@||example.com^`).
    pub allow_domains: HashSet<String>,
    /// User-controlled permanent allowlist (saved to V2 cache).
    pub site_allowlist_perm: HashSet<String>,
    /// User-controlled temporary session allowlist (never written to disk).
    pub site_allowlist_temp: HashSet<String>,
    /// Document/cosmetic exceptions from filter lists (`@@||site.com^$document/$elemhide/$generichide`).
    pub doc_exceptions: HashSet<String>,
    pub elemhide_exceptions: HashSet<String>,
    pub generichide_exceptions: HashSet<String>,
    /// Compiled pattern rules + inverted single-token index.
    pub pattern_rules: Vec<PatternRule>,
    pattern_index: HashMap<u64, Vec<u32>>,
    pattern_unindexed: Vec<u32>,
    pattern_seen: HashSet<u64>,
    /// Global cosmetic CSS selectors (`##.ad-banner`).
    pub global_cosmetic: HashSet<String>,
    /// Per-domain cosmetic CSS selectors (`site.com##.promo`).
    pub domain_cosmetic: HashMap<String, HashSet<String>>,
    /// Per-domain cosmetic exceptions (`site.com#@#.promo` or `~site.com##.promo`).
    pub domain_cosmetic_exceptions: HashMap<String, HashSet<String>>,
    /// Per-source sync metadata.
    pub sources: BTreeMap<String, SourceStatus>,
    /// User-added custom rules.
    pub custom_rules: Vec<String>,
    /// Transparent counts for unsupported rule syntax.
    pub unsupported: UnsupportedStats,
    /// Volatile counters + decision cache (interior mutability enables concurrent read locks).
    stats: Mutex<VolatileStats>,
    /// Generation counter invalidated on rule/allowlist/toggle edits.
    rules_gen: u64,
    /// True when rules, source toggles, allowlist, or enabled state changed since last cache write.
    pub dirty: bool,
}

impl std::fmt::Debug for AdBlockEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdBlockEngine")
            .field("enabled", &self.enabled)
            .field("blocked_count", &self.blocked_count)
            .field("blocked_domains", &self.blocked_domains.len())
            .field("pattern_rules", &self.pattern_rules.len())
            .field("sources", &self.sources.len())
            .field("unsupported", &self.unsupported.total())
            .finish()
    }
}

impl Clone for AdBlockEngine {
    fn clone(&self) -> Self {
        let stats = self.stats.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Self {
            enabled: self.enabled,
            hide_newsletters: self.hide_newsletters,
            blocked_count: self.blocked_count,
            last_sync_ts: self.last_sync_ts,
            last_compile_us: self.last_compile_us,
            blocked_domains: self.blocked_domains.clone(),
            allow_domains: self.allow_domains.clone(),
            site_allowlist_perm: self.site_allowlist_perm.clone(),
            site_allowlist_temp: self.site_allowlist_temp.clone(),
            doc_exceptions: self.doc_exceptions.clone(),
            elemhide_exceptions: self.elemhide_exceptions.clone(),
            generichide_exceptions: self.generichide_exceptions.clone(),
            pattern_rules: self.pattern_rules.clone(),
            pattern_index: self.pattern_index.clone(),
            pattern_unindexed: self.pattern_unindexed.clone(),
            pattern_seen: self.pattern_seen.clone(),
            global_cosmetic: self.global_cosmetic.clone(),
            domain_cosmetic: self.domain_cosmetic.clone(),
            domain_cosmetic_exceptions: self.domain_cosmetic_exceptions.clone(),
            sources: self.sources.clone(),
            custom_rules: self.custom_rules.clone(),
            unsupported: self.unsupported.clone(),
            stats: Mutex::new(stats),
            rules_gen: self.rules_gen,
            dirty: self.dirty,
        }
    }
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
                    license: src.license.to_string(),
                    default_category: src.default_category,
                    enabled: true,
                    rules_loaded: 0,
                    last_status: "Seed ready (tap Sync All to download live)".to_string(),
                    last_sync_ts: 0,
                    last_ok_ts: 0,
                    last_attempt_ts: 0,
                    sha256: String::new(),
                    bytes: 0,
                },
            );
        }
        let mut engine = Self {
            enabled: true,
            hide_newsletters: true,
            blocked_count: 0,
            last_sync_ts: 0,
            last_compile_us: 0,
            blocked_domains: HashMap::new(),
            allow_domains: HashSet::new(),
            site_allowlist_perm: HashSet::new(),
            site_allowlist_temp: HashSet::new(),
            doc_exceptions: HashSet::new(),
            elemhide_exceptions: HashSet::new(),
            generichide_exceptions: HashSet::new(),
            pattern_rules: Vec::new(),
            pattern_index: HashMap::new(),
            pattern_unindexed: Vec::new(),
            pattern_seen: HashSet::new(),
            global_cosmetic: HashSet::new(),
            domain_cosmetic: HashMap::new(),
            domain_cosmetic_exceptions: HashMap::new(),
            sources,
            custom_rules: Vec::new(),
            unsupported: UnsupportedStats::default(),
            stats: Mutex::new(VolatileStats::default()),
            rules_gen: 1,
            dirty: false,
        };
        let t0 = Instant::now();
        engine.ingest_list_text("builtin-seed", BUILTIN_SEED_RULES);
        engine.last_compile_us = t0.elapsed().as_micros() as u64;
        engine
    }

    pub fn total_rules(&self) -> usize {
        self.blocked_domains.len()
            + self.allow_domains.len()
            + self.pattern_rules.len()
            + self.global_cosmetic.len()
            + self
                .domain_cosmetic
                .values()
                .map(HashSet::len)
                .sum::<usize>()
    }

    pub fn total_blocked_count(&self) -> u64 {
        let live = self
            .stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .blocked_total;
        self.blocked_count.max(live)
    }

    fn bump_gen(&mut self) {
        self.rules_gen = self.rules_gen.wrapping_add(1).max(1);
        self.stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .decision_cache
            .clear();
    }

    /// Protection status label for a site host.
    pub fn site_status(&self, host: &str) -> &'static str {
        let clean = normalize_host(host);
        if is_internal_host(&clean) {
            return "internal";
        }
        if !self.enabled {
            return "global_off";
        }
        if match_domain_suffix_set(&clean, &self.site_allowlist_temp).is_some() {
            return "paused_temp";
        }
        if match_domain_suffix_set(&clean, &self.site_allowlist_perm).is_some() {
            return "allowlisted";
        }
        if match_domain_suffix_set(&clean, &self.doc_exceptions).is_some() {
            return "list_allowlisted";
        }
        "protected"
    }

    /// True if blocking & cosmetic hiding must be bypassed for `host`.
    pub fn is_site_exempt(&self, host: &str) -> bool {
        let clean = normalize_host(host);
        if is_internal_host(&clean) || !self.enabled {
            return true;
        }
        match_domain_suffix_set(&clean, &self.site_allowlist_temp).is_some()
            || match_domain_suffix_set(&clean, &self.site_allowlist_perm).is_some()
            || match_domain_suffix_set(&clean, &self.doc_exceptions).is_some()
    }

    /// Temporarily disable protection for `host` during the current session (never persisted).
    pub fn allow_site_temp(&mut self, host: &str) -> bool {
        let clean = normalize_host(host);
        if clean.is_empty() || is_internal_host(&clean) {
            return false;
        }
        let ok = self.site_allowlist_temp.insert(clean);
        self.bump_gen();
        ok
    }

    /// Permanently allowlist `host` (persisted in V2 cache).
    pub fn allow_site_perm(&mut self, host: &str) -> bool {
        let clean = normalize_host(host);
        if clean.is_empty() || is_internal_host(&clean) {
            return false;
        }
        self.site_allowlist_temp.remove(&clean);
        let ok = self.site_allowlist_perm.insert(clean);
        self.dirty = true;
        self.bump_gen();
        ok
    }

    /// Restore default protection for `host` (clears temporary & permanent allowlist entries).
    pub fn restore_site(&mut self, host: &str) -> bool {
        let clean = normalize_host(host);
        if clean.is_empty() {
            return false;
        }
        let mut removed = self.site_allowlist_temp.remove(&clean);
        if self.site_allowlist_perm.remove(&clean) {
            self.dirty = true;
            removed = true;
        }
        // Also clear matching parent domain entries user explicitly added.
        let root = registrable_domain(&clean).to_string();
        if root != clean {
            removed |= self.site_allowlist_temp.remove(&root);
            if self.site_allowlist_perm.remove(&root) {
                self.dirty = true;
                removed = true;
            }
        }
        self.bump_gen();
        removed
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.dirty = true;
        self.bump_gen();
    }

    pub fn set_hide_newsletters(&mut self, hide: bool) {
        self.hide_newsletters = hide;
        self.dirty = true;
        self.bump_gen();
    }

    /// Wipe volatile per-tab stats (used when closing private tabs so zero history lingers).
    pub fn clear_tab_stats(&self, tab_id: u64) {
        self.stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .per_tab
            .remove(&tab_id);
    }

    /// Parse and merge an ABP, uBlock, AdGuard, hosts, or domains-wild filter list.
    /// Returns the number of unique new rules ingested.
    pub fn ingest_list_text(&mut self, source_id: &str, text: &str) -> usize {
        let t0 = Instant::now();
        let default_cat = source_default_category(source_id);
        let mut added = 0usize;
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty()
                || line.starts_with('!')
                || (line.starts_with('#')
                    && !line.starts_with("##")
                    && !line.starts_with("#@#")
                    && !line.starts_with("#?#"))
                || line.starts_with('[')
            {
                continue;
            }
            if self.parse_rule(line, default_cat) {
                added += 1;
            }
        }
        if added > 0 {
            self.bump_gen();
        }
        self.last_compile_us = self
            .last_compile_us
            .saturating_add(t0.elapsed().as_micros() as u64);
        added
    }

    /// Add a user-supplied rule immediately and record it for persistence.
    pub fn add_custom_rule(&mut self, rule: &str) -> bool {
        let trimmed = rule.trim();
        if trimmed.is_empty() {
            return false;
        }
        let ok = self.parse_rule(trimmed, CAT_AD);
        let mut recorded = false;
        if !self.custom_rules.iter().any(|r| r == trimmed) {
            self.custom_rules.push(trimmed.to_string());
            recorded = true;
        }
        if ok || recorded {
            self.dirty = true;
            self.bump_gen();
        }
        ok
    }

    fn parse_rule(&mut self, line: &str, default_cat: u8) -> bool {
        // Scriptlet / JS injection (`#%#`, `#+js`) — explicitly unsupported, counted honestly.
        if line.contains("#%#") || line.contains("#+js(") {
            self.unsupported.scriptlets += 1;
            return false;
        }
        // CSS injection (`#$#`, `#$?#`) — unsupported, counted honestly.
        if line.contains("#$#") || line.contains("#$?#") {
            self.unsupported.css_inject += 1;
            return false;
        }
        // Procedural cosmetic (`#?#`, `:has-text(`, `:xpath(`, `:matches-css(`) — unsupported.
        if line.contains("#?#")
            || line.contains("#@?#")
            || line.contains(":has-text(")
            || line.contains(":xpath(")
            || line.contains(":matches-css(")
        {
            self.unsupported.procedural_cosmetic += 1;
            return false;
        }

        // Cosmetic exception (`#@#.selector` or `domain.com#@#.selector`)
        if let Some((domains_part, selector)) = line.split_once("#@#") {
            let sel = selector.trim();
            if sel.is_empty() || sel.len() > 200 || sel.contains('{') || sel.contains('}') {
                return false;
            }
            if domains_part.is_empty() {
                return self.global_cosmetic.remove(sel);
            }
            let mut any = false;
            for d in domains_part.split(',') {
                let dom = d.trim().to_ascii_lowercase();
                if !dom.is_empty()
                    && !dom.starts_with('~')
                    && self
                        .domain_cosmetic_exceptions
                        .entry(dom)
                        .or_default()
                        .insert(sel.to_string())
                {
                    any = true;
                }
            }
            return any;
        }

        // Cosmetic hiding rules (`##.selector` or `domain.com,~sub.com##.selector`)
        if let Some((domains_part, selector)) = line.split_once("##") {
            let sel = selector.trim();
            if sel.is_empty() || sel.len() > 200 || sel.contains('{') || sel.contains('}') {
                return false;
            }
            if domains_part.is_empty() {
                return self.global_cosmetic.insert(sel.to_string());
            }
            let mut any = false;
            let mut has_positive = false;
            for d in domains_part.split(',') {
                let raw_d = d.trim().to_ascii_lowercase();
                if raw_d.is_empty() {
                    continue;
                }
                if let Some(neg) = raw_d.strip_prefix('~') {
                    if !neg.is_empty() {
                        any |= self
                            .domain_cosmetic_exceptions
                            .entry(neg.to_string())
                            .or_default()
                            .insert(sel.to_string());
                    }
                } else {
                    has_positive = true;
                    any |= self
                        .domain_cosmetic
                        .entry(raw_d)
                        .or_default()
                        .insert(sel.to_string());
                }
            }
            if !has_positive {
                any |= self.global_cosmetic.insert(sel.to_string());
            }
            return any;
        }

        // `/etc/hosts` format: `0.0.0.0 ads.example.com` or `127.0.0.1 tracker.net`
        if line.starts_with("0.0.0.0") || line.starts_with("127.0.0.1") || line.starts_with("::1") {
            let mut parts = line.split('#').next().unwrap_or("").split_whitespace();
            let _ip = parts.next();
            if let Some(domain) = parts.next() {
                let clean = domain.trim().trim_end_matches('.').to_ascii_lowercase();
                if is_valid_domain(&clean) && !is_internal_host(&clean) {
                    let cat = refine_category(default_cat, &clean);
                    return self.insert_blocked_domain(clean, cat);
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
            if is_valid_domain(&clean) && !is_internal_host(&clean) {
                let cat = refine_category(default_cat, &clean);
                return self.insert_blocked_domain(clean, cat);
            }
        }

        // ABP / uBlock / AdGuard network rules
        let (is_exception, body) = if let Some(rest) = line.strip_prefix("@@") {
            (true, rest)
        } else {
            (false, line)
        };

        let (pattern_part, opts_part) = split_rule_options(body);

        let mut third_party_only = false;
        let mut first_party_only = false;
        let mut important = false;
        let mut type_include: u16 = 0;
        let mut type_exclude: u16 = 0;
        let mut domains_include = Vec::new();
        let mut domains_exclude = Vec::new();
        let mut redirect = RedirectAction::Empty;
        let mut doc_exc = false;
        let mut elemhide_exc = false;
        let mut generichide_exc = false;

        if let Some(opts) = opts_part {
            for raw_opt in opts.split(',') {
                let o = raw_opt.trim().to_ascii_lowercase();
                if o.is_empty() {
                    continue;
                }
                match o.as_str() {
                    "third-party" | "3p" => third_party_only = true,
                    "~third-party" | "~3p" | "first-party" | "1p" => first_party_only = true,
                    "important" => important = true,
                    "all" => {}
                    "document" if is_exception => doc_exc = true,
                    "elemhide" if is_exception => elemhide_exc = true,
                    "generichide" if is_exception => generichide_exc = true,
                    "specifichide" if is_exception => elemhide_exc = true,
                    "badfilter" => return false,
                    other if other.starts_with("domain=") || other.starts_with("from=") => {
                        let val = other.split_once('=').map(|(_, v)| v).unwrap_or("");
                        for d in val.split('|') {
                            let dd = d.trim();
                            if dd.is_empty() {
                                continue;
                            }
                            if let Some(neg) = dd.strip_prefix('~') {
                                if !neg.is_empty() {
                                    domains_exclude.push(neg.to_string());
                                }
                            } else {
                                domains_include.push(dd.to_string());
                            }
                        }
                    }
                    other
                        if other.starts_with("redirect=")
                            || other.starts_with("redirect-rule=") =>
                    {
                        let val = other.split_once('=').map(|(_, v)| v).unwrap_or("");
                        match RedirectAction::from_name(val) {
                            Some(act) => redirect = act,
                            None => {
                                self.unsupported.unsupported_redirects += 1;
                                return false;
                            }
                        }
                    }
                    other if other.starts_with('~') => {
                        if let Some(bit) = ResourceType::from_option_name(&other[1..]) {
                            type_exclude |= bit;
                        } else {
                            self.unsupported.unknown_options += 1;
                            return false;
                        }
                    }
                    other => {
                        if let Some(bit) = ResourceType::from_option_name(other) {
                            type_include |= bit;
                        } else {
                            // Explicitly reject unsupported options (to=, csp=, permissions=, removeparam=, etc.).
                            self.unsupported.unknown_options += 1;
                            return false;
                        }
                    }
                }
            }
        }

        // Document / cosmetic exception domain shortcuts (`@@||example.com^$document`).
        if is_exception
            && (doc_exc || elemhide_exc || generichide_exc)
            && domains_include.is_empty()
            && domains_exclude.is_empty()
            && let Some(after_anchor) = pattern_part.strip_prefix("||")
        {
            let dom_raw = after_anchor.trim_end_matches('^').trim_end_matches('/');
            if is_valid_domain(dom_raw) {
                let dom = dom_raw.to_ascii_lowercase();
                let mut any = false;
                if doc_exc {
                    any |= self.doc_exceptions.insert(dom.clone());
                }
                if elemhide_exc {
                    any |= self.elemhide_exceptions.insert(dom.clone());
                }
                if generichide_exc {
                    any |= self.generichide_exceptions.insert(dom);
                }
                return any;
            }
        }

        let has_extra_scope = third_party_only
            || first_party_only
            || important
            || type_include != 0
            || type_exclude != 0
            || !domains_include.is_empty()
            || !domains_exclude.is_empty()
            || redirect != RedirectAction::Empty;

        // Fast-path exact domain anchor (`||example.com^` with no scoping modifiers).
        if !has_extra_scope
            && !doc_exc
            && !elemhide_exc
            && !generichide_exc
            && let Some(after_anchor) = pattern_part.strip_prefix("||")
        {
            let dom_raw = after_anchor.trim_end_matches('^').trim_end_matches('/');
            if !dom_raw.contains(['/', '*', '?', '^'])
                && is_valid_domain(dom_raw)
                && !is_internal_host(dom_raw)
            {
                let dom = dom_raw.to_ascii_lowercase();
                return if is_exception {
                    self.allow_domains.insert(dom)
                } else {
                    let cat = refine_category(default_cat, &dom);
                    self.insert_blocked_domain(dom, cat)
                };
            }
        }

        // Plain domain-only line (`ads.example.com`)
        if !is_exception
            && opts_part.is_none()
            && !pattern_part.contains(['/', '*', '?', '^', '|'])
            && is_valid_domain(pattern_part)
            && !is_internal_host(pattern_part)
        {
            let dom = pattern_part.to_ascii_lowercase();
            let cat = refine_category(default_cat, &dom);
            return self.insert_blocked_domain(dom, cat);
        }

        if self.pattern_rules.len() >= MAX_PATTERN_RULES {
            return false;
        }
        let rule_hash = fnv1a_64(line.as_bytes());
        if self.pattern_seen.contains(&rule_hash) {
            return false;
        }

        // Regex rule (`/pattern/`).
        let is_regex = pattern_part.len() >= 3
            && pattern_part.starts_with('/')
            && pattern_part.ends_with('/')
            && !pattern_part.starts_with("//");
        let (segments, anchor_host, anchor_start, anchor_end, sep_end, has_query, regex) =
            if is_regex {
                let inner = &pattern_part[1..pattern_part.len() - 1];
                match SafeRegex::compile(inner) {
                    Ok(re) => (Vec::new(), false, false, false, false, true, Some(re)),
                    Err(_) => {
                        self.unsupported.unsafe_regex += 1;
                        return false;
                    }
                }
            } else {
                let (anchor_host, mut body_pat) = match pattern_part.strip_prefix("||") {
                    Some(r) => (true, r),
                    None => (false, pattern_part),
                };
                let anchor_start = !anchor_host && body_pat.starts_with('|');
                if anchor_start {
                    body_pat = &body_pat[1..];
                }
                let anchor_end = body_pat.ends_with('|');
                if anchor_end {
                    body_pat = &body_pat[..body_pat.len() - 1];
                }
                let sep_end = body_pat.ends_with('^');
                if sep_end {
                    body_pat = &body_pat[..body_pat.len() - 1];
                }
                let lower_pat = body_pat.to_ascii_lowercase();
                let has_query = lower_pat.contains('?');
                let segments: Vec<String> = lower_pat
                    .split('*')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                if segments.is_empty() {
                    return false;
                }
                // Guard against ultra-short untyped substring patterns overblocking search queries.
                let total_len: usize = segments.iter().map(String::len).sum();
                let is_scoped = anchor_host
                    || third_party_only
                    || first_party_only
                    || type_include != 0
                    || !domains_include.is_empty();
                if total_len < 4 && !is_scoped {
                    return false;
                }
                if total_len < 6 && !is_scoped && !lower_pat.starts_with('/') {
                    return false;
                }
                (
                    segments,
                    anchor_host,
                    anchor_start,
                    anchor_end,
                    sep_end,
                    has_query,
                    None,
                )
            };

        let cat = refine_category(default_cat, &pattern_part.to_ascii_lowercase());
        let idx = self.pattern_rules.len() as u32;
        let index_key = if regex.is_some() {
            None
        } else {
            best_index_token(&segments)
        };
        if let Some(tok_hash) = index_key {
            self.pattern_index.entry(tok_hash).or_default().push(idx);
        } else {
            self.pattern_unindexed.push(idx);
        }
        self.pattern_seen.insert(rule_hash);
        self.pattern_rules.push(PatternRule {
            raw: line.to_string(),
            segments,
            anchor_host,
            anchor_start,
            anchor_end,
            sep_end,
            has_query,
            regex,
            third_party_only,
            first_party_only,
            is_exception,
            important,
            type_include,
            type_exclude,
            domains_include,
            domains_exclude,
            category: cat,
            redirect,
        });
        true
    }

    fn insert_blocked_domain(&mut self, domain: String, cat: u8) -> bool {
        if let Some(existing) = self.blocked_domains.get_mut(&domain) {
            let merged = *existing | cat;
            let changed = merged != *existing;
            *existing = merged;
            changed
        } else {
            self.blocked_domains.insert(domain, cat);
            true
        }
    }

    /// Evaluate a **main-frame** navigation URL using only exact/subdomain domain rules
    /// so untyped path/query substring patterns never trap the user on a previous page.
    pub fn check_main_frame_url(&mut self, url: &str) -> BlockDecision {
        self.check_main_frame_for_tab(url, 0, false)
    }

    pub fn check_main_frame_for_tab(
        &mut self,
        url: &str,
        tab_id: u64,
        is_private: bool,
    ) -> BlockDecision {
        let dec = self.check_main_frame_readonly(url, tab_id, is_private);
        if dec.blocked {
            self.blocked_count = self.total_blocked_count();
        }
        dec
    }

    pub fn check_main_frame_readonly(
        &self,
        url: &str,
        tab_id: u64,
        is_private: bool,
    ) -> BlockDecision {
        if !self.enabled {
            return BlockDecision::allow(None, false);
        }
        let host_lower = extract_host_lower(url);
        if is_internal_host(&host_lower) {
            return BlockDecision::allow(None, true);
        }
        if self.is_site_exempt(&host_lower) {
            return BlockDecision::allow(Some(format!("@@||{host_lower}^$user")), true);
        }
        if let Some(rule) = match_domain_suffix_set(&host_lower, &self.allow_domains) {
            return BlockDecision::allow(Some(format!("@@||{rule}^")), true);
        }
        if let Some((dom, cat)) = match_domain_suffix_map(&host_lower, &self.blocked_domains) {
            self.record_hit(&host_lower, &host_lower, cat, tab_id, is_private);
            return BlockDecision::block(format!("||{dom}^"), cat, RedirectAction::Empty);
        }
        BlockDecision::allow(None, false)
    }

    /// Legacy compatibility entry point (uses `ResourceType::Other`, zero-tab stats).
    pub fn check_url(&mut self, url: &str, page_host: Option<&str>) -> BlockDecision {
        let dec = self.check_request_readonly(url, page_host, ResourceType::Other, 0, false);
        if dec.blocked {
            self.blocked_count = self.total_blocked_count();
        }
        dec
    }

    /// Resource-type-aware check with mutable `blocked_count` sync.
    pub fn check_request(
        &mut self,
        url: &str,
        page_host: Option<&str>,
        res_type: ResourceType,
        tab_id: u64,
        is_private: bool,
    ) -> BlockDecision {
        let dec = self.check_request_readonly(url, page_host, res_type, tab_id, is_private);
        if dec.blocked {
            self.blocked_count = self.total_blocked_count();
        }
        dec
    }

    /// Thread-safe read-only request evaluation (takes `&self`, safe under `RwLock::read` across IO threads).
    pub fn check_request_readonly(
        &self,
        url: &str,
        page_host: Option<&str>,
        res_type: ResourceType,
        tab_id: u64,
        is_private: bool,
    ) -> BlockDecision {
        if !self.enabled {
            return BlockDecision::allow(None, false);
        }
        let host_lower = extract_host_lower(url);
        let page_lower = page_host.map(normalize_host).unwrap_or_default();

        // Never block Cairn internal hosts/services or loopback dev servers.
        if is_internal_host(&host_lower)
            || (!page_lower.is_empty() && is_internal_host(&page_lower))
        {
            return BlockDecision::allow(None, true);
        }
        // Protect core YouTube video stream host from accidental media breaks.
        if host_lower == "googlevideo.com" || host_lower.ends_with(".googlevideo.com") {
            return BlockDecision::allow(None, true);
        }
        // Respect per-site allowlists & filter-list `$document` exceptions.
        if !page_lower.is_empty() && self.is_site_exempt(&page_lower) {
            return BlockDecision::allow(Some(format!("@@||{page_lower}^$document")), true);
        }

        let cache_key = decision_cache_key(url, &page_lower, res_type);
        {
            let st = self.stats.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(&(g, blocked, cat, redir)) = st.decision_cache.get(&cache_key)
                && g == self.rules_gen
            {
                drop(st);
                if blocked {
                    self.record_hit(&page_lower, &host_lower, cat, tab_id, is_private);
                    return BlockDecision::block(
                        "cached".to_string(),
                        cat,
                        RedirectAction::from_code(redir),
                    );
                }
                return BlockDecision::allow(None, false);
            }
        }

        let url_lower = url.to_ascii_lowercase();
        let path_only_lower = url_lower
            .split('#')
            .next()
            .unwrap_or(&url_lower)
            .split('?')
            .next()
            .unwrap_or(&url_lower);
        let is_third_party = is_third_party_host(&host_lower, &page_lower);
        let type_mask = res_type.mask();

        let candidates = self.collect_candidate_indices(&url_lower);

        // 1. `$important` block rules override normal filter-list `@@` exceptions.
        for &idx in &candidates {
            let p = &self.pattern_rules[idx as usize];
            if !p.is_exception
                && p.important
                && pattern_matches_ctx(
                    p,
                    &url_lower,
                    path_only_lower,
                    &host_lower,
                    &page_lower,
                    is_third_party,
                    type_mask,
                )
            {
                self.cache_and_record(
                    cache_key,
                    true,
                    p.category,
                    p.redirect,
                    &page_lower,
                    &host_lower,
                    tab_id,
                    is_private,
                );
                return BlockDecision::block(p.raw.clone(), p.category, p.redirect);
            }
        }

        // 2. Domain exceptions (`@@||domain^`).
        if let Some(rule) = match_domain_suffix_set(&host_lower, &self.allow_domains) {
            self.cache_decision(cache_key, false, 0, RedirectAction::Empty);
            return BlockDecision::allow(Some(format!("@@||{rule}^")), true);
        }

        // 3. Pattern exceptions (`@@...`).
        for &idx in &candidates {
            let p = &self.pattern_rules[idx as usize];
            if p.is_exception
                && pattern_matches_ctx(
                    p,
                    &url_lower,
                    path_only_lower,
                    &host_lower,
                    &page_lower,
                    is_third_party,
                    type_mask,
                )
            {
                self.cache_decision(cache_key, false, 0, RedirectAction::Empty);
                return BlockDecision::allow(Some(p.raw.clone()), true);
            }
        }

        // 4. Exact/subdomain blocked domains (`O(labels)` lookup).
        if let Some((dom, cat)) = match_domain_suffix_map(&host_lower, &self.blocked_domains) {
            self.cache_and_record(
                cache_key,
                true,
                cat,
                RedirectAction::Empty,
                &page_lower,
                &host_lower,
                tab_id,
                is_private,
            );
            return BlockDecision::block(format!("||{dom}^"), cat, RedirectAction::Empty);
        }

        // 5. Token-indexed pattern block rules.
        for &idx in &candidates {
            let p = &self.pattern_rules[idx as usize];
            if !p.is_exception
                && !p.important
                && pattern_matches_ctx(
                    p,
                    &url_lower,
                    path_only_lower,
                    &host_lower,
                    &page_lower,
                    is_third_party,
                    type_mask,
                )
            {
                self.cache_and_record(
                    cache_key,
                    true,
                    p.category,
                    p.redirect,
                    &page_lower,
                    &host_lower,
                    tab_id,
                    is_private,
                );
                return BlockDecision::block(p.raw.clone(), p.category, p.redirect);
            }
        }

        self.cache_decision(cache_key, false, 0, RedirectAction::Empty);
        BlockDecision::allow(None, false)
    }

    fn collect_candidate_indices(&self, url_lower: &str) -> Vec<u32> {
        let mut out = self.pattern_unindexed.clone();
        let bytes = url_lower.as_bytes();
        let mut i = 0;
        let mut seen_tokens: Vec<u64> = Vec::with_capacity(16);
        while i < bytes.len() {
            while i < bytes.len() && !is_token_byte(bytes[i]) {
                i += 1;
            }
            let start = i;
            while i < bytes.len() && is_token_byte(bytes[i]) {
                i += 1;
            }
            if i - start >= 4 {
                let h = fnv1a_64(&bytes[start..i]);
                if !seen_tokens.contains(&h) {
                    seen_tokens.push(h);
                    if let Some(bucket) = self.pattern_index.get(&h) {
                        out.extend_from_slice(bucket);
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    fn cache_decision(&self, key: u64, blocked: bool, cat: u8, redirect: RedirectAction) {
        let mut st = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        st.clear_cache_if_stale(self.rules_gen);
        st.decision_cache
            .insert(key, (self.rules_gen, blocked, cat, redirect.code()));
    }

    #[allow(clippy::too_many_arguments)]
    fn cache_and_record(
        &self,
        key: u64,
        blocked: bool,
        cat: u8,
        redirect: RedirectAction,
        page_host: &str,
        req_host: &str,
        tab_id: u64,
        is_private: bool,
    ) {
        self.cache_decision(key, blocked, cat, redirect);
        self.record_hit(page_host, req_host, cat, tab_id, is_private);
    }

    fn record_hit(
        &self,
        page_host: &str,
        req_host: &str,
        category: u8,
        tab_id: u64,
        is_private: bool,
    ) {
        let mut st = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        st.blocked_total = st.blocked_total.saturating_add(1);
        if (category & CAT_MINER) != 0 {
            st.miners_total = st.miners_total.saturating_add(1);
        } else if (category & CAT_MALWARE) != 0 {
            st.malware_total = st.malware_total.saturating_add(1);
        } else if (category & CAT_TRACKER) != 0 {
            st.trackers_total = st.trackers_total.saturating_add(1);
        } else {
            st.ads_total = st.ads_total.saturating_add(1);
        }
        if tab_id > 0 {
            st.per_tab.entry(tab_id).or_default().record(category);
        }
        // Private browsing: never persist or expose visited/blocked hostnames globally.
        if !is_private {
            if !page_host.is_empty() && st.per_site.len() < 300 {
                st.per_site
                    .entry(registrable_domain(page_host).to_string())
                    .or_default()
                    .record(category);
            } else if let Some(entry) = st.per_site.get_mut(registrable_domain(page_host)) {
                entry.record(category);
            }
            if !req_host.is_empty()
                && (st.recent_blocked_hosts.contains_key(req_host)
                    || st.recent_blocked_hosts.len() < MAX_RECENT_HOSTS)
            {
                *st.recent_blocked_hosts
                    .entry(req_host.to_string())
                    .or_insert(0) += 1;
            }
        }
    }

    /// Export compact JSON arrays of blocked, miner, and allowed domains for document-start JS hooks.
    pub fn compact_domains_json(&self, max_blocked: usize) -> (String, String) {
        let mut blocked: Vec<&String> = self.blocked_domains.keys().collect();
        blocked.sort_unstable();
        blocked.truncate(max_blocked);
        let b_json = Json::Array(
            blocked
                .into_iter()
                .map(|s| Json::String(s.clone()))
                .collect(),
        )
        .to_json_string();

        let mut allowed: Vec<&String> = self
            .allow_domains
            .iter()
            .chain(self.site_allowlist_perm.iter())
            .chain(self.site_allowlist_temp.iter())
            .collect();
        allowed.sort_unstable();
        allowed.dedup();
        allowed.truncate(2_000);
        let a_json = Json::Array(
            allowed
                .into_iter()
                .map(|s| Json::String(s.clone()))
                .collect(),
        )
        .to_json_string();
        (b_json, a_json)
    }

    /// Generate cosmetic CSS hiding stylesheet string for a given page hostname,
    /// honoring `$elemhide`, `$generichide`, per-site allowlists, and `#@#` exceptions.
    pub fn cosmetic_css_for_host(&self, host: &str) -> String {
        let h = normalize_host(host);
        if self.is_site_exempt(&h)
            || match_domain_suffix_set(&h, &self.elemhide_exceptions).is_some()
        {
            return String::new();
        }
        let skip_generic = match_domain_suffix_set(&h, &self.generichide_exceptions).is_some();

        let mut excluded: HashSet<&str> = HashSet::new();
        let mut cur = h.as_str();
        while !cur.is_empty() {
            if let Some(ex_set) = self.domain_cosmetic_exceptions.get(cur) {
                for s in ex_set {
                    excluded.insert(s.as_str());
                }
            }
            match cur.split_once('.') {
                Some((_, rest)) => cur = rest,
                None => break,
            }
        }

        let mut standard: Vec<&str> = Vec::new();
        let mut modern_has: Vec<&str> = Vec::new();
        if !skip_generic {
            for s in self.global_cosmetic.iter().take(1_200) {
                if excluded.contains(s.as_str()) {
                    continue;
                }
                if s.contains(":has(") {
                    modern_has.push(s.as_str());
                } else {
                    standard.push(s.as_str());
                }
            }
        }

        let mut cur = h.as_str();
        while !cur.is_empty() {
            if let Some(set) = self.domain_cosmetic.get(cur) {
                for s in set.iter().take(300) {
                    if excluded.contains(s.as_str()) {
                        continue;
                    }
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
                "{} {{ display: none !important; visibility: hidden !important; height: 0 !important; min-height: 0 !important; overflow: hidden !important; }}",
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

    /// True when the engine is still running on seed-only rules or cached lists are older than 24h.
    #[allow(dead_code)]
    pub fn needs_auto_sync(&self) -> bool {
        if !self.enabled {
            return false;
        }
        let now = unix_now();
        self.last_sync_ts == 0
            || self.total_rules() < 500
            || now.saturating_sub(self.last_sync_ts) > 86_400
    }

    /// Snapshot metadata of all currently enabled filter lists so downloads run lock-free.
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
            user_agent:
                "CairnBrowser/0.21.0 (+https://github.com/kunalbuddhewar0235-sudo/cairn-browser)"
                    .to_string(),
            timeout: Duration::from_secs(20),
            max_body_bytes: 32 * 1024 * 1024,
            max_redirects: 4,
            enable_openssl_tls: true,
            block_private_ips: true,
            ..HttpConfig::default()
        };

        type SyncResults = Vec<(String, Result<String, String>)>;
        let results: Arc<Mutex<SyncResults>> = Arc::new(Mutex::new(Vec::new()));
        let queue: Arc<Mutex<Vec<FilterSource>>> = Arc::new(Mutex::new(targets));
        let mut handles = Vec::new();
        for _ in 0..6 {
            let q = Arc::clone(&queue);
            let res = Arc::clone(&results);
            let cfg = http_cfg.clone();
            handles.push(thread::spawn(move || {
                loop {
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
                }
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

    /// Validate integrity (reject captive portals, binary garbage, empty/corrupt bodies),
    /// skip re-parsing lists whose SHA-256 hash matches the cached version, and retain
    /// previous working rules & timestamps when any download fails.
    pub fn apply_fetched_lists(
        &mut self,
        drained: Vec<(String, Result<String, String>)>,
    ) -> SyncSummary {
        let t0 = Instant::now();
        let now = unix_now();
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        let mut unchanged_skipped = 0usize;

        for (id, outcome) in drained {
            match outcome {
                Ok(text) => {
                    if let Err(reason) = validate_filter_list(&text) {
                        if let Some(st) = self.sources.get_mut(&id) {
                            st.last_attempt_ts = now;
                            st.last_status = format!("Rejected corrupt list: {reason}");
                        }
                        failed += 1;
                        continue;
                    }
                    let hash = sha256_hex(text.as_bytes());
                    let already_loaded = self
                        .sources
                        .get(&id)
                        .is_some_and(|st| st.sha256 == hash && st.rules_loaded > 0);
                    if already_loaded {
                        if let Some(st) = self.sources.get_mut(&id) {
                            st.last_attempt_ts = now;
                            st.last_ok_ts = now;
                            st.last_sync_ts = now;
                            st.last_status = "OK (unchanged, SHA-256 verified)".to_string();
                        }
                        unchanged_skipped += 1;
                        succeeded += 1;
                        continue;
                    }
                    let new_unique = self.ingest_list_text(&id, &text);
                    if let Some(st) = self.sources.get_mut(&id) {
                        st.rules_loaded = new_unique;
                        st.bytes = text.len();
                        st.sha256 = hash;
                        st.last_attempt_ts = now;
                        st.last_ok_ts = now;
                        st.last_sync_ts = now;
                        st.last_status = format!("OK (+{new_unique} unique)");
                    }
                    succeeded += 1;
                }
                Err(e) => {
                    if let Some(st) = self.sources.get_mut(&id) {
                        st.last_attempt_ts = now;
                        // Preserve last_ok_ts, sha256, and rules_loaded from the working cache!
                        st.last_status = if st.last_ok_ts > 0 {
                            format!("Error (kept cache): {e}")
                        } else {
                            format!("Error: {e}")
                        };
                    }
                    failed += 1;
                }
            }
        }
        if succeeded > 0 {
            self.last_sync_ts = now;
            self.dirty = true;
            self.bump_gen();
        } else if failed > 0 {
            self.dirty = true;
        }
        self.last_compile_us = t0.elapsed().as_micros() as u64;

        SyncSummary {
            sources_attempted: succeeded + failed,
            sources_succeeded: succeeded,
            sources_failed: failed,
            sources_unchanged: unchanged_skipped,
            total_blocked_domains: self.blocked_domains.len(),
            total_allow_domains: self.allow_domains.len(),
            total_pattern_rules: self.pattern_rules.len(),
            total_cosmetic_rules: self.global_cosmetic.len()
                + self
                    .domain_cosmetic
                    .values()
                    .map(HashSet::len)
                    .sum::<usize>(),
        }
    }

    /// Download, validate, parse, merge, and deduplicate ALL enabled open-source lists concurrently.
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
        let reserve = self.allow_domains.len().min(2000) + self.site_allowlist_perm.len() + 1;

        let mut doms: Vec<&String> = self.blocked_domains.keys().collect();
        doms.sort_unstable();
        for dom in doms {
            if rules.len() >= limit.saturating_sub(reserve) {
                break;
            }
            let escaped = dom.replace('.', "\\.");
            let mut trig = Json::object();
            trig.insert(
                "url-filter",
                Json::String(format!("^https?://([^/]+\\.)?{escaped}([:/]|$)")),
            );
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
                .filter(|s| !s.contains(":has("))
                .take(400)
                .map(String::as_str)
                .collect();
            sels.sort_unstable();
            if !sels.is_empty() {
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
        }

        // Exception rules appended last (WebKit applies ignore-previous-rules in order).
        let mut allows: Vec<&String> = self
            .allow_domains
            .iter()
            .chain(self.site_allowlist_perm.iter())
            .chain(self.site_allowlist_temp.iter())
            .collect();
        allows.sort_unstable();
        allows.dedup();
        for dom in allows {
            if rules.len() >= limit {
                break;
            }
            let escaped = dom.replace('.', "\\.");
            let mut trig = Json::object();
            trig.insert(
                "url-filter",
                Json::String(format!("^https?://([^/]+\\.)?{escaped}([:/]|$)")),
            );
            let mut act = Json::object();
            act.insert("type", Json::String("ignore-previous-rules".to_string()));
            let mut entry = Json::object();
            entry.insert("trigger", trig);
            entry.insert("action", act);
            rules.push(entry);
        }

        Json::Array(rules).to_json_string()
    }

    /// Serialize deduplicated adblock rules, categories, allowlists, SHA-256 hashes, and metadata (V2).
    pub fn serialize_cache(&self) -> String {
        let total_blocked = self.total_blocked_count();
        let mut lines = Vec::with_capacity(
            self.blocked_domains.len() + self.allow_domains.len() + self.pattern_rules.len() + 96,
        );
        lines.push(format!(
            "#CAIRN_ADBLOCK_CACHE_V2 ts={} blocked={} enabled={} newsletters={}",
            self.last_sync_ts,
            total_blocked,
            u8::from(self.enabled),
            u8::from(self.hide_newsletters)
        ));
        for d in &self.site_allowlist_perm {
            lines.push(format!("#ALLOW_PERM:{d}"));
        }
        for d in &self.allow_domains {
            lines.push(format!("@@||{d}^"));
        }
        for d in &self.doc_exceptions {
            lines.push(format!("@@||{d}^$document"));
        }
        for d in &self.elemhide_exceptions {
            lines.push(format!("@@||{d}^$elemhide"));
        }
        for d in &self.generichide_exceptions {
            lines.push(format!("@@||{d}^$generichide"));
        }
        for (d, &cat) in &self.blocked_domains {
            if cat == CAT_AD {
                lines.push(format!("||{d}^"));
            } else {
                lines.push(format!("#DOM:{cat}:{d}"));
            }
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
        for (dom, set) in &self.domain_cosmetic_exceptions {
            for s in set {
                lines.push(format!("{dom}#@#{s}"));
            }
        }
        for r in &self.custom_rules {
            lines.push(format!("#CUSTOM:{r}"));
        }
        for st in self.sources.values() {
            lines.push(format!(
                "#SRC2:{}|{}|{}|{}|{}|{}|{}|{}",
                st.id,
                u8::from(st.enabled),
                st.rules_loaded,
                st.last_ok_ts,
                st.last_attempt_ts,
                st.sha256,
                st.bytes,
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
        fs::write(&tmp, payload).map_err(|e| format!("failed to write adblock cache: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("failed to commit adblock cache: {e}"))?;
        Ok(())
    }

    /// Persist deduplicated domains, categories, exceptions, cosmetics, allowlists, and metadata.
    pub fn save_cache(&self, path: &Path) -> Result<(), String> {
        Self::write_cache_atomic(path, &self.serialize_cache())
    }

    /// Load cached V2 (or legacy V1) rules on top of built-in defaults.
    pub fn load_cache(&mut self, path: &Path) -> Result<(), String> {
        if !path.exists() {
            return Ok(());
        }
        let t0 = Instant::now();
        let content =
            fs::read_to_string(path).map_err(|e| format!("failed to read adblock cache: {e}"))?;
        for line in content.lines() {
            if let Some(meta) = line
                .strip_prefix("#CAIRN_ADBLOCK_CACHE_V2 ")
                .or_else(|| line.strip_prefix("#CAIRN_ADBLOCK_CACHE_V1 "))
            {
                for kv in meta.split_whitespace() {
                    if let Some(v) = kv.strip_prefix("ts=") {
                        self.last_sync_ts = v.parse().unwrap_or(0);
                    } else if let Some(v) = kv.strip_prefix("blocked=") {
                        let parsed = v.parse().unwrap_or(0);
                        self.blocked_count = parsed;
                        self.stats
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .blocked_total = parsed;
                    } else if let Some(v) = kv.strip_prefix("enabled=") {
                        self.enabled = v != "0";
                    } else if let Some(v) = kv.strip_prefix("newsletters=") {
                        self.hide_newsletters = v != "0";
                    }
                }
            } else if let Some(dom) = line.strip_prefix("#ALLOW_PERM:") {
                let clean = normalize_host(dom);
                if is_valid_domain(&clean) && !is_internal_host(&clean) {
                    self.site_allowlist_perm.insert(clean);
                }
            } else if let Some(dom_entry) = line.strip_prefix("#DOM:") {
                if let Some((cat_s, dom)) = dom_entry.split_once(':')
                    && let Ok(cat) = cat_s.parse::<u8>()
                {
                    let clean = normalize_host(dom);
                    if is_valid_domain(&clean) && !is_internal_host(&clean) {
                        self.insert_blocked_domain(clean, if cat == 0 { CAT_AD } else { cat });
                    }
                }
            } else if let Some(custom) = line.strip_prefix("#CUSTOM:") {
                if !self.custom_rules.iter().any(|r| r == custom) {
                    self.custom_rules.push(custom.to_string());
                }
                self.parse_rule(custom, CAT_AD);
            } else if let Some(src_line) = line.strip_prefix("#SRC2:") {
                let parts: Vec<&str> = src_line.splitn(8, '|').collect();
                if parts.len() == 8
                    && let Some(st) = self.sources.get_mut(parts[0])
                {
                    st.enabled = parts[1] == "1";
                    st.rules_loaded = parts[2].parse().unwrap_or(0);
                    st.last_ok_ts = parts[3].parse().unwrap_or(0);
                    st.last_sync_ts = st.last_ok_ts;
                    st.last_attempt_ts = parts[4].parse().unwrap_or(0);
                    st.sha256 = parts[5].to_string();
                    st.bytes = parts[6].parse().unwrap_or(0);
                    st.last_status = parts[7].to_string();
                }
            } else if let Some(src_line) = line.strip_prefix("#SRC:") {
                let parts: Vec<&str> = src_line.splitn(5, '|').collect();
                if parts.len() == 5
                    && let Some(st) = self.sources.get_mut(parts[0])
                {
                    st.enabled = parts[1] == "1";
                    st.rules_loaded = parts[2].parse().unwrap_or(0);
                    st.last_sync_ts = parts[3].parse().unwrap_or(0);
                    st.last_ok_ts = st.last_sync_ts;
                    st.last_attempt_ts = st.last_sync_ts;
                    st.last_status = parts[4].to_string();
                }
            } else if !line.is_empty() && !line.starts_with('#') {
                self.parse_rule(line, CAT_AD);
            }
        }
        self.bump_gen();
        self.last_compile_us = t0.elapsed().as_micros() as u64;
        self.dirty = false;
        Ok(())
    }

    pub fn stats_json(&self) -> Json {
        self.stats_json_for_site(None, 0)
    }

    /// Rich shield JSON including current-site counters, protection status, allowlist state,
    /// active/total lists, unsupported rule transparency, and top blocked domains.
    pub fn stats_json_for_site(&self, page_host: Option<&str>, tab_id: u64) -> Json {
        let mut o = Json::object();
        let st = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        let total_blocked = self.blocked_count.max(st.blocked_total);
        o.insert("enabled", Json::Bool(self.enabled));
        o.insert("hide_newsletters", Json::Bool(self.hide_newsletters));
        o.insert("blocked_count", Json::Number(total_blocked as f64));
        o.insert("ads_blocked_total", Json::Number(st.ads_total as f64));
        o.insert(
            "trackers_blocked_total",
            Json::Number(st.trackers_total as f64),
        );
        o.insert("miners_blocked_total", Json::Number(st.miners_total as f64));
        o.insert(
            "malware_blocked_total",
            Json::Number(st.malware_total as f64),
        );
        o.insert("total_rules", Json::Number(self.total_rules() as f64));
        o.insert(
            "blocked_domains",
            Json::Number(self.blocked_domains.len() as f64),
        );
        o.insert(
            "allow_domains",
            Json::Number(self.allow_domains.len() as f64),
        );
        o.insert(
            "pattern_rules",
            Json::Number(self.pattern_rules.len() as f64),
        );
        let cosmetic_count = self.global_cosmetic.len()
            + self
                .domain_cosmetic
                .values()
                .map(HashSet::len)
                .sum::<usize>();
        o.insert("cosmetic_rules", Json::Number(cosmetic_count as f64));
        let active_sources = self.sources.values().filter(|s| s.enabled).count();
        o.insert("source_count", Json::Number(self.sources.len() as f64));
        o.insert("active_source_count", Json::Number(active_sources as f64));
        o.insert("last_sync_ts", Json::Number(self.last_sync_ts as f64));
        o.insert("last_compile_us", Json::Number(self.last_compile_us as f64));
        o.insert("unsupported", self.unsupported.to_json());
        o.insert(
            "allowlisted_sites",
            Json::Number(self.site_allowlist_perm.len() as f64),
        );

        let host_clean = page_host.map(normalize_host).unwrap_or_default();
        let status = self.site_status(&host_clean);
        let mut site_obj = Json::object();
        site_obj.insert("host", Json::String(host_clean.clone()));
        site_obj.insert("status", Json::String(status.to_string()));
        site_obj.insert(
            "is_temp_allowed",
            Json::Bool(match_domain_suffix_set(&host_clean, &self.site_allowlist_temp).is_some()),
        );
        site_obj.insert(
            "is_perm_allowed",
            Json::Bool(match_domain_suffix_set(&host_clean, &self.site_allowlist_perm).is_some()),
        );
        let tab_stats = if tab_id > 0 {
            st.per_tab.get(&tab_id).cloned().unwrap_or_default()
        } else if !host_clean.is_empty() {
            st.per_site
                .get(registrable_domain(&host_clean))
                .cloned()
                .unwrap_or_default()
        } else {
            SiteBlockStats::default()
        };
        site_obj.insert("counts", tab_stats.to_json());
        o.insert("site", site_obj);

        let srcs: Vec<Json> = self
            .sources
            .values()
            .map(|s| {
                let mut so = Json::object();
                so.insert("id", Json::String(s.id.clone()));
                so.insert("name", Json::String(s.name.clone()));
                so.insert("ecosystem", Json::String(s.ecosystem.clone()));
                so.insert("url", Json::String(s.url.clone()));
                so.insert("license", Json::String(s.license.clone()));
                so.insert("enabled", Json::Bool(s.enabled));
                so.insert("rules_loaded", Json::Number(s.rules_loaded as f64));
                so.insert("last_status", Json::String(s.last_status.clone()));
                so.insert("last_ok_ts", Json::Number(s.last_ok_ts as f64));
                so.insert("bytes", Json::Number(s.bytes as f64));
                so
            })
            .collect();
        o.insert("sources", Json::Array(srcs));

        let mut top_blocked: Vec<(&String, &u64)> = st.recent_blocked_hosts.iter().collect();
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
    pub sources_unchanged: usize,
    pub total_blocked_domains: usize,
    pub total_allow_domains: usize,
    pub total_pattern_rules: usize,
    pub total_cosmetic_rules: usize,
}

/// Validate downloaded filter list content before ingesting so captive portals,
/// HTML error pages, truncated replies, or binary corruption never overwrite working rules.
pub fn validate_filter_list(text: &str) -> Result<usize, String> {
    let bytes = text.as_bytes();
    if bytes.len() < 16 {
        return Err("body too short".to_string());
    }
    let head = text
        .trim_start()
        .chars()
        .take(512)
        .collect::<String>()
        .to_ascii_lowercase();
    if head.starts_with("<!doctype")
        || head.starts_with("<html")
        || head.starts_with("<head")
        || head.starts_with("<body")
        || head.starts_with("<?xml")
    {
        return Err("received HTML/XML instead of filter list".to_string());
    }
    let bad_bytes = bytes
        .iter()
        .take(8192)
        .filter(|&&b| b == 0 || (b < 9 || (b > 13 && b < 32)))
        .count();
    let sample_len = bytes.len().min(8192);
    if bad_bytes * 50 > sample_len {
        return Err("binary/corrupt payload".to_string());
    }
    let mut plausible_lines = 0usize;
    for line in text.lines().take(500) {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if l.starts_with('!')
            || l.starts_with('#')
            || l.starts_with('[')
            || l.starts_with("||")
            || l.starts_with("@@")
            || l.starts_with("0.0.0.0")
            || l.starts_with("127.0.0.1")
            || l.starts_with("*.")
            || l.contains("##")
            || l.contains('.')
        {
            plausible_lines += 1;
        }
    }
    if plausible_lines == 0 {
        return Err("no valid filter lines found".to_string());
    }
    Ok(plausible_lines)
}

/// Zero-dependency FIPS 180-4 SHA-256 returning lowercase 64-character hex digest.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut buf = data.to_vec();
    buf.push(0x80);
    while (buf.len() % 64) != 56 {
        buf.push(0);
    }
    buf.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in buf.as_chunks::<64>().0 {
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let j = i * 4;
            *slot = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut hex = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{word:08x}");
    }
    hex
}

pub fn is_internal_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h.is_empty()
        || h.starts_with("cairn://")
        || h == "cairn.local"
        || h == "localhost"
        || h == "localhost.localdomain"
        || h == "local"
        || h == "127.0.0.1"
        || h == "::1"
        || h == "[::1]"
}

/// Zero-allocation registrable domain (eTLD+1) helper for common 2-label ccSLDs.
pub fn registrable_domain(host: &str) -> &str {
    let h = host.trim_end_matches('.');
    if h.is_empty() || h.parse::<std::net::IpAddr>().is_ok() {
        return h;
    }
    let parts: Vec<&str> = h.split('.').collect();
    if parts.len() <= 2 {
        return h;
    }
    let tail2 = &parts[parts.len() - 2..];
    let is_cc_sld = matches!(
        (tail2[0], tail2[1]),
        (
            "co",
            "uk" | "in" | "jp" | "nz" | "za" | "kr" | "il" | "id" | "th"
        ) | ("org", "uk" | "in" | "au" | "nz")
            | ("ac", "uk" | "in" | "jp")
            | (
                "com",
                "au" | "br" | "mx" | "sg" | "hk" | "tr" | "tw" | "ar" | "cn"
            )
            | ("net", "au" | "in" | "uk" | "jp")
            | ("gov", "uk" | "in" | "au")
    );
    let keep = if is_cc_sld && parts.len() >= 3 { 3 } else { 2 };
    let mut skip_bytes = 0;
    for p in parts.iter().take(parts.len() - keep) {
        skip_bytes += p.len() + 1;
    }
    &h[skip_bytes..]
}

fn is_third_party_host(req_host: &str, page_host: &str) -> bool {
    if req_host.is_empty() || page_host.is_empty() {
        return false;
    }
    !registrable_domain(req_host).eq_ignore_ascii_case(registrable_domain(page_host))
}

fn split_rule_options(body: &str) -> (&str, Option<&str>) {
    // Regex patterns `/.../` may contain `$` as end anchor; split only at the LAST `$` outside `/.../`.
    if let Some(after_slash) = body.strip_prefix('/')
        && let Some(end_slash) = after_slash.rfind('/')
    {
        let pat_end = end_slash + 2;
        if pat_end < body.len()
            && let Some(rest) = body[pat_end..].strip_prefix('$')
        {
            return (&body[..pat_end], Some(rest.trim()));
        }
        return (body, None);
    }
    match body.split_once('$') {
        Some((p, o)) => (p.trim(), Some(o.trim())),
        None => (body.trim(), None),
    }
}

fn normalize_host(raw: &str) -> String {
    raw.trim().trim_end_matches('.').to_ascii_lowercase()
}

fn extract_host_lower(url: &str) -> String {
    ParsedUrl::parse(url)
        .ok()
        .map(|u| u.host.trim_end_matches('.').to_ascii_lowercase())
        .unwrap_or_default()
}

fn source_default_category(source_id: &str) -> u8 {
    FILTER_SOURCES
        .iter()
        .find(|s| s.id == source_id)
        .map(|s| s.default_category)
        .unwrap_or(CAT_AD)
}

fn refine_category(default_cat: u8, s: &str) -> u8 {
    if s.contains("coinhive")
        || s.contains("coin-hive")
        || s.contains("cryptoloot")
        || s.contains("crypto-loot")
        || s.contains("jsecoin")
        || s.contains("minero")
        || s.contains("webminepool")
        || s.contains("coinimp")
        || s.contains("moneroocean")
    {
        return CAT_MINER;
    }
    if s.contains("phish") || s.contains("malware") || s.contains("ransom") || s.contains("urlhaus")
    {
        return CAT_MALWARE;
    }
    if s.contains("analytics")
        || s.contains("telemetry")
        || s.contains("tracker")
        || s.contains("tracking")
        || s.contains("scorecardresearch")
        || s.contains("quantserve")
        || s.contains("hotjar")
        || s.contains("mixpanel")
        || s.contains("segment.io")
        || s.contains("amplitude")
        || s.contains("fullstory")
        || s.contains("mouseflow")
        || s.contains("clarity.ms")
        || s.contains("newrelic")
        || s.contains("nr-data")
        || s.contains("datadog")
        || s.contains("chartbeat")
        || s.contains("fbevents")
        || s.contains("signals/")
        || s.contains("pixel.")
        || s.contains("fpnpmcdn")
        || s.contains("openfpcdn")
        || s.contains("fingerprint")
        || s.contains("online-metrix")
        || s.contains("iovation")
        || s.contains("ptracking")
        || s.contains("api/stats/atr")
    {
        return default_cat | CAT_TRACKER;
    }
    default_cat
}

fn match_domain_suffix_set<'a>(host: &str, set: &'a HashSet<String>) -> Option<&'a str> {
    if host.is_empty() || set.is_empty() {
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

fn match_domain_suffix_map<'a>(host: &str, map: &'a HashMap<String, u8>) -> Option<(&'a str, u8)> {
    if host.is_empty() || map.is_empty() {
        return None;
    }
    let mut cur = host;
    loop {
        if let Some((k, &cat)) = map.get_key_value(cur) {
            return Some((k.as_str(), cat));
        }
        match cur.split_once('.') {
            Some((_, rest)) => cur = rest,
            None => return None,
        }
    }
}

fn host_matches_domain_list(host: &str, dom: &str) -> bool {
    if host == dom {
        return true;
    }
    host.len() > dom.len()
        && host.ends_with(dom)
        && host.as_bytes()[host.len() - dom.len() - 1] == b'.'
}

fn is_separator(b: u8) -> bool {
    !(b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.' || b == b'%')
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn decision_cache_key(url: &str, page_host: &str, res_type: ResourceType) -> u64 {
    let mut h = fnv1a_64(url.as_bytes());
    h ^= 0x9e37_79b9_7f4a_7c15;
    h = h.wrapping_mul(0x0100_0000_01b3);
    h ^= fnv1a_64(page_host.as_bytes());
    h ^= (res_type.mask() as u64) << 48;
    h
}

fn best_index_token(segments: &[String]) -> Option<u64> {
    let mut best: Option<&str> = None;
    for seg in segments {
        let bytes = seg.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            while i < bytes.len() && !is_token_byte(bytes[i]) {
                i += 1;
            }
            let start = i;
            while i < bytes.len() && is_token_byte(bytes[i]) {
                i += 1;
            }
            let tok = &seg[start..i];
            if tok.len() >= 4
                && !matches!(
                    tok,
                    "http" | "https" | "www" | "static" | "assets" | "index" | "html"
                )
                && best.is_none_or(|b| tok.len() > b.len())
            {
                best = Some(tok);
            }
        }
    }
    best.map(|s| fnv1a_64(s.as_bytes()))
}

fn pattern_matches_ctx(
    rule: &PatternRule,
    url_lower: &str,
    path_only_lower: &str,
    req_host: &str,
    page_host: &str,
    is_third_party: bool,
    type_mask: u16,
) -> bool {
    if rule.third_party_only && !is_third_party {
        return false;
    }
    if rule.first_party_only && is_third_party {
        return false;
    }
    if rule.type_include != 0 && (rule.type_include & type_mask) == 0 {
        return false;
    }
    if rule.type_exclude != 0 && (rule.type_exclude & type_mask) != 0 {
        return false;
    }
    if !rule.domains_include.is_empty()
        && (page_host.is_empty()
            || !rule
                .domains_include
                .iter()
                .any(|d| host_matches_domain_list(page_host, d)))
    {
        return false;
    }
    if !rule.domains_exclude.is_empty()
        && !page_host.is_empty()
        && rule
            .domains_exclude
            .iter()
            .any(|d| host_matches_domain_list(page_host, d))
    {
        return false;
    }

    let hay = if rule.has_query {
        url_lower
    } else {
        path_only_lower
    };

    if let Some(re) = &rule.regex {
        return re.is_match(hay);
    }

    let Some(first) = rule.segments.first() else {
        return false;
    };

    let mut pos;
    if rule.anchor_host {
        // Match host boundary right after `://` or a subdomain dot `.`
        let host_start = hay.find("://").map(|i| i + 3).unwrap_or(0);
        if first.contains('/') {
            let mut matched_at = None;
            let mut search_from = host_start;
            while let Some(rel) = hay[search_from..].find(first.as_str()) {
                let abs = search_from + rel;
                if abs == host_start || hay.as_bytes()[abs - 1] == b'.' {
                    matched_at = Some(abs + first.len());
                    break;
                }
                search_from = abs + 1;
            }
            let Some(end) = matched_at else {
                return false;
            };
            pos = end;
        } else if !first.contains('?') && is_valid_domain(first) {
            if !host_matches_domain_list(req_host, first) {
                return false;
            }
            let after_host = hay[host_start..]
                .find('/')
                .map(|r| host_start + r)
                .unwrap_or(hay.len());
            pos = after_host;
        } else {
            let mut matched_at = None;
            let mut search_from = host_start;
            while let Some(rel) = hay[search_from..].find(first.as_str()) {
                let abs = search_from + rel;
                if abs == host_start || hay.as_bytes()[abs - 1] == b'.' {
                    matched_at = Some(abs + first.len());
                    break;
                }
                search_from = abs + 1;
            }
            let Some(end) = matched_at else {
                return false;
            };
            pos = end;
        }
    } else if rule.anchor_start {
        if !hay.starts_with(first.as_str()) {
            return false;
        }
        pos = first.len();
    } else if let Some(rel) = hay.find(first.as_str()) {
        pos = rel + first.len();
    } else {
        return false;
    }

    for seg in &rule.segments[1..] {
        if let Some(rel) = hay[pos..].find(seg.as_str()) {
            pos += rel + seg.len();
        } else {
            return false;
        }
    }

    if rule.anchor_end && pos != hay.len() {
        return false;
    }
    if rule.sep_end && pos < hay.len() && !is_separator(hay.as_bytes()[pos]) {
        return false;
    }
    true
}

fn is_valid_domain(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.contains('.')
        && !s.starts_with('.')
        && !s.ends_with('.')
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
        assert!(
            ab.check_url("https://ads.doubleclick.net/pixel.js", Some("example.com"))
                .blocked
        );
        assert!(
            ab.check_url("https://sub.taboola.com/feed", Some("news.com"))
                .blocked
        );
        assert!(
            !ab.check_url("https://example.com/app.js", Some("example.com"))
                .blocked
        );

        ab.ingest_list_text(
            "hosts",
            "0.0.0.0 telemetry.vendor.io\n@@||safe.telemetry.vendor.io^",
        );
        assert!(
            ab.check_url("https://telemetry.vendor.io/collect", Some("site.org"))
                .blocked
        );
        assert!(
            !ab.check_url("https://safe.telemetry.vendor.io/ok", Some("site.org"))
                .blocked
        );

        let css = ab.cosmetic_css_for_host("example.com");
        assert!(css.contains(".adsbygoogle"));

        let json_rules = ab.export_webkit_content_blocker_json(100);
        let parsed = Json::parse(&json_rules).expect("exported WebKit rules must be valid JSON");
        assert!(parsed.as_array().is_some_and(|arr| !arr.is_empty()));
        assert!(json_rules.contains("doubleclick\\\\.net"));
    }

    #[test]
    fn third_party_option_respected_with_etld_plus_one() {
        let mut ab = AdBlockEngine::new();
        ab.ingest_list_text("test", "||cdn.tracker.test^$third-party");
        assert!(
            ab.check_url("https://cdn.tracker.test/a.js", Some("blog.example"))
                .blocked
        );
        assert!(
            !ab.check_url("https://cdn.tracker.test/a.js", Some("www.tracker.test"))
                .blocked
        );
        assert!(
            !ab.check_url("https://cdn.tracker.test/a.js", Some("tracker.test"))
                .blocked
        );
        assert_eq!(registrable_domain("sub.shop.co.uk"), "shop.co.uk");
        assert_eq!(registrable_domain("static.paypal.com"), "paypal.com");
    }

    #[test]
    fn scoped_rules_domain_type_important_and_redirect_work() {
        let mut ab = AdBlockEngine::new();
        ab.ingest_list_text(
            "test",
            concat!(
                "@@||doubleclick.net^$domain=example.org\n",
                "@@||analytics.google.com^$script,domain=foo.com\n",
                "@@||googlesyndication.com^$generichide\n",
                "||imgad.example.net/banner.png$image\n",
                "||video-ad.example.net/vast.xml$media,xmlhttprequest\n",
                "||miner-ws.example.net/ws$websocket\n",
                "||pop.example.net/open$popup\n",
                "||override.example.net/sdk.js$script,important,redirect=noopjs\n",
                "@@||override.example.net/sdk.js$script\n",
                "example.com##.promo-slot\n",
                "example.com#@#.promo-slot\n",
            ),
        );
        // Domain-scoped exceptions must NOT unblock globally!
        assert!(
            ab.check_url("https://ads.doubleclick.net/pixel.js", Some("news.com"))
                .blocked
        );
        assert!(
            !ab.check_url("https://ads.doubleclick.net/pixel.js", Some("example.org"))
                .blocked
        );
        assert!(
            ab.check_request(
                "https://analytics.google.com/g/collect",
                Some("news.com"),
                ResourceType::Script,
                1,
                false
            )
            .blocked
        );
        assert!(
            !ab.check_request(
                "https://analytics.google.com/g/collect",
                Some("foo.com"),
                ResourceType::Script,
                1,
                false
            )
            .blocked
        );

        // Resource-type precision.
        assert!(
            ab.check_request(
                "https://imgad.example.net/banner.png",
                Some("news.com"),
                ResourceType::Image,
                1,
                false
            )
            .blocked
        );
        assert!(
            !ab.check_request(
                "https://imgad.example.net/banner.png",
                Some("news.com"),
                ResourceType::Script,
                1,
                false
            )
            .blocked
        );
        assert!(
            ab.check_request(
                "https://video-ad.example.net/vast.xml",
                Some("news.com"),
                ResourceType::Media,
                1,
                false
            )
            .blocked
        );
        assert!(
            ab.check_request(
                "https://miner-ws.example.net/ws",
                Some("news.com"),
                ResourceType::WebSocket,
                1,
                false
            )
            .blocked
        );
        assert!(
            ab.check_request(
                "https://pop.example.net/open",
                Some("news.com"),
                ResourceType::Popup,
                1,
                false
            )
            .blocked
        );

        // `$important` overrides normal `@@` exception and delivers `NoopJs` redirect stub.
        let imp = ab.check_request(
            "https://override.example.net/sdk.js",
            Some("news.com"),
            ResourceType::Script,
            1,
            false,
        );
        assert!(imp.blocked);
        assert_eq!(imp.redirect, RedirectAction::NoopJs);

        // `#@#` removes site-specific cosmetic selector.
        assert!(
            !ab.cosmetic_css_for_host("example.com")
                .contains(".promo-slot")
        );
        // `$generichide` hides generic cosmetic selectors on googlesyndication.com.
        assert!(
            !ab.cosmetic_css_for_host("googlesyndication.com")
                .contains(".adsbygoogle")
        );
    }

    #[test]
    fn dirty_flag_tracks_mutations_and_apply_fetched_lists() {
        let mut ab = AdBlockEngine::new();
        assert!(!ab.dirty);
        assert!(ab.take_dirty_cache_payload().is_none());

        assert!(
            ab.check_url("https://ads.doubleclick.net/ad.js", Some("news.com"))
                .blocked
        );
        assert!(!ab.dirty);

        let body = "! Title: EasyList test\n||new-tracker.invalid^\n||second-ad.invalid^\n";
        let summary = ab.apply_fetched_lists(vec![("easylist".to_string(), Ok(body.to_string()))]);
        assert_eq!(summary.sources_succeeded, 1);
        assert_eq!(summary.sources_unchanged, 0);
        assert!(ab.dirty);
        assert!(
            ab.check_url("https://sub.new-tracker.invalid/p", Some("news.com"))
                .blocked
        );
        let payload = ab
            .take_dirty_cache_payload()
            .expect("expected dirty cache payload");
        assert!(payload.contains("#CAIRN_ADBLOCK_CACHE_V2"));
        assert!(payload.contains("#DOM:3:new-tracker.invalid"));
        assert!(payload.contains("||second-ad.invalid^"));
        assert!(!ab.dirty);

        // Second sync with identical SHA-256 skips re-parsing!
        let summary2 = ab.apply_fetched_lists(vec![("easylist".to_string(), Ok(body.to_string()))]);
        assert_eq!(summary2.sources_unchanged, 1);
        let ok_ts = ab.sources["easylist"].last_ok_ts;

        // Corrupt HTML download rejected and preserves last working state + ok timestamp!
        let summary3 = ab.apply_fetched_lists(vec![(
            "easylist".to_string(),
            Ok("<!DOCTYPE html><html><body>Captive Portal</body></html>".to_string()),
        )]);
        assert_eq!(summary3.sources_failed, 1);
        assert_eq!(ab.sources["easylist"].last_ok_ts, ok_ts);
        assert!(
            ab.check_url("https://sub.new-tracker.invalid/p", Some("news.com"))
                .blocked
        );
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
            !ab.check_url(
                "https://duckduckgo.com/?q=ad+tracker+pixel",
                Some("duckduckgo.com")
            )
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
        assert!(
            ab.check_url(
                "https://www.youtube.com/api/stats/ads?ns=yt",
                Some("www.youtube.com")
            )
            .blocked
        );
        assert!(
            ab.check_url(
                "https://m.youtube.com/pagead/viewthroughconversion/",
                Some("m.youtube.com")
            )
            .blocked
        );
        assert!(
            ab.check_url(
                "https://www.youtube.com/youtubei/v1/player/ad_break",
                Some("www.youtube.com")
            )
            .blocked
        );
        assert!(
            ab.check_url(
                "https://fundingchoicesmessages.google.com/i/pub-123",
                Some("news.com")
            )
            .blocked
        );
        assert!(
            !ab.check_url(
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
                Some("www.youtube.com")
            )
            .blocked
        );
        assert!(
            !ab.check_url(
                "https://www.youtube.com/youtubei/v1/player",
                Some("www.youtube.com")
            )
            .blocked
        );
        assert!(
            !ab.check_url(
                "https://rr1---sn-xyz.googlevideo.com/videoplayback?expire=1",
                Some("m.youtube.com")
            )
            .blocked
        );
        assert!(ab.needs_auto_sync());
    }

    #[test]
    fn sha256_matches_fips_vector_and_safe_regex_blocks_without_backtracking() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let mut ab = AdBlockEngine::new();
        ab.ingest_list_text(
            "test",
            concat!(
                "/^https?:\\/\\/ad[0-9]+\\.banner\\.test\\/.+\\.js$/$script\n",
                "/^(?=lookahead)bad/\n",
                "example.com#%#//scriptlet('set-constant')\n",
                "example.com#$#body { color: red }\n",
                "example.com#?#.item:has-text(Sponsored)\n",
            ),
        );
        assert!(
            ab.check_request(
                "https://ad42.banner.test/loader.js",
                Some("news.com"),
                ResourceType::Script,
                1,
                false
            )
            .blocked
        );
        assert!(
            !ab.check_request(
                "https://ad42.banner.test/loader.png",
                Some("news.com"),
                ResourceType::Image,
                1,
                false
            )
            .blocked
        );
        // Unsupported rules must be counted transparently, not silently ignored.
        assert_eq!(ab.unsupported.unsafe_regex, 1);
        assert_eq!(ab.unsupported.scriptlets, 1);
        assert_eq!(ab.unsupported.css_inject, 1);
        assert_eq!(ab.unsupported.procedural_cosmetic, 1);
    }

    #[test]
    fn per_site_allowlist_private_isolation_and_internal_exempt() {
        let mut ab = AdBlockEngine::new();
        assert_eq!(ab.site_status("cairn.local"), "internal");
        assert!(
            !ab.check_request(
                "https://doubleclick.net/ad.js",
                Some("cairn.local"),
                ResourceType::Script,
                1,
                false
            )
            .blocked
        );
        assert!(
            !ab.check_request(
                "https://doubleclick.net/ad.js",
                Some("localhost"),
                ResourceType::Script,
                1,
                false
            )
            .blocked
        );

        // Private tab blocks ads, updates tab stats, and does NOT pollute global recent_blocked_hosts.
        assert!(
            ab.check_request(
                "https://ads.doubleclick.net/p.js",
                Some("secret-site.example"),
                ResourceType::Script,
                99,
                true
            )
            .blocked
        );
        let stats_priv = ab.stats_json_for_site(Some("secret-site.example"), 99);
        assert_eq!(
            stats_priv
                .get("site")
                .and_then(|s| s.get("counts"))
                .and_then(|c| c.get("ads"))
                .and_then(Json::as_f64),
            Some(1.0)
        );
        assert!(
            stats_priv
                .get("top_blocked_hosts")
                .and_then(Json::as_array)
                .is_some_and(|a| a.is_empty())
        );
        ab.clear_tab_stats(99);
        let stats_after = ab.stats_json_for_site(Some("secret-site.example"), 99);
        assert_eq!(
            stats_after
                .get("site")
                .and_then(|s| s.get("counts"))
                .and_then(|c| c.get("total"))
                .and_then(Json::as_f64),
            Some(0.0)
        );

        // Temp allowlist disables blocking & cosmetic hiding immediately and is NOT saved to cache.
        ab.allow_site_temp("news.example");
        assert_eq!(ab.site_status("news.example"), "paused_temp");
        assert!(
            !ab.check_request(
                "https://ads.doubleclick.net/ad.js",
                Some("news.example"),
                ResourceType::Script,
                2,
                false
            )
            .blocked
        );
        assert!(ab.cosmetic_css_for_host("news.example").is_empty());
        assert!(!ab.serialize_cache().contains("news.example"));

        // Permanent allowlist persists across cache reload and can be restored.
        ab.allow_site_perm("bank.example");
        assert_eq!(ab.site_status("bank.example"), "allowlisted");
        let saved = ab.serialize_cache();
        assert!(saved.contains("#ALLOW_PERM:bank.example"));
        ab.restore_site("bank.example");
        assert_eq!(ab.site_status("bank.example"), "protected");
        assert!(
            ab.check_request(
                "https://ads.doubleclick.net/ad.js",
                Some("bank.example"),
                ResourceType::Script,
                3,
                false
            )
            .blocked
        );
    }

    #[test]
    fn high_volume_compile_and_lookup_performance() {
        let mut list = String::with_capacity(200_000);
        for i in 0..5_000 {
            list.push_str(&format!("||adnet{i}.example.invalid^\n"));
        }
        for i in 0..1_000 {
            list.push_str(&format!(
                "||tracker{i}.invalid/collect/v{i}.js$script,third-party\n"
            ));
        }
        let mut ab = AdBlockEngine::new();
        let t_compile = Instant::now();
        let added = ab.ingest_list_text("easylist", &list);
        let compile_ms = t_compile.elapsed().as_millis();
        assert_eq!(added, 6_000);
        assert!(compile_ms < 2_000, "compile took {compile_ms}ms");

        let t_lookup = Instant::now();
        let mut blocked = 0usize;
        for i in 0..1_000 {
            let u = format!("https://tracker{i}.invalid/collect/v{i}.js");
            if ab
                .check_request_readonly(&u, Some("publisher.test"), ResourceType::Script, 1, false)
                .blocked
            {
                blocked += 1;
            }
        }
        let lookup_us = t_lookup.elapsed().as_micros();
        assert_eq!(blocked, 1_000);
        // 1,000 indexed lookups should finish well under 150ms even in debug test builds.
        assert!(lookup_us < 150_000, "1000 lookups took {lookup_us}us");
    }
}
