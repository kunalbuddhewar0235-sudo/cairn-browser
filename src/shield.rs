//! Shared early-injection adblock, YouTube ad-killer, and cookie-rejection shield.
//!
//! Generates a single idempotent, pure-Rust JavaScript bundle reused by both
//! desktop (`wry` `with_initialization_script`) and Android (`MainActivity.java`
//! injected in `onPageStarted`, `doUpdateVisitedHistory`, and `onPageFinished`).

use cairn_search::json::Json;

/// Returns `true` for YouTube web hosts where player/feed JSON pruning and ad-skipping run.
pub fn is_youtube_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h == "youtube.com"
        || h.ends_with(".youtube.com")
        || h == "youtube-nocookie.com"
        || h.ends_with(".youtube-nocookie.com")
        || h == "youtu.be"
}

/// Returns `true` for Google/YouTube consent wall hosts where auto-reject must click
/// "Reject all" before any banner hiding runs.
pub fn is_consent_wall_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h == "consent.youtube.com" || h == "consent.google.com" || h.starts_with("consent.google.")
}

/// Built-in cosmetic selectors applied across all websites when adblock is enabled.
/// Kept free of `:has(...)` so older WebView CSS parsers never discard the rule block.
const GLOBAL_AD_CSS: &str = concat!(
    "ins.adsbygoogle,.adsbygoogle,[id^=\"google_ads_\"],[id^=\"div-gpt-ad\"],",
    "[data-ad-slot],[data-ad-unit],[data-google-query-id],[data-ad-client],",
    "[aria-label=\"Advertisement\"],[aria-label=\"Sponsored\"],",
    "amp-ad,amp-embed,amp-sticky-ad,.ad-banner,.ad-container,.ad-slot,.ad-wrapper,",
    ".ad-box,.ad-leaderboard,.ad-sidebar,.adsbox,.adunit,.sponsored-content,",
    ".taboola-widget,[id^=\"taboola-\"],.OUTBRAIN,[data-widget-id*=\"taboola\"],",
    ".ob-widget,.mgbox,.rc-wc,.sticky-ad,.floating-ad,.interstitial-ad,.popunder",
    "{display:none!important;visibility:hidden!important;height:0!important;min-height:0!important;max-height:0!important;overflow:hidden!important;pointer-events:none!important;}"
);

/// Built-in YouTube desktop & mobile cosmetic ad selectors (safe for player & comments).
const YOUTUBE_AD_CSS: &str = concat!(
    "ytd-ad-slot-renderer,ytd-in-feed-ad-layout-renderer,ytd-display-ad-renderer,",
    "ytd-promoted-sparkles-web-renderer,ytd-promoted-video-renderer,",
    "ytd-compact-promoted-video-renderer,ytd-banner-promo-renderer,",
    "ytd-statement-banner-renderer,ytd-masthead-ad-v3-renderer,",
    "ytd-player-legacy-desktop-watch-ads-renderer,",
    "ytd-engagement-panel-section-list-renderer[target-id=\"engagement-panel-ads\"],",
    "ytm-promoted-sparkles-web-renderer,ytm-promoted-video-renderer,",
    "ytm-companion-ad-renderer,ytm-ad-slot-renderer,ytm-statement-banner-renderer,",
    "ytm-in-feed-ad-layout-renderer,ytm-banner-promo-renderer,ytm-mealbar-promo-renderer,",
    "#masthead-ad,#player-ads,.ytp-ad-module,.ytp-ad-overlay-container,",
    ".ytp-ad-image-overlay,.video-ads,.ad-div,[target-id=\"engagement-panel-ads\"],",
    "ytd-merch-shelf-renderer,ytd-enforcement-message-view-model",
    "{display:none!important;visibility:hidden!important;height:0!important;max-height:0!important;overflow:hidden!important;pointer-events:none!important;}"
);

/// Modern `:has(...)` rules placed in their own stylesheet block so older CSS engines ignore only these.
const YOUTUBE_AD_HAS_CSS: &str = concat!(
    "ytd-rich-item-renderer:has(ytd-ad-slot-renderer),",
    "ytm-rich-item-renderer:has(ytm-ad-slot-renderer),",
    "ytd-rich-section-renderer:has(ytd-statement-banner-renderer),",
    "ytd-rich-item-renderer:has(ytd-display-ad-renderer),",
    "tp-yt-paper-dialog:has(ytd-enforcement-message-view-model)",
    "{display:none!important;}"
);

