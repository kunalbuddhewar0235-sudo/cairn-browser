//! Independent HTML5 tokenizer & tree builder with standards-oriented error recovery.
//!
//! Zero Servo / zero html5ever / zero external crates — pure safe Rust.

use crate::entities::decode_entities;
use crate::node::{DomDocument, NodeData, NodeId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptTag {
    pub node: NodeId,
    pub src: Option<String>,
    pub script_type: String,
    pub is_module: bool,
    pub is_defer: bool,
    pub is_async: bool,
    pub inline_code: String,
}

#[derive(Debug)]
pub struct ParsedDocument {
    pub dom: DomDocument,
    pub title: String,
    pub stylesheets: Vec<String>,
    pub inline_styles: Vec<String>,
    pub scripts: Vec<ScriptTag>,
}

#[derive(Debug, Clone)]
enum Token {
    Doctype {
        name: String,
    },
    StartTag {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    EndTag {
        name: String,
    },
    Comment(String),
    Text(String),
}

fn is_void_element(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn is_raw_text_element(tag: &str) -> bool {
    matches!(
        tag,
        "script" | "style" | "textarea" | "title" | "xmp" | "iframe" | "noembed"
    )
}

fn is_head_element(tag: &str) -> bool {
    matches!(
        tag,
        "meta" | "link" | "title" | "style" | "base" | "noscript"
    )
}

/// Tokenize HTML5 input with raw-text handling, duplicate-attr dedup, and entity decoding.
fn tokenize(html: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let bytes = html.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'<' {
                i += 1;
            }
            let raw = &html[start..i];
            if !raw.is_empty() {
                tokens.push(Token::Text(decode_entities(raw)));
            }
            continue;
        }

        // Comment <!-- ... -->
        if html[i..].starts_with("<!--") {
            let body_start = i + 4;
            if let Some(rel_end) = html[body_start..].find("-->") {
                tokens.push(Token::Comment(
                    html[body_start..body_start + rel_end].to_string(),
                ));
                i = body_start + rel_end + 3;
            } else {
                tokens.push(Token::Comment(html[body_start..].to_string()));
                i = bytes.len();
            }
            continue;
        }

        // DOCTYPE <!DOCTYPE ...>
        if bytes.len() >= i + 9 && bytes[i..i + 9].eq_ignore_ascii_case(b"<!doctype") {
            let end = html[i..].find('>').map(|r| i + r).unwrap_or(bytes.len());
            let inner = html[i + 9..end].trim();
            let name = inner
                .split_whitespace()
                .next()
                .unwrap_or("html")
                .to_ascii_lowercase();
            tokens.push(Token::Doctype { name });
            i = (end + 1).min(bytes.len());
            continue;
        }

        // Stray declaration <! ... > or processing instruction <? ... >
        if i + 1 < bytes.len() && (bytes[i + 1] == b'!' || bytes[i + 1] == b'?') {
            let end = html[i..].find('>').map(|r| i + r).unwrap_or(bytes.len());
            tokens.push(Token::Comment(html[i + 1..end].to_string()));
            i = (end + 1).min(bytes.len());
            continue;
        }

        // End tag </tag>
        if i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            let name_start = i + 2;
            let mut j = name_start;
            while j < bytes.len()
                && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'-' || bytes[j] == b':')
            {
                j += 1;
            }
            if j == name_start {
                // HTML5 recovery: treat malformed "</" as bogus comment or text.
                let end = html[i..].find('>').map(|r| i + r + 1).unwrap_or(i + 2);
                if end > i + 2 {
                    tokens.push(Token::Comment(html[i + 2..end - 1].to_string()));
                } else {
                    tokens.push(Token::Text("</".to_string()));
                }
                i = end.min(bytes.len());
                continue;
            }
            let name = html[name_start..j].to_ascii_lowercase();
            let end = html[j..]
                .find('>')
                .map(|r| j + r + 1)
                .unwrap_or(bytes.len());
            tokens.push(Token::EndTag { name });
            i = end;
            continue;
        }

        // Start tag <tag attr="val" ...>
        let name_start = i + 1;
        if name_start >= bytes.len() || !bytes[name_start].is_ascii_alphabetic() {
            tokens.push(Token::Text("<".to_string()));
            i += 1;
            continue;
        }
        let mut j = name_start;
        while j < bytes.len()
            && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'-' || bytes[j] == b':')
        {
            j += 1;
        }
        let tag_name = html[name_start..j].to_ascii_lowercase();
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;

        loop {
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
            if bytes[j] == b'>' {
                j += 1;
                break;
            }
            if bytes[j] == b'/' {
                j += 1;
                if j < bytes.len() && bytes[j] == b'>' {
                    self_closing = true;
                    j += 1;
                    break;
                }
                continue;
            }
            let an_start = j;
            while j < bytes.len()
                && !bytes[j].is_ascii_whitespace()
                && !matches!(bytes[j], b'=' | b'>' | b'/')
            {
                j += 1;
            }
            let attr_name = html[an_start..j].to_ascii_lowercase();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let attr_val = if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= bytes.len() {
                    String::new()
                } else if bytes[j] == b'"' || bytes[j] == b'\'' {
                    let quote = bytes[j];
                    j += 1;
                    let v_start = j;
                    while j < bytes.len() && bytes[j] != quote {
                        j += 1;
                    }
                    let v = decode_entities(&html[v_start..j]);
                    if j < bytes.len() {
                        j += 1;
                    }
                    v
                } else {
                    let v_start = j;
                    while j < bytes.len() && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>' {
                        j += 1;
                    }
                    decode_entities(&html[v_start..j])
                }
            } else {
                String::new()
            };
            // HTML5 §13.2.5.33: keep only the first occurrence of duplicate attributes.
            if !attr_name.is_empty() && !attrs.iter().any(|(k, _)| k == &attr_name) {
                attrs.push((attr_name, attr_val));
            }
        }

        i = j;
        let void_or_sc = self_closing && is_void_element(&tag_name);
        tokens.push(Token::StartTag {
            name: tag_name.clone(),
            attrs,
            self_closing,
        });

        // Raw-text elements consume verbatim until matching case-insensitive closing tag.
        if !void_or_sc && is_raw_text_element(&tag_name) && !is_void_element(&tag_name) {
            let needle = format!("</{tag_name}");
            let mut scan = i;
            let mut close_pos = None;
            while scan < bytes.len() {
                if bytes[scan] == b'<'
                    && scan.saturating_add(needle.len()) <= bytes.len()
                    && bytes[scan..scan + needle.len()].eq_ignore_ascii_case(needle.as_bytes())
                {
                    let after = scan + needle.len();
                    if after >= bytes.len()
                        || bytes[after].is_ascii_whitespace()
                        || bytes[after] == b'>'
                        || bytes[after] == b'/'
                    {
                        close_pos = Some(scan);
                        break;
                    }
                }
                scan += 1;
            }
            let end_raw = close_pos.unwrap_or(bytes.len());
            let raw = &html[i..end_raw];
            if !raw.is_empty() {
                let text = if matches!(tag_name.as_str(), "title" | "textarea") {
                    decode_entities(raw)
                } else {
                    raw.to_string()
                };
                tokens.push(Token::Text(text));
            }
            if let Some(cp) = close_pos {
                let gt = html[cp..]
                    .find('>')
                    .map(|r| cp + r + 1)
                    .unwrap_or(bytes.len());
                tokens.push(Token::EndTag { name: tag_name });
                i = gt;
            } else {
                i = bytes.len();
            }
        }
    }

    tokens
}

