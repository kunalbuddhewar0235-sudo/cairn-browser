//! HTML `<audio>` / `<video>` playback state machine, timeline, seeking,
//! WebVTT subtitle parser, MediaSource buffer model, container sniffing,
//! pure-Rust RIFF/WAVE PCM audio decoder, and honest codec/DRM capabilities.

#![forbid(unsafe_code)]

pub mod clearkey;
pub mod video;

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

/// Detected media container format based on magic bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerFormat {
    Wav,
    Mp4,
    WebM,
    Ogg,
    Flac,
    Mp3,
    Unknown,
}

/// Sniff container format from leading payload bytes (no allocation).
pub fn detect_container(bytes: &[u8]) -> ContainerFormat {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return ContainerFormat::Wav;
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return ContainerFormat::Mp4;
    }
    if bytes.len() >= 4 && bytes[0..4] == [0x1a, 0x45, 0xdf, 0xa3] {
        return ContainerFormat::WebM;
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        return ContainerFormat::Ogg;
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"fLaC" {
        return ContainerFormat::Flac;
    }
    if (bytes.len() >= 3 && &bytes[0..3] == b"ID3")
        || (bytes.len() >= 2 && bytes[0] == 0xff && (bytes[1] & 0xe0) == 0xe0)
    {
        return ContainerFormat::Mp3;
    }
    ContainerFormat::Unknown
}

/// Decoded interleaved floating-point PCM audio buffer (`-1.0..=1.0`).
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedAudio {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub samples: Vec<f32>,
}

impl DecodedAudio {
    pub fn duration_s(&self) -> f64 {
        let frames = self.samples.len() as f64 / self.channels.max(1) as f64;
        if self.sample_rate == 0 {
            0.0
        } else {
            frames / self.sample_rate as f64
        }
    }
}

/// Pure-Rust RIFF/WAVE PCM (`8-bit` unsigned / `16-bit` signed) decoder.
pub fn decode_wav_pcm(bytes: &[u8]) -> Result<DecodedAudio, String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".to_string());
    }
    let mut pos = 12usize;
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        pos += 8;
        let end = pos.saturating_add(size).min(bytes.len());
        if id == b"fmt " && end - pos >= 16 {
            let audio_fmt = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]);
            let channels = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]);
            let sample_rate = u32::from_le_bytes([
                bytes[pos + 4],
                bytes[pos + 5],
                bytes[pos + 6],
                bytes[pos + 7],
            ]);
            let bps = u16::from_le_bytes([bytes[pos + 14], bytes[pos + 15]]);
            fmt = Some((audio_fmt, channels, sample_rate, bps));
        } else if id == b"data" {
            data_slice = Some(&bytes[pos..end]);
            break;
        }
        // RIFF chunks are word-aligned (even byte lengths).
        pos = end + (size & 1);
    }

    let (audio_fmt, channels, sample_rate, bps) =
        fmt.ok_or_else(|| "WAV missing fmt chunk".to_string())?;
    if audio_fmt != 1 {
        return Err(format!(
            "unsupported WAV encoding format {audio_fmt} (expected PCM=1)"
        ));
    }
    if channels == 0 || sample_rate == 0 {
        return Err("invalid WAV channel count or sample rate".to_string());
    }
    let data = data_slice.ok_or_else(|| "WAV missing data chunk".to_string())?;
    let samples = match bps {
        8 => data.iter().map(|&b| (b as f32 - 128.0) / 128.0).collect(),
        16 => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| i16::from_le_bytes(pair) as f32 / 32768.0)
            .collect(),
        _ => {
            return Err(format!(
                "unsupported WAV bit depth {bps} (supported: 8, 16)"
            ));
        }
    };
    Ok(DecodedAudio {
        sample_rate,
        channels,
        bits_per_sample: bps,
        samples,
    })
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
    /// Pure-Rust software PCM decoder available (symphonia 0.6.1 multi-codec audio).
    SupportedSoftwarePcm,
    /// Pure-Rust software video decoder linked (VP8, VP9, AV1, H.264/AVC).
    SupportedPureRustVideo,
    /// No in-tree decoder linked yet (native Android MediaCodec / AAudio integration pending).
    PendingNativeDecoder,
    /// Proprietary/DRM protected streaming is NOT supported without licensed platform CDM.
    UnsupportedDrm,
}

