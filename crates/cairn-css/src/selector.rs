//! CSS selector parser, specificity calculation `(id, class/attr/pseudo, type)`, and DOM matcher.

use cairn_dom::{DomDocument, ElementData, NodeId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Specificity {
    pub ids: u32,
    pub classes: u32,
    pub types: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Combinator {
    Descendant,
    Child,
    NextSibling,
    SubsequentSibling,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrOp {
    Exists,
    Equals(String),
    Includes(String),
    StartsWith(String),
    EndsWith(String),
    Contains(String),
    DashMatch(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleSelector {
    pub tag: Option<String>,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub attrs: Vec<(String, AttrOp)>,
    pub pseudo_classes: Vec<String>,
    pub pseudo_element: Option<String>,
}

impl SimpleSelector {
    pub fn specificity(&self) -> Specificity {
        let mut s = Specificity::default();
        if self.id.is_some() {
            s.ids += 1;
        }
        s.classes += self.classes.len() as u32 + self.attrs.len() as u32;
        for pc in &self.pseudo_classes {
            if let Some(inner) = pc.strip_prefix("where(").and_then(|x| x.strip_suffix(')')) {
                let _ = inner;
                continue; // :where() has zero specificity per Selectors L4
            }
            if let Some(inner) = pc
                .strip_prefix("is(")
                .or_else(|| pc.strip_prefix("not("))
                .and_then(|x| x.strip_suffix(')'))
            {
                let max_inner = parse_selector_list(inner)
                    .into_iter()
                    .map(|sel| sel.specificity())
                    .max()
                    .unwrap_or_default();
                s.ids += max_inner.ids;
                s.classes += max_inner.classes;
                s.types += max_inner.types;
            } else {
                s.classes += 1;
            }
        }
        if let Some(tag) = &self.tag
            && tag != "*"
        {
            s.types += 1;
        }
        if self.pseudo_element.is_some() {
            s.types += 1;
        }
        s
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selector {
    /// Sequence of `(simple_selector, combinator_to_previous)`. Last element is the subject.
    pub parts: Vec<(SimpleSelector, Option<Combinator>)>,
}

impl Selector {
    pub fn specificity(&self) -> Specificity {
        self.parts
            .iter()
            .fold(Specificity::default(), |mut acc, (s, _)| {
                let sp = s.specificity();
                acc.ids += sp.ids;
                acc.classes += sp.classes;
                acc.types += sp.types;
                acc
            })
    }

    pub fn pseudo_element(&self) -> Option<&str> {
        self.parts.last()?.0.pseudo_element.as_deref()
    }
}

pub fn specificity(raw_selector: &str) -> Specificity {
    parse_selector_list(raw_selector)
        .into_iter()
        .map(|s| s.specificity())
        .max()
        .unwrap_or_default()
}

pub fn parse_selector_list(raw: &str) -> Vec<Selector> {
    raw.split(',')
        .filter_map(|s| parse_selector(s.trim()))
        .collect()
}

pub fn parse_selector(raw: &str) -> Option<Selector> {
    let mut parts = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    let mut pending_comb: Option<Combinator> = None;

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        match bytes[i] {
            b'>' => {
                pending_comb = Some(Combinator::Child);
                i += 1;
                continue;
            }
            b'+' => {
                pending_comb = Some(Combinator::NextSibling);
                i += 1;
                continue;
            }
            b'~' => {
                pending_comb = Some(Combinator::SubsequentSibling);
                i += 1;
                continue;
            }
            _ => {}
        }
        let start = i;
        let mut paren = 0usize;
        let mut bracket = 0usize;
        while i < bytes.len() {
            match bytes[i] {
                b'(' => paren += 1,
                b')' => paren = paren.saturating_sub(1),
                b'[' => bracket += 1,
                b']' => bracket = bracket.saturating_sub(1),
                b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'+' | b'~' if paren == 0 && bracket == 0 => {
                    break;
                }
                _ => {}
            }
            i += 1;
        }
        let chunk = &raw[start..i];
        if !chunk.is_empty() {
            let simple = parse_simple_selector(chunk);
            let comb = if parts.is_empty() {
                None
            } else {
                Some(pending_comb.take().unwrap_or(Combinator::Descendant))
            };
            parts.push((simple, comb));
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(Selector { parts })
    }
}

pub fn parse_simple_selector(chunk: &str) -> SimpleSelector {
    let mut sel = SimpleSelector {
        tag: None,
        id: None,
        classes: Vec::new(),
        attrs: Vec::new(),
        pseudo_classes: Vec::new(),
        pseudo_element: None,
    };
    let bytes = chunk.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'#' => {
                i += 1;
                let s = i;
                while i < bytes.len() && is_ident_char(bytes[i]) {
                    i += 1;
                }
                if i > s {
                    sel.id = Some(chunk[s..i].to_string());
                }
            }
            b'.' => {
                i += 1;
                let s = i;
                while i < bytes.len() && is_ident_char(bytes[i]) {
                    i += 1;
                }
                if i > s {
                    sel.classes.push(chunk[s..i].to_string());
                }
            }
            b'[' => {
                i += 1;
                let s = i;
                while i < bytes.len() && bytes[i] != b']' {
                    i += 1;
                }
                let inner = chunk[s..i].trim();
                if i < bytes.len() {
                    i += 1;
                }
                if let Some((name, op)) = parse_attr_selector(inner) {
                    sel.attrs.push((name, op));
                }
            }
            b':' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b':' {
                    i += 2;
                    let s = i;
                    while i < bytes.len() && is_ident_char(bytes[i]) {
                        i += 1;
                    }
                    if i > s {
                        sel.pseudo_element = Some(chunk[s..i].to_ascii_lowercase());
                    }
                } else {
                    i += 1;
                    let s = i;
                    let mut paren = 0usize;
                    while i < bytes.len() {
                        if bytes[i] == b'(' {
                            paren += 1;
                        } else if bytes[i] == b')' {
                            paren = paren.saturating_sub(1);
                            i += 1;
                            if paren == 0 {
                                break;
                            }
                            continue;
                        } else if paren == 0 && !is_ident_char(bytes[i]) {
                            break;
                        }
                        i += 1;
                    }
                    if i > s {
                        let pc = chunk[s..i].to_ascii_lowercase();
                        if matches!(pc.as_str(), "before" | "after") {
                            sel.pseudo_element = Some(pc);
                        } else {
                            sel.pseudo_classes.push(pc);
                        }
                    }
                }
            }
            b'*' => {
                sel.tag = Some("*".to_string());
                i += 1;
            }
            _ => {
                let s = i;
                while i < bytes.len() && is_ident_char(bytes[i]) {
                    i += 1;
                }
                if i > s {
                    sel.tag = Some(chunk[s..i].to_ascii_lowercase());
                } else {
                    i += 1;
                }
            }
        }
    }
    sel
}

fn parse_attr_selector(inner: &str) -> Option<(String, AttrOp)> {
    for (sym, ctor) in [
        ("~=", 0u8),
        ("^=", 1),
        ("$=", 2),
        ("*=", 3),
        ("|=", 4),
        ("=", 5),
    ] {
        if let Some((k, v)) = inner.split_once(sym) {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().trim_matches(|c| c == '"' || c == '\'').to_string();
            let op = match ctor {
                0 => AttrOp::Includes(val),
                1 => AttrOp::StartsWith(val),
                2 => AttrOp::EndsWith(val),
                3 => AttrOp::Contains(val),
                4 => AttrOp::DashMatch(val),
                _ => AttrOp::Equals(val),
            };
            return Some((key, op));
        }
    }
    if inner.is_empty() {
        None
    } else {
        Some((inner.to_ascii_lowercase(), AttrOp::Exists))
    }
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')
}

pub fn matches_selector(dom: &DomDocument, node_id: NodeId, sel: &Selector) -> bool {
    if sel.parts.is_empty() {
        return false;
    }
    match_part(dom, node_id, &sel.parts, sel.parts.len() - 1)
}

fn match_part(
    dom: &DomDocument,
    node_id: NodeId,
    parts: &[(SimpleSelector, Option<Combinator>)],
    idx: usize,
) -> bool {
    let (simple, comb) = &parts[idx];
    if !matches_simple(dom, node_id, simple) {
        return false;
    }
    if idx == 0 {
        return true;
    }
    let Some(c) = comb else {
        return true;
    };
    match c {
        Combinator::Child => dom
            .node(node_id)
            .and_then(|n| n.parent)
            .is_some_and(|p| match_part(dom, p, parts, idx - 1)),
        Combinator::Descendant => {
            let mut cur = dom.node(node_id).and_then(|n| n.parent);
            while let Some(p) = cur {
                if match_part(dom, p, parts, idx - 1) {
                    return true;
                }
                cur = dom.node(p).and_then(|n| n.parent);
            }
            false
        }
        Combinator::NextSibling => prev_element_sibling(dom, node_id)
            .is_some_and(|sib| match_part(dom, sib, parts, idx - 1)),
        Combinator::SubsequentSibling => {
            let mut cur = prev_element_sibling(dom, node_id);
            while let Some(sib) = cur {
                if match_part(dom, sib, parts, idx - 1) {
                    return true;
                }
                cur = prev_element_sibling(dom, sib);
            }
            false
        }
    }
}

fn prev_element_sibling(dom: &DomDocument, node_id: NodeId) -> Option<NodeId> {
    let parent = dom.node(node_id)?.parent?;
    let sibs = &dom.node(parent)?.children;
    let pos = sibs.iter().position(|&id| id == node_id)?;
    sibs[..pos]
        .iter()
        .rev()
        .copied()
        .find(|&id| dom.element(id).is_some())
}

fn matches_simple(dom: &DomDocument, node_id: NodeId, sel: &SimpleSelector) -> bool {
    let Some(el) = dom.element(node_id) else {
        return false;
    };
    if let Some(tag) = &sel.tag
        && tag != "*"
        && el.tag != *tag
    {
        return false;
    }
    if let Some(id) = &sel.id
        && el.id() != Some(id.as_str())
    {
        return false;
    }
    for cls in &sel.classes {
        if !el.has_class(cls) {
            return false;
        }
    }
    for (name, op) in &sel.attrs {
        if !matches_attr(el, name, op) {
            return false;
        }
    }
    for pc in &sel.pseudo_classes {
        if !matches_pseudo_class(dom, node_id, el, pc) {
            return false;
        }
    }
    true
}

fn matches_attr(el: &ElementData, name: &str, op: &AttrOp) -> bool {
    let val = el.get_attr(name);
    match op {
        AttrOp::Exists => val.is_some(),
        AttrOp::Equals(want) => val == Some(want.as_str()),
        AttrOp::Includes(want) => val.is_some_and(|v| v.split_whitespace().any(|w| w == want)),
        AttrOp::StartsWith(want) => !want.is_empty() && val.is_some_and(|v| v.starts_with(want)),
        AttrOp::EndsWith(want) => !want.is_empty() && val.is_some_and(|v| v.ends_with(want)),
        AttrOp::Contains(want) => !want.is_empty() && val.is_some_and(|v| v.contains(want)),
        AttrOp::DashMatch(want) => {
            val.is_some_and(|v| v == want || v.starts_with(&format!("{want}-")))
        }
    }
}

fn matches_pseudo_class(dom: &DomDocument, node_id: NodeId, el: &ElementData, pc: &str) -> bool {
    match pc {
        "root" => el.tag == "html",
        "link" | "any-link" => el.tag == "a" && el.has_attr("href"),
        "checked" => el.checked.unwrap_or(false),
        "disabled" => el.disabled,
        "enabled" => {
            !el.disabled && matches!(el.tag.as_str(), "input" | "button" | "select" | "textarea")
        }
        "empty" => dom.node(node_id).is_some_and(|n| n.children.is_empty()),
        "first-child" => element_index_in_parent(dom, node_id).is_some_and(|(idx, _)| idx == 0),
        "last-child" => {
            element_index_in_parent(dom, node_id).is_some_and(|(idx, len)| idx + 1 == len)
        }
        "only-child" => element_index_in_parent(dom, node_id).is_some_and(|(_, len)| len == 1),
        // Non-interactive defaults for stateless style pass (updated during live hit-testing).
        "hover" | "focus" | "active" | "visited" | "focus-visible" => false,
        _ => {
            if let Some(inner) = pc.strip_prefix("not(").and_then(|s| s.strip_suffix(')')) {
                return !parse_selector_list(inner)
                    .iter()
                    .any(|s| matches_selector(dom, node_id, s));
            }
            if let Some(inner) = pc
                .strip_prefix("is(")
                .or_else(|| pc.strip_prefix("where("))
                .and_then(|s| s.strip_suffix(')'))
            {
                return parse_selector_list(inner)
                    .iter()
                    .any(|s| matches_selector(dom, node_id, s));
            }
            if let Some(inner) = pc
                .strip_prefix("nth-child(")
                .and_then(|s| s.strip_suffix(')'))
                && let Some((idx, _)) = element_index_in_parent(dom, node_id)
            {
                return match_nth(idx + 1, inner.trim());
            }
            false
        }
    }
}

fn element_index_in_parent(dom: &DomDocument, node_id: NodeId) -> Option<(usize, usize)> {
    let parent = dom.node(node_id)?.parent?;
    let elems: Vec<NodeId> = dom
        .node(parent)?
        .children
        .iter()
        .copied()
        .filter(|&id| dom.element(id).is_some())
        .collect();
    let idx = elems.iter().position(|&id| id == node_id)?;
    Some((idx, elems.len()))
}

fn match_nth(one_based: usize, expr: &str) -> bool {
    let low = expr.to_ascii_lowercase();
    if low == "odd" {
        return one_based % 2 == 1;
    }
    if low == "even" {
        return one_based.is_multiple_of(2);
    }
    if let Ok(n) = low.parse::<usize>() {
        return one_based == n;
    }
    if let Some((a_raw, b_raw)) = low.split_once('n') {
        let a: i32 = match a_raw.trim() {
            "" | "+" => 1,
            "-" => -1,
            s => s.parse().unwrap_or(0),
        };
        let b: i32 = b_raw.replace(' ', "").parse().unwrap_or(0);
        if a == 0 {
            return b > 0 && one_based as i32 == b;
        }
        let diff = one_based as i32 - b;
        return diff % a == 0 && diff / a >= 0;
    }
    false
}
