//! Optional pure-Rust desktop GUI window powered by `winit` 0.30 + `softbuffer` 0.4.
//!
//! Zero GTK, zero WebView, zero Wry, zero C/C++ browser engines.
//! Enable with `--features desktop-gui` and launch via `cairn-browser --gui [url]`.

#![forbid(unsafe_code)]

use std::num::NonZeroU32;
use std::rc::Rc;

use cairn_engine::CairnPageEngine;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::adblock::{AdBlockEngine, ResourceType};
use crate::games::GameLibrary;

struct DesktopApp {
    start_url: String,
    engine: CairnPageEngine,
    adblock: AdBlockEngine,
    games: GameLibrary,
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    width: u32,
    height: u32,
    dark_mode: bool,
    cursor_x: f64,
    cursor_y: f64,
}

impl DesktopApp {
    fn new(start_url: String) -> Self {
        let mut adblock = AdBlockEngine::new();
        let games = GameLibrary::with_defaults();
        let mut engine = CairnPageEngine::new(false, true, false);
        if start_url.starts_with("cairn://games") {
            let html = desktop_games_html(&games, true);
            let _ = engine.load_html(&start_url, &html, 1024, 720, 1.0, true, false, |_, _| true);
        } else if start_url.starts_with("http://") || start_url.starts_with("https://") {
            let _ = engine.load_url(&start_url, 1024, 720, 1.0, true, |u, host| {
                let rt = ResourceType::infer(u, "", "", "", u == start_url);
                !adblock.check_request(u, Some(host), rt, 0, false).blocked
            });
        } else {
            let html = desktop_home_html(&games, true);
            let _ = engine.load_html(
                "cairn://home",
                &html,
                1024,
                720,
                1.0,
                true,
                false,
                |_, _| true,
            );
        }
        Self {
            start_url,
            engine,
            adblock,
            games,
            window: None,
            surface: None,
            width: 1024,
            height: 720,
            dark_mode: true,
            cursor_x: 0.0,
            cursor_y: 0.0,
        }
    }

    fn navigate(&mut self, url: &str) {
        self.start_url = url.to_string();
        if url == "cairn://home" {
            let html = desktop_home_html(&self.games, self.dark_mode);
            let _ = self.engine.load_html(
                url,
                &html,
                self.width,
                self.height,
                1.0,
                self.dark_mode,
                false,
                |_, _| true,
            );
        } else if url == "cairn://games" {
            let html = desktop_games_html(&self.games, self.dark_mode);
            let _ = self.engine.load_html(
                url,
                &html,
                self.width,
                self.height,
                1.0,
                self.dark_mode,
                false,
                |_, _| true,
            );
        } else if url == "cairn://toggle-theme" {
            self.dark_mode = !self.dark_mode;
            let cur = self.engine.url.clone();
            self.navigate(&cur);
            return;
        } else if url.starts_with("http://") || url.starts_with("https://") {
            let ab = &mut self.adblock;
            let _ = self.engine.load_url(
                url,
                self.width,
                self.height,
                1.0,
                self.dark_mode,
                |u, host| {
                    let rt = ResourceType::infer(u, "", "", "", u == url);
                    !ab.check_request(u, Some(host), rt, 0, false).blocked
                },
            );
        }
        self.redraw();
    }

    fn redraw(&mut self) {
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        let (Some(nw), Some(nh)) = (NonZeroU32::new(self.width), NonZeroU32::new(self.height))
        else {
            return;
        };
        if surface.resize(nw, nh).is_err() {
            return;
        }
        let rgba = self
            .engine
            .render_frame_slice(self.width, self.height, 1.0, self.dark_mode);
        let Ok(mut buffer) = surface.buffer_mut() else {
            return;
        };
        for (dst, px) in buffer.iter_mut().zip(rgba.as_chunks::<4>().0.iter()) {
            *dst = ((px[0] as u32) << 16) | ((px[1] as u32) << 8) | (px[2] as u32);
        }
        let _ = buffer.present();
    }
}

