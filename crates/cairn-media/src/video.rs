//! Pure-Rust video frame decoding via clean-room crates:
//! - VP8 (`filmcraft-vp8`, RFC 6386, MIT OR Apache-2.0)
//! - VP9 (`filmcraft-vp9`, VP9 spec v0.6, MIT OR Apache-2.0, no rayon)
//! - AV1 (`filmcraft-av1`, AV1 spec v1.0.0, MIT OR Apache-2.0, no rayon)
//! - H.264 / AVC (`rusty_h264-decoder`, Baseline/Main/High, BSD-2-Clause, no asm)
//!
//! Zero C/C++, zero assembly, zero `unsafe`. Converts decoded planar YUV to RGBA8888.

#![forbid(unsafe_code)]

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Borrowed planar 8-bit YUV buffer descriptor (BT.601 conversion).
#[derive(Debug, Clone, Copy)]
pub struct YuvPlanes<'a> {
    pub width: u32,
    pub height: u32,
    pub y: &'a [u8],
    pub y_stride: usize,
    pub u: &'a [u8],
    pub v: &'a [u8],
    pub uv_stride: usize,
    pub sub_x: bool,
    pub sub_y: bool,
}

fn clamp_u8(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// Convert planar YUV (4:2:0 / 4:2:2 / 4:4:4) 8-bit buffers into packed RGBA8888 (BT.601).
pub fn yuv_to_rgba(p: YuvPlanes<'_>) -> VideoFrame {
    let w = p.width as usize;
    let h = p.height as usize;
    let mut rgba = vec![255u8; w.saturating_mul(h).saturating_mul(4)];
    for py in 0..h {
        let uy = if p.sub_y { py >> 1 } else { py };
        for px in 0..w {
            let ux = if p.sub_x { px >> 1 } else { px };
            let y_val = *p.y.get(py * p.y_stride + px).unwrap_or(&16) as f32;
            let u_val = *p.u.get(uy * p.uv_stride + ux).unwrap_or(&128) as f32 - 128.0;
            let v_val = *p.v.get(uy * p.uv_stride + ux).unwrap_or(&128) as f32 - 128.0;
            let r = y_val + 1.402 * v_val;
            let g = y_val - 0.344_136 * u_val - 0.714_136 * v_val;
            let b = y_val + 1.772 * u_val;
            let dst = (py * w + px) * 4;
            rgba[dst] = clamp_u8(r);
            rgba[dst + 1] = clamp_u8(g);
            rgba[dst + 2] = clamp_u8(b);
            rgba[dst + 3] = 255;
        }
    }
    VideoFrame {
        width: p.width,
        height: p.height,
        rgba,
    }
}

fn plane_to_u8(plane: &filmcraft_vp9::Plane, bit_depth: u32) -> Vec<u8> {
    match plane {
        filmcraft_vp9::Plane::U8(v) => v.clone(),
        filmcraft_vp9::Plane::U16(v) => {
            let shift = bit_depth.saturating_sub(8);
            v.iter().map(|&s| (s >> shift).min(255) as u8).collect()
        }
    }
}

fn u16_plane_to_u8(plane: &[u16], bit_depth: u8) -> Vec<u8> {
    let shift = bit_depth.saturating_sub(8);
    plane.iter().map(|&s| (s >> shift).min(255) as u8).collect()
}

/// Decode a single VP8 frame (RFC 6386) into RGBA8888.
pub fn decode_vp8_frame(frame: &[u8], pts: i64) -> Result<Option<VideoFrame>, String> {
    let mut dec = filmcraft_vp8::Decoder::new();
    let pic = dec
        .decode(frame, pts)
        .map_err(|e| format!("VP8 decode failed: {e}"))?;
    Ok(pic.map(|p| {
        yuv_to_rgba(YuvPlanes {
            width: p.width,
            height: p.height,
            y: &p.y,
            y_stride: p.width as usize,
            u: &p.u,
            v: &p.v,
            uv_stride: p.chroma_width as usize,
            sub_x: true,
            sub_y: true,
        })
    }))
}

/// Decode a VP9 chunk (WebM/IVF frame or superframe) into RGBA8888 frames.
pub fn decode_vp9_chunk(chunk: &[u8], pts: i64) -> Result<Vec<VideoFrame>, String> {
    let mut dec = filmcraft_vp9::Decoder::new();
    let pics = dec
        .decode(chunk, pts)
        .map_err(|e| format!("VP9 decode failed: {e}"))?;
    Ok(pics
        .into_iter()
        .map(|p| {
            let y = plane_to_u8(&p.y, p.bit_depth);
            let u = plane_to_u8(&p.u, p.bit_depth);
            let v = plane_to_u8(&p.v, p.bit_depth);
            yuv_to_rgba(YuvPlanes {
                width: p.width,
                height: p.height,
                y: &y,
                y_stride: p.y_stride,
                u: &u,
                v: &v,
                uv_stride: p.uv_stride,
                sub_x: p.subsampling_x,
                sub_y: p.subsampling_y,
            })
        })
        .collect())
}

/// Decode an AV1 OBU chunk into RGBA8888 frames.
pub fn decode_av1_chunk(chunk: &[u8], pts: i64) -> Result<Vec<VideoFrame>, String> {
    let mut dec = filmcraft_av1::Decoder::new();
    let pics = dec
        .decode_pts(chunk, pts)
        .map_err(|e| format!("AV1 decode failed: {e}"))?;
    Ok(pics
        .into_iter()
        .map(|p| {
            let y = u16_plane_to_u8(&p.planes[0], p.bit_depth);
            let u = if p.mono_chrome {
                vec![128u8; y.len()]
            } else {
                u16_plane_to_u8(&p.planes[1], p.bit_depth)
            };
            let v = if p.mono_chrome {
                vec![128u8; y.len()]
            } else {
                u16_plane_to_u8(&p.planes[2], p.bit_depth)
            };
            let ssx = !p.mono_chrome && p.subsampling_x != 0;
            let ssy = !p.mono_chrome && p.subsampling_y != 0;
            let uv_stride = if ssx {
                (p.width as usize).div_ceil(2)
            } else {
                p.width as usize
            };
            yuv_to_rgba(YuvPlanes {
                width: p.width,
                height: p.height,
                y: &y,
                y_stride: p.width as usize,
                u: &u,
                v: &v,
                uv_stride,
                sub_x: ssx,
                sub_y: ssy,
            })
        })
        .collect())
}

/// Decode an H.264 / AVC Annex-B bitstream into display-ordered RGBA8888 frames.
pub fn decode_h264_annex_b(annex_b: &[u8]) -> Result<Vec<VideoFrame>, String> {
    let mut dec = rusty_h264_decoder::Decoder::new();
    let frames = dec
        .decode_stream(annex_b)
        .map_err(|e| format!("H.264 decode failed: {e:?}"))?;
    Ok(frames
        .into_iter()
        .map(|f| {
            yuv_to_rgba(YuvPlanes {
                width: f.width as u32,
                height: f.height as u32,
                y: &f.y,
                y_stride: f.width,
                u: &f.u,
                v: &f.v,
                uv_stride: f.width / 2,
                sub_x: true,
                sub_y: true,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuv_to_rgba_converts_bt601_and_decoders_reject_garbage_safely() {
        let f = yuv_to_rgba(YuvPlanes {
            width: 2,
            height: 2,
            y: &[235; 4],
            y_stride: 2,
            u: &[128],
            v: &[128],
            uv_stride: 1,
            sub_x: true,
            sub_y: true,
        });
        assert_eq!(f.rgba.len(), 16);
        assert!((f.rgba[0] as i32 - 235).abs() <= 1);
        assert!((f.rgba[1] as i32 - 235).abs() <= 1);
        assert!((f.rgba[2] as i32 - 235).abs() <= 1);

        assert!(decode_vp8_frame(b"bad-vp8", 0).is_err());
        assert!(decode_vp9_chunk(b"bad-vp9", 0).is_err());
        let av1 = decode_av1_chunk(b"bad-av1", 0);
        assert!(av1.is_err() || av1.unwrap().is_empty());
        let h264 = decode_h264_annex_b(b"\x00\x00\x00\x01\x67bad");
        assert!(h264.is_err() || h264.unwrap().is_empty());
    }

    #[test]
    fn decodes_real_multiframe_h264_annex_b_stream() {
        use rusty_h264_common::YuvFrame;
        use rusty_h264_encoder::{Encoder, EncoderConfig};

        let (w, h) = (32usize, 32usize);
        let cfg = EncoderConfig::baseline(w, h);
        let mut enc = Encoder::new(cfg).expect("create h264 encoder");
        let mut annex_b = Vec::new();
        // 3 frames: dark-emerald, bright-emerald, mid-emerald (exercises IDR + P-frames).
        for y_val in [60u8, 180u8, 120u8] {
            let f = YuvFrame {
                width: w,
                height: h,
                y: vec![y_val; w * h],
                u: vec![110u8; (w / 2) * (h / 2)],
                v: vec![90u8; (w / 2) * (h / 2)],
            };
            annex_b.extend_from_slice(&enc.encode(&f));
        }
        annex_b.extend_from_slice(&enc.flush());
        let decoded = decode_h264_annex_b(&annex_b).expect("decode real h264 stream");
        assert_eq!(decoded.len(), 3, "expected 3 decoded frames");
        for (idx, target_y) in [60i32, 180, 120].iter().enumerate() {
            assert_eq!(decoded[idx].width, 32);
            assert_eq!(decoded[idx].height, 32);
            // U=110, V=90 -> green channel closely tracks Y (BT.601)
            let mid = (16 * 32 + 16) * 4;
            let g = decoded[idx].rgba[mid + 1] as i32;
            assert!(
                (g - (*target_y + 33)).abs() < 25,
                "frame {idx}: expected green near {}, got {g}",
                target_y + 33
            );
        }
    }
}
