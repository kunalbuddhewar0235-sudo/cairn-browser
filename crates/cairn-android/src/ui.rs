//! Pure-Rust Rune-inspired UI renderer for Cairn Browser Android (`v0.17.0`).
//!
//! Built on top of [`crate::rune_design`] (modeled on `anomalyco/rune` tokens,
//! tonal surface elevation, `ButtonVariant`, and OpenCode neutral dark/light hierarchy).
//! Zero Java, zero Kotlin, zero WebView, zero unsupported `border-top`/`border-bottom`
//! shorthands, and zero raw default link underlines.

use cairn_compat::{BROWSER_VERSION, ENGINE_NAME};

use crate::rune_design::{
    self as rd, ButtonVariant, RunePalette, SafeArea, Tone, radius, rtype, space,
};

pub fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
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
    pub translucent: bool,
    pub safe: SafeArea,
}

impl<'a> UiPalette<'a> {
    pub fn build(dark: bool, bg_override: &'a str, accent: &'a str, translucent: bool) -> Self {
        let r = RunePalette::build(dark, bg_override, accent, translucent, SafeArea::default());
        Self {
            dark,
            bg: r.canvas,
            surface: r.surface,
            border: r.border,
            fg: r.fg,
            muted: r.muted,
            accent: r.accent,
            accent_fg: r.accent_fg,
            danger: r.danger,
            warn: r.warn,
            translucent,
            safe: SafeArea::default(),
        }
    }

    pub fn with_safe_area(mut self, safe: SafeArea) -> Self {
        self.safe = safe;
        self
    }

    pub fn to_rune(&self) -> RunePalette<'a> {
        RunePalette::build(self.dark, self.bg, self.accent, self.translucent, self.safe)
    }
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
    pub desktop_vp: bool,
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
        format!("{lock} • {} ({}%)", spec.active_host, spec.zoom_pct)
    } else {
        format!("{lock} • {}", spec.active_host)
    }
}

/// Top HUD chrome bar for external web pages with safe-area clearance and Rune styling.
pub fn render_top_hud(p: &UiPalette<'_>, spec: &ToolbarSpec<'_>) -> String {
    let r = p.to_rune();
    let pt = r.safe.top_dp;
    let prog = render_progress_strip(p, spec.loading);
    if spec.fullscreen {
        let vp_lbl = if spec.desktop_vp { "Mobile" } else { "Desktop" };
        let pad_lbl = if spec.gamepad_open { "Hide Pad" } else { "Pad" };
        return format!(
            r#"<div style="padding-top:{pt}px;background:#0a0b0d;display:flex;flex-direction:column;">{prog}
                <div style="display:flex;flex-direction:row;align-items:center;gap:6px;padding:6px 10px;">
                    <a href="cairn://back" style="padding:6px 10px;background:#1a1e26;color:{};border-radius:8px;font-size:12px;font-weight:700;text-decoration:none;">&lt; Exit</a>
                    <a href="cairn://home" style="padding:6px 10px;background:#1a1e26;color:#f4f5f7;border-radius:8px;font-size:12px;text-decoration:none;">Home</a>
                    <a href="cairn://video-assistant" style="padding:6px 10px;background:#1a1e26;color:#38bdf8;border-radius:8px;font-size:12px;text-decoration:none;">Video</a>
                    <a href="cairn://toggle-desktop-mode" style="padding:6px 10px;background:#1a1e26;color:#93c5fd;border-radius:8px;font-size:12px;text-decoration:none;">{vp_lbl}</a>
                    <a href="cairn://toggle-gamepad" style="padding:6px 10px;background:#1a1e26;color:#fbbf24;border-radius:8px;font-size:12px;text-decoration:none;">{pad_lbl}</a>
                    <a href="cairn://toggle-perf" style="padding:6px 10px;background:#1a1e26;color:#9aa3b2;border-radius:8px;font-size:12px;text-decoration:none;">Perf</a>
                </div>
                <div style="height:1px;background:#262b36;"></div>
            </div>"#,
            r.accent
        );
    }
    if spec.collapsed {
        return format!(
            r#"<div style="padding-top:{pt}px;background:{};display:flex;flex-direction:column;">{prog}
                <div style="display:flex;flex-direction:row;align-items:center;gap:8px;padding:6px 14px;">
                    <a href="cairn://restore-toolbar" style="flex-grow:1;font-size:11px;color:{};text-decoration:none;">{} — tap to expand</a>
                    <a href="cairn://tabs" style="font-size:11px;font-weight:700;color:{};text-decoration:none;">{} tabs</a>
                </div>{}
            </div>"#,
            r.panel,
            r.muted,
            esc_html(&host_pill_label(spec)),
            r.accent,
            spec.tab_count,
            rd::hairline(&r)
        );
    }
    let pill = esc_html(&host_pill_label(spec));
    match spec.layout {
        "top" => {
            let back_c = if spec.can_back { r.fg } else { r.subtle };
            let fwd_c = if spec.can_forward { r.fg } else { r.subtle };
            let reload_href = if spec.loading {
                "cairn://stop"
            } else {
                "cairn://reload"
            };
            let reload_lbl = if spec.loading { "Stop" } else { "R" };
            format!(
                r#"<div style="padding-top:{pt}px;background:{};display:flex;flex-direction:column;">{prog}
                    <div style="display:flex;flex-direction:row;align-items:center;gap:6px;padding:8px 10px;">
                        <a href="cairn://back" style="color:{back_c};padding:8px 10px;font-size:14px;font-weight:700;text-decoration:none;">&lt;</a>
                        <a href="cairn://forward" style="color:{fwd_c};padding:8px 8px;font-size:14px;font-weight:700;text-decoration:none;">&gt;</a>
                        <a href="{reload_href}" style="color:{};padding:8px 8px;font-size:12px;font-weight:600;text-decoration:none;">{reload_lbl}</a>
                        <a href="cairn://menu" style="color:{};padding:8px 10px;background:{};border:1px solid {};border-radius:10px;font-size:12px;font-weight:700;text-decoration:none;">Menu</a>
                        <a href="cairn://omnibox" style="flex-grow:1;color:{};padding:8px 12px;background:{};border:1px solid {};border-radius:14px;font-size:12px;text-decoration:none;">{pill}</a>
                        <a href="cairn://tabs" style="color:{};padding:8px 10px;background:{};border:1px solid {};border-radius:10px;font-size:12px;font-weight:700;text-decoration:none;">{}</a>
                    </div>{}
                </div>"#,
                r.panel,
                r.muted,
                r.accent,
                r.surface,
                r.border,
                r.fg,
                r.surface_raised,
                r.border_strong,
                r.fg,
                r.surface,
                r.border,
                spec.tab_count,
                rd::hairline(&r)
            )
        }
        "compact" => format!(
            r#"<div style="padding-top:{pt}px;background:{};display:flex;flex-direction:column;">{prog}<div style="height:2px;background:{};"></div></div>"#,
            r.canvas,
            if spec.is_https { r.accent } else { r.border }
        ),
        _ => format!(
            r#"<div style="padding-top:{pt}px;background:{};display:flex;flex-direction:column;">{prog}
                <div style="display:flex;flex-direction:row;align-items:center;gap:10px;padding:6px 14px;">
                    <a href="cairn://omnibox" style="flex-grow:1;font-size:12px;color:{};text-decoration:none;">{pill}</a>
                    <a href="cairn://shield" style="font-size:11px;font-weight:700;color:{};text-decoration:none;">Shield</a>
                    <a href="cairn://games" style="font-size:11px;font-weight:600;color:{};text-decoration:none;">Games</a>
                </div>{}
            </div>"#,
            r.panel,
            r.muted,
            r.accent,
            r.fg,
            rd::hairline(&r)
        ),
    }
}