impl ApplicationHandler for DesktopApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Cairn Browser — Pure-Rust Engine")
            .with_inner_size(LogicalSize::new(1024.0, 720.0));
        if let Ok(win) = event_loop.create_window(attrs) {
            let rc = Rc::new(win);
            let ctx = Context::new(Rc::clone(&rc)).ok();
            let surf = ctx.and_then(|c| Surface::new(&c, Rc::clone(&rc)).ok());
            self.window = Some(rc);
            self.surface = surf;
            self.redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(sz) => {
                self.width = sz.width.max(100);
                self.height = sz.height.max(100);
                self.redraw();
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_x = position.x;
                self.cursor_y = position.y;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * 32.0,
                    MouseScrollDelta::PixelDelta(p) => -p.y as f32,
                };
                self.engine.scroll_by(dy);
                self.redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } => {
                if let Some(href) = self.engine.tap(self.cursor_x as f32, self.cursor_y as f32) {
                    self.navigate(&href);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                match &event.logical_key {
                    Key::Named(NamedKey::Home) if down => self.navigate("cairn://home"),
                    Key::Named(NamedKey::Escape) if down => self.navigate("cairn://home"),
                    Key::Character(s) => {
                        self.engine.send_key(s.as_str(), s.as_str(), down);
                        self.redraw();
                    }
                    Key::Named(NamedKey::ArrowUp) => {
                        self.engine.send_key("ArrowUp", "ArrowUp", down);
                        self.redraw();
                    }
                    Key::Named(NamedKey::ArrowDown) => {
                        self.engine.send_key("ArrowDown", "ArrowDown", down);
                        self.redraw();
                    }
                    Key::Named(NamedKey::ArrowLeft) => {
                        self.engine.send_key("ArrowLeft", "ArrowLeft", down);
                        self.redraw();
                    }
                    Key::Named(NamedKey::ArrowRight) => {
                        self.engine.send_key("ArrowRight", "ArrowRight", down);
                        self.redraw();
                    }
                    Key::Named(NamedKey::Space) => {
                        self.engine.send_key(" ", "Space", down);
                        self.redraw();
                    }
                    Key::Named(NamedKey::Enter) => {
                        self.engine.send_key("Enter", "Enter", down);
                        self.redraw();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn desktop_home_html(games: &GameLibrary, dark: bool) -> String {
    let (bg, card, fg, accent) = if dark {
        ("#000000", "#111318", "#f5f6f8", "#34d399")
    } else {
        ("#ffffff", "#f1f3f5", "#111318", "#059669")
    };
    let mut favs = String::new();
    for g in games.games.iter().take(4) {
        favs.push_str(&format!(
            r#"<a href="{}" style="padding:14px;background:{card};border-radius:10px;color:{fg};">[{}] {}</a>"#,
            esc_html(&g.url),
            esc_html(&g.monogram),
            esc_html(&g.title)
        ));
    }
    format!(
        r#"<!doctype html><html><head><title>Cairn Browser</title></head>
        <body style="margin:0;background:{bg};color:{fg};padding:28px;">
        <div style="display:flex;flex-direction:row;gap:12px;margin-bottom:20px;">
            <a href="cairn://home" style="padding:10px 14px;background:{accent};color:#000000;border-radius:8px;">Home</a>
            <a href="cairn://games" style="padding:10px 14px;background:{card};color:{fg};border-radius:8px;">Gaming Hub ({})</a>
            <a href="cairn://toggle-theme" style="padding:10px 14px;background:{card};color:{fg};border-radius:8px;">Theme</a>
        </div>
        <h1 style="color:{accent};">Cairn Browser (Desktop)</h1>
        <p>Pure-Rust CairnEngine with winit + softbuffer (zero WebView/GTK/Wry/JNI).</p>
        <div style="display:grid;grid-template-columns:repeat(2, 1fr);gap:12px;">{favs}</div>
        </body></html>"#,
        games.games.len()
    )
}

fn desktop_games_html(games: &GameLibrary, dark: bool) -> String {
    let (bg, card, fg, accent) = if dark {
        ("#000000", "#111318", "#f5f6f8", "#34d399")
    } else {
        ("#ffffff", "#f1f3f5", "#111318", "#059669")
    };
    let mut tiles = String::new();
    for g in &games.games {
        let compat = if g.desktop_first {
            "Desktop-first • mobile unverified"
        } else {
            "mobile unverified"
        };
        tiles.push_str(&format!(
            r#"<a href="{}" style="padding:16px;background:{card};border-radius:10px;color:{fg};display:flex;flex-direction:column;gap:4px;">
                <div style="color:{accent};font-weight:bold;">[{}] {}</div>
                <div style="font-size:12px;color:#94a3b8;">{} • {compat}</div>
            </a>"#,
            esc_html(&g.url),
            esc_html(&g.monogram),
            esc_html(&g.title),
            esc_html(&g.category)
        ));
    }
    format!(
        r#"<!doctype html><html><head><title>Cairn Gaming Hub</title></head>
        <body style="margin:0;background:{bg};color:{fg};padding:24px;">
        <div style="display:flex;flex-direction:row;gap:12px;margin-bottom:16px;">
            <a href="cairn://home" style="padding:10px 14px;background:{card};color:{fg};border-radius:8px;">&lt; Home</a>
            <a href="cairn://toggle-theme" style="padding:10px 14px;background:{card};color:{fg};border-radius:8px;">Theme</a>
        </div>
        <h1 style="color:{accent};">Web Gaming Hub ({})</h1>
        <div style="display:grid;grid-template-columns:repeat(3, 1fr);gap:12px;">{tiles}</div>
        </body></html>"#,
        games.games.len()
    )
}

pub fn launch_desktop_gui(start_url: &str) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("failed to create event loop: {e}"))?;
    let mut app = DesktopApp::new(start_url.to_string());
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("desktop event loop error: {e}"))
}
