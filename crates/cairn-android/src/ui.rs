//! Pure-Rust Android mobile-only UI renderer helpers for Cairn Browser (`v0.20.0`, v0.13.0 OLED palette).
//!
//! Zero Apple assets, zero Java/Kotlin/WebView, zero expensive continuous backdrop blur.
//! Uses crisp high-contrast semi-tinted pill surfaces, 1px borders, rounded corners,
//! configurable Compact/Bottom/Top toolbars, modular Start Page, customizable Page Menu,
//! Tab Grid/List overview with thumbnails, Search Engines, History, Reading List,
//! Video Assistant, Downloads, Cairn Shield Security Center, Permissions Dashboard,
//! and Steam-like Web Gaming Hub.

use cairn_compat::{BROWSER_VERSION, ENGINE_NAME};

pub fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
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

#[derive(Debug, Clone, Copy)]
pub struct UiPalette<'a> {
    pub dark: bool,
    pub bg: &'a str,
    pub surface: &'a str,
    pub border: &'a str,
    pub fg: &'a str,
    pub muted: &'a str,
    pub accent: &'a str,
    pub accent_fg: &'a str,
    pub danger: &'a str,
    pub warn: &'a str,
    pub safe: SafeArea,
}

impl<'a> UiPalette<'a> {
    pub fn build(dark: bool, bg_override: &'a str, accent: &'a str, _translucent: bool) -> Self {
        if dark {
            Self {
                dark,
                bg: if bg_override == "#000000" {
                    "#202124"
                } else {
                    bg_override
                },
                surface: "#303134",
                border: "#3c4043",
                fg: "#e8eaed",
                muted: "#9aa0a6",
                accent: if accent == "#34d399" {
                    "#8ab4f8"
                } else {
                    accent
                },
                accent_fg: "#202124",
                danger: "#f28b82",
                warn: "#fdd663",
                safe: SafeArea::default(),
            }
        } else {
            Self {
                dark,
                bg: bg_override,
                surface: "#f1f3f4",
                border: "#dadce0",
                fg: "#202124",
                muted: "#5f6368",
                accent: if accent == "#059669" {
                    "#1a73e8"
                } else {
                    accent
                },
                accent_fg: "#ffffff",
                danger: "#d93025",
                warn: "#ea8600",
                safe: SafeArea::default(),
            }
        }
    }

    pub fn incognito() -> Self {
        Self {
            dark: true,
            bg: "#1f2023",
            surface: "#2d2e31",
            border: "#3c4043",
            fg: "#e8eaed",
            muted: "#9aa0a6",
            accent: "#c58af9",
            accent_fg: "#202124",
            danger: "#f28b82",
            warn: "#fdd663",
            safe: SafeArea::default(),
        }
    }

    pub fn with_safe_area(mut self, safe: SafeArea) -> Self {
        self.safe = safe;
        self
    }
}

/// Shared reset stylesheet removing UA body padding and raw default link underlines.
pub fn reset_style(p: &UiPalette<'_>) -> String {
    format!(
        r#"<style>html,body{{margin:0;padding:0;background:{};color:{};}}a{{text-decoration:none;}}</style>"#,
        p.bg, p.fg
    )
}

pub struct ToolbarSpec<'a> {
    pub layout: &'a str, // "compact" | "bottom" | "top"
    pub tab_count: usize,
    pub active_url: &'a str,
    pub active_host: &'a str,
    pub is_https: bool,
    pub loading: bool,
    pub can_back: bool,
    pub can_forward: bool,
    pub fullscreen: bool,
    pub gamepad_open: bool,
    pub collapsed: bool,
    pub zoom_pct: u16,
}

pub fn render_progress_strip(p: &UiPalette<'_>, loading: bool) -> String {
    if loading {
        format!(
            r#"<div style="height:3px;width:72%;background:{};"></div>"#,
            p.accent
        )
    } else {
        String::new()
    }
}

fn host_pill_label(spec: &ToolbarSpec<'_>) -> String {
    if spec.active_url == "cairn://home" {
        return "Search or website...".to_string();
    }
    if spec.active_url.starts_with("cairn://") {
        let rest = spec.active_url.trim_start_matches("cairn://");
        return format!("cairn://{}", rest.split('?').next().unwrap_or("home"));
    }
    let lock = if spec.is_https { "HTTPS" } else { "HTTP" };
    if spec.zoom_pct != 100 {
        format!("[{lock}] {} ({}%)", spec.active_host, spec.zoom_pct)
    } else {
        format!("[{lock}] {}", spec.active_host)
    }
}

/// Top HUD chrome bar for external pages (or inline top bar inside internal pages).
pub fn render_top_hud(p: &UiPalette<'_>, spec: &ToolbarSpec<'_>) -> String {
    let prog = render_progress_strip(p, spec.loading);
    if spec.fullscreen {
        let pad_lbl = if spec.gamepad_open { "Hide Pad" } else { "Pad" };
        return format!(
            r#"{prog}<div style="display:flex;flex-direction:row;gap:6px;padding-top:{}px;padding-right:10px;padding-bottom:6px;padding-left:10px;background:#090b0f;">
                <a href="cairn://back" style="color:{};padding:6px 10px;background:#111827;border-radius:10px;">&lt; Exit</a>
                <a href="cairn://home" style="color:#f5f6f8;padding:6px 10px;background:#111827;border-radius:10px;">Home</a>
                <a href="cairn://video-assistant" style="color:#38bdf8;padding:6px 10px;background:#111827;border-radius:10px;">Video</a>
                <a href="cairn://toggle-gamepad" style="color:#fbbf24;padding:6px 10px;background:#111827;border-radius:10px;">{pad_lbl}</a>
                <a href="cairn://toggle-perf" style="color:#94a3b8;padding:6px 10px;background:#111827;border-radius:10px;">Perf</a>
            </div>"#,
            p.safe.top_dp.saturating_add(6),
            p.accent
        );
    }
    if spec.collapsed {
        return format!(
            r#"{prog}<div style="display:flex;flex-direction:row;padding-top:{}px;padding-right:12px;padding-bottom:6px;padding-left:12px;background:{};border:1px solid {};">
                <a href="cairn://restore-toolbar" style="flex-grow:1;font-size:11px;color:{};">{} — tap to show controls</a>
                <a href="cairn://tabs" style="font-size:11px;color:{};">[{}]</a>
            </div>"#,
            p.safe.top_dp.saturating_add(4),
            p.surface,
            p.border,
            p.muted,
            esc_html(&host_pill_label(spec)),
            p.accent,
            spec.tab_count
        );
    }
    let pill = esc_html(&host_pill_label(spec));
    match spec.layout {
        "top" => {
            let back_c = if spec.can_back { p.fg } else { p.muted };
            let fwd_c = if spec.can_forward { p.fg } else { p.muted };
            let reload_href = if spec.loading {
                "cairn://stop"
            } else {
                "cairn://reload"
            };
            let reload_lbl = if spec.loading { "X" } else { "R" };
            format!(
                r#"{prog}<div style="display:flex;flex-direction:row;gap:6px;padding-top:{}px;padding-right:10px;padding-bottom:8px;padding-left:10px;background:{};">
                    <a href="cairn://back" style="color:{back_c};padding:8px 10px;">&lt;</a>
                    <a href="cairn://forward" style="color:{fwd_c};padding:8px 8px;">&gt;</a>
                    <a href="{reload_href}" style="color:{};padding:8px 8px;">{reload_lbl}</a>
                    <a href="cairn://menu" style="color:{};padding:8px 8px;background:{};border-radius:12px;">Menu</a>
                    <a href="cairn://omnibox" style="flex-grow:1;color:{};padding:8px 12px;background:{};border:1px solid {};border-radius:16px;">{pill}</a>
                    <a href="cairn://tabs" style="color:{};padding:8px 10px;">[{}]</a>
                </div>"#,
                p.safe.top_dp.saturating_add(8),
                p.surface,
                p.muted,
                p.accent,
                p.bg,
                p.fg,
                p.bg,
                p.border,
                p.fg,
                spec.tab_count
            )
        }
        "compact" => format!(
            r#"{prog}<div style="padding-top:{}px;background:{};"><div style="height:3px;background:{};"></div></div>"#,
            p.safe.top_dp,
            p.bg,
            if spec.is_https { p.accent } else { p.border }
        ),
        _ => format!(
            // Bottom mode keeps a minimal top status bar (HTTPS + Shield + Games).
            r#"{prog}<div style="display:flex;flex-direction:row;gap:8px;padding-top:{}px;padding-right:12px;padding-bottom:6px;padding-left:12px;background:{};">
                <a href="cairn://omnibox" style="flex-grow:1;font-size:11px;color:{};">{pill}</a>
                <a href="cairn://shield" style="font-size:11px;color:{};">Shield</a>
                <a href="cairn://games" style="font-size:11px;color:{};">Games</a>
            </div>"#,
            p.safe.top_dp.saturating_add(4),
            p.surface,
            p.muted,
            p.accent,
            p.fg
        ),
    }
}

