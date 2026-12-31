//! Cairn layout engine powered by pure-Rust `taffy` 0.17.0 (Block, Flexbox, CSS Grid)
//! with inline text measurement/wrapping, positioning, z-index stacking contexts,
//! overflow clipping, scroll containers, and device-pixel-ratio scaling.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use cairn_css::{
    AlignItems, Color, ComputedStyle, Display, EdgeSizes, FlexDirection, FlexWrap, JustifyContent,
    Length as CssLen, Overflow, Position as CssPos, StyleMap,
};
use cairn_dom::{DomDocument, NodeData, NodeId};
use taffy::prelude::*;
use taffy::tree::LayoutOutput;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px <= self.x + self.width && py <= self.y + self.height
    }
}

#[derive(Debug, Clone)]
pub struct TextRun {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color: Color,
    pub font_size: f32,
    pub font_weight: u16,
    pub underline: bool,
}

#[derive(Debug, Clone)]
pub struct LayoutBox {
    pub node: NodeId,
    pub tag: String,
    pub rect: Rect,
    pub content_rect: Rect,
    pub background: Color,
    pub border_width: EdgeSizes,
    pub border_color: Color,
    pub border_radius: f32,
    pub opacity: f32,
    pub z_index: i32,
    pub position: CssPos,
    pub overflow_x: Overflow,
    pub overflow_y: Overflow,
    pub is_fixed: bool,
    pub link_href: Option<String>,
    pub img_src: Option<String>,
    pub text_runs: Vec<TextRun>,
    pub children: Vec<LayoutBox>,
}

#[derive(Debug, Clone)]
pub struct LayoutTree {
    pub root: Option<LayoutBox>,
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub dpr: f32,
    pub content_height: f32,
    pub boxes_by_node: HashMap<NodeId, Rect>,
}

impl LayoutTree {
    /// Hit-test a point in document coordinates (accounting for scroll offset on non-fixed nodes).
    pub fn hit_test_link(&self, x: f32, y: f32, scroll_y: f32) -> Option<(NodeId, String)> {
        let root = self.root.as_ref()?;
        let mut best: Option<(i32, NodeId, String)> = None;
        hit_rec(root, x, y, scroll_y, None, &mut best);
        best.map(|(_, id, href)| (id, href))
    }

    pub fn hit_test_node(&self, x: f32, y: f32, scroll_y: f32) -> Option<NodeId> {
        let root = self.root.as_ref()?;
        let mut found = None;
        hit_node_rec(root, x, y, scroll_y, &mut found);
        found
    }
}

fn hit_rec(
    bx: &LayoutBox,
    x: f32,
    y: f32,
    scroll_y: f32,
    inherited_href: Option<&str>,
    best: &mut Option<(i32, NodeId, String)>,
) {
    let eff_y = if bx.is_fixed { y } else { y + scroll_y };
    if !bx.rect.contains(x, eff_y) && bx.overflow_y != Overflow::Visible {
        return;
    }
    let href = bx.link_href.as_deref().or(inherited_href);
    if bx.rect.contains(x, eff_y)
        && let Some(h) = href
    {
        let replace = best.as_ref().is_none_or(|(z, _, _)| bx.z_index >= *z);
        if replace {
            *best = Some((bx.z_index, bx.node, h.to_string()));
        }
    }
    for c in &bx.children {
        hit_rec(c, x, y, scroll_y, href, best);
    }
}

fn hit_node_rec(bx: &LayoutBox, x: f32, y: f32, scroll_y: f32, found: &mut Option<NodeId>) {
    let eff_y = if bx.is_fixed { y } else { y + scroll_y };
    if bx.rect.contains(x, eff_y) {
        *found = Some(bx.node);
        for c in &bx.children {
            hit_node_rec(c, x, y, scroll_y, found);
        }
    }
}

#[derive(Clone)]
struct NodeContext {
    text: Option<String>,
    font_size: f32,
    line_height: f32,
    is_image: bool,
    img_w: f32,
    img_h: f32,
}