/// Bottom floating pill dock for external pages with bottom safe-area clearance.
pub fn render_bottom_dock(p: &UiPalette<'_>, spec: &ToolbarSpec<'_>) -> String {
    if spec.collapsed && !spec.fullscreen {
        return String::new();
    }
    let r = p.to_rune();
    let pb = r.safe.bottom_dp.max(8);
    let pill = esc_html(&host_pill_label(spec));
    let reload_href = if spec.loading {
        "cairn://stop"
    } else {
        "cairn://reload"
    };
    let reload_lbl = if spec.loading { "Stop" } else { "R" };
    let back_c = if spec.can_back { r.fg } else { r.subtle };
    let fwd_c = if spec.can_forward { r.fg } else { r.subtle };
    match spec.layout {
        "compact" => format!(
            r#"<div style="background:{};display:flex;flex-direction:column;padding-bottom:{pb}px;">{}
                <div style="display:flex;flex-direction:row;align-items:center;gap:6px;padding:8px 10px;">
                    <a href="cairn://menu" style="color:{};padding:8px 10px;background:{};border:1px solid {};border-radius:10px;font-size:12px;font-weight:700;text-decoration:none;">Menu</a>
                    <a href="cairn://omnibox" style="flex-grow:1;color:{};padding:8px 12px;background:{};border:1px solid {};border-radius:14px;font-size:12px;text-decoration:none;">{pill}</a>
                    <a href="{reload_href}" style="color:{};padding:8px 10px;font-size:12px;font-weight:600;text-decoration:none;">{reload_lbl}</a>
                    <a href="cairn://tabs" style="color:{};padding:8px 10px;background:{};border:1px solid {};border-radius:10px;font-size:12px;font-weight:700;text-decoration:none;">{}</a>
                </div>
            </div>"#,
            r.panel,
            rd::hairline(&r),
            r.accent,
            r.surface,
            r.border,
            r.fg,
            r.surface_raised,
            r.border_strong,
            r.muted,
            r.fg,
            r.surface,
            r.border,
            spec.tab_count
        ),
        "top" => format!(
            r#"<div style="background:{};display:flex;flex-direction:column;padding-bottom:{pb}px;">{}
                <div style="display:flex;flex-direction:row;align-items:center;gap:6px;padding:8px 12px;">
                    <a href="cairn://home" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;color:{};padding:8px;font-size:12px;font-weight:700;text-decoration:none;">Home</a>
                    <a href="cairn://games" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;color:{};padding:8px;font-size:12px;text-decoration:none;">Games</a>
                    <a href="cairn://bookmarks" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;color:{};padding:8px;font-size:12px;text-decoration:none;">Marks</a>
                    <a href="cairn://shield" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;color:{};padding:8px;font-size:12px;text-decoration:none;">Shield</a>
                    <a href="cairn://settings" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;color:{};padding:8px;font-size:12px;text-decoration:none;">Settings</a>
                </div>
            </div>"#,
            r.panel,
            rd::hairline(&r),
            r.accent,
            r.fg,
            r.fg,
            r.fg,
            r.muted
        ),
        _ => format!(
            r#"<div style="background:{};display:flex;flex-direction:column;padding-bottom:{pb}px;">{}
                <div style="padding:8px 10px;display:flex;flex-direction:column;gap:6px;">
                    <div style="display:flex;flex-direction:row;align-items:center;gap:6px;">
                        <a href="cairn://menu" style="color:{};padding:8px 12px;background:{};border:1px solid {};border-radius:10px;font-size:12px;font-weight:700;text-decoration:none;">Menu</a>
                        <a href="cairn://omnibox" style="flex-grow:1;color:{};padding:8px 12px;background:{};border:1px solid {};border-radius:14px;font-size:12px;text-decoration:none;">{pill}</a>
                        <a href="{reload_href}" style="color:{};padding:8px 10px;font-size:12px;font-weight:600;text-decoration:none;">{reload_lbl}</a>
                    </div>
                    <div style="display:flex;flex-direction:row;align-items:center;gap:6px;">
                        <a href="cairn://back" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;color:{back_c};padding:6px;font-size:14px;font-weight:700;text-decoration:none;">&lt;</a>
                        <a href="cairn://forward" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;color:{fwd_c};padding:6px;font-size:14px;font-weight:700;text-decoration:none;">&gt;</a>
                        <a href="cairn://home" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;color:{};padding:6px;font-size:12px;font-weight:700;text-decoration:none;">Home</a>
                        <a href="cairn://games" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;color:{};padding:6px;font-size:12px;text-decoration:none;">Games</a>
                        <a href="cairn://tabs" style="flex-grow:1;display:flex;flex-direction:row;justify-content:center;color:{};padding:6px;font-size:12px;font-weight:700;text-decoration:none;">{}</a>
                    </div>
                </div>
            </div>"#,
            r.panel,
            rd::hairline(&r),
            r.accent,
            r.surface,
            r.border,
            r.fg,
            r.surface_raised,
            r.border_strong,
            r.muted,
            r.accent,
            r.fg,
            r.fg,
            spec.tab_count
        ),
    }
}