/// Pure-Rust multi-codec audio decoder powered by `symphonia` 0.6.1
/// (MP3, AAC-LC, FLAC, ALAC, Ogg/Vorbis, ADPCM, PCM, WAV, ISOMP4/M4A, MKV/WebM).
pub fn decode_audio_bytes(bytes: &[u8], ext_hint: Option<&str>) -> Result<DecodedAudio, String> {
    use std::io::Cursor;
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::errors::Error as SymError;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::default::{get_codecs, get_probe};

    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes.to_vec())), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = ext_hint {
        hint.with_extension(ext);
    }
    let mut format = get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| format!("media probe failed: {e}"))?;
    let track = format
        .default_track(symphonia::core::formats::TrackType::Audio)
        .ok_or_else(|| "no audio track found".to_string())?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|cp| cp.audio())
        .ok_or_else(|| "missing audio codec parameters".to_string())?
        .clone();
    let sample_rate = params.sample_rate.unwrap_or(0);
    let channels = params
        .channels
        .as_ref()
        .map(|c| c.count() as u16)
        .unwrap_or(1);

    let mut decoder = get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| format!("unsupported audio codec: {e}"))?;

    let mut samples: Vec<f32> = Vec::new();
    const MAX_SAMPLES: usize = 48_000 * 2 * 60; // Cap decoded buffer at ~60s stereo.
    loop {
        let pkt = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(_) => break,
        };
        if pkt.track_id != track_id {
            continue;
        }
        if let Ok(decoded) = decoder.decode(&pkt) {
            let frames = decoded.frames();
            let ch = decoded.spec().channels().count();
            let needed = frames * ch;
            let start = samples.len();
            samples.resize(start + needed, 0.0);
            decoded.copy_to_slice_interleaved(&mut samples[start..]);
            if samples.len() >= MAX_SAMPLES {
                samples.truncate(MAX_SAMPLES);
                break;
            }
        }
    }
    if samples.is_empty() {
        return Err("decoded audio buffer was empty".to_string());
    }
    Ok(DecodedAudio {
        sample_rate,
        channels,
        bits_per_sample: 32,
        samples,
    })
}

/// Honest media MIME support query (never claims proprietary DRM playback works).
pub fn can_play_type(mime: &str) -> CodecSupport {
    let low = mime.to_ascii_lowercase();
    if low.contains("widevine")
        || low.contains("playready")
        || low.contains("fairplay")
        || low.contains("drm")
    {
        return CodecSupport::UnsupportedDrm;
    }
    if low.contains("audio/wav")
        || low.contains("audio/wave")
        || low.contains("audio/x-wav")
        || low.contains("audio/mpeg")
        || low.contains("audio/mp3")
        || low.contains("audio/flac")
        || low.contains("audio/ogg")
        || low.contains("audio/vorbis")
        || low.contains("audio/mp4")
        || low.contains("audio/aac")
        || low.contains("audio/alac")
    {
        return CodecSupport::SupportedSoftwarePcm;
    }
    if low.contains("vp8")
        || low.contains("vp09")
        || low.contains("vp9")
        || low.contains("av01")
        || low.contains("av1")
        || low.contains("avc1")
        || low.contains("h264")
        || low.contains("h.264")
    {
        return CodecSupport::SupportedPureRustVideo;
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
        assert_eq!(
            can_play_type("video/mp4; widevine"),
            CodecSupport::UnsupportedDrm
        );
        assert_eq!(
            can_play_type("audio/wav"),
            CodecSupport::SupportedSoftwarePcm
        );
    }

    #[test]
    fn source_buffer_evicts_oldest_under_budget() {
        let mut sb = SourceBuffer::new("video/webm", 10);
        sb.append(0, vec![0; 6]);
        sb.append(1000, vec![1; 6]);
        assert!(sb.total_bytes() <= 10);
        assert!(sb.segments.contains_key(&1000));
    }

    #[test]
    fn sniffs_containers_and_decodes_16bit_wav_pcm() {
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&44u32.to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&16000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&8u32.to_le_bytes());
        for s in [0i16, 16384, -16384, 32767] {
            wav.extend_from_slice(&s.to_le_bytes());
        }
        assert_eq!(detect_container(&wav), ContainerFormat::Wav);
        let decoded = decode_wav_pcm(&wav).unwrap();
        assert_eq!(decoded.sample_rate, 8000);
        assert_eq!(decoded.channels, 1);
        assert_eq!(decoded.samples.len(), 4);
        assert!((decoded.samples[1] - 0.5).abs() < 0.001);
        assert!((decoded.samples[2] + 0.5).abs() < 0.001);
        let decoded_sym = decode_audio_bytes(&wav, Some("wav")).unwrap();
        assert_eq!(decoded_sym.sample_rate, 8000);
        assert_eq!(decoded_sym.samples.len(), 4);
        assert_eq!(
            can_play_type("audio/mpeg"),
            CodecSupport::SupportedSoftwarePcm
        );
        assert_eq!(
            can_play_type("audio/flac"),
            CodecSupport::SupportedSoftwarePcm
        );
        assert_eq!(
            can_play_type("audio/ogg"),
            CodecSupport::SupportedSoftwarePcm
        );
        assert_eq!(
            detect_container(b"\x00\x00\x00\x18ftypisom"),
            ContainerFormat::Mp4
        );
        assert_eq!(
            detect_container(&[0x1a, 0x45, 0xdf, 0xa3]),
            ContainerFormat::WebM
        );
        assert_eq!(detect_container(b"OggS\x00"), ContainerFormat::Ogg);
    }
}
