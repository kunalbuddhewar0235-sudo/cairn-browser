//! Local, zero-telemetry phishing, Unicode homograph, punycode, and lookalike detection.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhishingFlag {
    PunycodeIdn,
    MixedScriptHomograph,
    UserInfoSpoof,
    BrandLookalike,
    DeceptiveLoginSubdomain,
    PlaintextHttpSensitive,
}

impl PhishingFlag {
    pub fn description(self) -> &'static str {
        match self {
            Self::PunycodeIdn => "Internationalized punycode domain (xn--) — verify real site name",
            Self::MixedScriptHomograph => {
                "Mixed Unicode scripts detected (homograph spoofing risk)"
            }
            Self::UserInfoSpoof => {
                "URL contains '@' userinfo before host (deceptive redirect risk)"
            }
            Self::BrandLookalike => "Domain closely resembles a commonly impersonated brand",
            Self::DeceptiveLoginSubdomain => {
                "Subdomain mentions brand/login terms on unrelated host"
            }
            Self::PlaintextHttpSensitive => "Unencrypted HTTP connection on a login/payment page",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhishingAssessment {
    pub high_risk: bool,
    pub flags: Vec<PhishingFlag>,
    pub warning: Option<String>,
}

const HIGH_VALUE_BRANDS: &[&str] = &[
    "google.com",
    "youtube.com",
    "github.com",
    "microsoft.com",
    "apple.com",
    "amazon.com",
    "paypal.com",
    "facebook.com",
    "instagram.com",
    "whatsapp.com",
    "netflix.com",
    "discord.com",
    "cloudflare.com",
];

fn char_script(c: char) -> u8 {
    let cp = c as u32;
    if c.is_ascii_alphabetic() {
        1 // Latin
    } else if (0x0400..=0x04FF).contains(&cp) {
        2 // Cyrillic
    } else if (0x0370..=0x03FF).contains(&cp) {
        3 // Greek
    } else {
        0 // Neutral / digit / hyphen / other
    }
}

fn edit_distance_le_1(a: &str, b: &str) -> bool {
    if a == b {
        return false;
    }
    let ab: Vec<char> = a.chars().collect();
    let bb: Vec<char> = b.chars().collect();
    if ab.len().abs_diff(bb.len()) > 1 {
        return false;
    }
    let (mut i, mut j, mut edits) = (0usize, 0usize, 0usize);
    while i < ab.len() && j < bb.len() {
        if ab[i] == bb[j] {
            i += 1;
            j += 1;
        } else {
            edits += 1;
            if edits > 1 {
                return false;
            }
            if ab.len() > bb.len() {
                i += 1;
            } else if bb.len() > ab.len() {
                j += 1;
            } else {
                i += 1;
                j += 1;
            }
        }
    }
    if i < ab.len() || j < bb.len() {
        edits += 1;
    }
    edits == 1
}

/// Evaluate a URL strictly locally without transmitting browsing history anywhere.
pub fn inspect_phishing_risk(raw_url: &str) -> PhishingAssessment {
    let trimmed = raw_url.trim();
    let low = trimmed.to_ascii_lowercase();
    let mut flags = Vec::new();

    let (scheme, rest) = if let Some(r) = low.strip_prefix("https://") {
        ("https", r)
    } else if let Some(r) = low.strip_prefix("http://") {
        ("http", r)
    } else {
        return PhishingAssessment {
            high_risk: false,
            flags,
            warning: None,
        };
    };

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let path_q = &rest[authority.len()..];

    let host_port = if let Some((_userinfo, after)) = authority.rsplit_once('@') {
        flags.push(PhishingFlag::UserInfoSpoof);
        after
    } else {
        authority
    };
    let host = host_port
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches('.');

    if host.contains("xn--") {
        flags.push(PhishingFlag::PunycodeIdn);
    }

    for label in host.split('.') {
        let mut saw_latin = false;
        let mut saw_other = false;
        for ch in label.chars() {
            match char_script(ch) {
                1 => saw_latin = true,
                2 | 3 => saw_other = true,
                _ => {}
            }
        }
        if saw_latin && saw_other {
            flags.push(PhishingFlag::MixedScriptHomograph);
            break;
        }
    }

    let labels: Vec<&str> = host.split('.').collect();
    let reg_domain = if labels.len() >= 2 {
        format!("{}.{}", labels[labels.len() - 2], labels[labels.len() - 1])
    } else {
        host.to_string()
    };
    let reg_stem = reg_domain.split('.').next().unwrap_or("");

    for &brand in HIGH_VALUE_BRANDS {
        let brand_stem = brand.split('.').next().unwrap_or("");
        if reg_domain == brand || host.ends_with(&format!(".{brand}")) {
            continue;
        }
        if edit_distance_le_1(reg_stem, brand_stem) && reg_stem.len() >= 5 {
            flags.push(PhishingFlag::BrandLookalike);
            break;
        }
        let sub_prefix = host.strip_suffix(&format!(".{reg_domain}")).unwrap_or("");
        if !sub_prefix.is_empty()
            && sub_prefix.contains(brand_stem)
            && (host.contains("login")
                || host.contains("verify")
                || host.contains("signin")
                || host.contains("account")
                || path_q.contains("login")
                || path_q.contains("signin"))
        {
            flags.push(PhishingFlag::DeceptiveLoginSubdomain);
            break;
        }
    }

    if scheme == "http"
        && (path_q.contains("login")
            || path_q.contains("signin")
            || path_q.contains("password")
            || path_q.contains("checkout")
            || path_q.contains("payment"))
    {
        flags.push(PhishingFlag::PlaintextHttpSensitive);
    }

    let high_risk = flags.iter().any(|f| {
        matches!(
            f,
            PhishingFlag::MixedScriptHomograph
                | PhishingFlag::UserInfoSpoof
                | PhishingFlag::BrandLookalike
                | PhishingFlag::DeceptiveLoginSubdomain
        )
    });
    let warning = if flags.is_empty() {
        None
    } else {
        Some(
            flags
                .iter()
                .map(|f| f.description())
                .collect::<Vec<_>>()
                .join(" • "),
        )
    };
    PhishingAssessment {
        high_risk,
        flags,
        warning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_homograph_userinfo_lookalike_and_allows_legit_sites() {
        assert!(!inspect_phishing_risk("https://github.com/login").high_risk);
        assert!(
            inspect_phishing_risk("https://stradagame.com/")
                .flags
                .is_empty()
        );

        let homograph = inspect_phishing_risk("https://pаypal.com/signin"); // Cyrillic 'а'
        assert!(homograph.high_risk);
        assert!(
            homograph
                .flags
                .contains(&PhishingFlag::MixedScriptHomograph)
        );

        let userinfo = inspect_phishing_risk("https://google.com@evil.example/login");
        assert!(userinfo.high_risk);
        assert!(userinfo.flags.contains(&PhishingFlag::UserInfoSpoof));

        let typo = inspect_phishing_risk("https://paypa1.com/");
        assert!(typo.high_risk);
        assert!(typo.flags.contains(&PhishingFlag::BrandLookalike));

        let puny = inspect_phishing_risk("https://xn--pple-43d.com/");
        assert!(puny.flags.contains(&PhishingFlag::PunycodeIdn));

        let http_login = inspect_phishing_risk("http://example.org/login");
        assert!(
            http_login
                .flags
                .contains(&PhishingFlag::PlaintextHttpSensitive)
        );
    }
}
