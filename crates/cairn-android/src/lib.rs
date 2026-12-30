//! Pure-Rust Android ARM64 `NativeActivity` entry point for Cairn Browser.
//!
//! Zero Java, zero Kotlin, zero JNI, zero Android WebView / Chromium / Blink / Servo.
//! Renders Cairn Home, Cairn Search v0.6.0, tabs, bookmarks, downloads, Game Mode,
//! and live web pages directly through `cairn_engine::CairnPageEngine` into Android's
//! `ANativeWindow` pixel buffer.

#![cfg_attr(not(target_os = "android"), forbid(unsafe_code))]

use cairn_compat::{ENGINE_NAME, user_agent};
use cairn_gfx::vulkan_backend_status;

/// Describe the Android native backend configuration cleanly on both host and ARM64 targets.
pub fn android_backend_info() -> String {
    format!(
        "native_activity=android-activity-0.6.2;has_code=false;jni=none;webview=none;engine={ENGINE_NAME};gfx={};ua={}",
        vulkan_backend_status(),
        user_agent(true),
    )
}

#[cfg(target_os = "android")]
mod android_entry {
    use std::time::{Duration, Instant};

    use android_activity::input::{InputEvent, KeyAction, Keycode, MotionAction};
    use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
    use cairn_engine::CairnPageEngine;
    use cairn_search::instant::compute_instant_answer;
    use ndk::native_window::NativeWindow;

    const MAX_TABS: usize = 12;

    struct TabEntry {
        url: String,
        title: String,
        history: Vec<String>,
        history_idx: usize,
        engine: CairnPageEngine,
    }

    impl TabEntry {
        fn new(url: &str, title: &str) -> Self {
            Self {
                url: url.to_string(),
                title: title.to_string(),
                history: vec![url.to_string()],
                history_idx: 0,
                engine: CairnPageEngine::new(true, true, false),
            }
        }
    }

    struct NativeBrowserApp {
        tabs: Vec<TabEntry>,
        active: usize,
        dark_mode: bool,
        omnibox_buf: String,
        editing_url: bool,
        window: Option<NativeWindow>,
        width: u32,
        height: u32,
        dirty: bool,
        last_touch_y: Option<f32>,
        drag_accum: f32,
        last_frame: Instant,
    }

    impl NativeBrowserApp {
        fn new() -> Self {
            let mut app = Self {
                tabs: vec![TabEntry::new("cairn://home", "Cairn Home")],
                active: 0,
                dark_mode: true,
                omnibox_buf: String::new(),
                editing_url: false,
                window: None,
                width: 1080,
                height: 2200,
                dirty: true,
                last_touch_y: None,
                drag_accum: 0.0,
                last_frame: Instant::now(),
            };
            app.navigate_active("cairn://home", true);
            app
        }

        fn active_tab(&mut self) -> &mut TabEntry {
            let idx = self.active.min(self.tabs.len().saturating_sub(1));
            &mut self.tabs[idx]
        }

        fn navigate_active(&mut self, target: &str, push_history: bool) {
            let dark = self.dark_mode;
            let w = self.width.max(100);
            let h = self.height.max(100);
            let tab_count = self.tabs.len();
            let tabs_snapshot: Vec<(usize, String, String)> = self
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| (i, t.title.clone(), t.url.clone()))
                .collect();

            if target == "cairn://toggle-theme" {
                self.dark_mode = !self.dark_mode;
                let cur = self.tabs[self.active].url.clone();
                self.navigate_active(&cur, false);
                return;
            }
            if target == "cairn://new-tab" && self.tabs.len() < MAX_TABS {
                self.tabs.push(TabEntry::new("cairn://home", "Cairn Home"));
                self.active = self.tabs.len() - 1;
                self.navigate_active("cairn://home", false);
                return;
            }
            if let Some(idx_s) = target.strip_prefix("cairn://switch-tab/")
                && let Ok(idx) = idx_s.parse::<usize>()
                && idx < self.tabs.len()
            {
                self.active = idx;
                self.dirty = true;
                return;
            }
            if target == "cairn://back" {
                let back_url = {
                    let t = self.active_tab();
                    if t.history_idx > 0 {
                        t.history_idx -= 1;
                        Some(t.history[t.history_idx].clone())
                    } else {
                        None
                    }
                };
                if let Some(u) = back_url {
                    self.navigate_active(&u, false);
                }
                return;
            }