/// Optional font handle so text measurement matches actual rendered glyphs.
pub fn compute_layout(
    dom: &DomDocument,
    styles: &StyleMap,
    viewport_w: f32,
    viewport_h: f32,
    dpr: f32,
    font: Option<&fontdue::Font>,
) -> LayoutTree {
    let Some(root_dom) = dom.body().or_else(|| dom.document_element()) else {
        return LayoutTree {
            root: None,
            viewport_w,
            viewport_h,
            dpr,
            content_height: 0.0,
            boxes_by_node: HashMap::new(),
        };
    };

    let mut taffy: TaffyTree<NodeContext> = TaffyTree::new();
    let mut node_map: Vec<(taffy::NodeId, NodeId, Option<String>)> = Vec::new();
    let mut taffy_to_dom: HashMap<taffy::NodeId, NodeId> = HashMap::new();
    let mut dom_to_taffy: HashMap<NodeId, taffy::NodeId> = HashMap::new();

    let root_taffy = build_taffy_node(
        dom,
        styles,
        root_dom,
        viewport_w,
        viewport_h,
        &mut taffy,
        &mut node_map,
        &mut taffy_to_dom,
        &mut dom_to_taffy,
    );

    let Some(rt) = root_taffy else {
        return LayoutTree {
            root: None,
            viewport_w,
            viewport_h,
            dpr,
            content_height: 0.0,
            boxes_by_node: HashMap::new(),
        };
    };

    let avail = Size {
        width: AvailableSpace::Definite(viewport_w.max(100.0)),
        height: AvailableSpace::MaxContent,
    };

    let _ = taffy.compute_layout_with_measure(rt, avail, |input, _nid, ctx, _style| {
        let known_dims = input.known_dimensions;
        let avail_space = input.available_space;
        let Some(c) = ctx else {
            return LayoutOutput::DEFAULT;
        };
        if c.is_image {
            let w = known_dims.width.unwrap_or(c.img_w);
            let h = known_dims.height.unwrap_or(c.img_h);
            return LayoutOutput {
                size: Size {
                    width: w,
                    height: h,
                },
                ..LayoutOutput::DEFAULT
            };
        }
        if let Some(ref txt) = c.text {
            let max_w = match (known_dims.width, avail_space.width) {
                (Some(w), _) => w.max(24.0),
                (None, AvailableSpace::Definite(w)) => w.max(24.0),
                (None, AvailableSpace::MaxContent) => viewport_w.max(80.0),
                (None, AvailableSpace::MinContent) => 24.0,
            };
            let lines = wrap_text(txt, max_w, c.font_size, font);
            let measured_w = lines
                .iter()
                .map(|l| measure_text_width(l, c.font_size, font))
                .fold(0.0_f32, f32::max);
            let line_px = (c.font_size * c.line_height).max(c.font_size + 3.0);
            let safe_w = (measured_w.min(max_w)).ceil() + 0.5;
            return LayoutOutput {
                size: Size {
                    width: known_dims.width.unwrap_or(safe_w),
                    height: known_dims
                        .height
                        .unwrap_or((lines.len().max(1) as f32) * line_px),
                },
                ..LayoutOutput::DEFAULT
            };
        }
        LayoutOutput::DEFAULT
    });

    let mut boxes_by_node = HashMap::new();
    let root_box = materialize_box(
        dom,
        styles,
        &taffy,
        rt,
        &taffy_to_dom,
        0.0,
        0.0,
        font,
        &mut boxes_by_node,
    );
    let content_height = root_box
        .as_ref()
        .map(|b| b.rect.height.max(viewport_h))
        .unwrap_or(0.0);

    LayoutTree {
        root: root_box,
        viewport_w,
        viewport_h,
        dpr: dpr.max(1.0),
        content_height,
        boxes_by_node,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_taffy_node(
    dom: &DomDocument,
    styles: &StyleMap,
    dom_id: NodeId,
    vw: f32,
    vh: f32,
    taffy: &mut TaffyTree<NodeContext>,
    node_map: &mut Vec<(taffy::NodeId, NodeId, Option<String>)>,
    taffy_to_dom: &mut HashMap<taffy::NodeId, NodeId>,
    dom_to_taffy: &mut HashMap<NodeId, taffy::NodeId>,
) -> Option<taffy::NodeId> {
    let node = dom.node(dom_id)?;
    let el = match &node.data {
        NodeData::Element(e) => e,
        _ => return None,
    };
    let st = styles.get(&dom_id)?;
    if st.display == Display::None {
        return None;
    }

    let mut child_tids: Vec<taffy::NodeId> = Vec::new();
    let mut inline_buf = String::new();
    let flush_text = |buf: &mut String,
                      taffy: &mut TaffyTree<NodeContext>,
                      child_tids: &mut Vec<taffy::NodeId>| {
        let collapsed = collapse_ws(buf);
        buf.clear();
        if collapsed.is_empty() {
            return;
        }
        let leaf_style = Style {
            display: taffy::Display::Block,
            ..Style::default()
        };
        if let Ok(tid) = taffy.new_leaf_with_context(
            leaf_style,
            NodeContext {
                text: Some(collapsed),
                font_size: st.font_size,
                line_height: st.line_height,
                is_image: false,
                img_w: 0.0,
                img_h: 0.0,
            },
        ) {
            child_tids.push(tid);
        }
    };

    if let Some(before) = &st.content_before
        && !before.is_empty()
    {
        inline_buf.push_str(before);
        inline_buf.push(' ');
    }

    // Replaced elements (`img`, `canvas`, `iframe`).
    if matches!(el.tag.as_str(), "img" | "canvas" | "iframe") {
        let (def_w, def_h) = if el.tag == "img" {
            (180.0, 120.0)
        } else {
            (300.0, 150.0)
        };
        let iw = el
            .get_attr("width")
            .and_then(|s| s.trim_end_matches("px").parse::<f32>().ok())
            .unwrap_or(def_w);
        let ih = el
            .get_attr("height")
            .and_then(|s| s.trim_end_matches("px").parse::<f32>().ok())
            .unwrap_or(def_h);
        let ts = to_taffy_style(st, vw, vh);
        let tid = taffy
            .new_leaf_with_context(
                ts,
                NodeContext {
                    text: if el.tag == "img" {
                        el.get_attr("alt")
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                    } else {
                        None
                    },
                    font_size: st.font_size,
                    line_height: st.line_height,
                    is_image: true,
                    img_w: iw,
                    img_h: ih,
                },
            )
            .ok()?;
        taffy_to_dom.insert(tid, dom_id);
        dom_to_taffy.insert(dom_id, tid);
        node_map.push((tid, dom_id, None));
        return Some(tid);
    }

    for &cid in &node.children {
        let Some(cn) = dom.node(cid) else { continue };
        match &cn.data {
            NodeData::Text(t) => {
                inline_buf.push_str(t);
            }
            NodeData::Element(ce) => {
                if ce.tag == "br" {
                    inline_buf.push('\n');
                    continue;
                }
                let child_display = styles
                    .get(&cid)
                    .map(|s| s.display)
                    .unwrap_or(Display::Block);
                if child_display == Display::None {
                    continue;
                }
                if child_display == Display::Inline {
                    if ce.tag == "a" && ce.has_attr("href") {
                        // Do NOT copy anchor text into `inline_buf` — `build_taffy_node` emits
                        // the interactive box and its text once (fixing double-rendered links).
                        flush_text(&mut inline_buf, taffy, &mut child_tids);
                        if let Some(tid) = build_taffy_node(
                            dom,
                            styles,
                            cid,
                            vw,
                            vh,
                            taffy,
                            node_map,
                            taffy_to_dom,
                            dom_to_taffy,
                        ) {
                            child_tids.push(tid);
                        }
                    } else {
                        // Fold simple inline elements into flowing text runs so paragraphs wrap cleanly.
                        let txt = dom.text_content(cid);
                        if !txt.trim().is_empty() {
                            inline_buf.push_str(&txt);
                        }
                    }
                } else {
                    flush_text(&mut inline_buf, taffy, &mut child_tids);
                    if let Some(tid) = build_taffy_node(
                        dom,
                        styles,
                        cid,
                        vw,
                        vh,
                        taffy,
                        node_map,
                        taffy_to_dom,
                        dom_to_taffy,
                    ) {
                        child_tids.push(tid);
                    }
                }
            }
            _ => {}
        }
    }
    if el.tag == "input" {
        let label = el
            .value
            .clone()
            .or_else(|| el.get_attr("placeholder").map(str::to_string))
            .unwrap_or_default();
        if !label.is_empty() {
            inline_buf.push_str(&label);
        }
    }
    if let Some(after) = &st.content_after
        && !after.is_empty()
    {
        inline_buf.push(' ');
        inline_buf.push_str(after);
    }
    flush_text(&mut inline_buf, taffy, &mut child_tids);

    let ts = to_taffy_style(st, vw, vh);
    let tid = if child_tids.is_empty() {
        taffy.new_leaf(ts).ok()?
    } else {
        taffy.new_with_children(ts, &child_tids).ok()?
    };
    taffy_to_dom.insert(tid, dom_id);
    dom_to_taffy.insert(dom_id, tid);
    node_map.push((tid, dom_id, None));
    Some(tid)
}

#[allow(clippy::too_many_arguments)]
fn materialize_box(
    dom: &DomDocument,
    styles: &StyleMap,
    taffy: &TaffyTree<NodeContext>,
    tid: taffy::NodeId,
    taffy_to_dom: &HashMap<taffy::NodeId, NodeId>,
    parent_x: f32,
    parent_y: f32,
    font: Option<&fontdue::Font>,
    boxes_by_node: &mut HashMap<NodeId, Rect>,
) -> Option<LayoutBox> {
    let layout = taffy.layout(tid).ok()?;
    let x = parent_x + layout.location.x;
    let y = parent_y + layout.location.y;
    let rect = Rect {
        x,
        y,
        width: layout.size.width,
        height: layout.size.height,
    };

    let Some(&dom_id) = taffy_to_dom.get(&tid) else {
        // Synthetic text leaf node — handled inside parent's `text_runs`.
        return None;
    };
    let el = dom.element(dom_id)?;
    let st = styles.get(&dom_id)?;
    let content_rect = Rect {
        x: x + st.border_width.left + st.padding.left,
        y: y + st.border_width.top + st.padding.top,
        width: (rect.width
            - st.border_width.left
            - st.border_width.right
            - st.padding.left
            - st.padding.right)
            .max(0.0),
        height: (rect.height
            - st.border_width.top
            - st.border_width.bottom
            - st.padding.top
            - st.padding.bottom)
            .max(0.0),
    };
    boxes_by_node.insert(dom_id, rect);

    let mut text_runs = Vec::new();
    let mut children = Vec::new();
    if let Ok(t_children) = taffy.children(tid) {
        for ctid in t_children {
            if taffy_to_dom.contains_key(&ctid) {
                if let Some(cb) = materialize_box(
                    dom,
                    styles,
                    taffy,
                    ctid,
                    taffy_to_dom,
                    x,
                    y,
                    font,
                    boxes_by_node,
                ) {
                    children.push(cb);
                }
            } else if let (Ok(cl), Some(ctx)) = (taffy.layout(ctid), taffy.get_node_context(ctid))
                && let Some(txt) = &ctx.text
            {
                let lx = x + cl.location.x;
                let mut ly = y + cl.location.y;
                let line_px = (ctx.font_size * ctx.line_height).max(ctx.font_size + 3.0);
                for line in wrap_text(txt, cl.size.width.max(24.0) + 1.0, ctx.font_size, font) {
                    let w = measure_text_width(&line, ctx.font_size, font);
                    text_runs.push(TextRun {
                        text: line,
                        x: lx,
                        y: ly,
                        width: w,
                        height: line_px,
                        color: st.color,
                        font_size: ctx.font_size,
                        font_weight: st.font_weight,
                        underline: st.text_underline,
                    });
                    ly += line_px;
                }
            }
        }
    }

    // Paint order respects z-index stacking contexts.
    children.sort_by_key(|c| c.z_index);

    Some(LayoutBox {
        node: dom_id,
        tag: el.tag.clone(),
        rect,
        content_rect,
        background: st.background_color,
        border_width: st.border_width,
        border_color: st.border_color,
        border_radius: st.border_radius,
        opacity: st.opacity,
        z_index: st.z_index,
        position: st.position,
        overflow_x: st.overflow_x,
        overflow_y: st.overflow_y,
        is_fixed: st.position == CssPos::Fixed,
        link_href: if el.tag == "a" {
            el.get_attr("href").map(str::to_string)
        } else {
            None
        },
        img_src: match el.tag.as_str() {
            "img" => el.get_attr("src").map(str::to_string),
            "canvas" => Some(format!("cairn-canvas://{}", dom_id.0)),
            "iframe" => Some(format!("cairn-iframe://{}", dom_id.0)),
            _ => None,
        },
        text_runs,
        children,
    })
}

fn to_taffy_style(st: &ComputedStyle, vw: f32, vh: f32) -> Style {
    let display = match st.display {
        Display::None => taffy::Display::None,
        Display::Flex => taffy::Display::Flex,
        Display::Grid => taffy::Display::Grid,
        Display::Block | Display::Inline | Display::InlineBlock => taffy::Display::Block,
    };
    let position = match st.position {
        CssPos::Absolute | CssPos::Fixed => taffy::Position::Absolute,
        CssPos::Static | CssPos::Relative | CssPos::Sticky => taffy::Position::Relative,
    };
    let flex_direction = match st.flex_direction {
        FlexDirection::Row => taffy::FlexDirection::Row,
        FlexDirection::Column => taffy::FlexDirection::Column,
        FlexDirection::RowReverse => taffy::FlexDirection::RowReverse,
        FlexDirection::ColumnReverse => taffy::FlexDirection::ColumnReverse,
    };
    let flex_wrap = match st.flex_wrap {
        FlexWrap::NoWrap => taffy::FlexWrap::NoWrap,
        FlexWrap::Wrap => taffy::FlexWrap::Wrap,
    };
    let justify_content = match st.justify_content {
        JustifyContent::FlexStart => taffy::JustifyContent::FLEX_START,
        JustifyContent::Center => taffy::JustifyContent::CENTER,
        JustifyContent::FlexEnd => taffy::JustifyContent::FLEX_END,
        JustifyContent::SpaceBetween => taffy::JustifyContent::SPACE_BETWEEN,
        JustifyContent::SpaceAround => taffy::JustifyContent::SPACE_AROUND,
        JustifyContent::SpaceEvenly => taffy::JustifyContent::SPACE_EVENLY,
    };
    let align_items = match st.align_items {
        AlignItems::Stretch => taffy::AlignItems::STRETCH,
        AlignItems::FlexStart => taffy::AlignItems::FLEX_START,
        AlignItems::Center => taffy::AlignItems::CENTER,
        AlignItems::FlexEnd => taffy::AlignItems::FLEX_END,
    };
    let grid_template_columns: Vec<GridTemplateComponent<String>> = st
        .grid_template_columns
        .iter()
        .map(|track| {
            if let Some(fr_s) = track.strip_suffix("fr")
                && let Ok(v) = fr_s.trim().parse::<f32>()
            {
                fr(v.max(0.1))
            } else if let Some(px_s) = track.strip_suffix("px")
                && let Ok(v) = px_s.trim().parse::<f32>()
            {
                length(v.max(0.0))
            } else {
                auto()
            }
        })
        .collect();

    Style {
        display,
        position,
        inset: taffy::Rect {
            top: to_lp_auto(st.top, vw, vh),
            right: to_lp_auto(st.right, vw, vh),
            bottom: to_lp_auto(st.bottom, vw, vh),
            left: to_lp_auto(st.left, vw, vh),
        },
        size: Size {
            width: to_dim(st.width, vw, vh),
            height: to_dim(st.height, vw, vh),
        },
        min_size: Size {
            width: to_lp_auto(st.min_width, vw, vh),
            height: to_lp_auto(st.min_height, vw, vh),
        },
        max_size: Size {
            width: to_lp_auto(st.max_width, vw, vh),
            height: to_lp_auto(st.max_height, vw, vh),
        },
        margin: taffy::Rect {
            top: length(st.margin.top),
            right: length(st.margin.right),
            bottom: length(st.margin.bottom),
            left: length(st.margin.left),
        },
        padding: taffy::Rect {
            top: length(st.padding.top),
            right: length(st.padding.right),
            bottom: length(st.padding.bottom),
            left: length(st.padding.left),
        },
        border: taffy::Rect {
            top: length(st.border_width.top),
            right: length(st.border_width.right),
            bottom: length(st.border_width.bottom),
            left: length(st.border_width.left),
        },
        flex_direction,
        flex_wrap,
        justify_content,
        align_items,
        flex_grow: st.flex_grow,
        flex_shrink: st.flex_shrink,
        gap: Size {
            width: length(st.gap),
            height: length(st.gap),
        },
        grid_template_columns,
        ..Style::default()
    }
}

fn to_dim(len: CssLen, vw: f32, vh: f32) -> Dimension {
    match len {
        CssLen::Auto => Dimension::auto(),
        CssLen::Zero => Dimension::length(0.0),
        CssLen::Px(v) => Dimension::length(v),
        CssLen::Percent(p) => Dimension::percent(p / 100.0),
        CssLen::Vw(v) => Dimension::length(vw * v / 100.0),
        CssLen::Vh(v) => Dimension::length(vh * v / 100.0),
    }
}

fn to_lp_auto(len: CssLen, vw: f32, vh: f32) -> LengthPercentageAuto {
    match len {
        CssLen::Auto => LengthPercentageAuto::auto(),
        CssLen::Zero => LengthPercentageAuto::length(0.0),
        CssLen::Px(v) => LengthPercentageAuto::length(v),
        CssLen::Percent(p) => LengthPercentageAuto::percent(p / 100.0),
        CssLen::Vw(v) => LengthPercentageAuto::length(vw * v / 100.0),
        CssLen::Vh(v) => LengthPercentageAuto::length(vh * v / 100.0),
    }
}

fn collapse_ws(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_ws = false;
    for ch in raw.chars() {
        if ch == '\n' {
            out.push('\n');
            prev_ws = false;
        } else if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out.trim().to_string()
}

pub fn measure_text_width(text: &str, font_size: f32, font: Option<&fontdue::Font>) -> f32 {
    if let Some(f) = font {
        let mut w = 0.0_f32;
        for ch in text.chars() {
            let adv = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                f.metrics(ch, font_size).advance_width
            }))
            .unwrap_or(font_size * 0.56);
            w += adv;
        }
        return w;
    }
    text.chars().count() as f32 * font_size * 0.56
}

