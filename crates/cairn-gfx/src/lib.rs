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

use cairn_css::Color;
use cairn_layout::{LayoutBox, LayoutTree, Rect};
use fontdue::{Font, FontSettings};
use tiny_skia::{
    Color as SkColor, FillRule, Paint, PathBuilder, Pixmap, Rect as SkRect, Transform,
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

/// Build an ordered display list from a `LayoutTree` applying scroll offset on non-fixed boxes.
pub fn build_display_list(tree: &LayoutTree, scroll_y: f32) -> DisplayList {
    let mut dl = DisplayList::default();
    if let Some(root) = &tree.root {
        emit_box(root, scroll_y, tree.viewport_h, &mut dl);
    }
    dl
}

fn emit_box(bx: &LayoutBox, scroll_y: f32, vh: f32, dl: &mut DisplayList) {
    let dy = if bx.is_fixed { 0.0 } else { -scroll_y };
    let r = Rect {
        x: bx.rect.x,
        y: bx.rect.y + dy,
        width: bx.rect.width,
        height: bx.rect.height,
    };
    if r.y + r.height < -64.0 || r.y > vh + 64.0 {
        return;
    }
    if bx.background.a > 0 {
        let mut c = bx.background;
        c.a = ((c.a as f32) * bx.opacity).clamp(0.0, 255.0) as u8;
        dl.commands.push(PaintCmd::FillRect {
            rect: r,
            color: c,
            radius: bx.border_radius,
        });
    }
    let bw = bx
        .border_width
        .top
        .max(bx.border_width.left)
        .max(bx.border_width.right)
        .max(bx.border_width.bottom);
    if bw > 0.1 && bx.border_color.a > 0 {
        dl.commands.push(PaintCmd::StrokeRect {
            rect: r,
            color: bx.border_color,
            width: bw,
        });
    }
    if let Some(src) = &bx.img_src {
        dl.commands.push(PaintCmd::Image {
            rect: r,
            src: src.clone(),
        });
    }
    for run in &bx.text_runs {
        let ry = run.y + dy;
        if ry + run.height >= -16.0 && ry <= vh + 16.0 {
            dl.commands.push(PaintCmd::Text {
                text: run.text.clone(),
                x: run.x,
                y: ry,
                size: run.font_size,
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
        emit_box(child, scroll_y, vh, dl);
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
    let img = image::load_from_memory(bytes).map_err(|e| format!("image decode: {e}"))?;
    let rgba = img.to_rgba8();
    Ok(DecodedImage {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

/// Load a system TrueType font on Linux or Android (zero bundled font bloat).
pub fn load_system_font() -> Option<Font> {
    let candidates = [
        "/system/fonts/Roboto-Regular.ttf",
        "/system/fonts/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
    ];
    for p in candidates {
        if let Ok(bytes) = std::fs::read(Path::new(p))
            && let Ok(font) = Font::from_bytes(bytes, FontSettings::default())
        {
            return Some(font);
        }
    }
    None
}

/// Software rasterizer producing crisp anti-aliased RGBA frames (also backs Android ANativeWindow).
pub struct Rasterizer {
    pub font: Option<Font>,
    glyph_cache: HashMap<(char, u32), (fontdue::Metrics, Vec<u8>)>,
    pub image_cache: HashMap<String, DecodedImage>,
    image_access: HashMap<String, u64>,
    access_seq: u64,
    pub image_budget_bytes: usize,
    image_bytes_used: usize,
    frame_pixmap: Option<Pixmap>,
}

impl Default for Rasterizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Rasterizer {
    pub fn new() -> Self {
        Self {
            font: load_system_font(),
            glyph_cache: HashMap::new(),
            image_cache: HashMap::new(),
            image_access: HashMap::new(),
            access_seq: 0,
            image_budget_bytes: 24 * 1024 * 1024,
            image_bytes_used: 0,
            frame_pixmap: None,
        }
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
    }

    pub fn clear_caches(&mut self) {
        self.glyph_cache.clear();
        self.image_cache.clear();
        self.image_access.clear();
        self.image_bytes_used = 0;
        self.frame_pixmap = None;
    }

    /// Zero-copy render into the rasterizer's reused framebuffer `Pixmap`.
    pub fn render_reused(&mut self, dl: &DisplayList, width: u32, height: u32, bg: Color) -> &[u8] {
        let w = width.max(1);
        let h = height.max(1);
        let need_alloc = self
            .frame_pixmap
            .as_ref()
            .is_none_or(|p| p.width() != w || p.height() != h);
        if need_alloc {
            self.frame_pixmap =
                Some(Pixmap::new(w, h).unwrap_or_else(|| Pixmap::new(1, 1).expect("1x1 pixmap")));
        }
        let mut pix = self.frame_pixmap.take().expect("frame_pixmap initialized");
        pix.fill(SkColor::from_rgba8(bg.r, bg.g, bg.b, 255));
        let mut clip_stack: Vec<Rect> = Vec::with_capacity(8);

        for cmd in &dl.commands {
            match cmd {
                PaintCmd::ClipPush(r) => clip_stack.push(*r),
                PaintCmd::ClipPop => {
                    clip_stack.pop();
                }
                PaintCmd::FillRect {
                    rect,
                    color,
                    radius,
                } => {
                    let clip = clip_stack.last().copied();
                    draw_rect(&mut pix, *rect, *color, *radius, clip);
                }
                PaintCmd::StrokeRect { rect, color, width } => {
                    let clip = clip_stack.last().copied();
                    let w_s = (*width).max(1.0);
                    draw_rect(
                        &mut pix,
                        Rect {
                            x: rect.x,
                            y: rect.y,
                            width: rect.width,
                            height: w_s,
                        },
                        *color,
                        0.0,
                        clip,
                    );
                    draw_rect(
                        &mut pix,
                        Rect {
                            x: rect.x,
                            y: rect.y + rect.height - w_s,
                            width: rect.width,
                            height: w_s,
                        },
                        *color,
                        0.0,
                        clip,
                    );
                    draw_rect(
                        &mut pix,
                        Rect {
                            x: rect.x,
                            y: rect.y,
                            width: w_s,
                            height: rect.height,
                        },
                        *color,
                        0.0,
                        clip,
                    );
                    draw_rect(
                        &mut pix,
                        Rect {
                            x: rect.x + rect.width - w_s,
                            y: rect.y,
                            width: w_s,
                            height: rect.height,
                        },
                        *color,
                        0.0,
                        clip,
                    );
                }
                PaintCmd::Text {
                    text,
                    x,
                    y,
                    size,
                    color,
                    underline,
                } => {
                    let clip = clip_stack.last().copied();
                    self.draw_text(&mut pix, text, *x, *y, *size, *color, *underline, clip);
                }
                PaintCmd::Image { rect, src } => {
                    if let Some(img) = self.image_cache.get(src) {
                        self.access_seq = self.access_seq.wrapping_add(1);
                        self.image_access.insert(src.clone(), self.access_seq);
                        blit_image(&mut pix, *rect, img);
                    }
                }
            }
        }
        self.frame_pixmap = Some(pix);
        self.frame_pixmap.as_ref().expect("frame_pixmap set").data()
    }

    pub fn render(&mut self, dl: &DisplayList, width: u32, height: u32, bg: Color) -> Vec<u8> {
        self.render_reused(dl, width, height, bg).to_vec()
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &mut self,
        pix: &mut Pixmap,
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
                c.x as i32,
                c.y as i32,
                (c.x + c.width) as i32,
                (c.y + c.height) as i32,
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
            let (metrics, bitmap) = self
                .glyph_cache
                .entry((ch, px_key))
                .or_insert_with(|| font.rasterize(ch, px_key as f32));
            let gx = (cursor_x + metrics.xmin as f32) as i32;
            let gy = (baseline - metrics.height as f32 - metrics.ymin as f32) as i32;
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
                    let a = (cov * ca) / 255;
                    let inv = 255 - a;
                    let idx = (px_row_base + sx as usize) * 4;
                    data[idx] = ((cr_r * a + data[idx] as u32 * inv) / 255) as u8;
                    data[idx + 1] = ((cr_g * a + data[idx + 1] as u32 * inv) / 255) as u8;
                    data[idx + 2] = ((cr_b * a + data[idx + 2] as u32 * inv) / 255) as u8;
                    data[idx + 3] = 255;
                }
            }
            cursor_x += metrics.advance_width;
        }
        if underline && cursor_x > x {
            draw_rect(
                pix,
                Rect {
                    x,
                    y: baseline + 2.0,
                    width: cursor_x - x,
                    height: 1.0,
                },
                color,
                0.0,
                clip,
            );
        }
    }
}

fn draw_rect(pix: &mut Pixmap, rect: Rect, color: Color, radius: f32, clip: Option<Rect>) {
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
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, color.a);
    paint.anti_alias = radius > 0.5;

    if radius > 0.5 {
        let rad = radius.min(r.width * 0.5).min(r.height * 0.5);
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
        if let Some(path) = pb.finish() {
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

fn blit_image(pix: &mut Pixmap, rect: Rect, img: &DecodedImage) {
    let pw = pix.width() as i32;
    let ph = pix.height() as i32;
    let dst = pix.data_mut();
    let dx0 = rect.x.max(0.0) as i32;
    let dy0 = rect.y.max(0.0) as i32;
    let target_w = rect.width.max(1.0) as i32;
    let target_h = rect.height.max(1.0) as i32;
    let dw = target_w.min(pw - dx0);
    let dh = target_h.min(ph - dy0);
    if dw <= 0 || dh <= 0 || img.width == 0 || img.height == 0 {
        return;
    }
    let iw = img.width as usize;
    let ih = img.height as usize;
    let x_step_fp = (((img.width as u64) << 16) / target_w as u64) as usize;
    let y_step_fp = (((img.height as u64) << 16) / target_h as u64) as usize;
    let mut sy_fp = 0usize;
    for y in 0..dh {
        let sy = (sy_fp >> 16).min(ih - 1);
        sy_fp += y_step_fp;
        let src_row = sy * iw;
        let dst_row = ((dy0 + y) * pw + dx0) as usize;
        let mut sx_fp = 0usize;
        for x in 0..dw {
            let sx = (sx_fp >> 16).min(iw - 1);
            sx_fp += x_step_fp;
            let s_idx = (src_row + sx) * 4;
            let d_idx = (dst_row + x as usize) * 4;
            let a = img.rgba[s_idx + 3] as u32;
            if a == 255 {
                dst[d_idx] = img.rgba[s_idx];
                dst[d_idx + 1] = img.rgba[s_idx + 1];
                dst[d_idx + 2] = img.rgba[s_idx + 2];
                dst[d_idx + 3] = 255;
            } else if a > 0 {
                let inv = 255 - a;
                dst[d_idx] = ((img.rgba[s_idx] as u32 * a + dst[d_idx] as u32 * inv) / 255) as u8;
                dst[d_idx + 1] =
                    ((img.rgba[s_idx + 1] as u32 * a + dst[d_idx + 1] as u32 * inv) / 255) as u8;
                dst[d_idx + 2] =
                    ((img.rgba[s_idx + 2] as u32 * a + dst[d_idx + 2] as u32 * inv) / 255) as u8;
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
        Self {
            pix: Pixmap::new(width.max(1), height.max(1)).expect("canvas pixmap"),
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
        draw_rect(
            &mut self.pix,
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
        draw_rect(
            &mut self.pix,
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
            &mut self.pix,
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
            &mut self.pix,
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
            &mut self.pix,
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
        let tree = compute_layout(&parsed.dom, &styles, 320.0, 200.0, 1.0, r.font.as_ref());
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
}