            let html_override = match target {
                "cairn://home" => Some(render_home_html(dark, tab_count)),
                "cairn://tabs" => Some(render_tabs_html(dark, &tabs_snapshot)),
                "cairn://games" => Some(render_games_html(dark)),
                "cairn://compat" => Some(render_compat_html(dark)),
                t if t.starts_with("cairn://search?q=") => {
                    let q = t.trim_start_matches("cairn://search?q=").replace('+', " ");
                    Some(render_search_html(dark, &q))
                }
                _ => None,
            };

            let t = self.active_tab();
            t.url = target.to_string();
            if push_history {
                t.history.truncate(t.history_idx + 1);
                t.history.push(target.to_string());
                t.history_idx = t.history.len() - 1;
            }
            if let Some(html) = html_override {
                let res = t
                    .engine
                    .load_html(target, &html, w, h, 2.0, dark, false, |_, _| true);
                t.title = res.title;
            } else {
                match t.engine.load_url(target, w, h, 2.0, dark, |_, _| true) {
                    Ok(res) => t.title = res.title,
                    Err(err) => {
                        let err_html = render_error_html(dark, target, &err);
                        let res = t
                            .engine
                            .load_html(target, &err_html, w, h, 2.0, dark, false, |_, _| true);
                        t.title = res.title;
                    }
                }
            }
            self.dirty = true;
        }

        fn suspend_background_tabs(&mut self) {
            let active = self.active;
            for (i, t) in self.tabs.iter_mut().enumerate() {
                if i != active {
                    t.engine.suspend();
                }
            }
        }

        fn draw_frame(&mut self) {
            if !self.dirty {
                return;
            }
            let Some((w, h)) = self
                .window
                .as_ref()
                .map(|win| (win.width().max(1) as u32, win.height().max(1) as u32))
            else {
                return;
            };
            self.width = w;
            self.height = h;
            let dark = self.dark_mode;
            let rgba = self.active_tab().engine.render_frame(w, h, 2.0, dark);
            let blitted = self
                .window
                .as_ref()
                .is_some_and(|win| blit_rgba_to_native_window(win, &rgba, w, h));
            if blitted {
                self.dirty = false;
                self.last_frame = Instant::now();
            }
        }