/// Bottom floating pill dock for Compact/Bottom/Top layouts.
pub fn render_bottom_dock(p: &UiPalette<'_>, spec: &ToolbarSpec<'_>) -> String {
    if spec.collapsed && !spec.fullscreen {
        return String::new();
    }
    let pill = esc_html(&host_pill_label(spec));
    let reload_href = if spec.loading {
        "cairn://stop"
    } else {
        "cairn://reload"
    };
    let reload_lbl = if spec.loading { "Stop" } else { "R" };
    let back_c = if spec.can_back { p.fg } else { p.muted };
    let fwd_c = if spec.can_forward { p.fg } else { p.muted };
    match spec.layout {
        "compact" => format!(
            r#"<div style="display:flex;flex-direction:row;gap:6px;padding-top:8px;padding-right:10px;padding-bottom:{}px;padding-left:10px;background:{};border:1px solid {};border-radius:16px;">
                <a href="cairn://menu" style="color:{};padding:8px 10px;background:{};border-radius:12px;">Menu</a>
                <a href="cairn://omnibox" style="flex-grow:1;color:{};padding:8px 12px;background:{};border:1px solid {};border-radius:16px;">{pill}</a>
                <a href="{reload_href}" style="color:{};padding:8px 10px;">{reload_lbl}</a>
                <a href="cairn://tabs" style="color:{};padding:8px 10px;background:{};border-radius:12px;">[{}]</a>
            </div>"#,
            p.safe.bottom_dp.max(8),
            p.surface,
            p.border,
            p.accent,
            p.bg,
            p.fg,
            p.bg,
            p.border,
            p.muted,
            p.fg,
            p.bg,
            spec.tab_count
        ),
        "top" => format!(
            r#"<div style="display:flex;flex-direction:row;gap:6px;padding-top:8px;padding-right:12px;padding-bottom:{}px;padding-left:12px;background:{};">
                <a href="cairn://home" style="flex-grow:1;color:{};padding:8px;">Home</a>
                <a href="cairn://games" style="flex-grow:1;color:{};padding:8px;">Games</a>
                <a href="cairn://bookmarks" style="flex-grow:1;color:{};padding:8px;">Marks</a>
                <a href="cairn://shield" style="flex-grow:1;color:{};padding:8px;">Shield</a>
                <a href="cairn://settings" style="flex-grow:1;color:{};padding:8px;">Settings</a>
            </div>"#,
            p.safe.bottom_dp.max(8),
            p.surface,
            p.accent,
            p.fg,
            p.fg,
            p.fg,
            p.muted
        ),
        _ => format!(
            // Bottom Safari-style floating pill + thumb navigation row.
            r#"<div style="padding-top:8px;padding-right:10px;padding-bottom:{}px;padding-left:10px;background:{};display:flex;flex-direction:column;gap:6px;">
                <div style="display:flex;flex-direction:row;gap:6px;">
                    <a href="cairn://menu" style="color:{};padding:7px 10px;background:{};border:1px solid {};border-radius:12px;">Menu</a>
                    <a href="cairn://omnibox" style="flex-grow:1;color:{};padding:7px 12px;background:{};border:1px solid {};border-radius:16px;">{pill}</a>
                    <a href="{reload_href}" style="color:{};padding:7px 10px;">{reload_lbl}</a>
                </div>
                <div style="display:flex;flex-direction:row;gap:6px;">
                    <a href="cairn://back" style="flex-grow:1;color:{back_c};padding:6px;">&lt;</a>
                    <a href="cairn://forward" style="flex-grow:1;color:{fwd_c};padding:6px;">&gt;</a>
                    <a href="cairn://home" style="flex-grow:1;color:{};padding:6px;">Home</a>
                    <a href="cairn://games" style="flex-grow:1;color:{};padding:6px;">Games</a>
                    <a href="cairn://tabs" style="flex-grow:1;color:{};padding:6px;">[{}]</a>
                </div>
            </div>"#,
            p.safe.bottom_dp.max(8),
            p.surface,
            p.accent,
            p.bg,
            p.border,
            p.fg,
            p.bg,
            p.border,
            p.muted,
            p.accent,
            p.fg,
            p.fg,
            spec.tab_count
        ),
    }
}

pub fn render_banner(p: &UiPalette<'_>, msg: Option<&str>) -> String {
    match msg {
        Some(m) => format!(
            r#"<div style="padding:10px 14px;background:{};border:1px solid {};color:{};border-radius:12px;margin-bottom:8px;">{}</div>"#,
            p.surface,
            p.accent,
            p.accent,
            esc_html(m)
        ),
        None => String::new(),
    }
}

pub struct TabCardView<'a> {
    pub idx: usize,
    pub id: u64,
    pub title: &'a str,
    pub url: &'a str,
    pub group: &'a str,
    pub is_active: bool,
    pub is_private: bool,
    pub is_game: bool,
    pub pinned: bool,
    pub locked: bool,
    pub has_thumb: bool,
}

