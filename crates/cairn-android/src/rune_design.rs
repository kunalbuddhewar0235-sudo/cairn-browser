//! Pure-Rust Rune-inspired design system for Cairn Browser (`v0.17.0`).
//!
//! Models token architecture and component ergonomics after `anomalyco/rune`
//! (`tok::{space, radius, motion}`, tonal surface elevation, `ButtonVariant`,
//! OpenCode-inspired obsidian dark / paper light hierarchy) while remaining
//! 100% pure Rust with zero Kotlin, zero Java, zero JNI, and zero `classes.dex`.
//!
//! NOTE: `anomalyco/rune`'s official Android host (`dev.rune.RuneActivity`) uses
//! Kotlin + JNI (`kotlinc` + `d8`). This module intentionally re-implements the
//! design system tokens and component kit purely inside Cairn's own Rust renderer.

use crate::ui::esc_html;

/// Spacing scale matching `anomalyco/rune` `crates/rune-core/src/tok.rs`.
pub mod space {
    pub const S1: u16 = 4;
    pub const S2: u16 = 8;
    pub const S3: u16 = 12;
    pub const S4: u16 = 16;
    pub const S5: u16 = 20;
    pub const S6: u16 = 24;
}

/// Corner radius scale matching `anomalyco/rune` `tok::radius`.
pub mod radius {
    pub const XS: u16 = 4;
    pub const SM: u16 = 6;
    pub const MD: u16 = 8;
    pub const LG: u16 = 12;
    pub const XL: u16 = 16;
    pub const PILL: u16 = 24;
}

/// Motion timing constants (ms) matching Rune's snappy/lead curves.
pub mod motion {
    pub const SNAPPY_MS: u16 = 120;
    pub const SMOOTH_MS: u16 = 200;
    pub const LEAD_MS: u16 = 280;
}

/// Logical CSS pixel type scale (rendered at 2x physical px on DPR=2.0 displays).
pub mod rtype {
    pub const DISPLAY: u16 = 26;
    pub const TITLE: u16 = 20;
    pub const HEADING: u16 = 16;
    pub const BODY: u16 = 14;
    pub const LABEL: u16 = 13;
    pub const CAPTION: u16 = 12;
    pub const MICRO: u16 = 11;
}

/// Safe-area insets in logical CSS dp for Android 15 edge-to-edge displays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SafeArea {
    pub top_dp: u16,
    pub bottom_dp: u16,
}

impl Default for SafeArea {
    fn default() -> Self {
        Self {
            top_dp: 44,
            bottom_dp: 24,
        }
    }
}

/// Tonal surface elevation & semantic palette inspired by Rune + OpenCode.
#[derive(Debug, Clone, Copy)]
pub struct RunePalette<'a> {
    pub dark: bool,
    pub canvas: &'a str,
    pub panel: &'a str,
    pub surface: &'a str,
    pub surface_raised: &'a str,
    pub surface_active: &'a str,
    pub border: &'a str,
    pub border_strong: &'a str,
    pub fg: &'a str,
    pub muted: &'a str,
    pub subtle: &'a str,
    pub accent: &'a str,
    pub accent_fg: &'a str,
    pub accent_soft: &'a str,
    pub danger: &'a str,
    pub danger_soft: &'a str,
    pub warn: &'a str,
    pub warn_soft: &'a str,
    pub ok: &'a str,
    pub safe: SafeArea,
}

