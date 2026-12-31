//! CSS cascade, inheritance, custom properties (`--*` / `var()`), UA stylesheet,
//! shorthand expansion, colors, lengths, transforms, transitions/animations & computed style.

use std::collections::HashMap;

use cairn_dom::{DomDocument, NodeData, NodeId};

use crate::parser::{Stylesheet, parse_inline_style, parse_stylesheet};
use crate::selector::{Specificity, matches_selector, parse_selector_list};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };
    pub const BLACK: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    pub const LINK_BLUE: Self = Self {
        r: 96,
        g: 165,
        b: 250,
        a: 255,
    };

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    Auto,
    Px(f32),
    Percent(f32),
    Vw(f32),
    Vh(f32),
    Zero,
}

impl Length {
    pub fn to_px(self, containing: f32, viewport_w: f32, viewport_h: f32) -> Option<f32> {
        match self {
            Self::Auto => None,
            Self::Zero => Some(0.0),
            Self::Px(v) => Some(v),
            Self::Percent(p) => Some(containing * p / 100.0),
            Self::Vw(v) => Some(viewport_w * v / 100.0),
            Self::Vh(v) => Some(viewport_h * v / 100.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EdgeSizes {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Display {
    #[default]
    Block,
    Inline,
    InlineBlock,
    Flex,
    Grid,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Position {
    #[default]
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlexDirection {
    #[default]
    Row,
    Column,
    RowReverse,
    ColumnReverse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlexWrap {
    #[default]
    NoWrap,
    Wrap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JustifyContent {
    #[default]
    FlexStart,
    Center,
    FlexEnd,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlignItems {
    #[default]
    Stretch,
    FlexStart,
    Center,
    FlexEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overflow {
    #[default]
    Visible,
    Hidden,
    Scroll,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Transform2D {
    pub translate_x: f32,
    pub translate_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotate_deg: f32,
}

impl Transform2D {
    pub fn identity() -> Self {
        Self {
            translate_x: 0.0,
            translate_y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotate_deg: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TransitionSpec {
    pub property: String,
    pub duration_ms: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnimationSpec {
    pub name: String,
    pub duration_ms: f32,
    pub infinite: bool,
}

#[derive(Debug, Clone)]
pub struct ComputedStyle {
    pub display: Display,
    pub position: Position,
    pub top: Length,
    pub right: Length,
    pub bottom: Length,
    pub left: Length,
    pub z_index: i32,
    pub width: Length,
    pub height: Length,
    pub min_width: Length,
    pub max_width: Length,
    pub min_height: Length,
    pub max_height: Length,
    pub margin: EdgeSizes,
    pub padding: EdgeSizes,
    pub border_width: EdgeSizes,
    pub border_color: Color,
    pub border_radius: f32,
    pub background_color: Color,
    pub color: Color,
    pub opacity: f32,
    pub font_size: f32,
    pub font_weight: u16,
    pub line_height: f32,
    pub text_align: TextAlign,
    pub text_underline: bool,
    pub flex_direction: FlexDirection,
    pub flex_wrap: FlexWrap,
    pub justify_content: JustifyContent,
    pub align_items: AlignItems,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub gap: f32,
    pub grid_template_columns: Vec<String>,
    pub overflow_x: Overflow,
    pub overflow_y: Overflow,
    pub transform: Transform2D,
    pub transition: Option<TransitionSpec>,
    pub animation: Option<AnimationSpec>,
    pub content_before: Option<String>,
    pub content_after: Option<String>,
    pub custom_props: HashMap<String, String>,
}

impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            display: Display::Block,
            position: Position::Static,
            top: Length::Auto,
            right: Length::Auto,
            bottom: Length::Auto,
            left: Length::Auto,
            z_index: 0,
            width: Length::Auto,
            height: Length::Auto,
            min_width: Length::Auto,
            max_width: Length::Auto,
            min_height: Length::Auto,
            max_height: Length::Auto,
            margin: EdgeSizes::default(),
            padding: EdgeSizes::default(),
            border_width: EdgeSizes::default(),
            border_color: Color::TRANSPARENT,
            border_radius: 0.0,
            background_color: Color::TRANSPARENT,
            color: Color::BLACK,
            opacity: 1.0,
            font_size: 16.0,
            font_weight: 400,
            line_height: 1.38,
            text_align: TextAlign::Left,
            text_underline: false,
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            justify_content: JustifyContent::FlexStart,
            align_items: AlignItems::Stretch,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            gap: 0.0,
            grid_template_columns: Vec::new(),
            overflow_x: Overflow::Visible,
            overflow_y: Overflow::Visible,
            transform: Transform2D::identity(),
            transition: None,
            animation: None,
            content_before: None,
            content_after: None,
            custom_props: HashMap::new(),
        }
    }
}

pub type StyleMap = HashMap<NodeId, ComputedStyle>;

pub fn user_agent_stylesheet(dark_mode: bool) -> Stylesheet {
    let (bg, fg, link, border) = if dark_mode {
        ("#000000", "#f5f5f7", "#60a5fa", "#27272a")
    } else {
        ("#ffffff", "#0a0a0b", "#1d4ed8", "#d4d4d8")
    };
    let css = format!(
        r#"
        html, body {{ display: block; margin: 0; padding: 0; background-color: {bg}; color: {fg}; font-size: 16px; line-height: 1.45; }}
        head, script, style, meta, link, title, template, noscript {{ display: none; }}
        body {{ padding: 12px; }}
        div, section, article, main, header, footer, nav, aside, figure, form, ul, ol, pre, blockquote {{ display: block; }}
        p {{ display: block; margin: 8px 0; }}
        h1 {{ display: block; font-size: 28px; font-weight: 700; margin: 14px 0 8px 0; line-height: 1.2; }}
        h2 {{ display: block; font-size: 22px; font-weight: 700; margin: 12px 0 6px 0; line-height: 1.25; }}
        h3 {{ display: block; font-size: 18px; font-weight: 700; margin: 10px 0 6px 0; }}
        h4, h5, h6 {{ display: block; font-size: 16px; font-weight: 700; margin: 8px 0 4px 0; }}
        span, a, strong, b, em, i, code, small, label {{ display: inline; }}
        strong, b {{ font-weight: 700; }}
        a {{ color: {link}; text-decoration: underline; }}
        li {{ display: block; margin: 4px 0; padding-left: 16px; }}
        hr {{ display: block; height: 1px; background-color: {border}; margin: 12px 0; }}
        button, input, select, textarea {{ display: inline-block; padding: 6px 12px; border: 1px solid {border}; border-radius: 8px; font-size: 14px; color: {fg}; }}
        img {{ display: inline-block; max-width: 100%; }}
        pre, code {{ font-size: 13px; }}
        blockquote {{ padding-left: 12px; border-left: 3px solid {border}; margin: 8px 0; }}
        table {{ display: block; width: 100%; }}
        tr {{ display: flex; flex-direction: row; }}
        td, th {{ display: block; padding: 6px; border: 1px solid {border}; flex-grow: 1; }}
        th {{ font-weight: 700; }}
        "#
    );
    parse_stylesheet(&css)
}

#[derive(Clone)]
struct MatchedDecl {
    important: bool,
    origin: u8, // 0 = UA, 1 = author, 2 = inline
    spec: Specificity,
    order: usize,
    name: String,
    value: String,
}

/// Compute cascaded & inherited styles for every element in `dom`.
pub fn compute_styles(
    dom: &DomDocument,
    author_sheets: &[Stylesheet],
    viewport_w: f32,
    viewport_h: f32,
    dark_mode: bool,
) -> StyleMap {
    let ua = user_agent_stylesheet(dark_mode);
    let mut map: StyleMap = HashMap::new();
    let root_style = ComputedStyle {
        color: if dark_mode {
            Color::WHITE
        } else {
            Color::BLACK
        },
        background_color: if dark_mode {
            Color::BLACK
        } else {
            Color::WHITE
        },
        ..ComputedStyle::default()
    };
    let mut stack: Vec<(NodeId, ComputedStyle)> = Vec::new();
    if let Some(root_el) = dom.document_element() {
        stack.push((root_el, root_style));
    }

    while let Some((id, parent_style)) = stack.pop() {
        let Some(node) = dom.node(id) else {
            continue;
        };
        let NodeData::Element(el) = &node.data else {
            continue;
        };
        let mut matched: Vec<MatchedDecl> = Vec::new();
        let mut before_decls: Vec<MatchedDecl> = Vec::new();
        let mut after_decls: Vec<MatchedDecl> = Vec::new();
        let mut order = 0usize;

        for (origin, sheet) in
            std::iter::once((0u8, &ua)).chain(author_sheets.iter().map(|s| (1u8, s)))
        {
            for rule in &sheet.rules {
                if let Some(mq) = &rule.media
                    && !mq.matches(viewport_w, viewport_h, dark_mode)
                {
                    continue;
                }
                for raw_sel in &rule.selectors {
                    for sel in parse_selector_list(raw_sel) {
                        if matches_selector(dom, id, &sel) {
                            let spec = sel.specificity();
                            let pe = sel.pseudo_element();
                            for d in &rule.declarations {
                                let md = MatchedDecl {
                                    important: d.important,
                                    origin,
                                    spec,
                                    order,
                                    name: d.name.clone(),
                                    value: d.value.clone(),
                                };
                                order += 1;
                                match pe {
                                    Some("before") => before_decls.push(md),
                                    Some("after") => after_decls.push(md),
                                    Some(_) => {}
                                    None => matched.push(md),
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(inline_css) = el.get_attr("style") {
            for d in parse_inline_style(inline_css) {
                matched.push(MatchedDecl {
                    important: d.important,
                    origin: 2,
                    spec: Specificity {
                        ids: 9999,
                        classes: 0,
                        types: 0,
                    },
                    order,
                    name: d.name,
                    value: d.value,
                });
                order += 1;
            }
        }

        matched.sort_by(|a, b| {
            a.important
                .cmp(&b.important)
                .then_with(|| a.origin.cmp(&b.origin))
                .then_with(|| a.spec.cmp(&b.spec))
                .then_with(|| a.order.cmp(&b.order))
        });

        let mut style = inherit_from(&parent_style);
        // First pass: resolve custom properties `--*`.
        for m in &matched {
            if m.name.starts_with("--") {
                style.custom_props.insert(m.name.clone(), m.value.clone());
            }
        }
        // Second pass: apply declarations with `var(--x, fallback)` resolution.
        for m in &matched {
            if !m.name.starts_with("--") {
                let resolved = resolve_vars(&m.value, &style.custom_props, 0);
                apply_declaration(&mut style, &m.name, &resolved, parent_style.font_size);
            }
        }
        for m in before_decls {
            if m.name == "content" {
                style.content_before =
                    Some(m.value.trim_matches(|c| c == '"' || c == '\'').to_string());
            }
        }
        for m in after_decls {
            if m.name == "content" {
                style.content_after =
                    Some(m.value.trim_matches(|c| c == '"' || c == '\'').to_string());
            }
        }

        for &child in node.children.iter().rev() {
            if dom.element(child).is_some() {
                stack.push((child, style.clone()));
            }
        }
        map.insert(id, style);
    }

    map
}

fn inherit_from(parent: &ComputedStyle) -> ComputedStyle {
    ComputedStyle {
        color: parent.color,
        font_size: parent.font_size,
        font_weight: parent.font_weight,
        line_height: parent.line_height,
        text_align: parent.text_align,
        text_underline: parent.text_underline,
        custom_props: parent.custom_props.clone(),
        ..ComputedStyle::default()
    }
}

fn resolve_vars(value: &str, props: &HashMap<String, String>, depth: u8) -> String {
    if depth > 6 || !value.contains("var(") {
        return value.to_string();
    }
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(idx) = rest.find("var(") {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + 4..];
        let mut pdepth = 1usize;
        let mut end = after.len();
        for (i, ch) in after.char_indices() {
            if ch == '(' {
                pdepth += 1;
            } else if ch == ')' {
                pdepth -= 1;
                if pdepth == 0 {
                    end = i;
                    break;
                }
            }
        }
        let inner = &after[..end];
        let (var_name, fallback) = match inner.split_once(',') {
            Some((n, f)) => (n.trim(), Some(f.trim())),
            None => (inner.trim(), None),
        };
        if let Some(val) = props.get(var_name) {
            out.push_str(&resolve_vars(val, props, depth + 1));
        } else if let Some(fb) = fallback {
            out.push_str(&resolve_vars(fb, props, depth + 1));
        }
        rest = if end < after.len() {
            &after[end + 1..]
        } else {
            ""
        };
    }
    out.push_str(rest);
    out
}

fn apply_declaration(style: &mut ComputedStyle, name: &str, val: &str, parent_font_size: f32) {
    let low = val.trim().to_ascii_lowercase();
    match name {
        "display" => {
            style.display = match low.as_str() {
                "none" => Display::None,
                "block" => Display::Block,
                "inline" => Display::Inline,
                "inline-block" => Display::InlineBlock,
                "flex" | "inline-flex" => Display::Flex,
                "grid" | "inline-grid" => Display::Grid,
                _ => style.display,
            };
        }
        "position" => {
            style.position = match low.as_str() {
                "relative" => Position::Relative,
                "absolute" => Position::Absolute,
                "fixed" => Position::Fixed,
                "sticky" => Position::Sticky,
                _ => Position::Static,
            };
        }
        "top" => style.top = parse_length(&low, style.font_size),
        "right" => style.right = parse_length(&low, style.font_size),
        "bottom" => style.bottom = parse_length(&low, style.font_size),
        "left" => style.left = parse_length(&low, style.font_size),
        "z-index" => style.z_index = low.parse().unwrap_or(0),
        "width" => style.width = parse_length(&low, style.font_size),
        "height" => style.height = parse_length(&low, style.font_size),
        "min-width" => style.min_width = parse_length(&low, style.font_size),
        "max-width" => style.max_width = parse_length(&low, style.font_size),
        "min-height" => style.min_height = parse_length(&low, style.font_size),
        "max-height" => style.max_height = parse_length(&low, style.font_size),
        "margin" => style.margin = parse_edges(&low, style.font_size),
        "margin-top" => style.margin.top = parse_px(&low, style.font_size).unwrap_or(0.0),
        "margin-right" => style.margin.right = parse_px(&low, style.font_size).unwrap_or(0.0),
        "margin-bottom" => style.margin.bottom = parse_px(&low, style.font_size).unwrap_or(0.0),
        "margin-left" => style.margin.left = parse_px(&low, style.font_size).unwrap_or(0.0),
        "padding" => style.padding = parse_edges(&low, style.font_size),
        "padding-top" => style.padding.top = parse_px(&low, style.font_size).unwrap_or(0.0),
        "padding-right" => style.padding.right = parse_px(&low, style.font_size).unwrap_or(0.0),
        "padding-bottom" => style.padding.bottom = parse_px(&low, style.font_size).unwrap_or(0.0),
        "padding-left" => style.padding.left = parse_px(&low, style.font_size).unwrap_or(0.0),
        "border" => {
            if low == "none" || low == "0" {
                style.border_width = EdgeSizes::default();
            } else {
                for tok in low.split_whitespace() {
                    if let Some(w) = parse_px(tok, style.font_size) {
                        style.border_width = EdgeSizes {
                            top: w,
                            right: w,
                            bottom: w,
                            left: w,
                        };
                    } else if let Some(c) = parse_color(tok) {
                        style.border_color = c;
                    }
                }
            }
        }
        "border-left" => {
            for tok in low.split_whitespace() {
                if let Some(w) = parse_px(tok, style.font_size) {
                    style.border_width.left = w;
                } else if let Some(c) = parse_color(tok) {
                    style.border_color = c;
                }
            }
        }
        "border-color" => {
            if let Some(c) = parse_color(&low) {
                style.border_color = c;
            }
        }
        "border-radius" => {
            if let Some(r) = parse_px(low.split_whitespace().next().unwrap_or(""), style.font_size)
            {
                style.border_radius = r.max(0.0);
            }
        }
        "background-color" => {
            if let Some(c) = parse_color(&low) {
                style.background_color = c;
            }
        }
        "background" => {
            if let Some(c) = parse_color(&low) {
                style.background_color = c;
            } else {
                for tok in low.split_whitespace() {
                    if let Some(c) = parse_color(tok) {
                        style.background_color = c;
                        break;
                    }
                }
            }
        }
        "color" => {
            if let Some(c) = parse_color(&low) {
                style.color = c;
            }
        }
        "opacity" => {
            if let Ok(o) = low.parse::<f32>() {
                style.opacity = o.clamp(0.0, 1.0);
            }
        }
        "font-size" => {
            if let Some(px) = parse_px(&low, parent_font_size) {
                style.font_size = px.clamp(6.0, 128.0);
            }
        }
        "font-weight" => {
            style.font_weight = match low.as_str() {
                "bold" | "bolder" => 700,
                "normal" => 400,
                "lighter" => 300,
                _ => low.parse::<u16>().unwrap_or(400).clamp(100, 900),
            };
        }
        "line-height" => {
            if let Ok(lh) = low.parse::<f32>() {
                style.line_height = lh.clamp(0.8, 4.0);
            } else if let Some(px) = parse_px(&low, style.font_size) {
                style.line_height = (px / style.font_size.max(1.0)).clamp(0.8, 4.0);
            }
        }
        "text-align" => {
            style.text_align = match low.as_str() {
                "center" => TextAlign::Center,
                "right" | "end" => TextAlign::Right,
                _ => TextAlign::Left,
            };
        }
        "text-decoration" => {
            style.text_underline = low.contains("underline");
        }
        "flex-direction" => {
            style.flex_direction = match low.as_str() {
                "column" => FlexDirection::Column,
                "row-reverse" => FlexDirection::RowReverse,
                "column-reverse" => FlexDirection::ColumnReverse,
                _ => FlexDirection::Row,
            };
        }
        "flex-wrap" => {
            style.flex_wrap = if low.starts_with("wrap") {
                FlexWrap::Wrap
            } else {
                FlexWrap::NoWrap
            };
        }
        "justify-content" => {
            style.justify_content = match low.as_str() {
                "center" => JustifyContent::Center,
                "flex-end" | "end" | "right" => JustifyContent::FlexEnd,
                "space-between" => JustifyContent::SpaceBetween,
                "space-around" => JustifyContent::SpaceAround,
                "space-evenly" => JustifyContent::SpaceEvenly,
                _ => JustifyContent::FlexStart,
            };
        }
        "align-items" => {
            style.align_items = match low.as_str() {
                "center" => AlignItems::Center,
                "flex-start" | "start" => AlignItems::FlexStart,
                "flex-end" | "end" => AlignItems::FlexEnd,
                _ => AlignItems::Stretch,
            };
        }
        "flex-grow" => style.flex_grow = low.parse().unwrap_or(0.0),
        "flex-shrink" => style.flex_shrink = low.parse().unwrap_or(1.0),
        "flex" => {
            if let Some(first) = low.split_whitespace().next()
                && let Ok(g) = first.parse::<f32>()
            {
                style.flex_grow = g.max(0.0);
            }
        }
        "gap" | "row-gap" | "column-gap" => {
            if let Some(g) = parse_px(low.split_whitespace().next().unwrap_or(""), style.font_size)
            {
                style.gap = g.max(0.0);
            }
        }
        "grid-template-columns" => {
            style.grid_template_columns = expand_grid_tracks(&low);
        }
        "overflow" | "overflow-x" | "overflow-y" => {
            let ov = match low.as_str() {
                "hidden" | "clip" => Overflow::Hidden,
                "scroll" => Overflow::Scroll,
                "auto" => Overflow::Auto,
                _ => Overflow::Visible,
            };
            if name == "overflow" || name == "overflow-x" {
                style.overflow_x = ov;
            }
            if name == "overflow" || name == "overflow-y" {
                style.overflow_y = ov;
            }
        }
        "transform" => {
            style.transform = parse_transform(&low, style.font_size);
        }
        "transition" => {
            let parts: Vec<&str> = low.split_whitespace().collect();
            if let Some(prop) = parts.first() {
                let dur = parts.get(1).and_then(|d| parse_ms(d)).unwrap_or(200.0);
                style.transition = Some(TransitionSpec {
                    property: (*prop).to_string(),
                    duration_ms: dur,
                });
            }
        }
        "animation" => {
            let parts: Vec<&str> = low.split_whitespace().collect();
            if let Some(aname) = parts.first() {
                let dur = parts.iter().find_map(|p| parse_ms(p)).unwrap_or(1000.0);
                let infinite = parts.contains(&"infinite");
                style.animation = Some(AnimationSpec {
                    name: (*aname).to_string(),
                    duration_ms: dur,
                    infinite,
                });
            }
        }
        _ => {}
    }
}

fn expand_grid_tracks(raw: &str) -> Vec<String> {
    if let Some(rest) = raw
        .strip_prefix("repeat(")
        .and_then(|s| s.strip_suffix(')'))
        && let Some((cnt_s, track_s)) = rest.split_once(',')
        && let Ok(cnt) = cnt_s.trim().parse::<usize>()
    {
        return vec![track_s.trim().to_string(); cnt.clamp(1, 24)];
    }
    raw.split_whitespace().map(str::to_string).collect()
}

fn parse_transform(raw: &str, font_size: f32) -> Transform2D {
    let mut t = Transform2D::identity();
    let mut rest = raw;
    while let Some(open) = rest.find('(') {
        let fn_name = rest[..open].split_whitespace().next_back().unwrap_or("");
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else { break };
        let args: Vec<&str> = after[..close].split(',').map(str::trim).collect();
        match fn_name {
            "translatex" => {
                t.translate_x += args
                    .first()
                    .and_then(|a| parse_px(a, font_size))
                    .unwrap_or(0.0)
            }
            "translatey" => {
                t.translate_y += args
                    .first()
                    .and_then(|a| parse_px(a, font_size))
                    .unwrap_or(0.0)
            }
            "translate" | "translate3d" => {
                t.translate_x += args
                    .first()
                    .and_then(|a| parse_px(a, font_size))
                    .unwrap_or(0.0);
                t.translate_y += args
                    .get(1)
                    .and_then(|a| parse_px(a, font_size))
                    .unwrap_or(0.0);
            }
            "scale" => {
                let sx = args
                    .first()
                    .and_then(|a| a.parse::<f32>().ok())
                    .unwrap_or(1.0);
                let sy = args
                    .get(1)
                    .and_then(|a| a.parse::<f32>().ok())
                    .unwrap_or(sx);
                t.scale_x *= sx;
                t.scale_y *= sy;
            }
            "rotate" => {
                if let Some(deg) = args
                    .first()
                    .and_then(|a| a.strip_suffix("deg"))
                    .and_then(|v| v.parse::<f32>().ok())
                {
                    t.rotate_deg += deg;
                }
            }
            _ => {}
        }
        rest = &after[close + 1..];
    }
    t
}

fn parse_ms(s: &str) -> Option<f32> {
    if let Some(ms) = s.strip_suffix("ms") {
        ms.trim().parse().ok()
    } else if let Some(sec) = s.strip_suffix('s') {
        sec.trim().parse::<f32>().ok().map(|v| v * 1000.0)
    } else {
        None
    }
}

pub fn parse_length(raw: &str, font_size: f32) -> Length {
    let s = raw.trim().to_ascii_lowercase();
    if s == "auto" || s == "none" {
        return Length::Auto;
    }
    if s == "0" {
        return Length::Zero;
    }
    if let Some(p) = s.strip_suffix('%') {
        return p
            .trim()
            .parse()
            .map(Length::Percent)
            .unwrap_or(Length::Auto);
    }
    if let Some(v) = s.strip_suffix("vw") {
        return v.trim().parse().map(Length::Vw).unwrap_or(Length::Auto);
    }
    if let Some(v) = s.strip_suffix("vh") {
        return v.trim().parse().map(Length::Vh).unwrap_or(Length::Auto);
    }
    parse_px(&s, font_size)
        .map(Length::Px)
        .unwrap_or(Length::Auto)
}

fn parse_px(raw: &str, font_size: f32) -> Option<f32> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "0" {
        return Some(0.0);
    }
    if let Some(v) = s.strip_suffix("px") {
        v.trim().parse().ok()
    } else if let Some(v) = s.strip_suffix("rem") {
        v.trim().parse::<f32>().ok().map(|n| n * 16.0)
    } else if let Some(v) = s.strip_suffix("em") {
        v.trim().parse::<f32>().ok().map(|n| n * font_size)
    } else if let Some(v) = s.strip_suffix("pt") {
        v.trim().parse::<f32>().ok().map(|n| n * 1.3333)
    } else {
        None
    }
}

fn parse_edges(raw: &str, font_size: f32) -> EdgeSizes {
    let vals: Vec<f32> = raw
        .split_whitespace()
        .filter_map(|t| parse_px(t, font_size))
        .collect();
    match vals.as_slice() {
        [a] => EdgeSizes {
            top: *a,
            right: *a,
            bottom: *a,
            left: *a,
        },
        [v, h] => EdgeSizes {
            top: *v,
            right: *h,
            bottom: *v,
            left: *h,
        },
        [t, h, b] => EdgeSizes {
            top: *t,
            right: *h,
            bottom: *b,
            left: *h,
        },
        [t, r, b, l, ..] => EdgeSizes {
            top: *t,
            right: *r,
            bottom: *b,
            left: *l,
        },
        _ => EdgeSizes::default(),
    }
}

pub fn parse_color(raw: &str) -> Option<Color> {
    let s = raw.trim().to_ascii_lowercase();
    if let Some(hex) = s.strip_prefix('#') {
        if !hex.is_ascii() {
            return None;
        }
        return match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                Some(Color::rgba(r, g, b, 255))
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(Color::rgba(r, g, b, 255))
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
                Some(Color::rgba(r, g, b, a))
            }
            _ => None,
        };
    }
    if let Some(inner) = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))
        .and_then(|x| x.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner
            .split([',', '/'])
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() >= 3 {
            let r = parts[0].parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
            let g = parts[1].parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
            let b = parts[2].parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
            let a = if let Some(ap) = parts.get(3) {
                (ap.parse::<f32>().ok()?.clamp(0.0, 1.0) * 255.0) as u8
            } else {
                255
            };
            return Some(Color::rgba(r, g, b, a));
        }
    }
    Some(match s.as_str() {
        "transparent" => Color::TRANSPARENT,
        "black" => Color::BLACK,
        "white" => Color::WHITE,
        "red" => Color::rgba(239, 68, 68, 255),
        "green" => Color::rgba(34, 197, 94, 255),
        "emerald" => Color::rgba(52, 211, 153, 255),
        "blue" => Color::rgba(59, 130, 246, 255),
        "yellow" => Color::rgba(250, 204, 21, 255),
        "gray" | "grey" => Color::rgba(139, 139, 147, 255),
        "orange" => Color::rgba(249, 115, 22, 255),
        "purple" => Color::rgba(168, 85, 247, 255),
        "cyan" => Color::rgba(6, 182, 212, 255),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cairn_dom::parse_html;

    #[test]
    fn cascade_specificity_important_vars_and_media_queries() {
        let html = r#"<html><head><style>
            :root { --accent: #34d399; }
            p { color: #111111; font-size: 14px; }
            .lead { color: #222222; }
            #hero { color: var(--accent, #ff0000); }
            @media (max-width: 600px) { .lead { font-size: 18px; } }
            p { background-color: #000000 !important; }
        </style></head><body><p id="hero" class="lead" style="background-color:#ffffff;">Hi</p></body></html>"#;
        let parsed = parse_html(html);
        let sheet = parse_stylesheet(&parsed.inline_styles[0]);
        let styles = compute_styles(&parsed.dom, &[sheet], 390.0, 844.0, true);
        let hero = parsed.dom.get_element_by_id("hero").unwrap();
        let st = styles.get(&hero).unwrap();
        assert_eq!(st.color, Color::rgba(0x34, 0xd3, 0x99, 255));
        assert_eq!(st.font_size, 18.0);
        // Author !important beats inline non-important.
        assert_eq!(st.background_color, Color::BLACK);
    }

    #[test]
    fn flex_grid_transforms_and_pseudo_selectors_parse() {
        let parsed = parse_html(
            r#"<div class="box"><span class="item">1</span><span class="item">2</span></div>"#,
        );
        let css = r#"
            .box { display: grid; grid-template-columns: repeat(2, 1fr); gap: 12px; transform: translate3d(10px, 4px, 0) scale(1.2); }
            .item:last-child { color: rgb(255, 0, 128); }
            .box::before { content: "★"; }
        "#;
        let sheet = parse_stylesheet(css);
        let styles = compute_styles(&parsed.dom, &[sheet], 800.0, 600.0, false);
        let box_id = parsed.dom.get_elements_by_class_name("box")[0];
        let bs = styles.get(&box_id).unwrap();
        assert_eq!(bs.display, Display::Grid);
        assert_eq!(bs.grid_template_columns, vec!["1fr", "1fr"]);
        assert_eq!(bs.gap, 12.0);
        assert_eq!(bs.transform.translate_x, 10.0);
        assert_eq!(bs.content_before.as_deref(), Some("★"));
        let items = parsed.dom.get_elements_by_class_name("item");
        assert_eq!(
            styles.get(&items[1]).unwrap().color,
            Color::rgba(255, 0, 128, 255)
        );
    }
}