pub fn render_tabs_overview(
    p: &UiPalette<'_>,
    tabs: &[TabCardView<'_>],
    groups: &[String],
    active_group: &str,
    grid_view: bool,
    closed_count: usize,
    search_query: &str,
) -> String {
    let mut group_chips = String::new();
    let all_active = active_group.is_empty() || active_group == "All";
    let chip_style = |sel: bool| {
        if sel {
            format!(
                "padding:7px 12px;background:{};color:{};border-radius:12px;font-weight:bold;",
                p.accent, p.accent_fg
            )
        } else {
            format!(
                "padding:7px 12px;background:{};color:{};border:1px solid {};border-radius:12px;",
                p.surface, p.fg, p.border
            )
        }
    };
    group_chips.push_str(&format!(
        r#"<a href="cairn://tab-group/All" style="{}">All</a>"#,
        chip_style(all_active)
    ));
    for g in groups {
        let sel = active_group.eq_ignore_ascii_case(g);
        group_chips.push_str(&format!(
            r#"<a href="cairn://tab-group/{}" style="{}">{}</a>"#,
            esc_html(g),
            chip_style(sel),
            esc_html(g)
        ));
    }
    group_chips.push_str(&format!(
        r#"<a href="cairn://tab-group/Private" style="{}">Private</a>"#,
        chip_style(active_group == "Private")
    ));

    let q_low = search_query.to_ascii_lowercase();
    let mut items = String::new();
    for t in tabs {
        if active_group == "Private" {
            if !t.is_private {
                continue;
            }
        } else if !all_active && !t.group.eq_ignore_ascii_case(active_group) {
            continue;
        }
        if !q_low.is_empty()
            && !t.title.to_ascii_lowercase().contains(&q_low)
            && !t.url.to_ascii_lowercase().contains(&q_low)
        {
            continue;
        }
        let mut badge = String::new();
        if t.pinned {
            badge.push_str("[Pin] ");
        }
        if t.locked {
            badge.push_str("[Lock] ");
        }
        if t.is_private {
            badge.push_str("[Private] ");
        } else if t.is_game {
            badge.push_str("[Game] ");
        } else if t.is_active {
            badge.push_str("[Active] ");
        }
        let border_c = if t.is_active { p.accent } else { p.border };
        let thumb_html = if grid_view && t.has_thumb {
            format!(
                r#"<img src="cairn-thumb://{}" style="width:96px;height:64px;border-radius:8px;">"#,
                t.id
            )
        } else if grid_view {
            format!(
                r#"<div style="padding:18px 10px;background:{};border-radius:8px;color:{};font-size:11px;">{}</div>"#,
                p.bg,
                p.muted,
                esc_html(t.group)
            )
        } else {
            String::new()
        };
        let pin_lbl = if t.pinned { "Unpin" } else { "Pin" };
        let lock_lbl = if t.locked { "Unlock" } else { "Lock" };
        items.push_str(&format!(
            r#"<div style="display:flex;flex-direction:column;gap:6px;padding:12px;background:{};border:1px solid {border_c};border-radius:14px;">
                <a href="cairn://switch-tab/{}" style="display:flex;flex-direction:row;gap:8px;color:{};">{thumb_html}
                    <div style="flex-grow:1;">
                        <div style="font-weight:bold;color:{};">{badge}{}</div>
                        <div style="font-size:11px;color:{};">{} • {}</div>
                    </div>
                </a>
                <div style="display:flex;flex-direction:row;gap:8px;font-size:11px;">
                    <a href="cairn://pin-tab/{}" style="color:{};">{pin_lbl}</a>
                    <a href="cairn://lock-tab/{}" style="color:{};">{lock_lbl}</a>
                    <a href="cairn://close-tab/{}" style="color:{};">Close</a>
                </div>
            </div>"#,
            p.surface,
            t.idx,
            p.fg,
            p.fg,
            esc_html(t.title),
            p.muted,
            esc_html(t.group),
            esc_html(t.url),
            t.idx,
            p.accent,
            t.idx,
            p.warn,
            t.idx,
            p.danger
        ));
    }
    if items.is_empty() {
        items = format!(
            r#"<div style="padding:14px;background:{};border-radius:12px;color:{};">No tabs match this group/filter.</div>"#,
            p.surface, p.muted
        );
    }
    let view_lbl = if grid_view { "List" } else { "Grid" };
    let container_css = if grid_view {
        "display:grid;grid-template-columns:repeat(2, 1fr);gap:10px;"
    } else {
        "display:flex;flex-direction:column;gap:8px;"
    };
    let closed_btn = if closed_count > 0 {
        format!(
            r#"<a href="cairn://restore-closed" style="padding:10px 12px;background:{};border:1px solid {};color:{};border-radius:12px;">Reopen Closed ({closed_count})</a>"#,
            p.surface, p.border, p.accent
        )
    } else {
        String::new()
    };
    format!(
        r#"<!doctype html><html><head><title>Tabs</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <h1 style="flex-grow:1;color:{};margin:0;">Tabs ({})</h1>
                <a href="cairn://toggle-tab-view" style="padding:8px 12px;background:{};border:1px solid {};color:{};border-radius:10px;">{view_lbl}</a>
                <a href="cairn://search-tabs" style="padding:8px 12px;background:{};border:1px solid {};color:{};border-radius:10px;">Search</a>
                <a href="cairn://back" style="padding:8px 12px;background:{};color:{};border-radius:10px;font-weight:bold;">Done</a>
            </div>
            <div style="display:flex;flex-direction:row;gap:6px;margin-bottom:10px;">{group_chips}</div>
            <div style="{container_css}">{items}</div>
            <div style="display:flex;flex-direction:row;gap:8px;margin-top:12px;">
                <a href="cairn://new-tab" style="flex-grow:1;padding:12px;background:{};color:{};border-radius:12px;font-weight:bold;">+ New Tab</a>
                <a href="cairn://new-private-tab" style="flex-grow:1;padding:12px;background:{};border:1px solid {};color:{};border-radius:12px;">+ Private</a>
                <a href="cairn://dup-active-tab" style="padding:12px;background:{};border:1px solid {};color:{};border-radius:12px;">Dup</a>
            </div>
            <div style="display:flex;flex-direction:row;gap:8px;margin-top:8px;">{closed_btn}
                <a href="cairn://close-other-tabs" style="padding:10px;background:{};border-radius:10px;color:{};">Close Others</a>
                <a href="cairn://close-private-tabs" style="padding:10px;background:{};border-radius:10px;color:{};">Close Private</a>
                <a href="cairn://close-all-tabs" style="padding:10px;background:{};border-radius:10px;color:{};">Close All</a>
            </div>
        </body></html>"#,
        p.bg,
        p.fg,
        p.accent,
        tabs.len(),
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.accent,
        p.accent_fg,
        p.accent,
        p.accent_fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.muted,
        p.surface,
        p.danger,
        p.surface,
        p.danger
    )
}

/// Customizable Safari-inspired Page Menu (`cairn://menu`).
pub fn render_page_menu(
    p: &UiPalette<'_>,
    host: &str,
    is_https: bool,
    zoom_pct: u16,
    pins: &[String],
    all_actions: &[(&str, &str, &str)],
) -> String {
    let mut pinned_html = String::new();
    for pin_id in pins {
        if let Some((_, label, href)) = all_actions.iter().find(|(id, _, _)| id == pin_id) {
            pinned_html.push_str(&format!(
                r#"<a href="{href}" style="padding:12px;background:{};border:1px solid {};color:{};border-radius:12px;font-weight:bold;">{}</a>"#,
                p.surface, p.border, p.accent, esc_html(label)
            ));
        }
    }
    if pinned_html.is_empty() {
        pinned_html = format!(
            r#"<div style="color:{};font-size:12px;">No pinned actions — tap Customize Menu below.</div>"#,
            p.muted
        );
    }
    let mut full_rows = String::new();
    for (_, label, href) in all_actions {
        full_rows.push_str(&format!(
            r#"<a href="{href}" style="padding:12px 14px;background:{};border:1px solid {};color:{};border-radius:12px;">{}</a>"#,
            p.surface, p.border, p.fg, esc_html(label)
        ));
    }
    let sec_lbl = if is_https {
        "HTTPS verified via rustls"
    } else {
        "Internal / HTTP"
    };
    format!(
        r#"<!doctype html><html><head><title>Page Menu</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <h1 style="flex-grow:1;color:{};margin:0;">Page Menu</h1>
                <a href="cairn://menu-edit" style="padding:8px 12px;background:{};border:1px solid {};color:{};border-radius:10px;">Customize</a>
                <a href="cairn://back" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Done</a>
            </div>
            <div style="padding:12px 14px;background:{};border:1px solid {};border-radius:12px;margin-bottom:10px;">
                <div style="font-weight:bold;">{}</div>
                <div style="font-size:11px;color:{};">{sec_lbl} • Android Mobile • Text Zoom: {zoom_pct}%</div>
            </div>
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <a href="cairn://zoom/out" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">A- ({zoom_pct}%)</a>
                <a href="cairn://zoom/reset" style="padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">100%</a>
                <a href="cairn://zoom/in" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">A+</a>
            </div>
            <div style="font-size:12px;color:{};margin-bottom:6px;">Quick Access (Pinned)</div>
            <div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:8px;margin-bottom:12px;">{pinned_html}</div>
            <div style="font-size:12px;color:{};margin-bottom:6px;">All Page &amp; Browser Actions</div>
            <div style="display:flex;flex-direction:column;gap:8px;">{full_rows}
                <a href="cairn://engines" style="padding:12px 14px;background:{};border:1px solid {};color:{};border-radius:12px;">Search Engines</a>
                <a href="cairn://history" style="padding:12px 14px;background:{};border:1px solid {};color:{};border-radius:12px;">History</a>
                <a href="cairn://reading-list" style="padding:12px 14px;background:{};border:1px solid {};color:{};border-radius:12px;">Reading List</a>
                <a href="cairn://downloads" style="padding:12px 14px;background:{};border:1px solid {};color:{};border-radius:12px;">Downloads</a>
                <a href="cairn://settings" style="padding:12px 14px;background:{};color:{};border-radius:12px;font-weight:bold;">Browser Settings</a>
            </div>
        </body></html>"#,
        p.bg,
        p.fg,
        p.accent,
        p.surface,
        p.border,
        p.accent,
        p.surface,
        p.fg,
        p.surface,
        p.border,
        esc_html(host),
        p.muted,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.muted,
        p.surface,
        p.border,
        p.fg,
        p.muted,
        p.muted,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.accent,
        p.accent_fg
    )
}

pub fn render_menu_editor(
    p: &UiPalette<'_>,
    pins: &[String],
    all_actions: &[(&str, &str, &str)],
) -> String {
    let mut rows = String::new();
    for (id, label, _) in all_actions {
        let on = pins.iter().any(|x| x == id);
        let badge = if on {
            "PINNED — tap to remove"
        } else {
            "Tap to pin"
        };
        let bc = if on { p.accent } else { p.border };
        rows.push_str(&format!(
            r#"<a href="cairn://menu-pin/{id}" style="display:flex;flex-direction:row;padding:12px 14px;background:{};border:1px solid {bc};border-radius:12px;color:{};">
                <span style="flex-grow:1;font-weight:bold;">{}</span><span style="color:{};font-size:11px;">{badge}</span>
            </a>"#,
            p.surface,
            p.fg,
            esc_html(label),
            if on { p.accent } else { p.muted }
        ));
    }
    format!(
        r#"<!doctype html><html><head><title>Customize Page Menu</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <h1 style="flex-grow:1;color:{};margin:0;">Customize Menu</h1>
                <a href="cairn://menu" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Done</a>
            </div>
            <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>
        </body></html>"#,
        p.bg, p.fg, p.accent, p.accent, p.accent_fg
    )
}

/// Samsung-Internet-inspired Cairn Video Assistant HUD (`cairn://video-assistant`).
pub fn render_video_assistant(p: &UiPalette<'_>, host: &str, banner: Option<&str>) -> String {
    let notice = render_banner(p, banner);
    format!(
        r#"<!doctype html><html><head><title>Video Assistant</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">{notice}
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <h1 style="flex-grow:1;color:{};margin:0;">Video Assistant</h1>
                <a href="cairn://back" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Back</a>
            </div>
            <div style="padding:12px;background:{};border:1px solid {};border-radius:12px;margin-bottom:12px;">Active site: {}</div>
            <div style="display:grid;grid-template-columns:repeat(3, 1fr);gap:8px;margin-bottom:12px;">
                <a href="cairn://media/seek_back" style="padding:14px;background:{};border:1px solid {};color:{};border-radius:12px;">-10s</a>
                <a href="cairn://media/play_pause" style="padding:14px;background:{};color:{};border-radius:12px;font-weight:bold;">Play / Pause</a>
                <a href="cairn://media/seek_fwd" style="padding:14px;background:{};border:1px solid {};color:{};border-radius:12px;">+10s</a>
                <a href="cairn://media/mute" style="padding:12px;background:{};border:1px solid {};color:{};border-radius:12px;">Mute / Unmute</a>
                <a href="cairn://media/captions" style="padding:12px;background:{};border:1px solid {};color:{};border-radius:12px;">Captions</a>
                <a href="cairn://toggle-fullscreen" style="padding:12px;background:{};border:1px solid {};color:{};border-radius:12px;">Fullscreen</a>
            </div>
            <div style="font-size:12px;color:{};margin-bottom:6px;">Playback Speed</div>
            <div style="display:flex;flex-direction:row;gap:6px;margin-bottom:14px;">
                <a href="cairn://media/speed_05" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">0.5x</a>
                <a href="cairn://media/speed_1" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">1x</a>
                <a href="cairn://media/speed_125" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">1.25x</a>
                <a href="cairn://media/speed_15" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">1.5x</a>
                <a href="cairn://media/speed_2" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">2x</a>
            </div>
            <div style="padding:12px;background:{};border:1px solid {};border-radius:12px;font-size:11px;color:{};">
                Honest Pure-Rust NativeActivity Note: Controls dispatch directly to active HTML5 &lt;video&gt;/&lt;audio&gt; elements. OS Picture-in-Picture, lock-screen MediaSessionCompat, system brightness/volume streams, and Widevine DRM require Java/AndroidX APIs not included in this zero-Java build.
            </div>
        </body></html>"#,
        p.bg,
        p.fg,
        p.accent,
        p.surface,
        p.fg,
        p.surface,
        p.border,
        esc_html(host),
        p.surface,
        p.border,
        p.fg,
        p.accent,
        p.accent_fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.muted,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.muted
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings_html(
    p: &UiPalette<'_>,
    toolbar_layout: &str,
    theme_mode: &str,
    accent_id: &str,
    auto_hide: bool,
    translucent: bool,
    https_only: bool,
    strip_tracking: bool,
    reject_cookies: bool,
    anti_fp: bool,
    hide_news: bool,
    active_engine_name: &str,
    banner: Option<&str>,
) -> String {
    let notice = render_banner(p, banner);
    let chip = |sel: bool, href: &str, lbl: &str| {
        if sel {
            format!(
                r#"<a href="{href}" style="flex-grow:1;padding:10px;background:{};color:{};border-radius:10px;font-weight:bold;">{lbl}</a>"#,
                p.accent, p.accent_fg
            )
        } else {
            format!(
                r#"<a href="{href}" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">{lbl}</a>"#,
                p.surface, p.border, p.fg
            )
        }
    };
    let toggle = |on: bool, href: &str, lbl: &str| {
        format!(
            r#"<a href="{href}" style="display:flex;flex-direction:row;padding:12px 14px;background:{};border:1px solid {};border-radius:12px;color:{};">
                <span style="flex-grow:1;">{lbl}</span><span style="color:{};font-weight:bold;">{}</span>
            </a>"#,
            p.surface,
            p.border,
            p.fg,
            if on { p.accent } else { p.muted },
            if on { "ON" } else { "OFF" }
        )
    };
    format!(
        r#"<!doctype html><html><head><title>Settings</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">{notice}
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <h1 style="flex-grow:1;color:{};margin:0;">Settings</h1>
                <a href="cairn://home" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Home</a>
                <a href="cairn://back" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Done</a>
            </div>
            <div style="font-size:12px;color:{};margin-bottom:6px;">Toolbar Layout (Safari-inspired)</div>
            <div style="display:flex;flex-direction:row;gap:6px;margin-bottom:10px;">
                {} {} {}
            </div>
            <div style="font-size:12px;color:{};margin-bottom:6px;">Appearance Theme</div>
            <div style="display:flex;flex-direction:row;gap:6px;margin-bottom:10px;">
                {} {} {}
            </div>
            <div style="font-size:12px;color:{};margin-bottom:6px;">Accent Color</div>
            <div style="display:flex;flex-direction:row;gap:6px;margin-bottom:10px;">
                {} {} {} {} {}
            </div>
            <div style="display:flex;flex-direction:column;gap:8px;margin-bottom:12px;">
                {} {}
                <a href="cairn://home-edit" style="padding:12px 14px;background:{};border:1px solid {};border-radius:12px;color:{};">Customize Start Page Sections &amp; Background</a>
                <a href="cairn://menu-edit" style="padding:12px 14px;background:{};border:1px solid {};border-radius:12px;color:{};">Customize Page Menu Quick Actions</a>
                <a href="cairn://engines" style="padding:12px 14px;background:{};border:1px solid {};border-radius:12px;color:{};">Search Engine: {}</a>
            </div>
            <div style="font-size:12px;color:{};margin-bottom:6px;">Privacy &amp; Security</div>
            <div style="display:flex;flex-direction:column;gap:8px;margin-bottom:12px;">
                {} {} {} {} {}
                <a href="cairn://security" style="padding:12px 14px;background:{};border:1px solid {};border-radius:12px;color:{};font-weight:bold;">Cairn Shield Encryption &amp; Security Center</a>
                <a href="cairn://permissions" style="padding:12px 14px;background:{};border:1px solid {};border-radius:12px;color:{};">Website Permissions Dashboard</a>
            </div>
            <div style="display:flex;flex-direction:row;gap:8px;">
                <a href="cairn://clear-history" style="flex-grow:1;padding:12px;background:{};border:1px solid {};color:{};border-radius:12px;">Clear History</a>
                <a href="cairn://clear-caches" style="flex-grow:1;padding:12px;background:{};border:1px solid {};color:{};border-radius:12px;">Clear Caches</a>
            </div>
            <div style="font-size:11px;color:{};margin-top:12px;">{ENGINE_NAME} {BROWSER_VERSION} • Pure Rust Android NativeActivity</div>
        </body></html>"#,
        p.bg,
        p.fg,
        p.accent,
        p.surface,
        p.fg,
        p.accent,
        p.accent_fg,
        p.muted,
        chip(
            toolbar_layout == "compact",
            "cairn://layout/compact",
            "Compact"
        ),
        chip(
            toolbar_layout == "bottom",
            "cairn://layout/bottom",
            "Bottom"
        ),
        chip(toolbar_layout == "top", "cairn://layout/top", "Top"),
        p.muted,
        chip(theme_mode == "dark", "cairn://theme-mode/dark", "Dark"),
        chip(theme_mode == "light", "cairn://theme-mode/light", "Light"),
        chip(
            theme_mode == "system",
            "cairn://theme-mode/system",
            "System"
        ),
        p.muted,
        chip(accent_id == "emerald", "cairn://accent/emerald", "Emr"),
        chip(accent_id == "sky", "cairn://accent/sky", "Sky"),
        chip(accent_id == "amber", "cairn://accent/amber", "Amb"),
        chip(accent_id == "violet", "cairn://accent/violet", "Vio"),
        chip(accent_id == "rose", "cairn://accent/rose", "Ros"),
        toggle(
            auto_hide,
            "cairn://toggle-auto-hide",
            "Auto-hide Toolbar on Scroll"
        ),
        toggle(
            translucent,
            "cairn://toggle-translucent",
            "Translucent Pill Surfaces"
        ),
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.accent,
        esc_html(active_engine_name),
        p.muted,
        toggle(
            https_only,
            "cairn://privacy-toggle/https",
            "HTTPS-Only Upgrade"
        ),
        toggle(
            strip_tracking,
            "cairn://privacy-toggle/tracking",
            "Strip Tracking Parameters"
        ),
        toggle(
            reject_cookies,
            "cairn://privacy-toggle/cookies",
            "Reject Cookie Banners"
        ),
        toggle(
            anti_fp,
            "cairn://privacy-toggle/fp",
            "Anti-Fingerprinting Shield"
        ),
        toggle(
            hide_news,
            "cairn://privacy-toggle/news",
            "Hide Newsletter Overlays"
        ),
        p.surface,
        p.border,
        p.accent,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.danger,
        p.surface,
        p.border,
        p.warn,
        p.muted
    )
}

pub fn render_search_engines_html(
    p: &UiPalette<'_>,
    default_id: &str,
    engines: &[(String, String, String, bool)], // (id, name, bang, is_builtin)
    banner: Option<&str>,
) -> String {
    let notice = render_banner(p, banner);
    let mut rows = String::new();
    for (id, name, bang, builtin) in engines {
        let active = id == default_id;
        let bc = if active { p.accent } else { p.border };
        let status = if active { "DEFAULT" } else { "Use" };
        let del = if !builtin {
            format!(
                r#"<a href="cairn://del-engine/{}" style="color:{};padding:0 8px;">Remove</a>"#,
                esc_html(id),
                p.danger
            )
        } else {
            String::new()
        };
        rows.push_str(&format!(
            r#"<div style="display:flex;flex-direction:row;gap:8px;padding:12px;background:{};border:1px solid {bc};border-radius:12px;">
                <a href="cairn://set-engine/{}" style="flex-grow:1;color:{};">{} (!{})</a>
                <span style="color:{};font-size:11px;font-weight:bold;">{status}</span>{del}
            </div>"#,
            p.surface,
            esc_html(id),
            p.fg,
            esc_html(name),
            esc_html(bang),
            if active { p.accent } else { p.muted }
        ));
    }
    format!(
        r#"<!doctype html><html><head><title>Search Engines</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">{notice}
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <h1 style="flex-grow:1;color:{};margin:0;">Search Engines</h1>
                <a href="cairn://add-engine" style="padding:8px 12px;background:{};color:{};border-radius:10px;font-weight:bold;">+ Custom</a>
                <a href="cairn://settings" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Back</a>
            </div>
            <div style="font-size:11px;color:{};margin-bottom:8px;">Tip: Use !g, !ddg, !br, !sp, !ec, !b, !w, !gh in the omnibox. Custom format: Name|https://site/search?q={{query}}</div>
            <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>
        </body></html>"#,
        p.bg, p.fg, p.accent, p.accent, p.accent_fg, p.surface, p.fg, p.muted
    )
}

pub struct HomeSectionData<'a> {
    pub tab_count: usize,
    pub is_private: bool,
    pub active_engine_name: &'a str,
    pub filter_source_count: usize,
    pub total_blocked: u64,
    pub game_count: usize,
    pub download_count: usize,
    pub bookmark_count: usize,
    pub quick_games: &'a [(u64, &'a str, &'a str)], // (id, monogram, title)
    pub favorites: &'a [(&'a str, &'a str, &'a str)], // (url, monogram, title)
    pub frequently_visited: &'a [(&'a str, &'a str, u32)], // (url, title, visits)
    pub reading_list: &'a [(u64, &'a str, &'a str)], // (id, url, title)
    pub closed_tabs: &'a [(&'a str, &'a str)],      // (url, title)
    pub sections: &'a [(&'a str, bool)],            // (id, visible)
}