/// Cookie-banner hiding CSS applied ONLY after the auto-reject script has scanned once
/// (and never on `consent.youtube.com` / `consent.google.com` so the reject button can submit).
const COOKIE_HIDE_CSS: &str = concat!(
    "#onetrust-banner-sdk,#onetrust-consent-sdk .onetrust-pc-dark-filter,",
    "#CybotCookiebotDialog,#CybotCookiebotDialogBodyUnderlay,",
    "#didomi-host,#didomi-popup,.qc-cmp2-container,.cky-consent-container,",
    ".cc-window,.cc-banner,.cookie-banner,#cookie-law-info-bar,",
    ".fc-consent-root,.osano-cm-window,.truste_box_overlay,.truste_overlay,",
    "#sp_message_container_,.sp_message_container,ytd-consent-bump-v2-lightbox,",
    "ytm-consent-bump-v2-renderer,[id^=\"sp_message_container_\"]",
    "{display:none!important;visibility:hidden!important;opacity:0!important;pointer-events:none!important;}"
);

/// Build the unified, idempotent shield JavaScript bundle for a target page host.
#[allow(clippy::too_many_arguments)]
pub fn build_shield_js(
    extra_cosmetic_css: &str,
    blocked_domains_json: &str,
    allow_domains_json: &str,
    adblock_enabled: bool,
    anti_fp: bool,
    reject_cookies: bool,
    host: &str,
    with_ipc: bool,
) -> String {
    let is_yt = is_youtube_host(host);
    let is_consent_wall = is_consent_wall_host(host);
    let extra_css_json = Json::String(extra_cosmetic_css.to_string()).to_json_string();
    let global_css_json = Json::String(GLOBAL_AD_CSS.to_string()).to_json_string();
    let yt_css_json = Json::String(YOUTUBE_AD_CSS.to_string()).to_json_string();
    let yt_has_css_json = Json::String(YOUTUBE_AD_HAS_CSS.to_string()).to_json_string();
    let cookie_css_json = Json::String(COOKIE_HIDE_CSS.to_string()).to_json_string();
    let blocked_arg = if blocked_domains_json.is_empty() {
        "[]"
    } else {
        blocked_domains_json
    };
    let allowed_arg = if allow_domains_json.is_empty() {
        "[]"
    } else {
        allow_domains_json
    };

    format!(
        r#"(function(){{
  const abEnabled = {adblock_enabled};
  const antiFp = {anti_fp};
  const rejectCookies = {reject_cookies};
  const isYt = {is_yt};
  const isConsentWall = {is_consent_wall};
  const withIpc = {with_ipc};
  const hostNow = (location.hostname || '').toLowerCase();
  const ytRuntime = isYt || hostNow === 'youtube.com' || hostNow.endsWith('.youtube.com') || hostNow.endsWith('youtube-nocookie.com');
  const consentRuntime = isConsentWall || hostNow === 'consent.youtube.com' || hostNow.startsWith('consent.google.');

  function addStyle(id, text) {{
    if (!text) return;
    const parent = document.head || document.documentElement;
    if (!parent) return;
    let st = document.getElementById(id);
    if (!st) {{
      st = document.createElement('style');
      st.id = id;
      st.textContent = text;
      parent.appendChild(st);
    }} else if (st.textContent !== text) {{
      st.textContent = text;
    }}
  }}

  function ensureStyles(hideCookies) {{
    if (abEnabled) {{
      addStyle('__cairn_ab_base__', {global_css_json});
      if ({extra_css_json}) addStyle('__cairn_ab_style__', {extra_css_json});
      if (ytRuntime) {{
        addStyle('__cairn_yt_ads__', {yt_css_json});
        addStyle('__cairn_yt_ads_has__', {yt_has_css_json});
      }}
    }}
    if (rejectCookies && hideCookies && !consentRuntime) {{
      addStyle('__cairn_cookie_hide__', {cookie_css_json});
    }}
  }}

  function unlockScroll() {{
    const els = [document.documentElement, document.body];
    for (const el of els) {{
      if (!el) continue;
      const cls = el.classList;
      if (cls) {{
        for (const c of ['no-scroll','noscroll','modal-open','cookie-modal-open','didomi-popup-open','qc-cmp2-showing-ui','overflow-hidden']) {{
          if (cls.contains(c)) cls.remove(c);
        }}
      }}
      const st = el.style;
      if (st && st.overflow === 'hidden') st.overflow = '';
      if (st && st.overflowY === 'hidden') st.overflowY = '';
      if (el === document.body && st && st.position === 'fixed') st.position = '';
    }}
  }}

  const TRACKING_COOKIE_RE = /^(_ga|_gid|_gat|_gcl_|_fbp|_fbc|_tt_|_ttp|_pin_|_uetsid|_uetvid|_clck|_clsk|_ym_|__utm|_hjid|_hjSession|_hjIncluded|_scid|_rdt_uuid|__gads|__gpi|__eoi|IDE$|DSID$|MUID$|NID$|fr$|tr$|_sctr|ajs_anonymous_id|amplitude_id|mp_.*_mixpanel|intercom-id)/i;
  const ACCEPT_DENY_RE = /\b(accept\s+all|allow\s+all|agree\s+and\s+continue|i\s+agree|accept\s+cookies|allow\s+cookies|enable\s+all|yes,\s*i\s+agree|got\s+it|accept\s+&\s+continue)\b/i;
  const REJECT_TEXT_RE = /^(reject\s+all|reject|decline\s+all|decline|deny\s+all|deny|refuse\s+all|refuse|only\s+necessary|necessary\s+only|essential\s+only|use\s+essential(\s+cookies)?(\s+only)?|continue\s+without\s+accepting|continue\s+without\s+agreeing|only\s+required|required\s+only|reject\s+non-?essential|reject\s+optional|do\s+not\s+consent|do\s+not\s+accept|no\s+thanks|disagree|disable\s+all|opt\s*out)$/i;
  const KNOWN_REJECT_SELECTORS = [
    '#onetrust-reject-all-handler',
    '.ot-pc-refuse-all-handler',
    '#CybotCookiebotDialogBodyButtonDecline',
    '#CybotCookiebotDialogBodyLevelButtonLevelOptinDeclineAll',
    '#didomi-notice-disagree-button',
    '.sp_choice_type_REJECT_ALL',
    '.cky-btn-reject',
    '[data-cookie-refuse]',
    '[data-testid="uc-deny-all-button"]',
    '.cn-decline',
    '.osano-cm-denyAll',
    '.osano-cm-deny',
    '#ez-accept-necessary',
    '.fc-cta-do-not-consent',
    '[data-testid="GDPR-reject"]',
    'button[aria-label*="Reject all" i]',
    'button[aria-label*="Decline all" i]',
    'button[aria-label*="Refuse all" i]',
    'button[aria-label*="Use essential" i]'
  ];
  const CONSENT_CONTAINER_SELECTORS = [
    '#onetrust-banner-sdk',
    '#CybotCookiebotDialog',
    '#didomi-host',
    '.qc-cmp2-container',
    '.cky-consent-container',
    '.cc-window',
    '.fc-consent-root',
    '.osano-cm-window',
    'ytd-consent-bump-v2-lightbox',
    'ytm-consent-bump-v2-renderer',
    'form[action*="consent"]',
    '[role="dialog"]',
    '[aria-modal="true"]',
    '[id*="cookie" i]',
    '[class*="cookie" i]',
    '[id*="consent" i]',
    '[class*="consent" i]',
    '[id*="gdpr" i]',
    '[class*="gdpr" i]'
  ];

  function clickRejectBtn(el) {{
    if (!el || el.dataset.cairnRejected === '1') return false;
    const label = ((el.innerText || el.textContent || '') + ' ' + (el.getAttribute('aria-label') || '')).replace(/\s+/g, ' ').trim();
    if (ACCEPT_DENY_RE.test(label) && !/\breject\s+all\b/i.test(label)) return false;
    el.dataset.cairnRejected = '1';
    try {{ el.click(); return true; }} catch (_) {{ return false; }}
  }}

  function scanAndRejectCookies() {{
    if (!rejectCookies) return false;
    let clicked = false;
    for (const sel of KNOWN_REJECT_SELECTORS) {{
      let nodes;
      try {{ nodes = document.querySelectorAll(sel); }} catch (_) {{ continue; }}
      for (const n of nodes) {{
        if (n.offsetParent !== null || consentRuntime) {{
          if (clickRejectBtn(n)) clicked = true;
        }}
      }}
    }}
    if (!clicked) {{
      for (const cSel of CONSENT_CONTAINER_SELECTORS) {{
        let containers;
        try {{ containers = document.querySelectorAll(cSel); }} catch (_) {{ continue; }}
        for (const box of containers) {{
          if (!box || (box.offsetParent === null && !consentRuntime)) continue;
          const btns = box.querySelectorAll('button, a[role="button"], input[type="submit"], input[type="button"]');
          for (const b of btns) {{
            const raw = (b.innerText || b.textContent || b.value || b.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim();
            if (!raw || raw.length > 64) continue;
            if (ACCEPT_DENY_RE.test(raw)) continue;
            if (REJECT_TEXT_RE.test(raw) || (consentRuntime && /\breject\s+all\b/i.test(raw))) {{
              if (clickRejectBtn(b)) {{ clicked = true; break; }}
            }}
          }}
          if (clicked) break;
        }}
        if (clicked) break;
      }}
    }}
    if (clicked) unlockScroll();
    return clicked;
  }}

  const YT_AD_KEYS = ['adPlacements','playerAds','adSlots','adBreakHeartbeatParams'];
  const YT_AD_RENDERER_KEYS = ['adSlotRenderer','promotedSparklesWebRenderer','promotedVideoRenderer','displayAdRenderer','compactPromotedVideoRenderer','bannerPromoRenderer','statementBannerRenderer','inFeedAdLayoutRenderer','feedAdMetadataViewModel'];

  function pruneYtJson(node, depth) {{
    if (!node || typeof node !== 'object' || depth > 10) return node;
    if (Array.isArray(node)) {{
      let write = 0;
      for (let i = 0; i < node.length; i++) {{
        const item = node[i];
        if (item && typeof item === 'object') {{
          let isAd = false;
          for (const k of YT_AD_RENDERER_KEYS) {{
            if (k in item) {{ isAd = true; break; }}
          }}
          if (isAd) continue;
          pruneYtJson(item, depth + 1);
        }}
        node[write++] = item;
      }}
      node.length = write;
      return node;
    }}
    for (const k of YT_AD_KEYS) {{
      if (k in node) delete node[k];
    }}
    for (const k in node) {{
      if (Object.prototype.hasOwnProperty.call(node, k)) {{
        const v = node[k];
        if (v && typeof v === 'object') pruneYtJson(v, depth + 1);
      }}
    }}
    return node;
  }}

  let savedMute = null;
  let savedRate = null;
  function cleanYouTubeDom() {{
    if (!abEnabled || !ytRuntime) return;
    // Auto-click skip / overlay-close buttons immediately.
    const skipSels = [
      '.ytp-ad-skip-button',
      '.ytp-skip-ad-button',
      '.ytp-ad-skip-button-modern',
      '.ytp-ad-skip-button-slot button',
      '.ytm-skip-ad-button',
      '.ytp-ad-overlay-close-button',
      '.ytp-ad-overlay-close-container'
    ];
    for (const s of skipSels) {{
      const el = document.querySelector(s);
      if (el) {{ try {{ el.click(); }} catch (_) {{}} }}
    }}
    // Fast-forward and mute active ad playback only when player marks `.ad-showing`/`.ad-interrupting`.
    const player = document.querySelector('.html5-video-player.ad-showing, .html5-video-player.ad-interrupting, .ytm-player.ad-showing');
    const vid = document.querySelector('video');
    if (player && vid) {{
      if (savedMute === null) savedMute = vid.muted;
      if (savedRate === null) savedRate = vid.playbackRate || 1;
      try {{
        vid.muted = true;
        vid.playbackRate = 16;
        if (Number.isFinite(vid.duration) && vid.duration > 0 && vid.currentTime < vid.duration - 0.1) {{
          vid.currentTime = vid.duration;
        }}
      }} catch (_) {{}}
    }} else if (vid && (savedMute !== null || savedRate !== null)) {{
      try {{
        if (savedMute !== null) vid.muted = savedMute;
        if (savedRate !== null) vid.playbackRate = savedRate;
      }} catch (_) {{}}
      savedMute = null;
      savedRate = null;
    }}
    // Remove anti-adblock nag popups and resume playback if paused by dialog.
    const nag = document.querySelector('ytd-enforcement-message-view-model');
    if (nag) {{
      const dlg = nag.closest('tp-yt-paper-dialog');
      if (dlg) dlg.remove(); else nag.remove();
      unlockScroll();
      if (vid && vid.paused) {{ try {{ vid.play().catch(() => {{}}); }} catch (_) {{}} }}
    }}
  }}

  if (!window.__cairnShieldHooks__) {{
    window.__cairnShieldHooks__ = true;

    if (antiFp || rejectCookies) {{
      try {{ Object.defineProperty(navigator, 'globalPrivacyControl', {{ get: () => true, configurable: true }}); }} catch (_) {{}}
      try {{ Object.defineProperty(navigator, 'doNotTrack', {{ get: () => '1', configurable: true }}); }} catch (_) {{}}
      try {{ if ('browsingTopics' in document) document.browsingTopics = () => Promise.resolve([]); }} catch (_) {{}}
      try {{ if ('interestCohort' in document) document.interestCohort = () => Promise.reject(new Error('disabled')); }} catch (_) {{}}
    }}

    if (rejectCookies) {{
      try {{
        const desc = Object.getOwnPropertyDescriptor(Document.prototype, 'cookie')
          || Object.getOwnPropertyDescriptor(HTMLDocument.prototype, 'cookie');
        if (desc && desc.get && desc.set) {{
          Object.defineProperty(document, 'cookie', {{
            configurable: true,
            get: function() {{ return desc.get.call(this); }},
            set: function(val) {{
              try {{
                const name = String(val || '').split('=')[0].trim();
                if (TRACKING_COOKIE_RE.test(name)) return;
              }} catch (_) {{}}
              return desc.set.call(this, val);
            }}
          }});
        }}
      }} catch (_) {{}}
    }}

    if (abEnabled) {{
      const blocked = new Set({blocked_arg});
      const allowed = new Set({allowed_arg});
      const YT_AD_PATH_RE = /\/(pagead\/|api\/stats\/ads|ptracking|get_midroll_info|api\/stats\/atr|youtubei\/v1\/player\/ad_break)/i;
      const AD_HOST_RE = /(^|\.)(doubleclick\.net|googlesyndication\.com|googleadservices\.com|adservice\.google\.|fundingchoicesmessages\.google\.com|taboola\.com|outbrain\.com|adnxs\.com|adsrvr\.org|criteo\.com|pubmatic\.com|rubiconproject\.com|moatads\.com|scorecardresearch\.com|quantserve\.com|amazon-adsystem\.com|revcontent\.com|mgid\.com|popads\.net|popcash\.net|propellerads\.com|exoclick\.com|adsterra\.com)$/i;

      const matchBlocked = (urlStr) => {{
        try {{
          const u = new URL(urlStr, location.href);
          const h = u.hostname.toLowerCase();
          if (h === 'googlevideo.com' || h.endsWith('.googlevideo.com')) return null;
          let cur = h;
          while (cur) {{
            if (allowed.has(cur)) return null;
            if (blocked.has(cur)) return {{ host: cur, isJson: false }};
            const idx = cur.indexOf('.');
            if (idx === -1) break;
            cur = cur.slice(idx + 1);
          }}
          if (AD_HOST_RE.test(h)) return {{ host: h, isJson: false }};
          if ((h === 'youtube.com' || h.endsWith('.youtube.com')) && YT_AD_PATH_RE.test(u.pathname)) {{
            return {{ host: h, isJson: true }};
          }}
        }} catch (_) {{}}
        return null;
      }};

      const notify = (h) => {{
        if (!withIpc) return;
        try {{ window.ipc && window.ipc.postMessage(JSON.stringify({{type:'ad_blocked', host: h}})); }} catch (_) {{}}
      }};

      const origFetch = window.fetch;
      if (origFetch) {{
        window.fetch = function(input, init) {{
          const u = (typeof input === 'string') ? input : (input && input.url);
          const hit = u ? matchBlocked(u) : null;
          if (hit) {{
            notify(hit.host);
            if (hit.isJson) {{
              return Promise.resolve(new Response('{{}}', {{ status: 200, headers: {{ 'Content-Type': 'application/json' }} }}));
            }}
            return Promise.resolve(new Response('', {{ status: 204 }}));
          }}
          return origFetch.call(this, input, init);
        }};
      }}

      const origOpen = XMLHttpRequest.prototype.open;
      XMLHttpRequest.prototype.open = function(method, url) {{
        const hit = url ? matchBlocked(url) : null;
        if (hit) {{
          notify(hit.host);
          const stub = hit.isJson ? 'data:application/json,{{}}' : 'data:text/plain,';
          return origOpen.call(this, method, stub, false);
        }}
        return origOpen.apply(this, arguments);
      }};

      if (navigator.sendBeacon) {{
        const origBeacon = navigator.sendBeacon.bind(navigator);
        navigator.sendBeacon = function(url, data) {{
          const hit = url ? matchBlocked(url) : null;
          if (hit) {{ notify(hit.host); return true; }}
          return origBeacon(url, data);
        }};
      }}

      if (ytRuntime) {{
        const YT_MARKER_RE = /"adPlacements"|"playerAds"|"adSlots"|"adSlotRenderer"|"promotedSparklesWebRenderer"|"promotedVideoRenderer"|"displayAdRenderer"|"bannerPromoRenderer"|"inFeedAdLayoutRenderer"/;
        const origParse = JSON.parse;
        JSON.parse = function(text, reviver) {{
          const out = origParse.call(this, text, reviver);
          if (typeof text === 'string' && text.length > 80 && YT_MARKER_RE.test(text)) {{
            try {{ pruneYtJson(out, 0); }} catch (_) {{}}
          }}
          return out;
        }};
        if (window.Response && Response.prototype.json) {{
          const origJson = Response.prototype.json;
          Response.prototype.json = function() {{
            return origJson.call(this).then((data) => {{
              try {{ pruneYtJson(data, 0); }} catch (_) {{}}
              return data;
            }});
          }};
        }}
        for (const prop of ['ytInitialPlayerResponse', 'ytInitialData']) {{
          try {{
            let val = window[prop];
            if (val && typeof val === 'object') pruneYtJson(val, 0);
            Object.defineProperty(window, prop, {{
              configurable: true,
              get() {{ return val; }},
              set(next) {{
                if (next && typeof next === 'object') {{
                  try {{ pruneYtJson(next, 0); }} catch (_) {{}}
                }}
                val = next;
              }}
            }});
          }} catch (_) {{}}
        }}
        setInterval(cleanYouTubeDom, 250);
      }}
    }}

    if (rejectCookies) {{
      setTimeout(() => {{ scanAndRejectCookies(); ensureStyles(true); }}, 350);
      setTimeout(() => {{ scanAndRejectCookies(); ensureStyles(true); }}, 1200);
      setTimeout(() => {{ scanAndRejectCookies(); ensureStyles(true); }}, 2600);
    }}

    const bootObserver = () => {{
      const target = document.documentElement || document.body;
      if (!target || typeof MutationObserver === 'undefined') return;
      let pending = false;
      const obs = new MutationObserver(() => {{
        if (pending) return;
        pending = true;
        setTimeout(() => {{
          pending = false;
          if (ytRuntime) cleanYouTubeDom();
          if (rejectCookies) scanAndRejectCookies();
        }}, 180);
      }});
      obs.observe(target, {{ childList: true, subtree: true }});
    }};
    if (document.documentElement) bootObserver();
    else document.addEventListener('DOMContentLoaded', bootObserver, {{ once: true }});

    if (withIpc) {{
      window.addEventListener('keydown', (e) => {{
        if (e.key === 'F11') {{
          e.preventDefault();
          window.ipc && window.ipc.postMessage(JSON.stringify({{type:'toggle_fullscreen'}}));
        }} else if (e.key === 'Escape') {{
          window.ipc && window.ipc.postMessage(JSON.stringify({{type:'exit_fullscreen'}}));
        }}
      }}, true);
    }}
  }}

  ensureStyles(false);
  if (ytRuntime) cleanYouTubeDom();
  if (rejectCookies) scanAndRejectCookies();
}})();"#,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_and_consent_host_detection() {
        assert!(is_youtube_host("m.youtube.com"));
        assert!(is_youtube_host("www.youtube.com"));
        assert!(is_youtube_host("youtube-nocookie.com"));
        assert!(!is_youtube_host("googlevideo.com"));
        assert!(!is_youtube_host("example.com"));
        assert!(is_consent_wall_host("consent.youtube.com"));
        assert!(is_consent_wall_host("consent.google.com"));
        assert!(!is_consent_wall_host("www.google.com"));
    }

    #[test]
    fn shield_js_includes_youtube_pruner_and_cookie_rejector() {
        let js = build_shield_js(
            ".extra{display:none}",
            "[\"doubleclick.net\"]",
            "[]",
            true,
            true,
            true,
            "m.youtube.com",
            false,
        );
        assert!(js.contains("pruneYtJson"));
        assert!(js.contains("adPlacements"));
        assert!(js.contains("TRACKING_COOKIE_RE"));
        assert!(js.contains("REJECT_TEXT_RE"));
        assert!(js.contains("onetrust-reject-all-handler"));
        assert!(js.contains("const isYt = true;"));
        assert!(js.contains("const rejectCookies = true;"));
    }
}
