//! HTML `<audio>` / `<video>` playback state machine, timeline, seeking,
//! WebVTT subtitle parser, MediaSource buffer model, and honest codec/DRM capabilities.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadyState {
    HaveNothing = 0,
    HaveMetadata = 1,
    HaveCurrentData = 2,
    HaveFutureData = 3,
    HaveEnoughData = 4,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// Parse WebVTT subtitle cues (`00:00:01.000 --> 00:00:04.000`).
pub fn parse_webvtt(vtt: &str) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    let lines: Vec<&str> = vtt.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();
        if let Some((start_s, end_s)) = line.split_once("-->")
            && let (Some(start_ms), Some(end_ms)) = (parse_vtt_ts(start_s), parse_vtt_ts(end_s))
        {
            i += 1;
            let mut text_lines = Vec::new();
            while i < lines.len() && !lines[i].trim().is_empty() {
                text_lines.push(lines[i].trim());
                i += 1;
            }
            if !text_lines.is_empty() {
                cues.push(SubtitleCue {
                    start_ms,
                    end_ms,
                    text: text_lines.join("\n"),
                });
            }
        }
        i += 1;
    }
    cues
}

fn parse_vtt_ts(raw: &str) -> Option<u64> {
    let token = raw.split_whitespace().next()?.trim();
    let (hms, ms_s) = token.split_once('.')?;
    let ms: u64 = ms_s.parse().ok()?;
    let parts: Vec<u64> = hms.split(':').filter_map(|p| p.parse().ok()).collect();
    match parts.as_slice() {
        [m, s] => Some((*m * 60 + *s) * 1000 + ms),
        [h, m, s] => Some((*h * 3600 + *m * 60 + *s) * 1000 + ms),
        _ => None,
    }
}

/// HTMLMediaElement playback & seek state machine.
#[derive(Debug, Clone)]
pub struct MediaElementState {
    pub src: String,
    pub is_video: bool,
    pub paused: bool,
    pub muted: bool,
    pub volume: f32,
    pub playback_rate: f32,
    pub current_time_s: f64,
    pub duration_s: f64,
    pub ready_state: ReadyState,
    pub cues: Vec<SubtitleCue>,
}

impl MediaElementState {
    pub fn new(src: impl Into<String>, is_video: bool) -> Self {
        Self {
            src: src.into(),
            is_video,
            paused: true,
            muted: false,
            volume: 1.0,
            playback_rate: 1.0,
            current_time_s: 0.0,
            duration_s: 0.0,
            ready_state: ReadyState::HaveNothing,
            cues: Vec::new(),
        }
    }

    pub fn play(&mut self) {
        self.paused = false;
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn seek(&mut self, time_s: f64) {
        self.current_time_s = if self.duration_s > 0.0 {
            time_s.clamp(0.0, self.duration_s)
        } else {
            time_s.max(0.0)
        };
    }

    pub fn advance(&mut self, dt_s: f64) {
        if !self.paused && dt_s > 0.0 {
            self.seek(self.current_time_s + dt_s * self.playback_rate as f64);
            if self.duration_s > 0.0 && self.current_time_s >= self.duration_s {
                self.paused = true;
            }
        }
    }

    pub fn active_subtitle(&self) -> Option<&str> {
        let t_ms = (self.current_time_s * 1000.0) as u64;
        self.cues
            .iter()
            .find(|c| t_ms >= c.start_ms && t_ms <= c.end_ms)
            .map(|c| c.text.as_str())
    }
}

/// MediaSource byte-range buffer foundation for streaming append & eviction.
#[derive(Debug, Default)]
pub struct SourceBuffer {
    pub mime: String,
    pub segments: BTreeMap<u64, Vec<u8>>,
    pub max_bytes: usize,
}

impl SourceBuffer {
    pub fn new(mime: impl Into<String>, max_bytes: usize) -> Self {
        Self {
            mime: mime.into(),
            segments: BTreeMap::new(),
            max_bytes,
        }
    }

    pub fn append(&mut self, offset_ms: u64, data: Vec<u8>) {
        self.segments.insert(offset_ms, data);
        while self.total_bytes() > self.max_bytes && self.segments.len() > 1 {
            if let Some(&first_k) = self.segments.keys().next() {
                self.segments.remove(&first_k);
            } else {
                break;
            }
        }
    }

    pub fn total_bytes(&self) -> usize {
        self.segments.values().map(Vec::len).sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecSupport {
    /// No in-tree decoder linked yet (native Android MediaCodec Rust integration pending).
    PendingNativeDecoder,
    /// Proprietary/DRM protected streaming is NOT supported without licensed platform CDM.
    UnsupportedDrm,
}

/// Honest media MIME support query (never claims DRM or unlinked codec playback works).
pub fn can_play_type(mime: &str) -> CodecSupport {
    let low = mime.to_ascii_lowercase();
    if low.contains("widevine") || low.contains("playready") || low.contains("fairplay") || low.contains("drm") {
        return CodecSupport::UnsupportedDrm;
    }
    CodecSupport::PendingNativeDecoder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_webvtt_and_tracks_playback_seek() {
        let vtt = "WEBVTT\n\n00:00:01.000 --> 00:00:03.500\nHello Cairn!\n";
        let mut el = MediaElementState::new("https://example.com/v.mp4", true);
        el.duration_s = 10.0;
        el.cues = parse_webvtt(vtt);
        el.play();
        el.advance(2.0);
        assert_eq!(el.active_subtitle(), Some("Hello Cairn!"));
        el.seek(50.0);
        assert_eq!(el.current_time_s, 10.0);
        el.advance(1.0);
        assert!(el.paused);
        assert_eq!(can_play_type("video/mp4; widevine"), CodecSupport::UnsupportedDrm);
    }

    #[test]
    fn source_buffer_evicts_oldest_under_budget() {
        let mut sb = SourceBuffer::new("video/webm", 10);
        sb.append(0, vec![0; 6]);
        sb.append(1000, vec![1; 6]);
        assert!(sb.total_bytes() <= 10);
        assert!(sb.segments.contains_key(&1000));
    }
}