pub fn render_home_v15(
    p: &UiPalette<'_>,
    top_bar: &str,
    bottom_dock: &str,
    banner: Option<&str>,
    data: &HomeSectionData<'_>,
) -> String {
    let notice = render_banner(p, banner);
    let mode_badge = if data.is_private { " • Private" } else { "" };
    let mut sections_html = String::new();
    for (sec_id, visible) in data.sections {
        if !visible {
            continue;
        }
        match *sec_id {
            "quick_links" => {
                sections_html.push_str(&format!(
                    r#"<div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:10px;">
                        <a href="cairn://games" style="padding:13px;background:{};color:{};border-radius:14px;font-weight:bold;">Gaming Hub ({})</a>
                        <a href="cairn://tabs" style="padding:13px;background:{};border:1px solid {};color:{};border-radius:14px;">Tabs ({})</a>
                        <a href="cairn://bookmarks" style="padding:13px;background:{};border:1px solid {};color:{};border-radius:14px;">Bookmarks ({})</a>
                        <a href="cairn://downloads" style="padding:13px;background:{};border:1px solid {};color:{};border-radius:14px;">Downloads ({})</a>
                        <a href="cairn://shield" style="padding:13px;background:{};border:1px solid {};color:{};border-radius:14px;">Ad Shield</a>
                        <a href="cairn://new-private-tab" style="padding:13px;background:{};border:1px solid {};color:{};border-radius:14px;">Private Tab</a>
                    </div>"#,
                    p.accent,
                    p.accent_fg,
                    data.game_count,
                    p.surface,
                    p.border,
                    p.fg,
                    data.tab_count,
                    p.surface,
                    p.border,
                    p.fg,
                    data.bookmark_count,
                    p.surface,
                    p.border,
                    p.fg,
                    data.download_count,
                    p.surface,
                    p.border,
                    p.fg,
                    p.surface,
                    p.border,
                    p.fg
                ));
            }
            "favorites" => {
                let mut tiles = String::new();
                for (url, mono, title) in data.favorites.iter().take(6) {
                    tiles.push_str(&format!(
                        r#"<a href="{}" style="padding:10px;background:{};border:1px solid {};border-radius:12px;color:{};">[{}] {}</a>"#,
                        esc_html(url),
                        p.surface,
                        p.border,
                        p.fg,
                        esc_html(mono),
                        esc_html(title)
                    ));
                }
                if !tiles.is_empty() {
                    sections_html.push_str(&format!(
                        r#"<div style="font-size:12px;color:{};">Favorites / Speed Dial</div>
                        <div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:8px;">{tiles}</div>"#,
                        p.muted
                    ));
                }
            }
            "gaming" => {
                let mut gtiles = String::new();
                for (gid, mono, title) in data.quick_games.iter().take(4) {
                    gtiles.push_str(&format!(
                        r#"<a href="cairn://play-game/{gid}" style="padding:11px;background:{};border:1px solid {};border-radius:12px;color:{};">[{}] {}</a>"#,
                        p.surface,
                        p.border,
                        p.fg,
                        esc_html(mono),
                        esc_html(title)
                    ));
                }
                sections_html.push_str(&format!(
                    r#"<div style="display:flex;flex-direction:row;gap:8px;">
                        <span style="flex-grow:1;font-size:12px;color:{};">Quick Play</span>
                        <a href="cairn://games" style="font-size:11px;color:{};">All {} games &gt;</a>
                    </div>
                    <div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:8px;">{gtiles}</div>"#,
                    p.muted, p.accent, data.game_count
                ));
            }
            "privacy_report" => {
                sections_html.push_str(&format!(
                    r#"<a href="cairn://shield" style="padding:12px 14px;background:{};border:1px solid {};border-radius:14px;color:{};">
                        <div style="font-weight:bold;color:{};">Privacy Report</div>
                        <div style="font-size:11px;color:{};">{} requests blocked • {} filter lists active</div>
                    </a>"#,
                    p.surface,
                    p.border,
                    p.fg,
                    p.accent,
                    p.muted,
                    data.total_blocked,
                    data.filter_source_count
                ));
            }
            "frequently_visited" if !data.frequently_visited.is_empty() => {
                let mut rows = String::new();
                for (url, title, visits) in data.frequently_visited.iter().take(4) {
                    rows.push_str(&format!(
                        r#"<a href="{}" style="padding:9px 12px;background:{};border:1px solid {};border-radius:10px;color:{};">{} ({visits}x)</a>"#,
                        esc_html(url),
                        p.surface,
                        p.border,
                        p.fg,
                        esc_html(title)
                    ));
                }
                sections_html.push_str(&format!(
                    r#"<div style="display:flex;flex-direction:row;"><span style="flex-grow:1;font-size:12px;color:{};">Frequently Visited</span><a href="cairn://history" style="font-size:11px;color:{};">History &gt;</a></div>
                    <div style="display:flex;flex-direction:column;gap:6px;">{rows}</div>"#,
                    p.muted, p.accent
                ));
            }
            "reading_list" if !data.reading_list.is_empty() => {
                let mut rows = String::new();
                for (_, url, title) in data.reading_list.iter().take(3) {
                    rows.push_str(&format!(
                        r#"<a href="{}" style="padding:9px 12px;background:{};border:1px solid {};border-radius:10px;color:{};">{}</a>"#,
                        esc_html(url),
                        p.surface,
                        p.border,
                        p.fg,
                        esc_html(title)
                    ));
                }
                sections_html.push_str(&format!(
                    r#"<div style="display:flex;flex-direction:row;"><span style="flex-grow:1;font-size:12px;color:{};">Reading List</span><a href="cairn://reading-list" style="font-size:11px;color:{};">Manage &gt;</a></div>
                    <div style="display:flex;flex-direction:column;gap:6px;">{rows}</div>"#,
                    p.muted, p.accent
                ));
            }
            "recently_closed" if !data.closed_tabs.is_empty() => {
                let (url, title) = data.closed_tabs[0];
                sections_html.push_str(&format!(
                    r#"<a href="cairn://restore-closed" style="padding:10px 12px;background:{};border:1px solid {};border-radius:12px;color:{};">Reopen Closed Tab: {} ({})</a>"#,
                    p.surface,
                    p.border,
                    p.accent,
                    esc_html(title),
                    esc_html(url)
                ));
            }
            "downloads" if data.download_count > 0 => {
                sections_html.push_str(&format!(
                    r#"<a href="cairn://downloads" style="padding:10px 12px;background:{};border:1px solid {};border-radius:12px;color:{};">Open Downloads ({})</a>"#,
                    p.surface, p.border, p.fg, data.download_count
                ));
            }
            _ => {}
        }
    }
    let top_pad = if top_bar.is_empty() {
        p.safe.top_dp.saturating_add(14)
    } else {
        16
    };
    format!(
        r#"<!doctype html><html><head><title>Cairn Home</title>
        <style>html,body{{margin:0;padding:0;background:{};color:{};}}a{{text-decoration:none;}}</style>
        </head><body>{top_bar}
        <div style="padding-top:{top_pad}px;padding-right:16px;padding-bottom:16px;padding-left:16px;display:flex;flex-direction:column;gap:12px;">{notice}
            <div style="display:flex;flex-direction:row;gap:8px;">
                <h1 style="flex-grow:1;color:{};margin:0;">Cairn{mode_badge}</h1>
                <a href="cairn://home-edit" style="padding:8px 12px;background:{};border:1px solid {};color:{};border-radius:10px;">Edit</a>
                <a href="cairn://settings" style="padding:8px 12px;background:{};border:1px solid {};color:{};border-radius:10px;">Settings</a>
            </div>
            <div style="font-size:11px;color:{};">{ENGINE_NAME} {BROWSER_VERSION} • Search: {} • {} lists</div>
            <a href="cairn://omnibox" style="padding:14px 16px;background:{};border:1px solid {};border-radius:18px;color:{};">Search {} or enter URL...</a>
            {sections_html}
            <div style="display:flex;flex-direction:row;gap:8px;">
                <a href="cairn://history" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">History</a>
                <a href="cairn://reading-list" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">Reading</a>
                <a href="cairn://toggle-perf" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">Perf</a>
                <a href="cairn://compat" style="flex-grow:1;padding:10px;background:{};border:1px solid {};color:{};border-radius:10px;">Diag</a>
            </div>
        </div>{bottom_dock}</body></html>"#,
        p.bg,
        p.fg,
        p.accent,
        p.surface,
        p.border,
        p.accent,
        p.surface,
        p.border,
        p.fg,
        p.muted,
        esc_html(data.active_engine_name),
        data.filter_source_count,
        p.surface,
        p.border,
        p.fg,
        esc_html(data.active_engine_name),
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.muted,
        p.surface,
        p.border,
        p.muted
    )
}