impl<'a> RunePalette<'a> {
    pub fn build(
        dark: bool,
        bg_override: &'a str,
        accent: &'a str,
        translucent: bool,
        safe: SafeArea,
    ) -> Self {
        let accent_soft = accent_soft_tint(accent, dark);
        if dark {
            let oled = bg_override.eq_ignore_ascii_case("#000000");
            Self {
                dark: true,
                canvas: if oled { "#000000" } else { bg_override },
                panel: if oled { "#0c0e11" } else { "#111317" },
                surface: if translucent {
                    if oled { "#12151a" } else { "#16191f" }
                } else if oled {
                    "#14171c"
                } else {
                    "#181b22"
                },
                surface_raised: if oled { "#191d24" } else { "#1f232c" },
                surface_active: "#252a36",
                border: if oled { "#232833" } else { "#282e3b" },
                border_strong: "#363e4f",
                fg: "#f4f5f7",
                muted: "#9aa3b2",
                subtle: "#6e7787",
                accent,
                accent_fg: "#07110d",
                accent_soft,
                danger: "#f87171",
                danger_soft: "#2b1417",
                warn: "#fbbf24",
                warn_soft: "#281f0e",
                ok: "#34d399",
                safe,
            }
        } else {
            Self {
                dark: false,
                canvas: if bg_override.eq_ignore_ascii_case("#ffffff") {
                    "#fafafa"
                } else {
                    bg_override
                },
                panel: "#f3f4f6",
                surface: "#ffffff",
                surface_raised: "#f4f4f5",
                surface_active: "#e4e4e7",
                border: "#e4e4e7",
                border_strong: "#d4d4d8",
                fg: "#111318",
                muted: "#52525b",
                subtle: "#71717a",
                accent,
                accent_fg: "#ffffff",
                accent_soft,
                danger: "#dc2626",
                danger_soft: "#fef2f2",
                warn: "#b45309",
                warn_soft: "#fffbeb",
                ok: "#059669",
                safe,
            }
        }
    }
}

