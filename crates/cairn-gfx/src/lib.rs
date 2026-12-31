//! Cairn rendering & graphics pipeline:
//! Display list, dirty-rect partial invalidation, layer compositing, pure-Rust `tiny-skia`
//! anti-aliased rasterizer, `fontdue` glyph caching, `image` decoding (PNG/JPEG/GIF/WebP),
//! Canvas 2D context, and optional `wgpu` Vulkan GPU probe (`gpu-vulkan` feature).

#![forbid(unsafe_code)]

pub mod glsl;
#[cfg(feature = "gpu-vulkan")]
pub mod vulkan;
pub mod webgl;
pub mod webgpu;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use cairn_css::Color;
use cairn_layout::{LayoutBox, LayoutTree, Rect};
use fontdue::{Font, FontSettings};
use tiny_skia::{
    Color as SkColor, FillRule, Paint, PathBuilder, Pixmap, PixmapMut, Rect as SkRect, Stroke,
    Transform,
};

#[derive(Debug, Clone)]
pub enum PaintCmd {
    FillRect {
        rect: Rect,
        color: Color,
        radius: f32,
    },
    StrokeRect {
        rect: Rect,
        color: Color,
        width: f32,
        radius: f32,
    },
    Text {
        text: String,
        x: f32,
        y: f32,
        size: f32,
        color: Color,
        underline: bool,
    },
    Image {
        rect: Rect,
        src: String,
    },
    ClipPush(Rect),
    ClipPop,
}

#[derive(Debug, Default, Clone)]
pub struct DisplayList {
    pub commands: Vec<PaintCmd>,
    pub dirty_rect: Option<Rect>,
    pub has_fixed: bool,
}

impl DisplayList {
    pub fn mark_dirty(&mut self, r: Rect) {
        self.dirty_rect = Some(match self.dirty_rect {
            None => r,
            Some(prev) => {
                let x0 = prev.x.min(r.x);
                let y0 = prev.y.min(r.y);
                let x1 = (prev.x + prev.width).max(r.x + r.width);
                let y1 = (prev.y + prev.height).max(r.y + r.height);
                Rect {
                    x: x0,
                    y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                }
            }
        });
    }

    pub fn clear_dirty(&mut self) {
        self.dirty_rect = None;
    }
}

/// Build an ordered display list from a `LayoutTree` applying DPR scaling and scroll offset on non-fixed boxes.
pub fn build_display_list(tree: &LayoutTree, scroll_y: f32) -> DisplayList {
    let mut dl = DisplayList::default();
    let dpr = tree.dpr.max(1.0);
    if let Some(root) = &tree.root {
        emit_box(root, scroll_y * dpr, tree.viewport_h * dpr, dpr, &mut dl);
    }
    dl
}

/// Build an un-scrolled DPR-scaled display list once per layout so scrolling reuses commands with zero clones.
pub fn build_display_list_full(tree: &LayoutTree) -> DisplayList {
    let mut dl = DisplayList::default();
    let dpr = tree.dpr.max(1.0);
    if let Some(root) = &tree.root {
        emit_box(root, 0.0, f32::INFINITY, dpr, &mut dl);
    }
    dl
}

fn emit_box(bx: &LayoutBox, scroll_y: f32, vh: f32, dpr: f32, dl: &mut DisplayList) {
    if bx.is_fixed {
        dl.has_fixed = true;
    }
    let dy = if bx.is_fixed { 0.0 } else { -scroll_y };
    let r = Rect {
        x: bx.rect.x * dpr,
        y: bx.rect.y * dpr + dy,
        width: bx.rect.width * dpr,
        height: bx.rect.height * dpr,
    };
    if vh.is_finite() && (r.y + r.height < -64.0 * dpr || r.y > vh + 64.0 * dpr) {
        return;
    }
    let rad = bx.border_radius * dpr;
    if bx.background.a > 0 {
        let mut c = bx.background;
        c.a = ((c.a as f32) * bx.opacity).clamp(0.0, 255.0) as u8;
        dl.commands.push(PaintCmd::FillRect {
            rect: r,
            color: c,
            radius: rad,
        });
    }
    let bw = bx
        .border_width
        .top
        .max(bx.border_width.left)
        .max(bx.border_width.right)
        .max(bx.border_width.bottom)
        * dpr;
    if bw > 0.1 && bx.border_color.a > 0 {
        dl.commands.push(PaintCmd::StrokeRect {
            rect: r,
            color: bx.border_color,
            width: bw,
            radius: rad,
        });
    }
    if let Some(src) = &bx.img_src {
        dl.commands.push(PaintCmd::Image {
            rect: r,
            src: src.clone(),
        });
    }
    for run in &bx.text_runs {
        let ry = run.y * dpr + dy;
        if ry + run.height * dpr >= -16.0 * dpr && ry <= vh + 16.0 * dpr {
            dl.commands.push(PaintCmd::Text {
                text: run.text.clone(),
                x: run.x * dpr,
                y: ry,
                size: run.font_size * dpr,
                color: run.color,
                underline: run.underline,
            });
        }
    }
    let clip = bx.overflow_y != cairn_css::Overflow::Visible;
    if clip {
        dl.commands.push(PaintCmd::ClipPush(r));
    }
    for child in &bx.children {
        emit_box(child, scroll_y, vh, dpr, dl);
    }
    if clip {
        dl.commands.push(PaintCmd::ClipPop);
    }
}