pub fn render_banner(p: &UiPalette<'_>, msg: Option<&str>) -> String {
    rd::banner(&p.to_rune(), msg)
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
    let r = p.to_rune();
    let all_active = active_group.is_empty() || active_group == "All";
    let mut group_chips = rd::chip(&r, "cairn://tab-group/All", "All", all_active, false);
    for g in groups {
        let sel = active_group.eq_ignore_ascii_case(g);
        let href = format!("cairn://tab-group/{}", esc_html(g));
        group_chips.push_str(&rd::chip(&r, &href, g, sel, false));
    }
    group_chips.push_str(&rd::chip(
        &r,
        "cairn://tab-group/Private",
        "Private",
        active_group == "Private",
        false,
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
        let mut pills = String::new();
        if t.pinned {
            pills.push_str(&rd::status_pill(&r, "PIN", Tone::Accent));
        }
        if t.locked {
            pills.push_str(&rd::status_pill(&r, "LOCK", Tone::Warn));
        }
        if t.is_private {
            pills.push_str(&rd::status_pill(&r, "PRIV", Tone::Warn));
        } else if t.is_game {
            pills.push_str(&rd::status_pill(&r, "GAME", Tone::Accent));
        } else if t.is_active {
            pills.push_str(&rd::status_pill(&r, "ACTIVE", Tone::Accent));
        }
        let thumb_html = if grid_view && t.has_thumb {
            format!(
                r#"<img src="cairn-thumb://{}" style="width:96px;height:64px;border-radius:8px;">"#,
                t.id
            )
        } else if grid_view {
            format!(
                r#"<div style="padding:14px 10px;background:{};border-radius:{}px;color:{};font-size:{}px;font-weight:600;">{}</div>"#,
                r.panel,
                radius::MD,
                r.subtle,
                rtype::MICRO,
                esc_html(t.group)
            )
        } else {
            String::new()
        };
        let pin_lbl = if t.pinned { "Unpin" } else { "Pin" };
        let lock_lbl = if t.locked { "Unlock" } else { "Lock" };
        let inner = format!(
            r#"<a href="cairn://switch-tab/{}" style="display:flex;flex-direction:column;gap:{}px;color:{};text-decoration:none;">
                {thumb_html}
                <div style="display:flex;flex-direction:row;gap:4px;">{pills}</div>
                <div style="font-size:{}px;font-weight:700;color:{};">{}</div>
                <div style="font-size:{}px;color:{};">{}</div>
            </a>
            {}
            <div style="display:flex;flex-direction:row;gap:6px;">
                {} {} {}
            </div>"#,
            t.idx,
            space::S1 + 2,
            r.fg,
            rtype::BODY,
            r.fg,
            esc_html(t.title),
            rtype::MICRO,
            r.muted,
            esc_html(t.url),
            rd::hairline(&r),
            rd::button(
                &r,
                &format!("cairn://pin-tab/{}", t.idx),
                pin_lbl,
                ButtonVariant::Ghost,
                true,
            ),
            rd::button(
                &r,
                &format!("cairn://lock-tab/{}", t.idx),
                lock_lbl,
                ButtonVariant::Ghost,
                true,
            ),
            rd::button(
                &r,
                &format!("cairn://close-tab/{}", t.idx),
                "Close",
                ButtonVariant::Danger,
                true,
            ),
        );
        items.push_str(&rd::card(&r, &inner, t.is_active));
    }
    if items.is_empty() {
        items = rd::empty_state(
            &r,
            "No matching tabs",
            "Try clearing the search query or switching groups.",
        );
    }
    let view_lbl = if grid_view { "List" } else { "Grid" };
    let container_css = if grid_view {
        "display:grid;grid-template-columns:repeat(2, 1fr);gap:10px;"
    } else {
        "display:flex;flex-direction:column;gap:10px;"
    };
    let closed_btn = if closed_count > 0 {
        rd::button(
            &r,
            "cairn://restore-closed",
            &format!("Reopen Closed ({closed_count})"),
            ButtonVariant::Soft,
            true,
        )
    } else {
        String::new()
    };
    let title = format!("Tabs ({})", tabs.len());
    let right = format!(
        r#"<div style="display:flex;flex-direction:row;gap:6px;">{}{}{}</div>"#,
        rd::button(
            &r,
            "cairn://toggle-tab-view",
            view_lbl,
            ButtonVariant::Secondary,
            false
        ),
        rd::button(
            &r,
            "cairn://search-tabs",
            "Search",
            ButtonVariant::Secondary,
            false
        ),
        rd::button(&r, "cairn://back", "Done", ButtonVariant::Primary, false),
    );
    let inner = format!(
        r#"{}
        <div style="display:flex;flex-direction:row;gap:6px;">{group_chips}</div>
        <div style="{container_css}">{items}</div>
        <div style="display:flex;flex-direction:row;gap:8px;">{}{}{}</div>
        <div style="display:flex;flex-direction:row;gap:6px;">{}{}{}{}</div>
        {}"#,
        rd::header_bar(&r, &title, Some("Tab groups & previews"), None, &right),
        rd::button(
            &r,
            "cairn://new-tab",
            "+ New Tab",
            ButtonVariant::Primary,
            true
        ),
        rd::button(
            &r,
            "cairn://new-private-tab",
            "+ Private",
            ButtonVariant::Secondary,
            true
        ),
        rd::button(
            &r,
            "cairn://dup-active-tab",
            "Dup",
            ButtonVariant::Secondary,
            false
        ),
        closed_btn,
        rd::button(
            &r,
            "cairn://close-other-tabs",
            "Others",
            ButtonVariant::Ghost,
            true
        ),
        rd::button(
            &r,
            "cairn://close-private-tabs",
            "Private",
            ButtonVariant::Danger,
            true
        ),
        rd::button(
            &r,
            "cairn://close-all-tabs",
            "All",
            ButtonVariant::Danger,
            true
        ),
        rd::floating_dock(&r, "tabs", tabs.len()),
    );
    rd::page_shell(&r, "Tabs", &rd::content_column(&r, &inner, 0))
}

/// Customizable Safari-inspired Page Menu (`cairn://menu`).
pub fn render_page_menu(
    p: &UiPalette<'_>,
    host: &str,
    is_https: bool,
    zoom_pct: u16,
    desktop_vp: bool,
    pins: &[String],
    all_actions: &[(&str, &str, &str)],
) -> String {
    let r = p.to_rune();
    let mut pinned_html = String::new();
    for pin_id in pins {
        if let Some((_, label, href)) = all_actions.iter().find(|(id, _, _)| id == pin_id) {
            pinned_html.push_str(&rd::button(&r, href, label, ButtonVariant::Soft, false));
        }
    }
    if pinned_html.is_empty() {
        pinned_html = rd::empty_state(
            &r,
            "No pinned quick actions",
            "Tap Customize to pin frequent actions here.",
        );
    }
    let mut full_rows = String::new();
    for (_, label, href) in all_actions {
        full_rows.push_str(&rd::list_row(&r, href, label, None, "", false));
    }
    let sec_lbl = if is_https {
        "HTTPS verified via rustls"
    } else {
        "Internal / HTTP"
    };
    let vp_lbl = if desktop_vp { "Desktop" } else { "Mobile" };
    let site_card = rd::card(
        &r,
        &format!(
            r#"<div style="display:flex;flex-direction:row;align-items:center;gap:8px;">
                <div style="flex-grow:1;font-size:{}px;font-weight:700;color:{};">{}</div>
                {}
            </div>
            <div style="font-size:{}px;color:{};">{sec_lbl} • {vp_lbl} • Zoom {zoom_pct}%</div>"#,
            rtype::BODY,
            r.fg,
            esc_html(host),
            rd::status_pill(
                &r,
                if is_https { "TLS" } else { "LOCAL" },
                if is_https {
                    Tone::Accent
                } else {
                    Tone::Neutral
                }
            ),
            rtype::MICRO,
            r.muted,
        ),
        false,
    );
    let right = format!(
        r#"<div style="display:flex;flex-direction:row;gap:6px;">{}{}</div>"#,
        rd::button(
            &r,
            "cairn://menu-edit",
            "Customize",
            ButtonVariant::Secondary,
            false
        ),
        rd::button(&r, "cairn://back", "Done", ButtonVariant::Primary, false),
    );
    let inner = format!(
        r#"{}
        {site_card}
        <div style="display:flex;flex-direction:row;gap:8px;">{}{}{}</div>
        {}
        <div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:8px;">{pinned_html}</div>
        {}
        <div style="display:flex;flex-direction:column;gap:8px;">{full_rows}{}{}{}{}{}</div>"#,
        rd::header_bar(&r, "Page Menu", None, None, &right),
        rd::button(
            &r,
            "cairn://zoom/out",
            &format!("A- ({zoom_pct}%)"),
            ButtonVariant::Secondary,
            true
        ),
        rd::button(
            &r,
            "cairn://zoom/reset",
            "100%",
            ButtonVariant::Ghost,
            false
        ),
        rd::button(&r, "cairn://zoom/in", "A+", ButtonVariant::Secondary, true),
        rd::section_header(&r, "QUICK ACCESS", ""),
        rd::section_header(&r, "ALL ACTIONS", ""),
        rd::list_row(&r, "cairn://engines", "Search Engines", None, "", false),
        rd::list_row(&r, "cairn://history", "History", None, "", false),
        rd::list_row(&r, "cairn://reading-list", "Reading List", None, "", false,),
        rd::list_row(&r, "cairn://downloads", "Downloads", None, "", false),
        rd::button(
            &r,
            "cairn://settings",
            "Browser Settings",
            ButtonVariant::Primary,
            true,
        ),
    );
    rd::page_shell(&r, "Page Menu", &rd::content_column(&r, &inner, 0))
}

pub fn render_menu_editor(
    p: &UiPalette<'_>,
    pins: &[String],
    all_actions: &[(&str, &str, &str)],
) -> String {
    let r = p.to_rune();
    let mut rows = String::new();
    for (id, label, _) in all_actions {
        let on = pins.iter().any(|x| x == id);
        let sub = if on {
            "PINNED — tap to remove"
        } else {
            "Tap to pin to Quick Access"
        };
        rows.push_str(&rd::toggle_row(
            &r,
            &format!("cairn://menu-pin/{id}"),
            label,
            Some(sub),
            on,
        ));
    }
    let inner = format!(
        r#"{}
        <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>"#,
        rd::header_bar(
            &r,
            "Customize Menu",
            Some("Choose pinned Quick Access actions"),
            None,
            &rd::button(&r, "cairn://menu", "Done", ButtonVariant::Primary, false),
        ),
    );
    rd::page_shell(
        &r,
        "Customize Page Menu",
        &rd::content_column(&r, &inner, 0),
    )
}

/// Samsung-Internet-inspired Cairn Video Assistant HUD (`cairn://video-assistant`).
pub fn render_video_assistant(p: &UiPalette<'_>, host: &str, banner: Option<&str>) -> String {
    let r = p.to_rune();
    let note = rd::card(
        &r,
        &format!(
            r#"<div style="font-size:{}px;font-weight:700;color:{};">Pure-Rust NativeActivity Scope</div>
            <div style="font-size:{}px;color:{};">Controls dispatch directly to active HTML5 &lt;video&gt;/&lt;audio&gt; elements. OS Picture-in-Picture, lock-screen MediaSessionCompat, system brightness/volume streams, and Widevine DRM require Java/AndroidX APIs not included in this zero-Java build.</div>"#,
            rtype::CAPTION,
            r.warn,
            rtype::MICRO,
            r.muted,
        ),
        false,
    );
    let inner = format!(
        r#"{}{}
        {}
        <div style="display:grid;grid-template-columns:repeat(3, 1fr);gap:8px;">{}{}{}{}{}{}</div>
        {}
        <div style="display:flex;flex-direction:row;gap:6px;">{}{}{}{}{}</div>
        {note}"#,
        rd::banner(&r, banner),
        rd::header_bar(
            &r,
            "Video Assistant",
            Some(host),
            None,
            &rd::button(&r, "cairn://back", "Back", ButtonVariant::Secondary, false),
        ),
        rd::section_header(&r, "PLAYBACK", ""),
        rd::button(
            &r,
            "cairn://media/seek_back",
            "-10s",
            ButtonVariant::Secondary,
            false
        ),
        rd::button(
            &r,
            "cairn://media/play_pause",
            "Play / Pause",
            ButtonVariant::Primary,
            false
        ),
        rd::button(
            &r,
            "cairn://media/seek_fwd",
            "+10s",
            ButtonVariant::Secondary,
            false
        ),
        rd::button(
            &r,
            "cairn://media/mute",
            "Mute",
            ButtonVariant::Secondary,
            false
        ),
        rd::button(
            &r,
            "cairn://media/captions",
            "Captions",
            ButtonVariant::Secondary,
            false
        ),
        rd::button(
            &r,
            "cairn://toggle-fullscreen",
            "Fullscreen",
            ButtonVariant::Soft,
            false
        ),
        rd::section_header(&r, "SPEED", ""),
        rd::button(
            &r,
            "cairn://media/speed_05",
            "0.5x",
            ButtonVariant::Secondary,
            true
        ),
        rd::button(&r, "cairn://media/speed_1", "1x", ButtonVariant::Soft, true),
        rd::button(
            &r,
            "cairn://media/speed_125",
            "1.25x",
            ButtonVariant::Secondary,
            true
        ),
        rd::button(
            &r,
            "cairn://media/speed_15",
            "1.5x",
            ButtonVariant::Secondary,
            true
        ),
        rd::button(
            &r,
            "cairn://media/speed_2",
            "2x",
            ButtonVariant::Secondary,
            true
        ),
    );
    rd::page_shell(&r, "Video Assistant", &rd::content_column(&r, &inner, 0))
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
    let r = p.to_rune();
    let right = format!(
        r#"<div style="display:flex;flex-direction:row;gap:6px;">{}{}</div>"#,
        rd::button(&r, "cairn://home", "Home", ButtonVariant::Secondary, false),
        rd::button(&r, "cairn://back", "Done", ButtonVariant::Primary, false),
    );
    let inner = format!(
        r#"{}{}
        {}
        <div style="display:flex;flex-direction:row;gap:6px;">{}{}{}</div>
        {}
        <div style="display:flex;flex-direction:row;gap:6px;">{}{}{}</div>
        {}
        <div style="display:flex;flex-direction:row;gap:6px;">{}{}{}{}{}</div>
        {}
        <div style="display:flex;flex-direction:column;gap:8px;">
            {}{}{}{}{}
        </div>
        {}
        <div style="display:flex;flex-direction:column;gap:8px;">
            {}{}{}{}{}{}{}
        </div>
        <div style="display:flex;flex-direction:row;gap:8px;">{}{}</div>
        <div style="font-size:{}px;color:{};">{ENGINE_NAME} {BROWSER_VERSION} • Rune-inspired Pure-Rust UI • Zero Java/JNI</div>"#,
        rd::banner(&r, banner),
        rd::header_bar(
            &r,
            "Settings",
            Some("Appearance, toolbar & Cairn Shield"),
            None,
            &right
        ),
        rd::section_header(&r, "TOOLBAR LAYOUT", ""),
        rd::chip(
            &r,
            "cairn://layout/compact",
            "Compact",
            toolbar_layout == "compact",
            true
        ),
        rd::chip(
            &r,
            "cairn://layout/bottom",
            "Bottom",
            toolbar_layout == "bottom",
            true
        ),
        rd::chip(
            &r,
            "cairn://layout/top",
            "Top",
            toolbar_layout == "top",
            true
        ),
        rd::section_header(&r, "APPEARANCE", ""),
        rd::chip(
            &r,
            "cairn://theme-mode/dark",
            "Dark",
            theme_mode == "dark",
            true
        ),
        rd::chip(
            &r,
            "cairn://theme-mode/light",
            "Light",
            theme_mode == "light",
            true
        ),
        rd::chip(
            &r,
            "cairn://theme-mode/system",
            "System",
            theme_mode == "system",
            true
        ),
        rd::section_header(&r, "ACCENT", ""),
        rd::chip(
            &r,
            "cairn://accent/emerald",
            "Emr",
            accent_id == "emerald",
            true
        ),
        rd::chip(&r, "cairn://accent/sky", "Sky", accent_id == "sky", true),
        rd::chip(
            &r,
            "cairn://accent/amber",
            "Amb",
            accent_id == "amber",
            true
        ),
        rd::chip(
            &r,
            "cairn://accent/violet",
            "Vio",
            accent_id == "violet",
            true
        ),
        rd::chip(&r, "cairn://accent/rose", "Ros", accent_id == "rose", true),
        rd::section_header(&r, "CHROME & START PAGE", ""),
        rd::toggle_row(
            &r,
            "cairn://toggle-auto-hide",
            "Auto-hide Toolbar",
            Some("Collapse while scrolling"),
            auto_hide
        ),
        rd::toggle_row(
            &r,
            "cairn://toggle-translucent",
            "Tonal Surfaces",
            Some("Rune layered surface contrast"),
            translucent
        ),
        rd::list_row(
            &r,
            "cairn://home-edit",
            "Customize Start Page",
            Some("Sections & background preset"),
            "",
            false
        ),
        rd::list_row(
            &r,
            "cairn://menu-edit",
            "Customize Page Menu",
            Some("Pin quick-access actions"),
            "",
            false
        ),
        rd::list_row(
            &r,
            "cairn://engines",
            "Search Engine",
            Some(active_engine_name),
            &rd::status_pill(&r, "SET", Tone::Accent),
            false,
        ),
        rd::section_header(&r, "PRIVACY & CAIRN SHIELD", ""),
        rd::toggle_row(
            &r,
            "cairn://privacy-toggle/https",
            "HTTPS-Only Upgrade",
            None,
            https_only
        ),
        rd::toggle_row(
            &r,
            "cairn://privacy-toggle/tracking",
            "Strip Tracking Params",
            None,
            strip_tracking
        ),
        rd::toggle_row(
            &r,
            "cairn://privacy-toggle/cookies",
            "Reject Cookie Banners",
            None,
            reject_cookies
        ),
        rd::toggle_row(
            &r,
            "cairn://privacy-toggle/fp",
            "Anti-Fingerprinting Shield",
            None,
            anti_fp
        ),
        rd::toggle_row(
            &r,
            "cairn://privacy-toggle/news",
            "Hide Newsletter Overlays",
            None,
            hide_news
        ),
        rd::list_row(
            &r,
            "cairn://security",
            "Cairn Shield Security Center",
            Some("AES-256-GCM encryption & PQ status"),
            &rd::status_pill(&r, "OPEN", Tone::Accent),
            true,
        ),
        rd::list_row(
            &r,
            "cairn://permissions",
            "Website Permissions",
            Some("Default deny / ask per origin"),
            "",
            false
        ),
        rd::button(
            &r,
            "cairn://clear-history",
            "Clear History",
            ButtonVariant::Danger,
            true
        ),
        rd::button(
            &r,
            "cairn://clear-caches",
            "Clear Caches",
            ButtonVariant::Secondary,
            true
        ),
        rtype::MICRO,
        r.subtle,
    );
    rd::page_shell(&r, "Settings", &rd::content_column(&r, &inner, 0))
}

pub fn render_search_engines_html(
    p: &UiPalette<'_>,
    default_id: &str,
    engines: &[(String, String, String, bool)],
    banner: Option<&str>,
) -> String {
    let r = p.to_rune();
    let mut rows = String::new();
    for (id, name, bang, builtin) in engines {
        let active = id == default_id;
        let badge = if active {
            rd::status_pill(&r, "DEFAULT", Tone::Accent)
        } else {
            rd::status_pill(&r, "USE", Tone::Neutral)
        };
        let del = if !builtin {
            rd::button(
                &r,
                &format!("cairn://del-engine/{}", esc_html(id)),
                "Del",
                ButtonVariant::Danger,
                false,
            )
        } else {
            String::new()
        };
        rows.push_str(&format!(
            r#"<div style="display:flex;flex-direction:row;align-items:center;gap:6px;">
                <div style="flex-grow:1;">{}</div>
                {del}
            </div>"#,
            rd::list_row(
                &r,
                &format!("cairn://set-engine/{}", esc_html(id)),
                name,
                Some(&format!("Shortcut: !{bang}")),
                &badge,
                active,
            ),
        ));
    }
    let right = format!(
        r#"<div style="display:flex;flex-direction:row;gap:6px;">{}{}</div>"#,
        rd::button(
            &r,
            "cairn://add-engine",
            "+ Custom",
            ButtonVariant::Primary,
            false
        ),
        rd::button(
            &r,
            "cairn://settings",
            "Back",
            ButtonVariant::Secondary,
            false
        ),
    );
    let inner = format!(
        r#"{}{}
        <div style="font-size:{}px;color:{};">Use !g, !ddg, !br, !sp, !ec, !b, !w, !gh in the omnibox. Custom format: Name|https://site/search?q={{query}}</div>
        <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>"#,
        rd::banner(&r, banner),
        rd::header_bar(&r, "Search Engines", None, None, &right),
        rtype::MICRO,
        r.muted,
    );
    rd::page_shell(&r, "Search Engines", &rd::content_column(&r, &inner, 0))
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
    pub quick_games: &'a [(u64, &'a str, &'a str)],
    pub favorites: &'a [(&'a str, &'a str, &'a str)],
    pub frequently_visited: &'a [(&'a str, &'a str, u32)],
    pub reading_list: &'a [(u64, &'a str, &'a str)],
    pub closed_tabs: &'a [(&'a str, &'a str)],
    pub sections: &'a [(&'a str, bool)],
}