/// Parse a full HTML5 document with implicit `html`/`head`/`body` synthesis and tag recovery.
pub fn parse_html(html: &str) -> ParsedDocument {
    let tokens = tokenize(html);
    let mut dom = DomDocument::new();
    let mut html_id: Option<NodeId> = None;
    let mut head_id: Option<NodeId> = None;
    let mut body_id: Option<NodeId> = None;
    let mut stack: Vec<(String, NodeId)> = Vec::new();
    let mut seen_head_close = false;

    let ensure_html = |dom: &mut DomDocument, html_id: &mut Option<NodeId>| -> NodeId {
        if let Some(id) = *html_id {
            id
        } else {
            let id = dom.create_element("html", Vec::new());
            dom.append_child(dom.root, id);
            *html_id = Some(id);
            id
        }
    };

    let ensure_head = |dom: &mut DomDocument,
                       html_id: &mut Option<NodeId>,
                       head_id: &mut Option<NodeId>|
     -> NodeId {
        if let Some(id) = *head_id {
            id
        } else {
            let h = ensure_html(dom, html_id);
            let id = dom.create_element("head", Vec::new());
            dom.append_child(h, id);
            *head_id = Some(id);
            id
        }
    };

    let ensure_body = |dom: &mut DomDocument,
                       html_id: &mut Option<NodeId>,
                       head_id: &mut Option<NodeId>,
                       body_id: &mut Option<NodeId>|
     -> NodeId {
        if let Some(id) = *body_id {
            id
        } else {
            let h = ensure_html(dom, html_id);
            let _ = ensure_head(dom, html_id, head_id);
            let id = dom.create_element("body", Vec::new());
            dom.append_child(h, id);
            *body_id = Some(id);
            id
        }
    };

    for tok in tokens {
        match tok {
            Token::Doctype { name } => {
                if html_id.is_none() {
                    let dt = dom.create_doctype(name);
                    dom.append_child(dom.root, dt);
                }
            }
            Token::Comment(text) => {
                let target = stack
                    .last()
                    .map(|(_, id)| *id)
                    .or(body_id)
                    .or(head_id)
                    .unwrap_or(dom.root);
                let c = dom.create_comment(text);
                dom.append_child(target, c);
            }
            Token::Text(text) => {
                if text.trim().is_empty() && stack.is_empty() {
                    continue;
                }
                let target = if let Some((top_tag, top_id)) = stack.last() {
                    if top_tag == "html" && text.trim().is_empty() {
                        continue;
                    }
                    *top_id
                } else {
                    ensure_body(&mut dom, &mut html_id, &mut head_id, &mut body_id)
                };
                dom.append_text(target, &text);
            }
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => {
                if name == "html" {
                    let h = ensure_html(&mut dom, &mut html_id);
                    for (k, v) in attrs {
                        if !dom.element(h).is_some_and(|e| e.has_attr(&k)) {
                            dom.set_attribute(h, &k, v);
                        }
                    }
                    if stack.is_empty() {
                        stack.push(("html".to_string(), h));
                    }
                    continue;
                }
                if name == "head" {
                    let hd = ensure_head(&mut dom, &mut html_id, &mut head_id);
                    stack.push(("head".to_string(), hd));
                    continue;
                }
                if name == "body" {
                    seen_head_close = true;
                    while let Some((t, _)) = stack.last() {
                        if t == "head" {
                            stack.pop();
                        } else {
                            break;
                        }
                    }
                    let bd = ensure_body(&mut dom, &mut html_id, &mut head_id, &mut body_id);
                    for (k, v) in attrs {
                        if !dom.element(bd).is_some_and(|e| e.has_attr(&k)) {
                            dom.set_attribute(bd, &k, v);
                        }
                    }
                    stack.push(("body".to_string(), bd));
                    continue;
                }

                // Auto-close optional tags per HTML5 tree construction rules.
                auto_close_for_start(&mut stack, &name);

                let in_head_context = stack.iter().any(|(t, _)| t == "head");
                let parent = if is_head_element(&name) && !seen_head_close && body_id.is_none() {
                    ensure_head(&mut dom, &mut html_id, &mut head_id)
                } else if in_head_context && !is_head_element(&name) && name != "script" {
                    // Implicitly leave <head> and enter <body> when body content appears.
                    seen_head_close = true;
                    while let Some((t, _)) = stack.last() {
                        if t == "head" {
                            stack.pop();
                        } else {
                            break;
                        }
                    }
                    let bd = ensure_body(&mut dom, &mut html_id, &mut head_id, &mut body_id);
                    stack.push(("body".to_string(), bd));
                    bd
                } else if let Some((_, id)) = stack.last() {
                    *id
                } else if is_head_element(&name) && !seen_head_close {
                    ensure_head(&mut dom, &mut html_id, &mut head_id)
                } else {
                    let bd = ensure_body(&mut dom, &mut html_id, &mut head_id, &mut body_id);
                    stack.push(("body".to_string(), bd));
                    bd
                };

                let el_id = dom.create_element(name.clone(), attrs);
                dom.append_child(parent, el_id);
                if !is_void_element(&name) && !self_closing {
                    stack.push((name, el_id));
                }
            }
            Token::EndTag { name } => {
                if name == "head" {
                    seen_head_close = true;
                }
                if name == "p" && !stack.iter().any(|(t, _)| t == "p") {
                    // HTML5: unmatched </p> generates an empty <p></p> element.
                    let parent = stack.last().map(|(_, id)| *id).unwrap_or_else(|| {
                        ensure_body(&mut dom, &mut html_id, &mut head_id, &mut body_id)
                    });
                    let p = dom.create_element("p", Vec::new());
                    dom.append_child(parent, p);
                    continue;
                }
                // Match nearest open tag on stack (recovers cleanly from misnested tags like <b><i></b></i>).
                if let Some(pos) = stack.iter().rposition(|(t, _)| t == &name) {
                    stack.truncate(pos);
                }
            }
        }
    }

    let _ = ensure_body(&mut dom, &mut html_id, &mut head_id, &mut body_id);
    dom.drain_mutations();

    let title = dom.title();
    let mut stylesheets = Vec::new();
    let mut inline_styles = Vec::new();
    let mut scripts = Vec::new();

    for id in dom.descendants(dom.root) {
        let Some(el) = dom.element(id) else {
            continue;
        };
        match el.tag.as_str() {
            "link" => {
                let is_css = el.get_attr("rel").is_some_and(|r| {
                    r.split_whitespace()
                        .any(|w| w.eq_ignore_ascii_case("stylesheet"))
                });
                if is_css && let Some(href) = el.get_attr("href").filter(|h| !h.trim().is_empty()) {
                    stylesheets.push(href.trim().to_string());
                }
            }
            "style" => {
                let raw = raw_children_text(&dom, id);
                if !raw.trim().is_empty() {
                    inline_styles.push(raw);
                }
            }
            "script" => {
                let script_type = el
                    .get_attr("type")
                    .unwrap_or("text/javascript")
                    .trim()
                    .to_ascii_lowercase();
                let is_module = script_type == "module";
                scripts.push(ScriptTag {
                    node: id,
                    src: el
                        .get_attr("src")
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty()),
                    is_defer: el.has_attr("defer"),
                    is_async: el.has_attr("async"),
                    inline_code: raw_children_text(&dom, id),
                    script_type,
                    is_module,
                });
            }
            _ => {}
        }
    }

    ParsedDocument {
        dom,
        title,
        stylesheets,
        inline_styles,
        scripts,
    }
}