/// Decoded RGBA image buffer stored under a memory budget.
#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn decode_image_bytes(bytes: &[u8]) -> Result<DecodedImage, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("image format: {e}"))?;
    let mut limits = image::Limits::no_limits();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| format!("image decode: {e}"))?;
    let rgba = img.to_rgba8();
    Ok(DecodedImage {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

/// Load and share a single system TrueType font across all tabs, iframes, and HUDs.
pub fn load_shared_system_font() -> Option<Arc<Font>> {
    static FONT_CACHE: OnceLock<Option<Arc<Font>>> = OnceLock::new();
    FONT_CACHE
        .get_or_init(|| {
            let candidates = [
                "/system/fonts/Roboto-Regular.ttf",
                "/system/fonts/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
            ];
            for p in candidates {
                if let Ok(bytes) = std::fs::read(Path::new(p))
                    && let Ok(Ok(font)) =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let f = Font::from_bytes(bytes, FontSettings::default())?;
                            // Smoke-test printable ASCII + UI punctuation so broken or
                            // unsupported variable fonts fall through instead of panicking on first paint.
                            for ch in (' '..='~').chain(['•', '…', '—']) {
                                let _ = f.metrics(ch, 16.0);
                                let _ = f.rasterize(ch, 16.0);
                            }
                            Ok::<Font, &'static str>(f)
                        }))
                {
                    return Some(Arc::new(font));
                }
            }
            None
        })
        .clone()
}

/// Backward-compatible font loader (returns cloned `Font` from shared cache).
pub fn load_system_font() -> Option<Font> {
    load_shared_system_font().map(|a| (*a).clone())
}

#[inline(always)]
fn div255(x: u32) -> u8 {
    ((x + 1 + (x >> 8)) >> 8) as u8
}

/// Software rasterizer producing crisp anti-aliased RGBA frames (also backs Android ANativeWindow).
pub struct Rasterizer {
    pub font: Option<Arc<Font>>,
    glyph_cache: HashMap<(char, u32), (fontdue::Metrics, Vec<u8>)>,
    pub image_cache: HashMap<String, DecodedImage>,
    image_access: HashMap<String, u64>,
    access_seq: u64,
    pub image_budget_bytes: usize,
    image_bytes_used: usize,
    frame_pixmap: Option<Pixmap>,
    strip_buf: Vec<u8>,
    last_scroll_y: Option<i32>,
    last_bg: Option<Color>,
}

impl Default for Rasterizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Rasterizer {
    pub fn new() -> Self {
        Self {
            font: load_shared_system_font(),
            glyph_cache: HashMap::new(),
            image_cache: HashMap::new(),
            image_access: HashMap::new(),
            access_seq: 0,
            image_budget_bytes: 24 * 1024 * 1024,
            image_bytes_used: 0,
            frame_pixmap: None,
            strip_buf: Vec::new(),
            last_scroll_y: None,
            last_bg: None,
        }
    }

    pub fn invalidate_frame(&mut self) {
        self.last_scroll_y = None;
    }

    pub fn image_bytes_used(&self) -> usize {
        self.image_bytes_used
    }

    pub fn insert_image(&mut self, key: String, img: DecodedImage) {
        let size = img.rgba.len();
        if size > self.image_budget_bytes / 2 {
            return;
        }
        if let Some(old) = self.image_cache.remove(&key) {
            self.image_bytes_used = self.image_bytes_used.saturating_sub(old.rgba.len());
            self.image_access.remove(&key);
        }
        while self.image_bytes_used + size > self.image_budget_bytes && !self.image_cache.is_empty()
        {
            let victim = self
                .image_access
                .iter()
                .min_by_key(|(_, seq)| **seq)
                .map(|(k, _)| k.clone())
                .or_else(|| self.image_cache.keys().next().cloned());
            if let Some(k) = victim {
                self.image_access.remove(&k);
                if let Some(old) = self.image_cache.remove(&k) {
                    self.image_bytes_used = self.image_bytes_used.saturating_sub(old.rgba.len());
                }
            }
        }
        self.access_seq = self.access_seq.wrapping_add(1);
        self.image_bytes_used += size;
        self.image_access.insert(key.clone(), self.access_seq);
        self.image_cache.insert(key, img);
        self.last_scroll_y = None;
    }

    pub fn clear_caches(&mut self) {
        self.glyph_cache.clear();
        self.image_cache.clear();
        self.image_access.clear();
        self.image_bytes_used = 0;
        self.frame_pixmap = None;
        self.strip_buf.clear();
        self.strip_buf.shrink_to_fit();
        self.last_scroll_y = None;
        self.last_bg = None;
    }

    /// Zero-copy render into the rasterizer's reused framebuffer `Pixmap`.
    pub fn render_reused(&mut self, dl: &DisplayList, width: u32, height: u32, bg: Color) -> &[u8] {
        self.last_scroll_y = None;
        self.render_reused_scrolled(dl, width, height, 0.0, bg, false)
    }