/// Primary Rune-inspired Cairn Start Page (`cairn://home`).
pub fn render_home_v15(
    p: &UiPalette<'_>,
    top_bar: &str,
    _bottom_dock: &str,
    banner: Option<&str>,
    data: &HomeSectionData<'_>,
) -> String {
    let r = p.to_rune();
    let engine_short = data
        .active_engine_name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_ascii_uppercase();
    let mut sections_html = String::new();
    for (sec_id, visible) in data.sections {
        if !visible {
            continue;
        }
        match *sec_id {
            "quick_links" => {
                sections_html.push_str(&format!(
                    r#"<div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:10px;">
                        {}{}{}{}
                    </div>
                    <div style="display:flex;flex-direction:row;gap:8px;">{}{}</div>"#,
                    rd::stat_tile(
                        &r,
                        "cairn://games",
                        "Gaming Hub",
                        &format!("{} games", data.game_count),
                        true,
                    ),
                    rd::stat_tile(
                        &r,
                        "cairn://tabs",
                        "Open Tabs",
                        &format!("{}", data.tab_count),
                        false,
                    ),
                    rd::stat_tile(
                        &r,
                        "cairn://bookmarks",
                        "Bookmarks",
                        &format!("{}", data.bookmark_count),
                        false,
                    ),
                    rd::stat_tile(
                        &r,
                        "cairn://downloads",
                        "Downloads",
                        &format!("{}", data.download_count),
                        false,
                    ),
                    rd::button(
                        &r,
                        "cairn://shield",
                        "Ad Shield",
                        ButtonVariant::Secondary,
                        true,
                    ),
                    rd::button(
                        &r,
                        "cairn://new-private-tab",
                        "+ Private Tab",
                        ButtonVariant::Secondary,
                        true,
                    ),
                ));
            }
            "favorites" => {
                let mut tiles = String::new();
                for (url, mono, title) in data.favorites.iter().take(6) {
                    let (sw_bg, sw_fg) = rd::mono_swatch(title, r.dark);
                    tiles.push_str(&rd::monogram_tile(
                        &r,
                        &esc_html(url),
                        mono,
                        title,
                        None,
                        sw_bg,
                        sw_fg,
                    ));
                }
                if !tiles.is_empty() {
                    sections_html.push_str(&format!(
                        r#"{}<div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:8px;">{tiles}</div>"#,
                        rd::section_header(&r, "SPEED DIAL", ""),
                    ));
                }
            }
            "gaming" => {
                let mut gtiles = String::new();
                for (gid, mono, title) in data.quick_games.iter().take(4) {
                    let (sw_bg, sw_fg) = rd::mono_swatch(title, r.dark);
                    gtiles.push_str(&rd::monogram_tile(
                        &r,
                        &format!("cairn://play-game/{gid}"),
                        mono,
                        title,
                        Some("Tap to launch"),
                        sw_bg,
                        sw_fg,
                    ));
                }
                if !gtiles.is_empty() {
                    let all_link = format!(
                        r#"<a href="cairn://games" style="font-size:{}px;font-weight:700;color:{};text-decoration:none;">All {} &gt;</a>"#,
                        rtype::CAPTION,
                        r.accent,
                        data.game_count,
                    );
                    sections_html.push_str(&format!(
                        r#"{}<div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:8px;">{gtiles}</div>"#,
                        rd::section_header(&r, "QUICK PLAY", &all_link),
                    ));
                }
            }
            "privacy_report" => {
                sections_html.push_str(&rd::list_row(
                    &r,
                    "cairn://shield",
                    "Privacy Report",
                    Some(&format!(
                        "{} requests blocked • {} filter lists active",
                        data.total_blocked, data.filter_source_count
                    )),
                    &rd::status_pill(&r, "ACTIVE", Tone::Accent),
                    false,
                ));
            }
            "frequently_visited" if !data.frequently_visited.is_empty() => {
                let mut rows = String::new();
                for (url, title, visits) in data.frequently_visited.iter().take(4) {
                    rows.push_str(&rd::list_row(
                        &r,
                        &esc_html(url),
                        title,
                        Some(&format!("{visits} visits")),
                        "",
                        false,
                    ));
                }
                let hist_link = format!(
                    r#"<a href="cairn://history" style="font-size:{}px;font-weight:700;color:{};text-decoration:none;">History &gt;</a>"#,
                    rtype::CAPTION,
                    r.accent,
                );
                sections_html.push_str(&format!(
                    r#"{}<div style="display:flex;flex-direction:column;gap:6px;">{rows}</div>"#,
                    rd::section_header(&r, "FREQUENTLY VISITED", &hist_link),
                ));
            }
            "reading_list" if !data.reading_list.is_empty() => {
                let mut rows = String::new();
                for (_, url, title) in data.reading_list.iter().take(3) {
                    rows.push_str(&rd::list_row(&r, &esc_html(url), title, None, "", false));
                }
                let rl_link = format!(
                    r#"<a href="cairn://reading-list" style="font-size:{}px;font-weight:700;color:{};text-decoration:none;">Manage &gt;</a>"#,
                    rtype::CAPTION,
                    r.accent,
                );
                sections_html.push_str(&format!(
                    r#"{}<div style="display:flex;flex-direction:column;gap:6px;">{rows}</div>"#,
                    rd::section_header(&r, "READING LIST", &rl_link),
                ));
            }
            "recently_closed" if !data.closed_tabs.is_empty() => {
                let (url, title) = data.closed_tabs[0];
                sections_html.push_str(&rd::list_row(
                    &r,
                    "cairn://restore-closed",
                    &format!("Reopen: {title}"),
                    Some(url),
                    &rd::status_pill(&r, "UNDO", Tone::Accent),
                    false,
                ));
            }
            "downloads" if data.download_count > 0 => {
                sections_html.push_str(&rd::list_row(
                    &r,
                    "cairn://downloads",
                    &format!("Downloads ({})", data.download_count),
                    Some("Tap to manage saved files"),
                    "",
                    false,
                ));
            }
            _ => {}
        }
    }

    let brand_badge = if data.is_private {
        rd::status_pill(&r, "PRIVATE", Tone::Warn)
    } else {
        rd::status_pill(&r, &format!("v{BROWSER_VERSION}"), Tone::Accent)
    };
    let header_right = format!(
        r#"<div style="display:flex;flex-direction:row;gap:6px;">{}{}</div>"#,
        rd::button(&r, "cairn://home-edit", "Edit", ButtonVariant::Ghost, false),
        rd::button(
            &r,
            "cairn://settings",
            "Settings",
            ButtonVariant::Secondary,
            false
        ),
    );
    let hero_header = format!(
        r#"<div style="display:flex;flex-direction:row;align-items:center;gap:8px;">
            <div style="flex-grow:1;display:flex;flex-direction:row;align-items:center;gap:8px;">
                <h1 style="font-size:{}px;font-weight:700;color:{};">Cairn</h1>
                {brand_badge}
            </div>
            {header_right}
        </div>
        <div style="font-size:{}px;color:{};">{ENGINE_NAME} • {} • {} filter lists</div>"#,
        rtype::DISPLAY,
        r.fg,
        rtype::CAPTION,
        r.subtle,
        esc_html(data.active_engine_name),
        data.filter_source_count,
    );

    let inner = format!(
        r#"{}{}
        {hero_header}
        {}
        {sections_html}
        <div style="display:flex;flex-direction:row;gap:6px;margin-top:4px;">{}{}{}{}</div>
        {}"#,
        rd::banner(&r, banner),
        top_bar,
        rd::omnibox_capsule(
            &r,
            "cairn://omnibox",
            &format!("Search {} or enter URL...", data.active_engine_name),
            Some(&engine_short),
        ),
        rd::button(&r, "cairn://history", "History", ButtonVariant::Ghost, true),
        rd::button(
            &r,
            "cairn://reading-list",
            "Reading",
            ButtonVariant::Ghost,
            true
        ),
        rd::button(
            &r,
            "cairn://toggle-perf",
            "Perf",
            ButtonVariant::Ghost,
            true
        ),
        rd::button(&r, "cairn://compat", "Diag", ButtonVariant::Ghost, true),
        rd::floating_dock(&r, "home", data.tab_count),
    );

    let col = if top_bar.is_empty() {
        rd::content_column(&r, &inner, 0)
    } else {
        // When a fullscreen HUD top bar is already included, reduce extra top inset.
        let mut r2 = r;
        r2.safe.top_dp = 8;
        rd::content_column(&r2, &inner, 0)
    };
    rd::page_shell(&r, "Cairn Home", &col)
}