pub fn wrap_text(
    text: &str,
    max_width: f32,
    font_size: f32,
    font: Option<&fontdue::Font>,
) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let words: Vec<&str> = para.split_whitespace().collect();
        if words.is_empty() {
            if lines.is_empty() {
                lines.push(String::new());
            }
            continue;
        }
        let mut cur = String::new();
        for w in words {
            let candidate = if cur.is_empty() {
                w.to_string()
            } else {
                format!("{cur} {w}")
            };
            if !cur.is_empty() && measure_text_width(&candidate, font_size, font) > max_width {
                lines.push(cur);
                cur = w.to_string();
            } else {
                cur = candidate;
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use cairn_css::{compute_styles, parse_stylesheet};
    use cairn_dom::parse_html;

    #[test]
    fn flexbox_and_grid_compute_non_overlapping_geometry() {
        let html = r#"<div id="row" style="display:flex;flex-direction:row;gap:10px;width:410px;">
            <div id="a" style="flex-grow:1;height:40px;">A</div>
            <div id="b" style="flex-grow:1;height:40px;">B</div>
        </div>
        <div id="grid" style="display:grid;grid-template-columns:repeat(2, 1fr);gap:8px;width:408px;">
            <div id="g1" style="height:30px;">1</div>
            <div id="g2" style="height:30px;">2</div>
        </div>"#;
        let parsed = parse_html(html);
        let styles = compute_styles(&parsed.dom, &[parse_stylesheet("")], 450.0, 800.0, true);
        let tree = compute_layout(&parsed.dom, &styles, 450.0, 800.0, 2.0, None);
        let a = tree.boxes_by_node[&parsed.dom.get_element_by_id("a").unwrap()];
        let b = tree.boxes_by_node[&parsed.dom.get_element_by_id("b").unwrap()];
        assert!((a.width - 200.0).abs() < 1.0 && (b.width - 200.0).abs() < 1.0);
        assert!(b.x > a.x + a.width - 0.1);
        let g1 = tree.boxes_by_node[&parsed.dom.get_element_by_id("g1").unwrap()];
        let g2 = tree.boxes_by_node[&parsed.dom.get_element_by_id("g2").unwrap()];
        assert!((g1.width - 200.0).abs() < 1.0 && (g2.width - 200.0).abs() < 1.0);
    }

    #[test]
    fn inline_anchor_renders_text_once() {
        let html = r#"<div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:10px;">
            <a href="cairn://games">Gaming Hub (9)</a>
            <a href="cairn://tabs">Tabs (1)</a>
        </div>"#;
        let parsed = parse_html(html);
        let styles = compute_styles(&parsed.dom, &[parse_stylesheet("")], 540.0, 960.0, true);
        let tree = compute_layout(&parsed.dom, &styles, 540.0, 960.0, 2.0, None);
        fn count_label(bx: &LayoutBox, needle: &str) -> usize {
            let own = bx
                .text_runs
                .iter()
                .filter(|r| r.text.contains(needle))
                .count();
            own + bx
                .children
                .iter()
                .map(|c| count_label(c, needle))
                .sum::<usize>()
        }
        let root = tree.root.as_ref().expect("root box");
        assert_eq!(count_label(root, "Gaming Hub (9)"), 1);
        assert_eq!(count_label(root, "Tabs (1)"), 1);
    }

    #[test]
    fn taffy_rounding_does_not_phantom_wrap_single_line_labels() {
        let html = r#"<div style="display:flex;flex-direction:column;gap:8px;padding:16px;width:540px;">
            <div style="display:flex;flex-direction:row;align-items:center;gap:8px;">
                <span style="flex-grow:1;font-size:12px;">QUICK PLAY</span>
                <a href="cairn://games" style="font-size:12px;">All 9 &gt;</a>
            </div>
            <a href="cairn://permissions" style="flex-grow:1;display:flex;flex-direction:row;align-items:center;justify-content:center;padding:10px 12px;border:1px solid #363e4f;font-size:13px;">Manage Website Permissions</a>
        </div>"#;
        let parsed = parse_html(html);
        let styles = compute_styles(&parsed.dom, &[parse_stylesheet("")], 540.0, 960.0, true);
        let tree = compute_layout(&parsed.dom, &styles, 540.0, 960.0, 2.0, None);
        fn count_runs_containing(bx: &LayoutBox, word: &str) -> usize {
            let own = bx
                .text_runs
                .iter()
                .filter(|r| r.text.contains(word))
                .count();
            own + bx
                .children
                .iter()
                .map(|c| count_runs_containing(c, word))
                .sum::<usize>()
        }
        let root = tree.root.as_ref().expect("root box");
        assert_eq!(count_runs_containing(root, "QUICK PLAY"), 1);
        assert_eq!(count_runs_containing(root, "All 9 >"), 1);
        assert_eq!(count_runs_containing(root, "Manage Website Permissions"), 1);
    }
}