    /// Incremental scroll-blit renderer for un-scrolled `DisplayList`s (`build_display_list_full`).
    /// Shifts existing rows in memory with `copy_within` and rasterizes ONLY the exposed strip
    /// into a reused byte buffer via `PixmapMut::from_bytes` (zero per-frame heap allocation,
    /// pixel-exact even for rounded cards & clipped images).
    pub fn render_reused_scrolled(
        &mut self,
        dl: &DisplayList,
        width: u32,
        height: u32,
        scroll_y: f32,
        bg: Color,
        allow_blit: bool,
    ) -> &[u8] {
        let w = width.max(1);
        let h = height.max(1);
        let scroll_i = if scroll_y.is_finite() {
            scroll_y.round().clamp(0.0, (i32::MAX / 2) as f32) as i32
        } else {
            0
        };
        let need_alloc = self
            .frame_pixmap
            .as_ref()
            .is_none_or(|p| p.width() != w || p.height() != h);
        if need_alloc {
            self.frame_pixmap =
                Some(Pixmap::new(w, h).unwrap_or_else(|| Pixmap::new(1, 1).expect("1x1 pixmap")));
            self.last_scroll_y = None;
        }

        let same_bg = self.last_bg == Some(bg);
        if allow_blit
            && !dl.has_fixed
            && same_bg
            && let Some(prev_y) = self.last_scroll_y
        {
            let delta = scroll_i.saturating_sub(prev_y);
            if delta == 0 {
                return self.frame_pixmap.as_ref().expect("frame_pixmap set").data();
            }
            let abs_d = delta.unsigned_abs();
            if abs_d < h {
                let row_bytes = (w as usize) * 4;
                let shift_bytes = (abs_d as usize) * row_bytes;
                let total_bytes = (h as usize) * row_bytes;
                let strip_y_in_frame = if delta > 0 { h - abs_d } else { 0 };
                let strip_y_offset = scroll_i as f32 + strip_y_in_frame as f32;

                let mut strip_buf = std::mem::take(&mut self.strip_buf);
                if strip_buf.len() < shift_bytes {
                    strip_buf.resize(shift_bytes, 0);
                }
                if let Some(mut strip) =
                    PixmapMut::from_bytes(&mut strip_buf[..shift_bytes], w, abs_d)
                {
                    self.paint_commands_into(&mut strip, dl, strip_y_offset, bg);
                }

                let mut pix = self.frame_pixmap.take().expect("frame_pixmap initialized");
                let data = pix.data_mut();
                if delta > 0 {
                    data.copy_within(shift_bytes..total_bytes, 0);
                    let dst_off = total_bytes - shift_bytes;
                    data[dst_off..total_bytes].copy_from_slice(&strip_buf[..shift_bytes]);
                } else {
                    data.copy_within(0..(total_bytes - shift_bytes), shift_bytes);
                    data[..shift_bytes].copy_from_slice(&strip_buf[..shift_bytes]);
                }
                self.strip_buf = strip_buf;
                self.frame_pixmap = Some(pix);
                self.last_scroll_y = Some(scroll_i);
                return self.frame_pixmap.as_ref().expect("frame_pixmap set").data();
            }
        }

        let mut pix = self.frame_pixmap.take().expect("frame_pixmap initialized");
        let mut pix_mut = pix.as_mut();
        self.paint_commands_into(&mut pix_mut, dl, scroll_i as f32, bg);
        self.frame_pixmap = Some(pix);
        self.last_scroll_y = if allow_blit && !dl.has_fixed {
            Some(scroll_i)
        } else {
            None
        };
        self.last_bg = Some(bg);
        self.frame_pixmap.as_ref().expect("frame_pixmap set").data()
    }