pub fn render_home_editor(
    p: &UiPalette<'_>,
    sections: &[(&str, &str, bool)],
    active_bg: &str,
    bg_presets: &[(&str, &str)],
) -> String {
    let r = p.to_rune();
    let mut bg_chips = String::new();
    for (id, label) in bg_presets {
        bg_chips.push_str(&rd::chip(
            &r,
            &format!("cairn://home-bg/{id}"),
            label,
            *id == active_bg,
            false,
        ));
    }
    let mut rows = String::new();
    for (idx, (id, label, vis)) in sections.iter().enumerate() {
        let badge = if *vis {
            rd::status_pill(&r, "SHOWN", Tone::Accent)
        } else {
            rd::status_pill(&r, "HIDDEN", Tone::Neutral)
        };
        rows.push_str(&format!(
            r#"<div style="display:flex;flex-direction:row;align-items:center;gap:6px;">
                <div style="flex-grow:1;">{}</div>
                {}{}
            </div>"#,
            rd::list_row(
                &r,
                &format!("cairn://home-toggle/{id}"),
                label,
                None,
                &badge,
                *vis
            ),
            rd::button(
                &r,
                &format!("cairn://home-move/{idx}/up"),
                "Up",
                ButtonVariant::Ghost,
                false
            ),
            rd::button(
                &r,
                &format!("cairn://home-move/{idx}/down"),
                "Dn",
                ButtonVariant::Ghost,
                false
            ),
        ));
    }
    let inner = format!(
        r#"{}
        {}
        <div style="display:flex;flex-direction:row;gap:6px;">{bg_chips}</div>
        {}
        <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>"#,
        rd::header_bar(
            &r,
            "Edit Start Page",
            Some("Toggle visibility & reorder sections"),
            None,
            &rd::button(&r, "cairn://home", "Done", ButtonVariant::Primary, false),
        ),
        rd::section_header(&r, "BACKGROUND", ""),
        rd::section_header(&r, "SECTIONS", ""),
    );
    rd::page_shell(&r, "Edit Start Page", &rd::content_column(&r, &inner, 0))
}