pub fn render_home_editor(
    p: &UiPalette<'_>,
    sections: &[(&str, &str, bool)], // (id, label, visible)
    active_bg: &str,
    bg_presets: &[(&str, &str)], // (id, label)
) -> String {
    let mut bg_chips = String::new();
    for (id, label) in bg_presets {
        let sel = *id == active_bg;
        bg_chips.push_str(&format!(
            r#"<a href="cairn://home-bg/{id}" style="padding:8px 10px;background:{};color:{};border:1px solid {};border-radius:10px;">{}</a>"#,
            if sel { p.accent } else { p.surface },
            if sel { p.accent_fg } else { p.fg },
            if sel { p.accent } else { p.border },
            esc_html(label)
        ));
    }
    let mut rows = String::new();
    for (idx, (id, label, vis)) in sections.iter().enumerate() {
        let st = if *vis { "SHOWN" } else { "HIDDEN" };
        rows.push_str(&format!(
            r#"<div style="display:flex;flex-direction:row;gap:6px;padding:10px 12px;background:{};border:1px solid {};border-radius:12px;">
                <a href="cairn://home-toggle/{id}" style="flex-grow:1;color:{};">{} ({st})</a>
                <a href="cairn://home-move/{idx}/up" style="padding:4px 8px;color:{};">Up</a>
                <a href="cairn://home-move/{idx}/down" style="padding:4px 8px;color:{};">Dn</a>
            </div>"#,
            p.surface,
            if *vis { p.accent } else { p.border },
            p.fg,
            esc_html(label),
            p.accent,
            p.muted
        ));
    }
    format!(
        r#"<!doctype html><html><head><title>Edit Start Page</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <h1 style="flex-grow:1;color:{};margin:0;">Edit Start Page</h1>
                <a href="cairn://home" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Done</a>
            </div>
            <div style="font-size:12px;color:{};margin-bottom:6px;">Background Preset</div>
            <div style="display:flex;flex-direction:row;gap:6px;margin-bottom:12px;">{bg_chips}</div>
            <div style="font-size:12px;color:{};margin-bottom:6px;">Sections (tap to toggle, Up/Dn to reorder)</div>
            <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>
        </body></html>"#,
        p.bg, p.fg, p.accent, p.accent, p.accent_fg, p.muted, p.muted
    )
}

