//! Honest Cairn Browser identification, Client Hints, capability registry, and
//! per-site compatibility diagnostic system.
//!
//! Strictly NEVER spoofs Chrome, Blink, Gecko, Firefox, Safari, or WebKit User-Agents.

#![forbid(unsafe_code)]

use std::collections::HashMap;

pub const ENGINE_NAME: &str = "CairnEngine";
pub const BROWSER_NAME: &str = "Cairn Browser";
pub const BROWSER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Honest User-Agent string identifying Cairn's independent Rust engine on Android 15 Mobile.
/// Includes the explicit `Android 15` OS version so websites do not misclassify Cairn as Android < 4.0,
/// while strictly never spoofing Chrome, Blink, Gecko, Firefox, Safari, or WebKit.
pub fn user_agent(_is_mobile: bool) -> String {
    format!(
        "Mozilla/5.0 (Linux; Android 15; Mobile) {ENGINE_NAME}/{BROWSER_VERSION} CairnBrowser/{BROWSER_VERSION}"
    )
}

/// Consistent Client Hints headers matching `user_agent()` (Android 15 Mobile).
pub fn client_hints(_is_mobile: bool) -> Vec<(&'static str, String)> {
    vec![
        (
            "Sec-CH-UA",
            format!(
                "\"Cairn Browser\";v=\"{BROWSER_VERSION}\", \"{ENGINE_NAME}\";v=\"{BROWSER_VERSION}\""
            ),
        ),
        ("Sec-CH-UA-Mobile", "?1".to_string()),
        ("Sec-CH-UA-Platform", "\"Android\"".to_string()),
        ("Sec-CH-UA-Platform-Version", "\"15.0.0\"".to_string()),
        ("Sec-CH-UA-Model", "\"\"".to_string()),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompatCategory {
    UnsupportedJavaScript,
    MissingDomApi,
    UnsupportedCss,
    LayoutError,
    NetworkFailure,
    TlsFailure,
    AuthFailure,
    MediaIncompatibility,
    GraphicsApiLimitation,
    ProprietaryRequirement,
}

impl CompatCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnsupportedJavaScript => "unsupported_js",
            Self::MissingDomApi => "missing_dom_api",
            Self::UnsupportedCss => "unsupported_css",
            Self::LayoutError => "layout_error",
            Self::NetworkFailure => "network_failure",
            Self::TlsFailure => "tls_failure",
            Self::AuthFailure => "auth_failure",
            Self::MediaIncompatibility => "media_incompatibility",
            Self::GraphicsApiLimitation => "graphics_api_limitation",
            Self::ProprietaryRequirement => "proprietary_requirement",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatIssue {
    pub category: CompatCategory,
    pub feature: String,
    pub detail: String,
}

#[derive(Debug, Default, Clone)]
pub struct SiteDiagnosticLog {
    by_host: HashMap<String, Vec<CompatIssue>>,
}

impl SiteDiagnosticLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(
        &mut self,
        host: &str,
        category: CompatCategory,
        feature: impl Into<String>,
        detail: impl Into<String>,
    ) {
        let key = host.to_ascii_lowercase();
        let list = self.by_host.entry(key).or_default();
        if list.len() >= 128 {
            return;
        }
        let f = feature.into();
        let d = detail.into();
        if !list
            .iter()
            .any(|i| i.category == category && i.feature == f && i.detail == d)
        {
            list.push(CompatIssue {
                category,
                feature: f,
                detail: d,
            });
        }
    }

    pub fn issues_for(&self, host: &str) -> &[CompatIssue] {
        self.by_host
            .get(&host.to_ascii_lowercase())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn summary_for(&self, host: &str) -> String {
        let issues = self.issues_for(host);
        if issues.is_empty() {
            return format!("{host}: no compatibility issues recorded");
        }
        let mut counts: HashMap<CompatCategory, usize> = HashMap::new();
        for i in issues {
            *counts.entry(i.category).or_insert(0) += 1;
        }
        let mut parts: Vec<String> = counts
            .into_iter()
            .map(|(k, v)| format!("{}={v}", k.as_str()))
            .collect();
        parts.sort();
        format!("{host}: {} issue(s) [{}]", issues.len(), parts.join(", "))
    }
}

/// Honest feature matrix describing what CairnEngine actually implements vs does not.
pub fn capability_matrix() -> Vec<(&'static str, &'static str)> {
    vec![
        ("html5_parser", "implemented_subset"),
        ("dom_events_3phase", "implemented"),
        ("shadow_dom_and_custom_elements", "foundation"),
        (
            "iframes_nested",
            "implemented_bounded_depth_1_srcdoc_and_src_sandbox",
        ),
        ("css_cascade_vars_media", "implemented_subset"),
        ("css_flexbox_grid_block", "implemented_via_taffy"),
        ("js_ecmascript", "implemented_via_boa"),
        ("js_es_modules", "implemented_loader_graph_via_boa"),
        ("wasm", "implemented_via_wasmi_2_interpreter"),
        ("fetch_cookies_cors_csp", "implemented"),
        ("tls_1_2_1_3", "implemented_via_rustls"),
        ("websocket_rfc6455", "implemented_foundation"),
        (
            "canvas_2d",
            "implemented_dom_and_rasterizer_offscreen_imagebitmap",
        ),
        (
            "webgl_1_2",
            "implemented_glsl_es_vm_structs_sampler2d_dfdx_dfdy_varyings_discard_depth",
        ),
        (
            "webgpu_api",
            "implemented_naga_wgsl_validator_wgpu_vulkan_compute_render_and_software_fallback",
        ),
        ("platform_target", "android_arm64_mobile_only"),
        (
            "eme_clearkey",
            "implemented_pure_rust_org_w3_clearkey_aes128_ctr",
        ),
        ("drm_widevine_eme", "unsupported_proprietary_no_cdm"),
        (
            "audio_codecs",
            "implemented_pure_rust_symphonia_mp3_aac_flac_alac_vorbis_wav_mp4_mkv",
        ),
        (
            "video_codecs",
            "implemented_pure_rust_vp8_vp9_av1_h264_software_decode",
        ),
        (
            "android_jni_boundary",
            "zero_app_jni_transitive_jni_0_22_5_from_android_activity_0_6_2",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_agent_never_spoofs_other_engines() {
        let ua_m = user_agent(true);
        let ua_d = user_agent(false);
        for ua in [&ua_m, &ua_d] {
            assert!(ua.contains("CairnEngine"));
            assert!(ua.contains("Android 15"));
            assert!(ua.contains("Mobile"));
            let low = ua.to_ascii_lowercase();
            assert!(!low.contains("chrome/"));
            assert!(!low.contains("edg/"));
            assert!(!low.contains("firefox/"));
            assert!(!low.contains("applewebkit/"));
            assert!(!low.contains("gecko/"));
        }
        assert!(
            client_hints(true)
                .iter()
                .any(|(k, v)| *k == "Sec-CH-UA-Platform-Version" && v.contains("15.0.0"))
        );
    }

    #[test]
    fn diagnostic_log_deduplicates_and_summarizes() {
        let mut log = SiteDiagnosticLog::new();
        log.record(
            "example.com",
            CompatCategory::GraphicsApiLimitation,
            "webgl2",
            "not implemented",
        );
        log.record(
            "example.com",
            CompatCategory::GraphicsApiLimitation,
            "webgl2",
            "not implemented",
        );
        log.record(
            "example.com",
            CompatCategory::UnsupportedCss,
            "backdrop-filter",
            "skipped",
        );
        assert_eq!(log.issues_for("example.com").len(), 2);
        let s = log.summary_for("example.com");
        assert!(s.contains("graphics_api_limitation=1"));
        assert!(s.contains("unsupported_css=1"));
    }
}
