//! Independent CSS stylesheet, rule, declaration, `@media`, `@keyframes`, and inline style parser.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    pub name: String,
    pub value: String,
    pub important: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaQuery {
    pub raw: String,
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    pub prefers_dark: Option<bool>,
    pub prefers_reduced_motion: Option<bool>,
    pub only_print: bool,
}

impl MediaQuery {
    pub fn parse(raw: &str) -> Self {
        let low = raw.trim().to_ascii_lowercase();
        let mut mq = Self {
            raw: raw.trim().to_string(),
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
            prefers_dark: None,
            prefers_reduced_motion: None,
            only_print: low == "print" || low.starts_with("print "),
        };
        let mut cursor = 0usize;
        while let Some(open_rel) = low[cursor..].find('(') {
            let start = cursor + open_rel + 1;
            let Some(close_rel) = low[start..].find(')') else {
                break;
            };
            let expr = low[start..start + close_rel].trim();
            cursor = start + close_rel + 1;
            if let Some((k, v)) = expr.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "min-width" => mq.min_width = parse_media_px(val),
                    "max-width" => mq.max_width = parse_media_px(val),
                    "min-height" => mq.min_height = parse_media_px(val),
                    "max-height" => mq.max_height = parse_media_px(val),
                    "prefers-color-scheme" => {
                        mq.prefers_dark = Some(val == "dark");
                    }
                    "prefers-reduced-motion" => {
                        mq.prefers_reduced_motion = Some(val == "reduce");
                    }
                    _ => {}
                }
            }
        }
        mq
    }

    pub fn matches(&self, viewport_w: f32, viewport_h: f32, dark_mode: bool) -> bool {
        if self.only_print {
            return false;
        }
        if let Some(min_w) = self.min_width
            && viewport_w < min_w
        {
            return false;
        }
        if let Some(max_w) = self.max_width
            && viewport_w > max_w
        {
            return false;
        }
        if let Some(min_h) = self.min_height
            && viewport_h < min_h
        {
            return false;
        }
        if let Some(max_h) = self.max_height
            && viewport_h > max_h
        {
            return false;
        }
        if let Some(pd) = self.prefers_dark
            && pd != dark_mode
        {
            return false;
        }
        true
    }
}

fn parse_media_px(raw: &str) -> Option<f32> {
    let s = raw.trim().to_ascii_lowercase();
    if let Some(n) = s.strip_suffix("px") {
        n.trim().parse().ok()
    } else if let Some(n) = s.strip_suffix("rem").or_else(|| s.strip_suffix("em")) {
        n.trim().parse::<f32>().ok().map(|v| v * 16.0)
    } else {
        s.parse().ok()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub selectors: Vec<String>,
    pub declarations: Vec<Declaration>,
    pub media: Option<MediaQuery>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AtRule {
    Keyframes { name: String, body: String },
    FontFace { body: String },
    Import { url: String },
    Other { header: String, body: String },
}

#[derive(Debug, Clone, Default)]
pub struct Stylesheet {
    pub rules: Vec<Rule>,
    pub at_rules: Vec<AtRule>,
}

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let bytes = css.as_bytes();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            let ch = css[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            if b == b'\\' && i + ch.len_utf8() < bytes.len() {
                i += ch.len_utf8();
                let esc = css[i..].chars().next().unwrap_or(' ');
                out.push(esc);
                i += esc.len_utf8();
            } else {
                if b == q {
                    quote = None;
                }
                i += ch.len_utf8();
            }
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push(' ');
            continue;
        }
        let ch = css[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn parse_stylesheet(css: &str) -> Stylesheet {
    let clean = strip_comments(css);
    let mut sheet = Stylesheet::default();
    parse_block(&clean, None, &mut sheet);
    sheet
}

fn parse_block(input: &str, active_media: Option<MediaQuery>, sheet: &mut Stylesheet) {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        // Statement at-rule like @import ...;
        if bytes[i] == b'@' {
            let hdr_start = i;
            while i < bytes.len() && bytes[i] != b'{' && bytes[i] != b';' {
                i += 1;
            }
            let header = input[hdr_start..i].trim().to_string();
            if i < bytes.len() && bytes[i] == b';' {
                i += 1;
                if let Some(rest) = header.strip_prefix("@import") {
                    let url = rest
                        .trim()
                        .trim_start_matches("url(")
                        .trim_end_matches(')')
                        .trim_matches(|c| c == '"' || c == '\'')
                        .to_string();
                    if !url.is_empty() {
                        sheet.at_rules.push(AtRule::Import { url });
                    }
                }
                continue;
            }
            let Some((body, next_i)) = take_balanced_braces(input, i) else {
                break;
            };
            i = next_i;
            let h_low = header.to_ascii_lowercase();
            if let Some(rest) = h_low.strip_prefix("@media") {
                let mq = MediaQuery::parse(rest);
                parse_block(&body, Some(mq), sheet);
            } else if h_low.starts_with("@supports") {
                parse_block(&body, active_media.clone(), sheet);
            } else if h_low.starts_with("@keyframes") {
                let name = header.split_whitespace().nth(1).unwrap_or("").to_string();
                sheet.at_rules.push(AtRule::Keyframes { name, body });
            } else if h_low.starts_with("@font-face") {
                sheet.at_rules.push(AtRule::FontFace { body });
            } else {
                sheet.at_rules.push(AtRule::Other { header, body });
            }
            continue;
        }

        let sel_start = i;
        while i < bytes.len() && bytes[i] != b'{' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let sel_raw = input[sel_start..i].trim();
        let Some((body, next_i)) = take_balanced_braces(input, i) else {
            break;
        };
        i = next_i;

        let selectors: Vec<String> = split_top_level(sel_raw, b',')
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let declarations = parse_declarations(&body);
        if !selectors.is_empty() && !declarations.is_empty() {
            sheet.rules.push(Rule {
                selectors,
                declarations,
                media: active_media.clone(),
            });
        }
    }
}

fn take_balanced_braces(input: &str, open_idx: usize) -> Option<(String, usize)> {
    let bytes = input.as_bytes();
    if bytes.get(open_idx) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut i = open_idx;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some((input[open_idx + 1..i].to_string(), i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

pub fn parse_inline_style(style_attr: &str) -> Vec<Declaration> {
    parse_declarations(&strip_comments(style_attr))
}

fn parse_declarations(body: &str) -> Vec<Declaration> {
    let mut out = Vec::new();
    for raw_decl in split_top_level(body, b';') {
        let d = raw_decl.trim();
        if d.is_empty() {
            continue;
        }
        let Some((name_raw, val_raw)) = d.split_once(':') else {
            continue;
        };
        let name = if name_raw.trim().starts_with("--") {
            name_raw.trim().to_string()
        } else {
            name_raw.trim().to_ascii_lowercase()
        };
        if name.is_empty() {
            continue;
        }
        let mut val = val_raw.trim().to_string();
        let mut important = false;
        if let Some(idx) = val.to_ascii_lowercase().rfind("!important") {
            let tail = val[idx + 10..].trim();
            if tail.is_empty() {
                important = true;
                val = val[..idx].trim().to_string();
            }
        }
        if !val.is_empty() {
            out.push(Declaration {
                name,
                value: val,
                important,
            });
        }
    }
    out
}

fn split_top_level(input: &str, delim: u8) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut start = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            x if x == delim && paren == 0 && bracket == 0 => {
                out.push(&input[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start <= input.len() {
        out.push(&input[start..]);
    }
    out
}