pub fn render_history_html(
    p: &UiPalette<'_>,
    entries: &[(&str, &str, u32)], // (url, title, visits)
    banner: Option<&str>,
) -> String {
    let notice = render_banner(p, banner);
    let mut rows = String::new();
    for (url, title, visits) in entries {
        rows.push_str(&format!(
            r#"<a href="{}" style="padding:12px;background:{};border:1px solid {};border-radius:12px;color:{};">{} ({visits}x)<div style="font-size:11px;color:{};">{}</div></a>"#,
            esc_html(url),
            p.surface,
            p.border,
            p.fg,
            esc_html(title),
            p.muted,
            esc_html(url)
        ));
    }
    if rows.is_empty() {
        rows = format!(
            r#"<div style="padding:14px;background:{};border-radius:12px;color:{};">No browsing history yet. Private tabs are never recorded.</div>"#,
            p.surface, p.muted
        );
    }
    format!(
        r#"<!doctype html><html><head><title>History</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">{notice}
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <h1 style="flex-grow:1;color:{};margin:0;">History ({})</h1>
                <a href="cairn://clear-history" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Clear</a>
                <a href="cairn://back" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Done</a>
            </div>
            <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>
        </body></html>"#,
        p.bg,
        p.fg,
        p.accent,
        entries.len(),
        p.surface,
        p.danger,
        p.accent,
        p.accent_fg
    )
}