pub fn render_history_html(
    p: &UiPalette<'_>,
    entries: &[(&str, &str, u32)],
    banner: Option<&str>,
) -> String {
    let r = p.to_rune();
    let mut rows = String::new();
    for (url, title, visits) in entries {
        rows.push_str(&rd::list_row(
            &r,
            &esc_html(url),
            title,
            Some(&format!("{url} • {visits}x")),
            "",
            false,
        ));
    }
    if rows.is_empty() {
        rows = rd::empty_state(
            &r,
            "No browsing history yet",
            "Private tabs are never recorded to history.",
        );
    }
    let right = format!(
        r#"<div style="display:flex;flex-direction:row;gap:6px;">{}{}</div>"#,
        rd::button(
            &r,
            "cairn://clear-history",
            "Clear",
            ButtonVariant::Danger,
            false
        ),
        rd::button(&r, "cairn://back", "Done", ButtonVariant::Primary, false),
    );
    let inner = format!(
        r#"{}{}
        <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>"#,
        rd::banner(&r, banner),
        rd::header_bar(
            &r,
            &format!("History ({})", entries.len()),
            None,
            None,
            &right
        ),
    );
    rd::page_shell(&r, "History", &rd::content_column(&r, &inner, 0))
}

pub fn render_reading_list_html(
    p: &UiPalette<'_>,
    items: &[(u64, &str, &str)],
    banner: Option<&str>,
) -> String {
    let r = p.to_rune();
    let mut rows = String::new();
    for (id, url, title) in items {
        rows.push_str(&format!(
            r#"<div style="display:flex;flex-direction:row;align-items:center;gap:6px;">
                <div style="flex-grow:1;">{}</div>
                {}
            </div>"#,
            rd::list_row(&r, &esc_html(url), title, Some(url), "", false),
            rd::button(
                &r,
                &format!("cairn://reading-del/{id}"),
                "Del",
                ButtonVariant::Danger,
                false
            ),
        ));
    }
    if rows.is_empty() {
        rows = rd::empty_state(
            &r,
            "Reading List is empty",
            "Open any page and save it from the Page Menu.",
        );
    }
    let right = format!(
        r#"<div style="display:flex;flex-direction:row;gap:6px;">{}{}</div>"#,
        rd::button(
            &r,
            "cairn://reading-add",
            "+ Save",
            ButtonVariant::Soft,
            false
        ),
        rd::button(&r, "cairn://back", "Done", ButtonVariant::Primary, false),
    );
    let inner = format!(
        r#"{}{}
        <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>"#,
        rd::banner(&r, banner),
        rd::header_bar(
            &r,
            &format!("Reading List ({})", items.len()),
            None,
            None,
            &right
        ),
    );
    rd::page_shell(&r, "Reading List", &rd::content_column(&r, &inner, 0))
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
    let r = p.to_rune();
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
        let tone = match item.status {
            "completed" => Tone::Accent,
            "failed" | "cancelled" => Tone::Danger,
            _ => Tone::Warn,
        };
        let body = format!(
            r#"<div style="display:flex;flex-direction:row;align-items:center;gap:8px;">
                <div style="flex-grow:1;font-size:{}px;font-weight:700;color:{};">{}</div>
                {}
            </div>
            <div style="font-size:{}px;color:{};">{:.1} KB{total_s}{spd}</div>
            <div style="display:flex;flex-direction:row;gap:6px;">{}{}{}{}{}</div>"#,
            rtype::BODY,
            r.fg,
            esc_html(item.filename),
            rd::status_pill(&r, &item.status.to_ascii_uppercase(), tone),
            rtype::MICRO,
            r.muted,
            item.bytes_done as f64 / 1024.0,
            rd::button(
                &r,
                &format!("cairn://dl-pause/{}", item.id),
                "Pause",
                ButtonVariant::Ghost,
                true
            ),
            rd::button(
                &r,
                &format!("cairn://dl-resume/{}", item.id),
                "Resume",
                ButtonVariant::Soft,
                true
            ),
            rd::button(
                &r,
                &format!("cairn://dl-retry/{}", item.id),
                "Retry",
                ButtonVariant::Secondary,
                true
            ),
            rd::button(
                &r,
                &format!("cairn://dl-cancel/{}", item.id),
                "Cancel",
                ButtonVariant::Ghost,
                true
            ),
            rd::button(
                &r,
                &format!("cairn://dl-del/{}", item.id),
                "Del",
                ButtonVariant::Danger,
                true
            ),
        );
        rows.push_str(&rd::card(&r, &body, false));
    }
    if rows.is_empty() {
        rows = rd::empty_state(
            &r,
            "No downloads yet",
            "Downloaded files stay inside Cairn's app-private storage.",
        );
    }
    let right = format!(
        r#"<div style="display:flex;flex-direction:row;gap:6px;">{}{}</div>"#,
        rd::button(
            &r,
            "cairn://dl-clear-done",
            "Clear Done",
            ButtonVariant::Secondary,
            false
        ),
        rd::button(&r, "cairn://back", "Done", ButtonVariant::Primary, false),
    );
    let inner = format!(
        r#"{}{}
        <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>"#,
        rd::banner(&r, banner),
        rd::header_bar(
            &r,
            &format!("Downloads ({})", items.len()),
            None,
            None,
            &right
        ),
    );
    rd::page_shell(&r, "Downloads", &rd::content_column(&r, &inner, 0))
}