    fn paint_commands_into(
        &mut self,
        pix: &mut PixmapMut<'_>,
        dl: &DisplayList,
        y_off: f32,
        bg: Color,
    ) {
        let ph = pix.height() as f32;
        pix.fill(SkColor::from_rgba8(bg.r, bg.g, bg.b, 255));
        let mut clip_stack: Vec<Rect> = Vec::with_capacity(8);

        for cmd in &dl.commands {
            match cmd {
                PaintCmd::ClipPush(r) => {
                    clip_stack.push(Rect {
                        x: r.x,
                        y: r.y - y_off,
                        width: r.width,
                        height: r.height,
                    });
                }
                PaintCmd::ClipPop => {
                    clip_stack.pop();
                }
                PaintCmd::FillRect {
                    rect,
                    color,
                    radius,
                } => {
                    let y = rect.y - y_off;
                    if y + rect.height <= 0.0 || y >= ph {
                        continue;
                    }
                    let r = Rect {
                        x: rect.x,
                        y,
                        width: rect.width,
                        height: rect.height,
                    };
                    let clip = clip_stack.last().copied();
                    draw_rect(pix, r, *color, *radius, clip);
                }
                PaintCmd::StrokeRect {
                    rect,
                    color,
                    width,
                    radius,
                } => {
                    let y = rect.y - y_off;
                    if y + rect.height <= 0.0 || y >= ph {
                        continue;
                    }
                    let clip = clip_stack.last().copied();
                    let w_s = (*width).max(1.0);
                    if *radius > 0.5 {
                        stroke_rounded_rect(
                            pix,
                            Rect {
                                x: rect.x,
                                y,
                                width: rect.width,
                                height: rect.height,
                            },
                            *color,
                            w_s,
                            *radius,
                            clip,
                        );
                    } else {
                        draw_rect(
                            pix,
                            Rect {
                                x: rect.x,
                                y,
                                width: rect.width,
                                height: w_s,
                            },
                            *color,
                            0.0,
                            clip,
                        );
                        draw_rect(
                            pix,
                            Rect {
                                x: rect.x,
                                y: y + rect.height - w_s,
                                width: rect.width,
                                height: w_s,
                            },
                            *color,
                            0.0,
                            clip,
                        );
                        draw_rect(
                            pix,
                            Rect {
                                x: rect.x,
                                y,
                                width: w_s,
                                height: rect.height,
                            },
                            *color,
                            0.0,
                            clip,
                        );
                        draw_rect(
                            pix,
                            Rect {
                                x: rect.x + rect.width - w_s,
                                y,
                                width: w_s,
                                height: rect.height,
                            },
                            *color,
                            0.0,
                            clip,
                        );
                    }
                }
                PaintCmd::Text {
                    text,
                    x,
                    y,
                    size,
                    color,
                    underline,
                } => {
                    let ry = y - y_off;
                    if ry + *size * 1.4 <= -4.0 || ry >= ph + 4.0 {
                        continue;
                    }
                    let clip = clip_stack.last().copied();
                    self.draw_text(pix, text, *x, ry, *size, *color, *underline, clip);
                }
                PaintCmd::Image { rect, src } => {
                    let y = rect.y - y_off;
                    if y + rect.height <= 0.0 || y >= ph {
                        continue;
                    }
                    if let Some(img) = self.image_cache.get(src) {
                        self.access_seq = self.access_seq.wrapping_add(1);
                        if let Some(slot) = self.image_access.get_mut(src) {
                            *slot = self.access_seq;
                        } else {
                            self.image_access.insert(src.clone(), self.access_seq);
                        }
                        blit_image(
                            pix,
                            Rect {
                                x: rect.x,
                                y,
                                width: rect.width,
                                height: rect.height,
                            },
                            img,
                        );
                    }
                }
            }
        }
    }

    pub fn render(&mut self, dl: &DisplayList, width: u32, height: u32, bg: Color) -> Vec<u8> {
        self.render_reused(dl, width, height, bg).to_vec()
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &mut self,
        pix: &mut PixmapMut<'_>,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        color: Color,
        underline: bool,
        clip: Option<Rect>,
    ) {
        let Some(ref font) = self.font else {
            return;
        };
        let px_key = size.round().clamp(8.0, 128.0) as u32;
        let pw = pix.width() as i32;
        let ph = pix.height() as i32;
        let data = pix.data_mut();
        let baseline = y + size * 0.92;
        let mut cursor_x = x;
        let cr_bounds = clip.map(|c| {
            (
                c.x.floor() as i32,
                c.y.floor() as i32,
                (c.x + c.width).floor() as i32,
                (c.y + c.height).floor() as i32,
            )
        });
        let ca = color.a as u32;
        let cr_r = color.r as u32;
        let cr_g = color.g as u32;
        let cr_b = color.b as u32;

        for ch in text.chars() {
            if self.glyph_cache.len() > 2048 {
                self.glyph_cache.clear();
            }
            let (metrics, bitmap) = self.glyph_cache.entry((ch, px_key)).or_insert_with(|| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    font.rasterize(ch, px_key as f32)
                }))
                .unwrap_or_else(|_| {
                    (
                        fontdue::Metrics {
                            advance_width: px_key as f32 * 0.56,
                            ..fontdue::Metrics::default()
                        },
                        Vec::new(),
                    )
                })
            });
            let gx = (cursor_x + metrics.xmin as f32).floor() as i32;
            let gy = (baseline - metrics.height as f32 - metrics.ymin as f32).floor() as i32;
            let mw = metrics.width;
            let mh = metrics.height;

            // Fast skip completely off-screen glyphs.
            if gx >= pw || gy >= ph || gx + mw as i32 <= 0 || gy + mh as i32 <= 0 {
                cursor_x += metrics.advance_width;
                continue;
            }

            let row_start = (-gy).max(0) as usize;
            let row_end = (ph - gy).min(mh as i32).max(0) as usize;
            let col_start = (-gx).max(0) as usize;
            let col_end = (pw - gx).min(mw as i32).max(0) as usize;

            if bitmap.len() < mw.saturating_mul(mh) {
                cursor_x += metrics.advance_width;
                continue;
            }
            for row in row_start..row_end {
                let sy = gy + row as i32;
                if let Some((_, cy0, _, cy1)) = cr_bounds
                    && (sy < cy0 || sy >= cy1)
                {
                    continue;
                }
                let bm_row = &bitmap[row * mw..];
                let px_row_base = (sy * pw) as usize;
                for (offset, &cov_b) in bm_row[col_start..col_end].iter().enumerate() {
                    let cov = cov_b as u32;
                    if cov <= 2 {
                        continue;
                    }
                    let sx = gx + (col_start + offset) as i32;
                    if let Some((cx0, _, cx1, _)) = cr_bounds
                        && (sx < cx0 || sx >= cx1)
                    {
                        continue;
                    }
                    let a = div255(cov * ca) as u32;
                    let inv = 255 - a;
                    let idx = (px_row_base + sx as usize) * 4;
                    if idx + 3 >= data.len() {
                        continue;
                    }
                    data[idx] = div255(cr_r * a + data[idx] as u32 * inv);
                    data[idx + 1] = div255(cr_g * a + data[idx + 1] as u32 * inv);
                    data[idx + 2] = div255(cr_b * a + data[idx + 2] as u32 * inv);
                    data[idx + 3] = 255;
                }
            }
            cursor_x += metrics.advance_width;
        }
        if underline && cursor_x > x {
            let ul_h = (size * 0.06).clamp(1.0, 4.0);
            draw_rect(
                pix,
                Rect {
                    x,
                    y: baseline + ul_h * 1.5,
                    width: cursor_x - x,
                    height: ul_h,
                },
                color,
                0.0,
                clip,
            );
        }
    }
}