pub fn render_reading_list_html(
    p: &UiPalette<'_>,
    items: &[(u64, &str, &str)], // (id, url, title)
    banner: Option<&str>,
) -> String {
    let notice = render_banner(p, banner);
    let mut rows = String::new();
    for (id, url, title) in items {
        rows.push_str(&format!(
            r#"<div style="display:flex;flex-direction:row;gap:8px;padding:12px;background:{};border:1px solid {};border-radius:12px;">
                <a href="{}" style="flex-grow:1;color:{};">{}<div style="font-size:11px;color:{};">{}</div></a>
                <a href="cairn://reading-del/{id}" style="color:{};padding:0 6px;">Del</a>
            </div>"#,
            p.surface,
            p.border,
            esc_html(url),
            p.fg,
            esc_html(title),
            p.muted,
            esc_html(url),
            p.danger
        ));
    }
    if rows.is_empty() {
        rows = format!(
            r#"<div style="padding:14px;background:{};border-radius:12px;color:{};">Reading List is empty. Open any page and save it from the Page Menu.</div>"#,
            p.surface, p.muted
        );
    }
    format!(
        r#"<!doctype html><html><head><title>Reading List</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">{notice}
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <h1 style="flex-grow:1;color:{};margin:0;">Reading List ({})</h1>
                <a href="cairn://reading-add" style="padding:8px 12px;background:{};color:{};border-radius:10px;">+ Current</a>
                <a href="cairn://back" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Done</a>
            </div>
            <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>
        </body></html>"#,
        p.bg,
        p.fg,
        p.accent,
        items.len(),
        p.accent,
        p.accent_fg,
        p.surface,
        p.fg
    )
}

pub struct DownloadCardView<'a> {
    pub id: u64,
    pub filename: &'a str,
    pub status: &'a str,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub speed_bps: u64,
}