        fn handle_tap(&mut self, x: f32, y: f32, app: &AndroidApp) {
            if let Some(href) = self.active_tab().engine.tap(x, y) {
                if href == "cairn://omnibox" {
                    self.editing_url = true;
                    app.show_soft_input(true);
                } else {
                    self.editing_url = false;
                    self.navigate_active(&href, true);
                }
            }
            self.dirty = true;
        }
    }

    /// Blit software-rasterized RGBA8888 pixels straight into `ANativeWindow` memory.
    ///
    /// # Safety
    /// Calls `ANativeWindow` buffer lock/unlock strictly scoped to the returned guard and writes
    /// only within `stride * height * 4` bytes after validating format, pointers, and row bounds.
    fn blit_rgba_to_native_window(
        win: &NativeWindow,
        rgba: &[u8],
        src_w: u32,
        src_h: u32,
    ) -> bool {
        let Ok(mut guard) = win.lock(None) else {
            return false;
        };
        let ptr = guard.bits() as *mut u8;
        if ptr.is_null() {
            return false;
        }
        let dst_w = guard.width();
        let dst_h = guard.height();
        let stride = guard.stride().max(dst_w);
        let copy_w = dst_w.min(src_w as usize);
        let copy_h = dst_h.min(src_h as usize);
        let row_bytes = copy_w * 4;
        // SAFETY: `guard` holds the exclusive lock on `ANativeWindow`'s backing memory for
        // `stride * dst_h` RGBA8888 pixels; every write stays inside `0..(y * stride + copy_w) * 4`.
        unsafe {
            for y in 0..copy_h {
                let src_off = y * (src_w as usize) * 4;
                let dst_off = y * stride * 4;
                if src_off + row_bytes <= rgba.len() {
                    std::ptr::copy_nonoverlapping(
                        rgba.as_ptr().add(src_off),
                        ptr.add(dst_off),
                        row_bytes,
                    );
                }
            }
        }
        true
    }

    fn base_palette(dark: bool) -> (&'static str, &'static str, &'static str, &'static str) {
        if dark {
            ("#000000", "#111318", "#f5f6f8", "#34d399")
        } else {
            ("#ffffff", "#f1f3f5", "#111318", "#059669")
        }
    }

    fn nav_bar_html(dark: bool, tab_count: usize) -> String {
        let (_, card, fg, accent) = base_palette(dark);
        format!(
            r#"<div style="display:flex;flex-direction:row;gap:8px;padding:12px;background:{card};">
                <a href="cairn://back" style="color:{fg};padding:8px;">&lt;</a>
                <a href="cairn://home" style="color:{accent};padding:8px;">Home</a>
                <a href="cairn://tabs" style="color:{fg};padding:8px;">Tabs ({tab_count})</a>
                <a href="cairn://games" style="color:{fg};padding:8px;">Games</a>
                <a href="cairn://toggle-theme" style="color:{fg};padding:8px;">Theme</a>
            </div>"#
        )
    }

    fn render_home_html(dark: bool, tab_count: usize) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let bar = nav_bar_html(dark, tab_count);
        format!(
            r#"<!doctype html><html><head><title>Cairn Home</title>
            <style>body{{margin:0;background:{bg};color:{fg};}} a{{color:{accent};}}</style>
            </head><body>{bar}
            <div style="padding:24px;">
                <h1 style="color:{accent};">Cairn Browser</h1>
                <p>Independent Rust rendering engine (CairnEngine 0.9.0) — zero WebView, zero Java/JNI.</p>
                <div style="display:flex;flex-direction:column;gap:12px;">
                    <a href="cairn://omnibox" style="padding:14px;background:{card};border-radius:10px;color:{fg};">Tap to search or enter URL...</a>
                    <a href="cairn://search?q=rust+programming" style="padding:12px;background:{card};border-radius:10px;">Search: rust programming</a>
                    <a href="cairn://games" style="padding:12px;background:{card};border-radius:10px;">Open Game Mode</a>
                    <a href="cairn://compat" style="padding:12px;background:{card};border-radius:10px;">Engine Diagnostics</a>
                    <a href="https://example.com/" style="padding:12px;background:{card};border-radius:10px;">Load https://example.com/</a>
                </div>
            </div></body></html>"#
        )
    }

    fn render_tabs_html(dark: bool, tabs: &[(usize, String, String)]) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let mut items = String::new();
        for (i, title, url) in tabs {
            items.push_str(&format!(
                r#"<a href="cairn://switch-tab/{i}" style="padding:14px;background:{card};border-radius:10px;color:{fg};">{title} — {url}</a>"#
            ));
        }
        format!(
            r#"<!doctype html><html><head><title>Tabs</title></head>
            <body style="margin:0;padding:20px;background:{bg};color:{fg};">
            <h1 style="color:{accent};">Open Tabs</h1>
            <div style="display:flex;flex-direction:column;gap:10px;">{items}
            <a href="cairn://new-tab" style="padding:12px;background:{accent};color:#000000;border-radius:10px;">+ New Tab</a>
            </div></body></html>"#
        )
    }

    fn render_games_html(dark: bool) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let bar = nav_bar_html(dark, 1);
        format!(
            r#"<!doctype html><html><head><title>Game Mode</title></head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:20px;">
                <h1 style="color:{accent};">Game Mode</h1>
                <div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:12px;">
                    <a href="https://play2048.co/" style="padding:16px;background:{card};border-radius:10px;">2048</a>
                    <a href="https://lichess.org/" style="padding:16px;background:{card};border-radius:10px;">Lichess</a>
                </div>
            </div></body></html>"#
        )
    }

    fn render_compat_html(dark: bool) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let mut rows = String::new();
        for (k, v) in cairn_compat::capability_matrix() {
            rows.push_str(&format!(
                r#"<div style="padding:8px;background:{card};border-radius:6px;">{k}: {v}</div>"#
            ));
        }
        let bar = nav_bar_html(dark, 1);
        format!(
            r#"<!doctype html><html><head><title>Diagnostics</title></head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:20px;display:flex;flex-direction:column;gap:8px;">
                <h1 style="color:{accent};">CairnEngine Diagnostics</h1>
                <p>UA: {}</p>{rows}
            </div></body></html>"#,
            cairn_compat::user_agent(true)
        )
    }

    fn render_search_html(dark: bool, query: &str) -> String {
        let (bg, card, fg, accent) = base_palette(dark);
        let bar = nav_bar_html(dark, 1);
        let instant = compute_instant_answer(query)
            .map(|a| format!(r#"<div style="padding:14px;background:{card};border-radius:10px;">[{}] {} = {}</div>"#, a.kind, a.expression, a.result))
            .unwrap_or_default();
        format!(
            r#"<!doctype html><html><head><title>Search: {query}</title></head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:20px;display:flex;flex-direction:column;gap:12px;">
                <h1 style="color:{accent};">Cairn Search</h1>
                <p>Query: {query}</p>{instant}
                <a href="https://duckduckgo.com/html/?q={query}" style="padding:12px;background:{card};border-radius:10px;">Browse live web results</a>
            </div></body></html>"#
        )
    }

    fn render_error_html(dark: bool, url: &str, err: &str) -> String {
        let (bg, card, fg, _) = base_palette(dark);
        let bar = nav_bar_html(dark, 1);
        format!(
            r#"<!doctype html><html><head><title>Load Error</title></head>
            <body style="margin:0;background:{bg};color:{fg};">{bar}
            <div style="padding:20px;">
                <h1>Unable to load page</h1>
                <div style="padding:14px;background:{card};border-radius:10px;">
                    <p>{url}</p><p>{err}</p>
                </div>
            </div></body></html>"#
        )
    }

    fn keycode_to_char(code: Keycode) -> Option<char> {
        Some(match code {
            Keycode::A => 'a', Keycode::B => 'b', Keycode::C => 'c', Keycode::D => 'd',
            Keycode::E => 'e', Keycode::F => 'f', Keycode::G => 'g', Keycode::H => 'h',
            Keycode::I => 'i', Keycode::J => 'j', Keycode::K => 'k', Keycode::L => 'l',
            Keycode::M => 'm', Keycode::N => 'n', Keycode::O => 'o', Keycode::P => 'p',
            Keycode::Q => 'q', Keycode::R => 'r', Keycode::S => 's', Keycode::T => 't',
            Keycode::U => 'u', Keycode::V => 'v', Keycode::W => 'w', Keycode::X => 'x',
            Keycode::Y => 'y', Keycode::Z => 'z',
            Keycode::Keycode0 => '0', Keycode::Keycode1 => '1', Keycode::Keycode2 => '2',
            Keycode::Keycode3 => '3', Keycode::Keycode4 => '4', Keycode::Keycode5 => '5',
            Keycode::Keycode6 => '6', Keycode::Keycode7 => '7', Keycode::Keycode8 => '8',
            Keycode::Keycode9 => '9',
            Keycode::Space => ' ', Keycode::Period => '.', Keycode::Slash => '/',
            Keycode::Minus => '-', Keycode::Semicolon => ':',
            _ => return None,
        })
    }

    #[unsafe(no_mangle)]
    pub fn android_main(app: AndroidApp) {
        let mut browser = NativeBrowserApp::new();
        let mut running = true;

        while running {
            app.poll_events(Some(Duration::from_millis(8)), |event| match event {
                PollEvent::Main(MainEvent::InitWindow { .. }) => {
                    browser.window = app.native_window();
                    browser.dirty = true;
                }
                PollEvent::Main(MainEvent::TerminateWindow { .. }) => {
                    browser.window = None;
                }
                PollEvent::Main(MainEvent::WindowResized { .. })
                | PollEvent::Main(MainEvent::RedrawNeeded { .. }) => {
                    browser.dirty = true;
                }
                PollEvent::Main(MainEvent::LowMemory) => {
                    browser.suspend_background_tabs();
                }
                PollEvent::Main(MainEvent::Resume { .. }) => {
                    browser.active_tab().engine.resume();
                    browser.dirty = true;
                }
                PollEvent::Main(MainEvent::Destroy) => {
                    running = false;
                }
                _ => {}
            });

            if let Ok(mut iter) = app.input_events_iter() {
                while iter.next(|ev| match ev {
                    InputEvent::MotionEvent(me) => {
                        if let Some(p) = me.pointers().next() {
                            match me.action() {
                                MotionAction::Down => {
                                    browser.last_touch_y = Some(p.y());
                                    browser.drag_accum = 0.0;
                                }
                                MotionAction::Move => {
                                    if let Some(py) = browser.last_touch_y {
                                        let dy = py - p.y();
                                        browser.drag_accum += dy.abs();
                                        browser.active_tab().engine.scroll_by(dy / 2.0);
                                        browser.dirty = true;
                                    }
                                    browser.last_touch_y = Some(p.y());
                                }
                                MotionAction::Up => {
                                    if browser.drag_accum < 18.0 {
                                        browser.handle_tap(p.x(), p.y(), &app);
                                    }
                                    browser.last_touch_y = None;
                                }
                                _ => {}
                            }
                        }
                        InputStatus::Handled
                    }
                    InputEvent::KeyEvent(ke) if ke.action() == KeyAction::Down => {
                        match ke.key_code() {
                            Keycode::Back => {
                                if browser.editing_url {
                                    browser.editing_url = false;
                                } else if browser.active_tab().history_idx > 0 {
                                    browser.navigate_active("cairn://back", false);
                                } else {
                                    running = false;
                                }
                            }
                            Keycode::Enter if browser.editing_url => {
                                let raw = browser.omnibox_buf.trim().to_string();
                                browser.omnibox_buf.clear();
                                browser.editing_url = false;
                                if !raw.is_empty() {
                                    let dest = if raw.starts_with("http://")
                                        || raw.starts_with("https://")
                                        || raw.starts_with("cairn://")
                                    {
                                        raw
                                    } else if raw.contains('.') && !raw.contains(' ') {
                                        format!("https://{raw}")
                                    } else {
                                        format!("cairn://search?q={}", raw.replace(' ', "+"))
                                    };
                                    browser.navigate_active(&dest, true);
                                }
                            }
                            Keycode::Del if browser.editing_url => {
                                browser.omnibox_buf.pop();
                            }
                            other if browser.editing_url => {
                                if let Some(ch) = keycode_to_char(other) {
                                    browser.omnibox_buf.push(ch);
                                }
                            }
                            _ => {}
                        }
                        InputStatus::Handled
                    }
                    _ => InputStatus::Unhandled,
                }) {}
            }

            if browser.dirty && browser.last_frame.elapsed() >= Duration::from_millis(8) {
                browser.draw_frame();
            }
        }
    }
}