/// Parse an HTML fragment (e.g. for `innerHTML`) into a `DocumentFragment` node.
pub fn parse_html_fragment(dom: &mut DomDocument, html: &str) -> NodeId {
    let frag = dom.create_fragment();
    let tokens = tokenize(html);
    let mut stack: Vec<(String, NodeId)> = vec![("#fragment".to_string(), frag)];
    for tok in tokens {
        match tok {
            Token::Text(t) => {
                if let Some((_, pid)) = stack.last() {
                    dom.append_text(*pid, &t);
                }
            }
            Token::Comment(c) => {
                if let Some((_, pid)) = stack.last() {
                    let cid = dom.create_comment(c);
                    dom.append_child(*pid, cid);
                }
            }
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => {
                auto_close_for_start(&mut stack, &name);
                let parent = stack.last().map(|(_, id)| *id).unwrap_or(frag);
                let el = dom.create_element(name.clone(), attrs);
                dom.append_child(parent, el);
                if !is_void_element(&name) && !self_closing {
                    stack.push((name, el));
                }
            }
            Token::EndTag { name } => {
                if let Some(pos) = stack.iter().rposition(|(t, _)| t == &name)
                    && pos > 0
                {
                    stack.truncate(pos);
                }
            }
            Token::Doctype { .. } => {}
        }
    }
    frag
}