pub fn render_downloads_enhanced(
    p: &UiPalette<'_>,
    items: &[DownloadCardView<'_>],
    banner: Option<&str>,
) -> String {
    let notice = render_banner(p, banner);
    let mut rows = String::new();
    for item in items {
        let total_s = item
            .bytes_total
            .map(|t| format!(" / {:.1} KB", t as f64 / 1024.0))
            .unwrap_or_default();
        let spd = if item.speed_bps > 0 {
            format!(" • {:.1} KB/s", item.speed_bps as f64 / 1024.0)
        } else {
            String::new()
        };
        rows.push_str(&format!(
            r#"<div style="padding:12px;background:{};border:1px solid {};border-radius:12px;display:flex;flex-direction:column;gap:6px;">
                <div style="font-weight:bold;">{} ({})</div>
                <div style="font-size:11px;color:{};">{:.1} KB{total_s}{spd}</div>
                <div style="display:flex;flex-direction:row;gap:8px;font-size:11px;">
                    <a href="cairn://dl-pause/{}" style="color:{};">Pause</a>
                    <a href="cairn://dl-resume/{}" style="color:{};">Resume</a>
                    <a href="cairn://dl-retry/{}" style="color:{};">Retry</a>
                    <a href="cairn://dl-cancel/{}" style="color:{};">Cancel</a>
                    <a href="cairn://dl-del/{}" style="color:{};">Delete</a>
                </div>
            </div>"#,
            p.surface,
            p.border,
            esc_html(item.filename),
            esc_html(item.status),
            p.muted,
            item.bytes_done as f64 / 1024.0,
            item.id,
            p.warn,
            item.id,
            p.accent,
            item.id,
            p.accent,
            item.id,
            p.danger,
            item.id,
            p.danger
        ));
    }
    if rows.is_empty() {
        rows = format!(
            r#"<div style="padding:14px;background:{};border-radius:12px;color:{};">No downloads yet.</div>"#,
            p.surface, p.muted
        );
    }
    format!(
        r#"<!doctype html><html><head><title>Downloads</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">{notice}
            <div style="display:flex;flex-direction:row;gap:8px;margin-bottom:10px;">
                <h1 style="flex-grow:1;color:{};margin:0;">Downloads ({})</h1>
                <a href="cairn://dl-clear-done" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Clear Done</a>
                <a href="cairn://back" style="padding:8px 12px;background:{};color:{};border-radius:10px;">Done</a>
            </div>
            <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>
        </body></html>"#,
        p.bg,
        p.fg,
        p.accent,
        items.len(),
        p.surface,
        p.muted,
        p.accent,
        p.accent_fg
    )
}

pub fn render_omnibox_suggestions(
    p: &UiPalette<'_>,
    query: &str,
    items: &[(String, String, String)], // (badge, label, href)
) -> String {
    if query.trim().is_empty() || items.is_empty() {
        return String::new();
    }
    let mut rows = String::new();
    for (badge, label, href) in items.iter().take(6) {
        rows.push_str(&format!(
            r#"<a href="{}" style="display:flex;flex-direction:row;gap:8px;padding:8px 12px;background:{};border:1px solid {};color:{};">
                <span style="font-size:10px;color:{};">[{badge}]</span><span style="flex-grow:1;">{}</span>
            </a>"#,
            esc_html(href),
            p.surface,
            p.border,
            p.fg,
            p.accent,
            esc_html(label)
        ));
    }
    format!(r#"<div style="display:flex;flex-direction:column;gap:2px;">{rows}</div>"#)
}

pub fn render_security_center_html(
    p: &UiPalette<'_>,
    security_level: &str,
    key_id: u32,
    key_fp: &str,
    encryption_active: bool,
    pq_ready: bool,
    banner: Option<&str>,
) -> String {
    let notice = banner
        .map(|b| {
            format!(
                r#"<div style="padding:10px 12px;margin-bottom:10px;background:{};border:1px solid {};border-radius:10px;color:{};font-size:12px;">{}</div>"#,
                p.surface,
                p.accent,
                p.accent,
                esc_html(b)
            )
        })
        .unwrap_or_default();
    let enc_badge = if encryption_active {
        "Active (CSHD v1 • AES-256-GCM • HKDF-SHA-512)"
    } else {
        "Unavailable (no app data dir)"
    };
    let pq_badge = if pq_ready {
        "Ready: ML-KEM-768 (FIPS 203) + ML-DSA-65 (FIPS 204)"
    } else {
        "Disabled"
    };
    format!(
        r#"<!doctype html><html><head><title>Cairn Shield Security</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">
            <div style="display:flex;flex-direction:row;align-items:center;gap:8px;margin-bottom:12px;">
                <a href="cairn://settings" style="padding:8px 12px;background:{};border:1px solid {};border-radius:10px;color:{};">&lt; Settings</a>
                <h1 style="flex-grow:1;margin:0;color:{};font-size:18px;">Cairn Shield</h1>
            </div>
            {notice}
            <div style="padding:14px;background:{};border:1px solid {};border-radius:14px;margin-bottom:10px;">
                <div style="font-weight:bold;margin-bottom:4px;">Local Encryption at Rest</div>
                <div style="font-size:12px;color:{};">{enc_badge}</div>
                <div style="font-size:11px;color:{};margin-top:4px;">KEK Level: {} | Key ID: #{} | FP: {}</div>
                <div style="font-size:11px;color:{};margin-top:4px;">Honest note: pure-Rust NativeActivity has no Java/JNI Android Keystore access, so StrongBox/TEE cannot be invoked directly; relies on app-private Android FBE storage.</div>
            </div>
            <div style="padding:14px;background:{};border:1px solid {};border-radius:14px;margin-bottom:10px;">
                <div style="font-weight:bold;margin-bottom:4px;">Transport &amp; Post-Quantum Security</div>
                <div style="font-size:12px;color:{};">Websites: rustls TLS 1.3/1.2 + HSTS + X25519MLKEM768 preference</div>
                <div style="font-size:11px;color:{};margin-top:4px;">Device Pairing: {pq_badge}</div>
                <div style="font-size:11px;color:{};margin-top:4px;">Backup Format: CSHB v2 (Argon2id 64 MiB / 3 passes + AES-256-GCM; v1 PBKDF2 backups can be restored)</div>
            </div>
            <div style="padding:14px;background:{};border:1px solid {};border-radius:14px;margin-bottom:10px;">
                <div style="font-weight:bold;margin-bottom:4px;">Zero-Account Privacy &amp; Least Privilege</div>
                <div style="font-size:11px;color:{};">Permissions: INTERNET &amp; ACCESS_NETWORK_STATE only • allowBackup=false • usesCleartextTraffic=false • zero telemetry • zero Cairn accounts.</div>
                <div style="font-size:11px;color:{};margin-top:4px;">Private browsing clears session state locally, but does not hide traffic from websites, Wi-Fi operators, or your ISP.</div>
            </div>
            <div style="display:flex;flex-direction:column;gap:8px;">
                <a href="cairn://rotate-keys" style="padding:12px 14px;background:{};color:{};border-radius:12px;font-weight:bold;">Rotate Local Encryption Key Now</a>
                <a href="cairn://permissions" style="padding:12px 14px;background:{};border:1px solid {};border-radius:12px;color:{};">Manage Website Permissions</a>
                <a href="cairn://clear-all-data" style="padding:12px 14px;background:{};border:1px solid {};border-radius:12px;color:{};">Clear History &amp; Site Permissions</a>
            </div>
        </body></html>"#,
        p.bg,
        p.fg,
        p.surface,
        p.border,
        p.fg,
        p.accent,
        p.surface,
        p.border,
        p.accent,
        p.muted,
        esc_html(security_level),
        key_id,
        esc_html(key_fp),
        p.warn,
        p.surface,
        p.border,
        p.fg,
        p.muted,
        p.muted,
        p.surface,
        p.border,
        p.fg,
        p.muted,
        p.accent,
        p.accent_fg,
        p.surface,
        p.border,
        p.fg,
        p.surface,
        p.border,
        p.danger,
    )
}

pub fn render_permissions_html(
    p: &UiPalette<'_>,
    entries: &[(&str, &str, &str)],
    banner: Option<&str>,
) -> String {
    let notice = banner
        .map(|b| {
            format!(
                r#"<div style="padding:10px 12px;margin-bottom:10px;background:{};border:1px solid {};border-radius:10px;color:{};font-size:12px;">{}</div>"#,
                p.surface,
                p.accent,
                p.accent,
                esc_html(b)
            )
        })
        .unwrap_or_default();
    let mut rows = String::new();
    for (origin, perm, decision) in entries {
        rows.push_str(&format!(
            r#"<div style="padding:12px;background:{};border:1px solid {};border-radius:12px;margin-bottom:8px;">
                <div style="font-size:13px;font-weight:bold;">{}</div>
                <div style="font-size:11px;color:{};">{} • {}</div>
            </div>"#,
            p.surface,
            p.border,
            esc_html(origin),
            p.muted,
            esc_html(perm),
            esc_html(decision)
        ));
    }
    if rows.is_empty() {
        rows = format!(
            r#"<div style="padding:14px;background:{};border:1px solid {};border-radius:12px;color:{};font-size:12px;">No site permissions granted. All origins default strictly to Ask/Deny.</div>"#,
            p.surface, p.border, p.muted
        );
    }
    format!(
        r#"<!doctype html><html><head><title>Permissions Dashboard</title><style>html,body{{margin:0;padding:0;}}a{{text-decoration:none;}}</style></head>
        <body style="margin:0;padding-top:60px;padding-right:16px;padding-bottom:40px;padding-left:16px;background:{};color:{};">
            <div style="display:flex;flex-direction:row;align-items:center;gap:8px;margin-bottom:12px;">
                <a href="cairn://security" style="padding:8px 12px;background:{};border:1px solid {};border-radius:10px;color:{};">&lt; Shield</a>
                <h1 style="flex-grow:1;margin:0;color:{};font-size:18px;">Site Permissions</h1>
            </div>
            {notice}
            <div style="font-size:11px;color:{};margin-bottom:12px;">Least privilege: Android manifest does NOT request Camera, Microphone, Location, Contacts, SMS, or Storage permissions.</div>
            {rows}
            <a href="cairn://perm-clear" style="display:block;padding:12px;background:{};border:1px solid {};border-radius:12px;color:{};margin-top:8px;">Revoke All Site Permissions</a>
        </body></html>"#,
        p.bg, p.fg, p.surface, p.border, p.fg, p.accent, p.muted, p.surface, p.border, p.danger
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_safari_inspired_ui_views_cleanly() {
        let p = UiPalette::build(true, "#000000", "#34d399", true);
        for layout in ["compact", "bottom", "top"] {
            let spec = ToolbarSpec {
                layout,
                tab_count: 3,
                active_url: "https://example.org/",
                active_host: "example.org",
                is_https: true,
                loading: true,
                can_back: true,
                can_forward: false,
                fullscreen: false,
                gamepad_open: false,
                collapsed: false,
                zoom_pct: 110,
            };
            let top = render_top_hud(&p, &spec);
            let bot = render_bottom_dock(&p, &spec);
            assert!(top.contains("cairn://") || bot.contains("cairn://"));
            assert!(top.contains("height:3px"));
        }

        let tabs = vec![TabCardView {
            idx: 0,
            id: 1,
            title: "Example",
            url: "https://example.org/",
            group: "Default",
            is_active: true,
            is_private: false,
            is_game: false,
            pinned: true,
            locked: false,
            has_thumb: true,
        }];
        let tabs_html = render_tabs_overview(
            &p,
            &tabs,
            &["Default".into(), "Gaming".into()],
            "All",
            true,
            1,
            "",
        );
        assert!(tabs_html.contains("cairn-thumb://1"));
        assert!(tabs_html.contains("Reopen Closed (1)"));

        let actions = [("reader", "Reader Mode", "cairn://reader")];
        let menu = render_page_menu(&p, "example.org", true, 100, &["reader".into()], &actions);
        assert!(menu.contains("cairn://reader"));
        let me = render_menu_editor(&p, &["reader".into()], &actions);
        assert!(me.contains("PINNED"));

        let va = render_video_assistant(&p, "m.youtube.com", None);
        assert!(va.contains("cairn://media/play_pause"));
        assert!(va.contains("Picture-in-Picture"));

        let set = render_settings_html(
            &p,
            "bottom",
            "dark",
            "emerald",
            true,
            true,
            true,
            true,
            true,
            true,
            true,
            "Cairn Search",
            None,
        );
        assert!(set.contains("cairn://layout/compact"));
        assert!(set.contains("cairn://home-edit"));

        let eng = render_search_engines_html(
            &p,
            "cairn",
            &[("cairn".into(), "Cairn Search".into(), "cairn".into(), true)],
            None,
        );
        assert!(eng.contains("Cairn Search"));

        let hdata = HomeSectionData {
            tab_count: 2,
            is_private: false,
            active_engine_name: "Cairn Search",
            filter_source_count: 25,
            total_blocked: 42,
            game_count: 9,
            download_count: 1,
            bookmark_count: 3,
            quick_games: &[(1, "SG", "StradaGame")],
            favorites: &[("https://stradagame.com/", "SG", "StradaGame")],
            frequently_visited: &[("https://example.org/", "Example", 4)],
            reading_list: &[(1, "https://example.org/a", "Article")],
            closed_tabs: &[("https://old.test/", "Old Tab")],
            sections: &[
                ("quick_links", true),
                ("favorites", true),
                ("gaming", true),
                ("privacy_report", true),
                ("frequently_visited", true),
                ("reading_list", true),
                ("recently_closed", true),
                ("downloads", true),
            ],
        };
        let home = render_home_v15(&p, "", "", None, &hdata);
        assert!(home.contains("Privacy Report"));
        assert!(home.contains("42 requests blocked"));
        assert!(home.contains("Reopen Closed Tab"));

        let dl_html = render_downloads_enhanced(
            &p,
            &[DownloadCardView {
                id: 7,
                filename: "file.zip",
                status: "downloading",
                bytes_done: 2048,
                bytes_total: Some(8192),
                speed_bps: 1024,
            }],
            None,
        );
        assert!(dl_html.contains("cairn://dl-pause/7"));
        assert!(dl_html.contains("cairn://dl-retry/7"));

        let sug = render_omnibox_suggestions(
            &p,
            "ru",
            &[("Tab".into(), "Rust".into(), "cairn://switch-tab/0".into())],
        );
        assert!(sug.contains("Rust"));

        let sec = render_security_center_html(
            &p,
            "fbe-software-fallback",
            2,
            "deadbeef01020304",
            true,
            true,
            None,
        );
        assert!(sec.contains("AES-256-GCM"));
        assert!(sec.contains("ML-KEM-768"));
        assert!(sec.contains("fbe-software-fallback"));

        let perms = render_permissions_html(&p, &[("https://example.org", "camera", "deny")], None);
        assert!(perms.contains("https://example.org"));
        assert!(perms.contains("cairn://perm-clear"));
    }
}