pub fn render_omnibox_suggestions(
    p: &UiPalette<'_>,
    query: &str,
    items: &[(String, String, String)],
) -> String {
    if query.trim().is_empty() || items.is_empty() {
        return String::new();
    }
    let r = p.to_rune();
    let mut rows = String::new();
    for (badge, label, href) in items.iter().take(6) {
        rows.push_str(&format!(
            r#"<a href="{}" style="display:flex;flex-direction:row;align-items:center;gap:8px;padding:10px 14px;background:{};color:{};text-decoration:none;">
                {}<span style="flex-grow:1;font-size:{}px;">{}</span>
            </a>{}"#,
            esc_html(href),
            r.surface,
            r.fg,
            rd::status_pill(&r, badge, Tone::Accent),
            rtype::BODY,
            esc_html(label),
            rd::hairline(&r),
        ));
    }
    format!(r#"<div style="display:flex;flex-direction:column;">{rows}</div>"#)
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
    let r = p.to_rune();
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
    let enc_card = rd::card(
        &r,
        &format!(
            r#"<div style="display:flex;flex-direction:row;align-items:center;gap:8px;">
                <div style="flex-grow:1;font-size:{}px;font-weight:700;color:{};">Local Encryption at Rest</div>
                {}
            </div>
            <div style="font-size:{}px;color:{};">{enc_badge}</div>
            <div style="font-size:{}px;color:{};">KEK Level: {} | Key ID: #{} | FP: {}</div>
            <div style="font-size:{}px;color:{};">Honest note: pure-Rust NativeActivity has no Java/JNI Android Keystore access, so StrongBox/TEE cannot be invoked directly; relies on app-private Android FBE storage.</div>"#,
            rtype::BODY,
            r.fg,
            rd::status_pill(
                &r,
                if encryption_active { "AES-GCM" } else { "OFF" },
                if encryption_active {
                    Tone::Accent
                } else {
                    Tone::Warn
                }
            ),
            rtype::CAPTION,
            r.accent,
            rtype::MICRO,
            r.muted,
            esc_html(security_level),
            key_id,
            esc_html(key_fp),
            rtype::MICRO,
            r.warn,
        ),
        encryption_active,
    );
    let net_card = rd::card(
        &r,
        &format!(
            r#"<div style="font-size:{}px;font-weight:700;color:{};">Transport &amp; Post-Quantum Security</div>
            <div style="font-size:{}px;color:{};">Websites: rustls TLS 1.3/1.2 + HSTS + X25519MLKEM768 preference</div>
            <div style="font-size:{}px;color:{};">Device Pairing: {pq_badge}</div>
            <div style="font-size:{}px;color:{};">Backup Format: CSHB v2 (Argon2id 64 MiB / 3 passes + AES-256-GCM; v1 PBKDF2 backups can be restored)</div>"#,
            rtype::BODY,
            r.fg,
            rtype::CAPTION,
            r.muted,
            rtype::MICRO,
            r.muted,
            rtype::MICRO,
            r.subtle,
        ),
        false,
    );
    let priv_card = rd::card(
        &r,
        &format!(
            r#"<div style="font-size:{}px;font-weight:700;color:{};">Zero-Account Privacy &amp; Least Privilege</div>
            <div style="font-size:{}px;color:{};">Permissions: INTERNET &amp; ACCESS_NETWORK_STATE only • allowBackup=false • usesCleartextTraffic=false • zero telemetry • zero Cairn accounts.</div>
            <div style="font-size:{}px;color:{};">Private browsing clears session state locally, but does not hide traffic from websites, Wi-Fi operators, or your ISP.</div>"#,
            rtype::BODY,
            r.fg,
            rtype::MICRO,
            r.muted,
            rtype::MICRO,
            r.subtle,
        ),
        false,
    );
    let inner = format!(
        r#"{}{}
        {enc_card}
        {net_card}
        {priv_card}
        <div style="display:flex;flex-direction:column;gap:8px;">{}{}{}</div>"#,
        rd::banner(&r, banner),
        rd::header_bar(
            &r,
            "Cairn Shield",
            Some("Cryptographic security & least privilege"),
            Some(&rd::button(
                &r,
                "cairn://settings",
                "< Settings",
                ButtonVariant::Secondary,
                false
            )),
            "",
        ),
        rd::button(
            &r,
            "cairn://rotate-keys",
            "Rotate Local Encryption Key Now",
            ButtonVariant::Primary,
            true
        ),
        rd::button(
            &r,
            "cairn://permissions",
            "Manage Website Permissions",
            ButtonVariant::Secondary,
            true
        ),
        rd::button(
            &r,
            "cairn://clear-all-data",
            "Clear History & Site Permissions",
            ButtonVariant::Danger,
            true
        ),
    );
    rd::page_shell(
        &r,
        "Cairn Shield Security",
        &rd::content_column(&r, &inner, 0),
    )
}

pub fn render_permissions_html(
    p: &UiPalette<'_>,
    entries: &[(&str, &str, &str)],
    banner: Option<&str>,
) -> String {
    let r = p.to_rune();
    let mut rows = String::new();
    for (origin, perm, decision) in entries {
        rows.push_str(&rd::list_row(
            &r,
            "cairn://permissions",
            origin,
            Some(perm),
            &rd::status_pill(&r, &decision.to_ascii_uppercase(), Tone::Warn),
            false,
        ));
    }
    if rows.is_empty() {
        rows = rd::empty_state(
            &r,
            "No site permissions granted",
            "All origins default strictly to Ask/Deny.",
        );
    }
    let inner = format!(
        r#"{}{}
        <div style="font-size:{}px;color:{};">Least privilege: Android manifest does NOT request Camera, Microphone, Location, Contacts, SMS, or Storage permissions.</div>
        <div style="display:flex;flex-direction:column;gap:8px;">{rows}</div>
        {}"#,
        rd::banner(&r, banner),
        rd::header_bar(
            &r,
            "Site Permissions",
            Some("Per-origin grants"),
            Some(&rd::button(
                &r,
                "cairn://security",
                "< Shield",
                ButtonVariant::Secondary,
                false
            )),
            "",
        ),
        rtype::MICRO,
        r.muted,
        rd::button(
            &r,
            "cairn://perm-clear",
            "Revoke All Site Permissions",
            ButtonVariant::Danger,
            true
        ),
    );
    rd::page_shell(
        &r,
        "Permissions Dashboard",
        &rd::content_column(&r, &inner, 0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_rune_ui_views_cleanly() {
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
                desktop_vp: false,
                gamepad_open: false,
                collapsed: false,
                zoom_pct: 110,
            };
            let top = render_top_hud(&p, &spec);
            let bot = render_bottom_dock(&p, &spec);
            assert!(top.contains("cairn://") || bot.contains("cairn://"));
            assert!(top.contains("height:3px"));
            assert!(!top.contains("border-top:"));
            assert!(!top.contains("border-bottom:"));
            assert!(!bot.contains("border-top:"));
            assert!(!bot.contains("border-bottom:"));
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
        assert!(tabs_html.contains("text-decoration: none;"));

        let actions = [("reader", "Reader Mode", "cairn://reader")];
        let menu = render_page_menu(
            &p,
            "example.org",
            true,
            100,
            false,
            &["reader".into()],
            &actions,
        );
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
        assert!(set.contains("text-decoration: none;"));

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
        assert!(home.contains("Reopen: Old Tab"));
        assert!(home.contains("padding-top:52px;"));
        assert!(home.contains("text-decoration: none;"));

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