fn accent_soft_tint(accent_hex: &str, dark: bool) -> &'static str {
    let low = accent_hex.to_ascii_lowercase();
    if dark {
        match low.as_str() {
            "#38bdf8" | "#0284c7" => "#0f2433",
            "#fbbf24" | "#d97706" => "#2a200c",
            "#a78bfa" | "#7c3aed" => "#1f1933",
            "#fb7185" | "#e11d48" => "#2d141c",
            _ => "#0e261d",
        }
    } else {
        match low.as_str() {
            "#38bdf8" | "#0284c7" => "#e0f2fe",
            "#fbbf24" | "#d97706" => "#fef3c7",
            "#a78bfa" | "#7c3aed" => "#ede9fe",
            "#fb7185" | "#e11d48" => "#ffe4e6",
            _ => "#d1fae5",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Soft,
    Ghost,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Warn,
    Danger,
}

/// Core reset stylesheet stripping raw browser underlines, UA body padding, and margin clutter.
pub fn base_style(p: &RunePalette<'_>) -> String {
    format!(
        r#"<style>
html, body {{ margin: 0; padding: 0; background: {canvas}; color: {fg}; font-size: {body}px; line-height: 1.4; }}
a {{ color: {fg}; text-decoration: none; }}
h1, h2, h3, h4, p, pre {{ margin: 0; }}
</style>"#,
        canvas = p.canvas,
        fg = p.fg,
        body = rtype::BODY,
    )
}

/// Full HTML document shell respecting safe-area insets for internal pages.
pub fn page_shell(p: &RunePalette<'_>, title: &str, body_html: &str) -> String {
    let style = base_style(p);
    format!(
        r#"<!doctype html><html><head><title>{}</title>{style}</head><body>{body_html}</body></html>"#,
        esc_html(title)
    )
}

/// Outer padded scroll container with Android 15 edge-to-edge top & bottom safe-area clearance.
pub fn content_column(p: &RunePalette<'_>, inner_html: &str, extra_bottom_dp: u16) -> String {
    let pt = p.safe.top_dp.saturating_add(space::S2);
    let pb = p
        .safe
        .bottom_dp
        .saturating_add(space::S4)
        .saturating_add(extra_bottom_dp);
    let px = space::S4;
    let gap = space::S3;
    format!(
        r#"<div style="display:flex;flex-direction:column;gap:{gap}px;padding-top:{pt}px;padding-right:{px}px;padding-bottom:{pb}px;padding-left:{px}px;background:{};">{inner_html}</div>"#,
        p.canvas
    )
}

/// Top header bar modeled on Rune's calm, scannable typographic headers.
pub fn header_bar(
    p: &RunePalette<'_>,
    title: &str,
    subtitle: Option<&str>,
    left_action: Option<&str>,
    right_actions: &str,
) -> String {
    let left = left_action.unwrap_or("");
    let sub = subtitle
        .map(|s| {
            format!(
                r#"<div style="font-size:{}px;color:{};">{}</div>"#,
                rtype::CAPTION,
                p.muted,
                esc_html(s)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div style="display:flex;flex-direction:row;align-items:center;gap:{}px;">{left}<div style="flex-grow:1;display:flex;flex-direction:column;gap:2px;"><h1 style="font-size:{}px;font-weight:700;color:{};">{title_esc}</h1>{sub}</div>{right_actions}</div>"#,
        space::S2,
        rtype::TITLE,
        p.fg,
        title_esc = esc_html(title),
    )
}

/// Crisp uppercase-style section header row with optional trailing action link.
pub fn section_header(p: &RunePalette<'_>, label: &str, trailing_html: &str) -> String {
    format!(
        r#"<div style="display:flex;flex-direction:row;align-items:center;gap:{}px;margin-top:{}px;margin-bottom:2px;">
            <span style="flex-grow:1;font-size:{}px;font-weight:700;color:{};">{}</span>
            {trailing_html}
        </div>"#,
        space::S2,
        space::S1,
        rtype::CAPTION,
        p.subtle,
        esc_html(label),
    )
}

/// True 1px hairline divider (avoids `border-bottom`/`border-top` shorthand gaps in `cairn-css`).
pub fn hairline(p: &RunePalette<'_>) -> String {
    format!(r#"<div style="height:1px;background:{};"></div>"#, p.border)
}

/// Tactile button matching `rune-kit` `ButtonVariant` semantics.
pub fn button(
    p: &RunePalette<'_>,
    href: &str,
    label: &str,
    variant: ButtonVariant,
    grow: bool,
) -> String {
    let (bg, fg, border_css, weight) = match variant {
        ButtonVariant::Primary => (p.accent, p.accent_fg, String::new(), "700"),
        ButtonVariant::Secondary => (
            p.surface_raised,
            p.fg,
            format!("border:1px solid {};", p.border_strong),
            "600",
        ),
        ButtonVariant::Soft => (
            p.accent_soft,
            p.accent,
            format!("border:1px solid {};", p.border),
            "700",
        ),
        ButtonVariant::Ghost => (p.panel, p.muted, String::new(), "600"),
        ButtonVariant::Danger => (
            p.danger_soft,
            p.danger,
            format!("border:1px solid {};", p.danger),
            "700",
        ),
    };
    let grow_css = if grow { "flex-grow:1;" } else { "" };
    format!(
        r#"<a href="{href}" style="{grow_css}display:flex;flex-direction:row;align-items:center;justify-content:center;padding:{}px {}px;background:{bg};{border_css}color:{fg};border-radius:{}px;font-size:{}px;font-weight:{weight};text-decoration:none;">{}</a>"#,
        space::S2 + 2,
        space::S3,
        radius::MD + 2,
        rtype::LABEL,
        esc_html(label),
    )
}

/// Compact pill filter/selector chip matching Rune's segmented tabs.
pub fn chip(p: &RunePalette<'_>, href: &str, label: &str, active: bool, grow: bool) -> String {
    let grow_css = if grow { "flex-grow:1;" } else { "" };
    let (bg, fg, border_css, weight) = if active {
        (p.accent, p.accent_fg, String::new(), "700")
    } else {
        (
            p.surface,
            p.muted,
            format!("border:1px solid {};", p.border),
            "600",
        )
    };
    format!(
        r#"<a href="{href}" style="{grow_css}display:flex;flex-direction:row;align-items:center;justify-content:center;padding:{}px {}px;background:{bg};{border_css}color:{fg};border-radius:{}px;font-size:{}px;font-weight:{weight};text-decoration:none;">{}</a>"#,
        space::S2,
        space::S3,
        radius::LG,
        rtype::CAPTION,
        esc_html(label),
    )
}

/// Elevated Rune card container with subtle border (or accent highlight).
pub fn card(p: &RunePalette<'_>, inner_html: &str, accent_border: bool) -> String {
    let bc = if accent_border { p.accent } else { p.border };
    format!(
        r#"<div style="display:flex;flex-direction:column;gap:{}px;padding:{}px;background:{};border:1px solid {bc};border-radius:{}px;">{inner_html}</div>"#,
        space::S2,
        space::S3 + 2,
        p.surface,
        radius::LG,
    )
}

/// Interactive list row with optional subtitle and trailing widget.
pub fn list_row(
    p: &RunePalette<'_>,
    href: &str,
    title: &str,
    subtitle: Option<&str>,
    trailing_html: &str,
    accent_border: bool,
) -> String {
    let bc = if accent_border { p.accent } else { p.border };
    let sub = subtitle
        .map(|s| {
            format!(
                r#"<div style="font-size:{}px;color:{};">{}</div>"#,
                rtype::MICRO,
                p.muted,
                esc_html(s)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<a href="{href}" style="display:flex;flex-direction:row;align-items:center;gap:{}px;padding:{}px {}px;background:{};border:1px solid {bc};border-radius:{}px;color:{};text-decoration:none;">
            <div style="flex-grow:1;display:flex;flex-direction:column;gap:2px;">
                <div style="font-size:{}px;font-weight:600;color:{};">{}</div>
                {sub}
            </div>
            {trailing_html}
        </a>"#,
        space::S3,
        space::S3,
        space::S3 + 2,
        p.surface,
        radius::LG,
        p.fg,
        rtype::BODY,
        p.fg,
        esc_html(title),
    )
}

/// Toggle row with crisp pill ON/OFF indicator matching Rune's settings panel.
pub fn toggle_row(
    p: &RunePalette<'_>,
    href: &str,
    title: &str,
    subtitle: Option<&str>,
    on: bool,
) -> String {
    let badge = if on {
        status_pill(p, "ON", Tone::Accent)
    } else {
        status_pill(p, "OFF", Tone::Neutral)
    };
    list_row(p, href, title, subtitle, &badge, on)
}

/// Compact semantic badge pill.
pub fn status_pill(p: &RunePalette<'_>, text: &str, tone: Tone) -> String {
    let (bg, fg) = match tone {
        Tone::Neutral => (p.surface_active, p.muted),
        Tone::Accent => (p.accent_soft, p.accent),
        Tone::Warn => (p.warn_soft, p.warn),
        Tone::Danger => (p.danger_soft, p.danger),
    };
    format!(
        r#"<div style="padding:3px 9px;background:{bg};color:{fg};border-radius:{}px;font-size:{}px;font-weight:700;">{}</div>"#,
        radius::PILL,
        rtype::MICRO,
        esc_html(text),
    )
}

/// Square monogram tile with label and subtitle (used in Speed Dial & Gaming Hub).
pub fn monogram_tile(
    p: &RunePalette<'_>,
    href: &str,
    mono: &str,
    title: &str,
    subtitle: Option<&str>,
    swatch_hex: &str,
    swatch_fg: &str,
) -> String {
    let sub = subtitle
        .map(|s| {
            format!(
                r#"<div style="font-size:{}px;color:{};">{}</div>"#,
                rtype::MICRO,
                p.subtle,
                esc_html(s)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<a href="{href}" style="display:flex;flex-direction:row;align-items:center;gap:{}px;padding:{}px;background:{};border:1px solid {};border-radius:{}px;color:{};text-decoration:none;">
            <div style="width:36px;height:36px;display:flex;flex-direction:row;align-items:center;justify-content:center;background:{swatch_hex};color:{swatch_fg};border-radius:{}px;font-size:{}px;font-weight:700;">{}</div>
            <div style="flex-grow:1;display:flex;flex-direction:column;gap:1px;">
                <div style="font-size:{}px;font-weight:600;color:{};">{}</div>
                {sub}
            </div>
        </a>"#,
        space::S2 + 2,
        space::S2 + 2,
        p.surface,
        p.border,
        radius::LG,
        p.fg,
        radius::MD + 2,
        rtype::CAPTION,
        esc_html(mono),
        rtype::LABEL,
        p.fg,
        esc_html(title),
    )
}

/// Metric card for Quick Access dashboard grids (e.g. Tabs, Games, Bookmarks, Downloads).
pub fn stat_tile(
    p: &RunePalette<'_>,
    href: &str,
    label: &str,
    value: &str,
    highlight: bool,
) -> String {
    let (bg, border_css, label_c, val_c) = if highlight {
        (
            p.accent_soft,
            format!("border:1px solid {};", p.accent),
            p.accent,
            p.fg,
        )
    } else {
        (
            p.surface,
            format!("border:1px solid {};", p.border),
            p.muted,
            p.fg,
        )
    };
    format!(
        r#"<a href="{href}" style="display:flex;flex-direction:column;gap:4px;padding:{}px;background:{bg};{border_css}border-radius:{}px;text-decoration:none;">
            <div style="font-size:{}px;color:{label_c};font-weight:600;">{}</div>
            <div style="font-size:{}px;color:{val_c};font-weight:700;">{}</div>
        </a>"#,
        space::S3,
        radius::LG,
        rtype::CAPTION,
        esc_html(label),
        rtype::TITLE,
        esc_html(value),
    )
}

/// Signature Rune-style omnibox capsule with subtle border and leading accent dot.
pub fn omnibox_capsule(
    p: &RunePalette<'_>,
    href: &str,
    placeholder: &str,
    trailing_badge: Option<&str>,
) -> String {
    let badge = trailing_badge
        .map(|b| status_pill(p, b, Tone::Neutral))
        .unwrap_or_default();
    format!(
        r#"<a href="{href}" style="display:flex;flex-direction:row;align-items:center;gap:{}px;padding:{}px {}px;background:{};border:1px solid {};border-radius:{}px;text-decoration:none;">
            <div style="width:8px;height:8px;background:{};border-radius:4px;"></div>
            <div style="flex-grow:1;font-size:{}px;color:{};">{}</div>
            {badge}
        </a>"#,
        space::S2 + 2,
        space::S3 + 2,
        space::S4,
        p.surface_raised,
        p.border_strong,
        radius::XL,
        p.accent,
        rtype::BODY,
        p.muted,
        esc_html(placeholder),
    )
}

/// Status banner card (info / confirmation / warning).
pub fn banner(p: &RunePalette<'_>, msg: Option<&str>) -> String {
    match msg {
        Some(m) => format!(
            r#"<div style="padding:{}px {}px;background:{};border:1px solid {};border-radius:{}px;color:{};font-size:{}px;font-weight:600;">{}</div>"#,
            space::S2 + 2,
            space::S3,
            p.accent_soft,
            p.accent,
            radius::LG,
            p.accent,
            rtype::CAPTION,
            esc_html(m),
        ),
        None => String::new(),
    }
}

/// Calm empty-state card.
pub fn empty_state(p: &RunePalette<'_>, title: &str, detail: &str) -> String {
    format!(
        r#"<div style="display:flex;flex-direction:column;gap:4px;padding:{}px;background:{};border:1px solid {};border-radius:{}px;">
            <div style="font-size:{}px;font-weight:600;color:{};">{}</div>
            <div style="font-size:{}px;color:{};">{}</div>
        </div>"#,
        space::S4,
        p.panel,
        p.border,
        radius::LG,
        rtype::BODY,
        p.fg,
        esc_html(title),
        rtype::CAPTION,
        p.muted,
        esc_html(detail),
    )
}

/// Floating Rune-style pill navigation dock placed cleanly at the bottom of internal screens.
pub fn floating_dock(p: &RunePalette<'_>, active: &str, tab_count: usize) -> String {
    let nav_item = |id: &str, href: &str, label: &str| {
        let is_act = id == active;
        let (bg, fg, weight) = if is_act {
            (p.accent_soft, p.accent, "700")
        } else {
            (p.surface, p.muted, "600")
        };
        format!(
            r#"<a href="{href}" style="flex-grow:1;display:flex;flex-direction:row;align-items:center;justify-content:center;padding:{}px {}px;background:{bg};color:{fg};border-radius:{}px;font-size:{}px;font-weight:{weight};text-decoration:none;">{}</a>"#,
            space::S2 + 2,
            space::S1,
            radius::MD + 2,
            rtype::CAPTION,
            esc_html(label),
        )
    };
    let tabs_lbl = format!("Tabs {tab_count}");
    format!(
        r#"<div style="display:flex;flex-direction:row;align-items:center;gap:{}px;padding:{}px;background:{};border:1px solid {};border-radius:{}px;margin-top:{}px;">
            {}
            {}
            {}
            {}
            {}
        </div>"#,
        space::S1,
        space::S1 + 2,
        p.surface,
        p.border_strong,
        radius::XL,
        space::S2,
        nav_item("home", "cairn://home", "Home"),
        nav_item("search", "cairn://omnibox", "Search"),
        nav_item("games", "cairn://games", "Games"),
        nav_item("shield", "cairn://shield", "Shield"),
        nav_item("tabs", "cairn://tabs", &tabs_lbl),
    )
}

/// Subtle tonal swatch color derived deterministically for Speed Dial / Favorite monograms.
pub fn mono_swatch(seed: &str, dark: bool) -> (&'static str, &'static str) {
    let hash = seed
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    if dark {
        match hash % 5 {
            0 => ("#0f2d23", "#34d399"),
            1 => ("#10253a", "#38bdf8"),
            2 => ("#2d220d", "#fbbf24"),
            3 => ("#221938", "#a78bfa"),
            _ => ("#311622", "#fb7185"),
        }
    } else {
        match hash % 5 {
            0 => ("#d1fae5", "#047857"),
            1 => ("#e0f2fe", "#0369a1"),
            2 => ("#fef3c7", "#b45309"),
            3 => ("#ede9fe", "#6d28d9"),
            _ => ("#ffe4e6", "#be123c"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rune_palette_and_components_have_no_unsupported_border_shorthands() {
        let p = RunePalette::build(true, "#000000", "#34d399", true, SafeArea::default());
        assert_eq!(p.canvas, "#000000");
        assert_eq!(p.surface, "#12151a");

        let html = page_shell(
            &p,
            "Test",
            &content_column(
                &p,
                &format!(
                    "{}{}{}{}{}{}",
                    header_bar(&p, "Cairn", Some("Sub"), None, ""),
                    omnibox_capsule(&p, "cairn://omnibox", "Search", Some("CS")),
                    button(&p, "cairn://games", "Play", ButtonVariant::Primary, true),
                    toggle_row(&p, "cairn://toggle", "Shield", Some("On"), true),
                    hairline(&p),
                    floating_dock(&p, "home", 3),
                ),
                0,
            ),
        );
        assert!(html.contains("text-decoration: none;"));
        assert!(html.contains("padding-top:52px;"));
        assert!(!html.contains("border-top:"));
        assert!(!html.contains("border-bottom:"));
        assert!(html.contains("cairn://games"));
    }
}
