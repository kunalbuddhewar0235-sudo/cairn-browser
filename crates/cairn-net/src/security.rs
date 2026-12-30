//! Browser web security policies: CORS, CSP, mixed-content blocking & Referrer-Policy.

use std::collections::HashMap;

use cairn_search::url::ParsedUrl;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReferrerPolicy {
    NoReferrer,
    Origin,
    SameOrigin,
    #[default]
    StrictOriginWhenCrossOrigin,
    UnsafeUrl,
}

impl ReferrerPolicy {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "no-referrer" => Self::NoReferrer,
            "origin" => Self::Origin,
            "same-origin" => Self::SameOrigin,
            "unsafe-url" => Self::UnsafeUrl,
            _ => Self::StrictOriginWhenCrossOrigin,
        }
    }

    pub fn header_value(self, from: &ParsedUrl, to: &ParsedUrl) -> Option<String> {
        let same_origin = is_same_origin(from, to);
        let origin_only = format!("{}://{}", from.scheme, from.host);
        let downgrade =
            from.scheme.eq_ignore_ascii_case("https") && to.scheme.eq_ignore_ascii_case("http");
        match self {
            Self::NoReferrer => None,
            Self::Origin => Some(origin_only),
            Self::SameOrigin => {
                if same_origin {
                    Some(from.canonical())
                } else {
                    None
                }
            }
            Self::StrictOriginWhenCrossOrigin => {
                if same_origin {
                    Some(from.canonical())
                } else if downgrade {
                    None
                } else {
                    Some(origin_only)
                }
            }
            Self::UnsafeUrl => Some(from.canonical()),
        }
    }
}

pub fn is_same_origin(a: &ParsedUrl, b: &ParsedUrl) -> bool {
    a.scheme.eq_ignore_ascii_case(&b.scheme)
        && a.host.eq_ignore_ascii_case(&b.host)
        && a.port == b.port
}

pub fn is_mixed_content(page_url: &ParsedUrl, resource_url: &ParsedUrl) -> bool {
    page_url.scheme.eq_ignore_ascii_case("https")
        && resource_url.scheme.eq_ignore_ascii_case("http")
}

/// Validate a cross-origin response against Fetch CORS semantics.
pub fn validate_cors_response(
    request_origin: &str,
    with_credentials: bool,
    response_headers: &[(String, String)],
) -> Result<(), String> {
    let acao = response_headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("access-control-allow-origin"))
        .map(|(_, v)| v.trim());
    let acac = response_headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("access-control-allow-credentials"))
        .is_some_and(|(_, v)| v.trim().eq_ignore_ascii_case("true"));

    let Some(allow) = acao else {
        return Err("missing Access-Control-Allow-Origin header".to_string());
    };
    if allow == "*" {
        if with_credentials {
            return Err("CORS forbids wildcard '*' when credentials are included".to_string());
        }
        return Ok(());
    }
    if allow.eq_ignore_ascii_case(request_origin) {
        if with_credentials && !acac {
            return Err("missing Access-Control-Allow-Credentials: true".to_string());
        }
        return Ok(());
    }
    Err(format!(
        "origin '{request_origin}' not permitted by ACAO '{allow}'"
    ))
}

/// Parsed Content-Security-Policy directive map.
#[derive(Debug, Default, Clone)]
pub struct CspPolicy {
    directives: HashMap<String, Vec<String>>,
}

impl CspPolicy {
    pub fn parse(header_val: &str) -> Self {
        let mut directives = HashMap::new();
        for part in header_val.split(';') {
            let mut toks = part.split_whitespace();
            let Some(name) = toks.next() else { continue };
            let vals: Vec<String> = toks.map(|t| t.to_ascii_lowercase()).collect();
            directives.insert(name.to_ascii_lowercase(), vals);
        }
        Self { directives }
    }

    pub fn allows_resource(
        &self,
        directive: &str,
        page_url: &ParsedUrl,
        res_url: &ParsedUrl,
    ) -> bool {
        let Some(sources) = self
            .directives
            .get(&directive.to_ascii_lowercase())
            .or_else(|| self.directives.get("default-src"))
        else {
            return true;
        };
        if sources.iter().any(|s| s == "'none'") {
            return false;
        }
        for src in sources {
            match src.as_str() {
                "*" => return true,
                "'self'" if is_same_origin(page_url, res_url) => return true,
                "https:" if res_url.scheme.eq_ignore_ascii_case("https") => return true,
                "http:" if res_url.scheme.eq_ignore_ascii_case("http") => return true,
                s if !s.starts_with('\'') => {
                    let clean = s
                        .trim_start_matches("https://")
                        .trim_start_matches("http://")
                        .split('/')
                        .next()
                        .unwrap_or("");
                    let host = res_url.host.to_ascii_lowercase();
                    if let Some(suffix) = clean.strip_prefix("*.") {
                        if host.ends_with(&format!(".{suffix}")) {
                            return true;
                        }
                    } else if host == clean {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    pub fn allows_inline_script(&self) -> bool {
        let Some(sources) = self
            .directives
            .get("script-src")
            .or_else(|| self.directives.get("default-src"))
        else {
            return true;
        };
        sources.iter().any(|s| s == "'unsafe-inline'" || s == "*")
    }
}