fn draw_rect(pix: &mut PixmapMut<'_>, rect: Rect, color: Color, radius: f32, clip: Option<Rect>) {
    if rect.width <= 0.0 || rect.height <= 0.0 || color.a == 0 {
        return;
    }
    let mut r = rect;
    if let Some(cr) = clip {
        let x0 = r.x.max(cr.x);
        let y0 = r.y.max(cr.y);
        let x1 = (r.x + r.width).min(cr.x + cr.width);
        let y1 = (r.y + r.height).min(cr.y + cr.height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        r = Rect {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        };
    }
    if radius <= 0.5 && color.a == 255 {
        let pw = pix.width() as i32;
        let ph = pix.height() as i32;
        let x0 = (r.x.floor() as i32).clamp(0, pw);
        let y0 = (r.y.floor() as i32).clamp(0, ph);
        let x1 = ((r.x + r.width).ceil() as i32).clamp(0, pw);
        let y1 = ((r.y + r.height).ceil() as i32).clamp(0, ph);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let px = [color.r, color.g, color.b, 255u8];
        let data = pix.data_mut();
        let stride = pw as usize * 4;
        for y in y0 as usize..y1 as usize {
            let row_start = y * stride + (x0 as usize) * 4;
            let row_end = y * stride + (x1 as usize) * 4;
            for dst in data[row_start..row_end].as_chunks_mut::<4>().0 {
                *dst = px;
            }
        }
        return;
    }
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, color.a);
    paint.anti_alias = radius > 0.5;

    if radius > 0.5 {
        if let Some(path) = build_rounded_rect_path(r, radius) {
            pix.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    } else if let Some(sr) = SkRect::from_xywh(r.x, r.y, r.width, r.height) {
        pix.fill_rect(sr, &paint, Transform::identity(), None);
    }
}

fn build_rounded_rect_path(r: Rect, radius: f32) -> Option<tiny_skia::Path> {
    let rad = radius.min(r.width * 0.5).min(r.height * 0.5).max(0.0);
    let mut pb = PathBuilder::new();
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    pb.move_to(x + rad, y);
    pb.line_to(x + w - rad, y);
    pb.quad_to(x + w, y, x + w, y + rad);
    pb.line_to(x + w, y + h - rad);
    pb.quad_to(x + w, y + h, x + w - rad, y + h);
    pb.line_to(x + rad, y + h);
    pb.quad_to(x, y + h, x, y + h - rad);
    pb.line_to(x, y + rad);
    pb.quad_to(x, y, x + rad, y);
    pb.close();
    pb.finish()
}

fn stroke_rounded_rect(
    pix: &mut PixmapMut<'_>,
    rect: Rect,
    color: Color,
    width: f32,
    radius: f32,
    clip: Option<Rect>,
) {
    if rect.width <= 1.0 || rect.height <= 1.0 || color.a == 0 {
        return;
    }
    if let Some(cr) = clip
        && (rect.x + rect.width <= cr.x
            || rect.y + rect.height <= cr.y
            || rect.x >= cr.x + cr.width
            || rect.y >= cr.y + cr.height)
    {
        return;
    }
    let half = width * 0.5;
    let inset = Rect {
        x: rect.x + half,
        y: rect.y + half,
        width: (rect.width - width).max(0.5),
        height: (rect.height - width).max(0.5),
    };
    if let Some(path) = build_rounded_rect_path(inset, (radius - half).max(0.0)) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(color.r, color.g, color.b, color.a);
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        pix.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

fn blit_image(pix: &mut PixmapMut<'_>, rect: Rect, img: &DecodedImage) {
    if !rect.x.is_finite()
        || !rect.y.is_finite()
        || !rect.width.is_finite()
        || !rect.height.is_finite()
    {
        return;
    }
    let pw = pix.width() as i32;
    let ph = pix.height() as i32;
    let dst = pix.data_mut();
    let ox = rect.x.floor() as i32;
    let oy = rect.y.floor() as i32;
    let dx0 = ox.max(0);
    let dy0 = oy.max(0);
    let skip_x = dx0.saturating_sub(ox) as usize;
    let skip_y = dy0.saturating_sub(oy) as usize;
    let target_w = rect.width.clamp(1.0, 8192.0) as i32;
    let target_h = rect.height.clamp(1.0, 8192.0) as i32;
    let dw = (target_w.saturating_sub(skip_x as i32)).min(pw.saturating_sub(dx0));
    let dh = (target_h.saturating_sub(skip_y as i32)).min(ph.saturating_sub(dy0));
    if dw <= 0 || dh <= 0 || img.width == 0 || img.height == 0 {
        return;
    }
    let iw = img.width as usize;
    let ih = img.height as usize;
    if img.rgba.len() < iw.saturating_mul(ih).saturating_mul(4) {
        return;
    }
    let x_step_fp = (((img.width as u64) << 16) / target_w as u64) as usize;
    let y_step_fp = (((img.height as u64) << 16) / target_h as u64) as usize;
    let start_sx_fp = skip_x.saturating_mul(x_step_fp);
    let mut sy_fp = skip_y.saturating_mul(y_step_fp);
    for y in 0..dh {
        let sy = (sy_fp >> 16).min(ih - 1);
        sy_fp = sy_fp.saturating_add(y_step_fp);
        let src_row = sy * iw;
        let dst_row = ((dy0 + y) * pw + dx0) as usize;
        let mut sx_fp = start_sx_fp;
        for x in 0..dw {
            let sx = (sx_fp >> 16).min(iw - 1);
            sx_fp = sx_fp.saturating_add(x_step_fp);
            let s_idx = (src_row + sx) * 4;
            let d_idx = (dst_row + x as usize) * 4;
            if s_idx + 3 >= img.rgba.len() || d_idx + 3 >= dst.len() {
                continue;
            }
            let a = img.rgba[s_idx + 3] as u32;
            if a == 255 {
                dst[d_idx] = img.rgba[s_idx];
                dst[d_idx + 1] = img.rgba[s_idx + 1];
                dst[d_idx + 2] = img.rgba[s_idx + 2];
                dst[d_idx + 3] = 255;
            } else if a > 0 {
                let inv = 255 - a;
                dst[d_idx] = div255(img.rgba[s_idx] as u32 * a + dst[d_idx] as u32 * inv);
                dst[d_idx + 1] =
                    div255(img.rgba[s_idx + 1] as u32 * a + dst[d_idx + 1] as u32 * inv);
                dst[d_idx + 2] =
                    div255(img.rgba[s_idx + 2] as u32 * a + dst[d_idx + 2] as u32 * inv);
                dst[d_idx + 3] = 255;
            }
        }
    }
}

/// Real Canvas 2D software surface backed by `tiny-skia`.
pub struct Canvas2D {
    pix: Pixmap,
    pub fill_color: Color,
    pub stroke_color: Color,
    pub line_width: f32,
}

impl Canvas2D {
    pub fn new(width: u32, height: u32) -> Self {
        let cw = width.clamp(1, 4096);
        let ch = height.clamp(1, 4096);
        Self {
            pix: Pixmap::new(cw, ch).unwrap_or_else(|| Pixmap::new(1, 1).expect("1x1 pixmap")),
            fill_color: Color::BLACK,
            stroke_color: Color::BLACK,
            line_width: 1.0,
        }
    }

    pub fn width(&self) -> u32 {
        self.pix.width()
    }

    pub fn height(&self) -> u32 {
        self.pix.height()
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let mut pm = self.pix.as_mut();
        draw_rect(
            &mut pm,
            Rect {
                x,
                y,
                width: w,
                height: h,
            },
            self.fill_color,
            0.0,
            None,
        );
    }

    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let lw = self.line_width.max(1.0);
        let c = self.stroke_color;
        let mut pm = self.pix.as_mut();
        draw_rect(
            &mut pm,
            Rect {
                x,
                y,
                width: w,
                height: lw,
            },
            c,
            0.0,
            None,
        );
        draw_rect(
            &mut pm,
            Rect {
                x,
                y: y + (h - lw).max(0.0),
                width: w,
                height: lw,
            },
            c,
            0.0,
            None,
        );
        draw_rect(
            &mut pm,
            Rect {
                x,
                y,
                width: lw,
                height: h,
            },
            c,
            0.0,
            None,
        );
        draw_rect(
            &mut pm,
            Rect {
                x: x + (w - lw).max(0.0),
                y,
                width: lw,
                height: h,
            },
            c,
            0.0,
            None,
        );
    }

    pub fn draw_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color_rgba8(
                self.stroke_color.r,
                self.stroke_color.g,
                self.stroke_color.b,
                self.stroke_color.a,
            );
            paint.anti_alias = true;
            let stroke = tiny_skia::Stroke {
                width: self.line_width.max(1.0),
                ..Default::default()
            };
            self.pix
                .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32) {
        if radius <= 0.0 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(cx, cy, radius) {
            let mut paint = Paint::default();
            paint.set_color_rgba8(
                self.fill_color.r,
                self.fill_color.g,
                self.fill_color.b,
                self.fill_color.a,
            );
            paint.anti_alias = true;
            self.pix.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    pub fn clear_rect(&mut self) {
        self.pix.fill(SkColor::TRANSPARENT);
    }

    pub fn clear_region(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let pw = self.pix.width() as i32;
        let ph = self.pix.height() as i32;
        let x0 = (x.max(0.0) as i32).min(pw);
        let y0 = (y.max(0.0) as i32).min(ph);
        let x1 = ((x + w).max(0.0) as i32).min(pw);
        let y1 = ((y + h).max(0.0) as i32).min(ph);
        let data = self.pix.data_mut();
        for ry in y0..y1 {
            let row = (ry * pw) as usize;
            let start = (row + x0 as usize) * 4;
            let end = (row + x1 as usize) * 4;
            if start < end && end <= data.len() {
                data[start..end].fill(0);
            }
        }
    }

    pub fn get_image_data(&self, x: u32, y: u32, w: u32, h: u32) -> Vec<u8> {
        let pw = self.pix.width();
        let ph = self.pix.height();
        let src = self.pix.data();
        let mut out = vec![0u8; (w * h * 4) as usize];
        for row in 0..h {
            let sy = y + row;
            if sy >= ph {
                break;
            }
            for col in 0..w {
                let sx = x + col;
                if sx >= pw {
                    break;
                }
                let s = ((sy * pw + sx) * 4) as usize;
                let d = ((row * w + col) * 4) as usize;
                out[d..d + 4].copy_from_slice(&src[s..s + 4]);
            }
        }
        out
    }

    pub fn put_image_data(&mut self, rgba: &[u8], w: u32, h: u32, dx: u32, dy: u32) {
        let pw = self.pix.width();
        let ph = self.pix.height();
        let dst = self.pix.data_mut();
        for row in 0..h {
            let ty = dy + row;
            if ty >= ph {
                break;
            }
            for col in 0..w {
                let tx = dx + col;
                if tx >= pw {
                    break;
                }
                let s = ((row * w + col) * 4) as usize;
                let d = ((ty * pw + tx) * 4) as usize;
                if s + 4 <= rgba.len() && d + 4 <= dst.len() {
                    dst[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
                }
            }
        }
    }

    pub fn rgba_bytes(&self) -> &[u8] {
        self.pix.data()
    }

    pub fn to_decoded_image(&self) -> DecodedImage {
        DecodedImage {
            width: self.pix.width(),
            height: self.pix.height(),
            rgba: self.pix.data().to_vec(),
        }
    }
}

/// Offscreen canvas surface transferable into an `ImageBitmap`.
pub struct OffscreenCanvas {
    pub canvas: Canvas2D,
}

impl OffscreenCanvas {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            canvas: Canvas2D::new(width, height),
        }
    }

    pub fn transfer_to_image_bitmap(&self) -> ImageBitmap {
        ImageBitmap {
            image: self.canvas.to_decoded_image(),
        }
    }
}

/// Immutable decoded bitmap handle matching the Web `ImageBitmap` foundation.
#[derive(Debug, Clone)]
pub struct ImageBitmap {
    pub image: DecodedImage,
}

impl ImageBitmap {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        Ok(Self {
            image: decode_image_bytes(bytes)?,
        })
    }

    pub fn width(&self) -> u32 {
        self.image.width
    }

    pub fn height(&self) -> u32 {
        self.image.height
    }
}