fn auto_close_for_start(stack: &mut Vec<(String, NodeId)>, next: &str) {
    let closes_p = matches!(
        next,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "details"
            | "div"
            | "dl"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hgroup"
            | "hr"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "ul"
    );
    if closes_p
        && let Some((top, _)) = stack.last()
        && top == "p"
    {
        stack.pop();
    }
    if next == "li"
        && let Some((top, _)) = stack.last()
        && top == "li"
    {
        stack.pop();
    }
    if matches!(next, "dt" | "dd")
        && let Some((top, _)) = stack.last()
        && matches!(top.as_str(), "dt" | "dd")
    {
        stack.pop();
    }
    if matches!(next, "td" | "th")
        && let Some((top, _)) = stack.last()
        && matches!(top.as_str(), "td" | "th")
    {
        stack.pop();
    }
    if next == "tr" {
        while let Some((top, _)) = stack.last() {
            if matches!(top.as_str(), "td" | "th" | "tr") {
                stack.pop();
            } else {
                break;
            }
        }
    }
    if next == "option"
        && let Some((top, _)) = stack.last()
        && top == "option"
    {
        stack.pop();
    }
}

fn raw_children_text(dom: &DomDocument, id: NodeId) -> String {
    let mut out = String::new();
    if let Some(node) = dom.node(id) {
        for &c in &node.children {
            if let Some(NodeData::Text(t)) = dom.node(c).map(|n| &n.data) {
                out.push_str(t);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{DomEvent, EventRegistry};
    use crate::node::{
        CustomElementRegistry, MutationObserverOptions, MutationObserverRegistry, ShadowMode,
    };

    #[test]
    fn parses_html5_with_implicit_structure_and_error_recovery() {
        let html = r#"<!doctype html><title>Hello &amp; World</title><p>First<p>Second<div><b><i>Bold</b></div><img src="x.png" alt="a" alt="b">"#;
        let parsed = parse_html(html);
        assert_eq!(parsed.title, "Hello & World");
        assert!(parsed.dom.head().is_some());
        assert!(parsed.dom.body().is_some());
        let ps = parsed.dom.get_elements_by_tag_name("p");
        assert_eq!(ps.len(), 2);
        assert_eq!(parsed.dom.text_content(ps[0]), "First");
        assert_eq!(parsed.dom.text_content(ps[1]), "Second");
        let img = parsed.dom.get_elements_by_tag_name("img")[0];
        assert_eq!(parsed.dom.element(img).unwrap().get_attr("alt"), Some("a"));
    }

    #[test]
    fn event_propagation_capture_bubble_and_stop() {
        let parsed = parse_html(r#"<div id="outer"><button id="inner">Go</button></div>"#);
        let outer = parsed.dom.get_element_by_id("outer").unwrap();
        let inner = parsed.dom.get_element_by_id("inner").unwrap();
        let mut reg = EventRegistry::new();
        reg.add_event_listener(outer, "click", true, false, 1);
        reg.add_event_listener(inner, "click", false, true, 2);
        reg.add_event_listener(outer, "click", false, false, 3);

        let mut log = Vec::new();
        let mut ev = DomEvent::new("click", inner, true, true);
        let not_prevented = reg.dispatch(&parsed.dom, &mut ev, |e, cb| {
            log.push(cb);
            if cb == 2 {
                e.prevent_default();
            }
        });
        assert_eq!(log, vec![1, 2, 3]);
        assert!(!not_prevented);
        // `once` listener (cb=2) removed after first dispatch
        let mut log2 = Vec::new();
        let mut ev2 = DomEvent::new("click", inner, true, true);
        reg.dispatch(&parsed.dom, &mut ev2, |_, cb| log2.push(cb));
        assert_eq!(log2, vec![1, 3]);
    }

    #[test]
    fn shadow_dom_custom_elements_observers_and_forms() {
        let parsed = parse_html(
            r#"<form id="f"><input name="email" type="email" value="bad" required><input name="ok" type="checkbox" checked></form><my-card id="c"></my-card>"#,
        );
        let mut dom = parsed.dom;
        let email = dom.get_elements_by_tag_name("input")[0];
        assert!(!dom.check_validity(email).valid);
        dom.set_attribute(email, "value", "user@example.com");
        assert!(dom.check_validity(email).valid);
        let form = dom.get_element_by_id("f").unwrap();
        let data = dom.form_data(form);
        assert!(data.contains(&("email".into(), "user@example.com".into())));
        assert!(data.contains(&("ok".into(), "on".into())));

        let card = dom.get_element_by_id("c").unwrap();
        let sr = dom.attach_shadow(card, ShadowMode::Open).unwrap();
        let mut obs = MutationObserverRegistry::new();
        let oid = obs.observe(
            card,
            MutationObserverOptions {
                attributes: true,
                attribute_old_value: true,
                ..Default::default()
            },
        );
        dom.set_attribute(card, "data-state", "open");
        dom.flush_observers(&mut obs);
        let recs = obs.take_records(oid);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].attribute_name.as_deref(), Some("data-state"));
        assert!(dom.shadow_root(card) == Some(sr));

        let mut ce = CustomElementRegistry::new();
        assert!(ce.define("bad", "X").is_err());
        assert!(ce.define("my-card", "MyCard").is_ok());
        assert!(ce.is_defined("my-card"));
        let parsed = parse_html(
            r#"<!doctype html><script>if (x < 1) { let s = "—©🚀"; }</script><p>ok</p>"#,
        );
        assert_eq!(parsed.scripts.len(), 1);
        assert!(parsed.scripts[0].inline_code.contains("—©🚀"));
        assert!(!parsed.dom.get_elements_by_tag_name("p").is_empty());
    }
}