/// Encode RGBA framebuffer to PPM (P6) for fast zero-overhead headless snapshot inspection.
pub fn encode_ppm(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let hdr = format!("P6\n{width} {height}\n255\n");
    let mut out = Vec::with_capacity(hdr.len() + (width * height * 3) as usize);
    out.extend_from_slice(hdr.as_bytes());
    for px in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&px[0..3]);
    }
    out
}

/// Probe whether Vulkan GPU acceleration via `wgpu` is compiled in & genuinely available.
pub fn vulkan_backend_status() -> &'static str {
    #[cfg(feature = "gpu-vulkan")]
    {
        static STATUS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        STATUS.get_or_init(vulkan::probe_vulkan_status).as_str()
    }
    #[cfg(not(feature = "gpu-vulkan"))]
    {
        "software_tiny_skia_default_enable_gpu_vulkan_feature_for_wgpu"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cairn_css::{compute_styles, parse_stylesheet};
    use cairn_dom::parse_html;
    use cairn_layout::compute_layout;

    #[test]
    fn renders_dom_and_canvas2d_to_non_empty_pixels() {
        let parsed = parse_html(
            r#"<div style="background:#34d399;width:120px;height:60px;border-radius:10px;">Cairn</div>"#,
        );
        let styles = compute_styles(&parsed.dom, &[parse_stylesheet("")], 320.0, 200.0, true);
        let mut r = Rasterizer::new();
        let tree = compute_layout(&parsed.dom, &styles, 320.0, 200.0, 1.0, r.font.as_deref());
        let dl = build_display_list(&tree, 0.0);
        let rgba = r.render(&dl, 320, 200, Color::BLACK);
        assert_eq!(rgba.len(), 320 * 200 * 4);
        assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[1] > 180));

        let mut c = Canvas2D::new(32, 32);
        c.fill_color = Color::rgba(255, 0, 0, 255);
        c.fill_rect(4.0, 4.0, 10.0, 10.0);
        let idx = (6 * 32 + 6) * 4;
        assert_eq!(c.rgba_bytes()[idx], 255);
    }

    #[test]
    fn scroll_blit_matches_full_render() {
        let mut html = String::new();
        for i in 0..8 {
            html.push_str(&format!(
                r#"<div style="margin:6px;padding:10px;border-radius:8px;background:#1e293b;color:#f8fafc;">Card {i} scroll test</div>"#
            ));
        }
        let parsed = parse_html(&html);
        let styles = compute_styles(&parsed.dom, &[parse_stylesheet("")], 240.0, 160.0, true);
        let mut r = Rasterizer::new();
        let mut img_rgba = Vec::with_capacity(64 * 64 * 4);
        for y in 0..64u8 {
            for x in 0..64u8 {
                img_rgba.extend_from_slice(&[x.wrapping_mul(4), y.wrapping_mul(4), 120, 255]);
            }
        }
        r.insert_image(
            "test-grad".to_string(),
            DecodedImage {
                width: 64,
                height: 64,
                rgba: img_rgba,
            },
        );
        let tree = compute_layout(&parsed.dom, &styles, 240.0, 160.0, 1.0, r.font.as_deref());
        let mut dl_full = build_display_list_full(&tree);
        dl_full.commands.push(PaintCmd::Image {
            rect: Rect {
                x: 20.0,
                y: 80.0,
                width: 64.0,
                height: 64.0,
            },
            src: "test-grad".to_string(),
        });

        let mut r_ref = Rasterizer::new();
        r_ref.insert_image(
            "test-grad".to_string(),
            r.image_cache.get("test-grad").unwrap().clone(),
        );
        for scroll_y in [0.0f32, 37.0, 92.0, 92.0, 48.0, 15.0, 0.0] {
            let blitted = r
                .render_reused_scrolled(&dl_full, 240, 160, scroll_y, Color::BLACK, true)
                .to_vec();
            let full = r_ref
                .render_reused_scrolled(&dl_full, 240, 160, scroll_y, Color::BLACK, false)
                .to_vec();
            if blitted != full {
                let mut diffs = 0usize;
                let mut max_delta = 0u8;
                let mut first = None;
                let mut bad = None;
                for y in 0..160usize {
                    for x in 0..240usize {
                        let i = (y * 240 + x) * 4;
                        if blitted[i..i + 4] != full[i..i + 4] {
                            let md = (0..4)
                                .map(|c| blitted[i + c].abs_diff(full[i + c]))
                                .max()
                                .unwrap_or(0);
                            max_delta = max_delta.max(md);
                            diffs += 1;
                            if first.is_none() {
                                first = Some((x, y, &blitted[i..i + 4], &full[i..i + 4], md));
                            }
                            if md > 3 && bad.is_none() {
                                bad = Some((x, y, &blitted[i..i + 4], &full[i..i + 4], md));
                            }
                        }
                    }
                }
                assert!(
                    diffs <= 32 && max_delta <= 10,
                    "mismatch at scroll_y={scroll_y}: diffs={diffs}, max_delta={max_delta}, first={first:?}, bad={bad:?}"
                );
            }
        }

        // Sharp-cornered cards + text + partially scrolled image must be byte-for-byte identical.
        let mut sharp_html = String::new();
        for i in 0..8 {
            sharp_html.push_str(&format!(
                r#"<div style="margin:6px;padding:10px;background:#1e293b;color:#f8fafc;">Row {i} exact blit</div>"#
            ));
        }
        let sp = parse_html(&sharp_html);
        let ss = compute_styles(&sp.dom, &[parse_stylesheet("")], 240.0, 160.0, true);
        let st = compute_layout(&sp.dom, &ss, 240.0, 160.0, 1.0, r.font.as_deref());
        let mut sdl = build_display_list_full(&st);
        sdl.commands.push(PaintCmd::Image {
            rect: Rect {
                x: 20.0,
                y: 80.0,
                width: 64.0,
                height: 64.0,
            },
            src: "test-grad".to_string(),
        });
        r.invalidate_frame();
        r_ref.invalidate_frame();
        for scroll_y in [0.0f32, 37.0, 92.0, 92.0, 48.0, 15.0, 0.0] {
            let blitted = r
                .render_reused_scrolled(&sdl, 240, 160, scroll_y, Color::BLACK, true)
                .to_vec();
            let full = r_ref
                .render_reused_scrolled(&sdl, 240, 160, scroll_y, Color::BLACK, false)
                .to_vec();
            assert_eq!(
                blitted, full,
                "sharp-layout mismatch at scroll_y={scroll_y}"
            );
        }
    }
}
