pub mod graphics;
pub mod view;

use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use image::AnimationDecoder;
use image::RgbaImage;
use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use ratatui::layout::Rect;

use crate::shared::path::find_binary;

const MAX_VIDEO_FRAMES: usize = 90;
const VIDEO_PREVIEW_FPS: f32 = 10.0;
const MAX_RASTER_DIM: u32 = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Svg,
    Gif,
    Video,
}

impl MediaKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "IMAGE",
            Self::Svg => "SVG",
            Self::Gif => "GIF",
            Self::Video => "VIDEO",
        }
    }

    pub fn is_animated_capable(self) -> bool {
        matches!(self, Self::Gif | Self::Video)
    }
}

/// Detects whether `path` is a supported media asset (image, SVG, animated GIF, or video).
pub fn detect_media_kind(path: &Path) -> Option<MediaKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "ico" | "avif" | "tiff" | "tif" | "tga"
        | "heic" | "heif" => Some(MediaKind::Image),
        "svg" => Some(MediaKind::Svg),
        "gif" => Some(MediaKind::Gif),
        "mp4" | "webm" | "mkv" | "mov" | "avi" | "m4v" | "ogv" | "flv" | "wmv" | "mpeg" | "mpg" => {
            Some(MediaKind::Video)
        }
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub struct MediaFrame {
    pub image: RgbaImage,
    pub delay_ms: u32,
}

#[derive(Debug, Clone, Default)]
pub struct MediaMetadata {
    pub format_label: String,
    pub orig_width: u32,
    pub orig_height: u32,
    pub file_size_bytes: u64,
    pub frame_count: usize,
    pub duration_secs: Option<f32>,
    pub fps: Option<f32>,
    pub codec: Option<String>,
}

#[derive(Debug, Clone)]
pub enum MediaLoadState {
    Loading,
    Ready {
        frames: Vec<MediaFrame>,
        meta: MediaMetadata,
    },
    Error(String),
}

#[derive(Debug, Default, Clone)]
pub struct MediaToolbarGeometry {
    pub play_btn_rect: Rect,
    pub prev_btn_rect: Rect,
    pub next_btn_rect: Rect,
    pub zoom_out_rect: Rect,
    pub zoom_reset_rect: Rect,
    pub zoom_in_rect: Rect,
    pub grid_btn_rect: Rect,
    pub code_btn_rect: Rect,
    pub canvas_area: Rect,
}

type CachedNativeImage = (
    graphics::NativePlacementKey,
    u16,
    u16,
    u16,
    u16,
    Arc<Vec<u8>>,
);

pub struct MediaEntry {
    pub kind: MediaKind,
    pub state: Arc<Mutex<MediaLoadState>>,
    pub current_frame: usize,
    pub playing: bool,
    pub last_frame_tick: Instant,
    /// `None` = Fit to viewport; `Some(pct)` = manual zoom percentage (`50..=300`).
    pub zoom_percent: Option<u16>,
    pub pan_x: i32,
    pub pan_y: i32,
    pub checkerboard: bool,
    pub show_info: bool,
    /// Cached anti-aliased resized frame `(frame_index, dst_w, dst_h, image)` for crisp half-block rendering.
    pub cached_scaled: Option<(usize, u32, u32, RgbaImage)>,
    /// Cached lossless PNG payload for Kitty Graphics Protocol rendering.
    pub cached_native: Option<CachedNativeImage>,
}

impl MediaEntry {
    fn new_loading(kind: MediaKind) -> Self {
        Self {
            kind,
            state: Arc::new(Mutex::new(MediaLoadState::Loading)),
            current_frame: 0,
            playing: true,
            last_frame_tick: Instant::now(),
            zoom_percent: None,
            pan_x: 0,
            pan_y: 0,
            checkerboard: matches!(kind, MediaKind::Image | MediaKind::Svg | MediaKind::Gif),
            show_info: true,
            cached_scaled: None,
            cached_native: None,
        }
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.last_frame_tick = Instant::now();
    }

    pub fn step_frame(&mut self, delta: isize) {
        let count = self.frame_count();
        if count <= 1 {
            return;
        }
        self.playing = false;
        let next = (self.current_frame as isize + delta).rem_euclid(count as isize) as usize;
        self.current_frame = next;
        self.last_frame_tick = Instant::now();
    }

    pub fn zoom_in(&mut self) {
        let next = match self.zoom_percent {
            None => 125,
            Some(p) => (p + 25).min(300),
        };
        self.zoom_percent = Some(next);
    }

    pub fn zoom_out(&mut self) {
        let next = match self.zoom_percent {
            None => 75,
            Some(p) => p.saturating_sub(25).max(25),
        };
        self.zoom_percent = Some(next);
    }

    pub fn reset_zoom(&mut self) {
        self.zoom_percent = None;
        self.pan_x = 0;
        self.pan_y = 0;
    }

    pub fn pan(&mut self, dx: i32, dy: i32) {
        self.pan_x = (self.pan_x + dx).clamp(-400, 400);
        self.pan_y = (self.pan_y + dy).clamp(-400, 400);
    }

    pub fn frame_count(&self) -> usize {
        self.state
            .lock()
            .ok()
            .and_then(|guard| match &*guard {
                MediaLoadState::Ready { frames, .. } => Some(frames.len()),
                _ => None,
            })
            .unwrap_or(0)
    }

    pub fn tick_animation(&mut self) -> bool {
        if !self.playing {
            return false;
        }
        let Ok(guard) = self.state.lock() else {
            return false;
        };
        let MediaLoadState::Ready { frames, .. } = &*guard else {
            return false;
        };
        if frames.len() <= 1 {
            return false;
        }
        let idx = self.current_frame.min(frames.len() - 1);
        let delay = Duration::from_millis(u64::from(frames[idx].delay_ms.max(20)));
        if self.last_frame_tick.elapsed() >= delay {
            self.current_frame = (idx + 1) % frames.len();
            self.last_frame_tick = Instant::now();
            return true;
        }
        false
    }
}

/// Core Media Viewer manager handling asynchronous decoding, caching, animation ticks,
/// and toolbar hit-testing for images, SVG, animated GIFs, and video files.
pub struct MediaViewerState {
    pub entries: HashMap<PathBuf, MediaEntry>,
    pub geometry: MediaToolbarGeometry,
    pub native_protocol: graphics::NativeImageProtocol,
    pub pending_native: Vec<graphics::PendingNativeImage>,
    displayed_native_keys: Vec<graphics::NativePlacementKey>,
    dirty: Arc<AtomicBool>,
}

impl Default for MediaViewerState {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaViewerState {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            geometry: MediaToolbarGeometry::default(),
            native_protocol: graphics::NativeImageProtocol::None,
            pending_native: Vec::new(),
            displayed_native_keys: Vec::new(),
            dirty: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn begin_frame(&mut self) {
        self.pending_native.clear();
    }

    pub fn queue_native_image(&mut self, img: graphics::PendingNativeImage) {
        self.pending_native.push(img);
    }

    pub fn flush_native_graphics<W: std::io::Write>(&mut self, out: &mut W) -> std::io::Result<()> {
        if self.native_protocol == graphics::NativeImageProtocol::None {
            return Ok(());
        }
        let next_keys: Vec<_> = self.pending_native.iter().map(|i| i.key.clone()).collect();
        if next_keys == self.displayed_native_keys {
            return Ok(());
        }
        if !self.displayed_native_keys.is_empty() || !next_keys.is_empty() {
            graphics::write_kitty_delete_all(out)?;
        }
        for img in &self.pending_native {
            graphics::write_kitty_image(out, img)?;
        }
        out.flush()?;
        self.displayed_native_keys = next_keys;
        Ok(())
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    /// Ensures `path` is loaded or currently decoding in a background thread.
    pub fn ensure_loaded(&mut self, path: &Path) -> Option<MediaKind> {
        let kind = detect_media_kind(path)?;
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        if self.entries.contains_key(&canonical) {
            return Some(kind);
        }
        self.spawn_load(canonical, kind);
        Some(kind)
    }

    /// Reloads a media file from disk (e.g., after editing and saving an `.svg` file).
    pub fn reload(&mut self, path: &Path) {
        let Some(kind) = detect_media_kind(path) else {
            return;
        };
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.spawn_load(canonical, kind);
    }

    pub fn remove(&mut self, path: &Path) {
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.entries.remove(&canonical);
    }

    #[cfg(test)]
    pub fn get(&self, path: &Path) -> Option<&MediaEntry> {
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.entries.get(&canonical)
    }

    pub fn get_mut(&mut self, path: &Path) -> Option<&mut MediaEntry> {
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.entries.get_mut(&canonical)
    }

    /// Advances animation frames for the currently active media tab (returns `true` if redraw needed).
    pub fn tick_active(&mut self, active_path: Option<&Path>) -> bool {
        let Some(path) = active_path else {
            return false;
        };
        let Some(entry) = self.get_mut(path) else {
            return false;
        };
        entry.tick_animation()
    }

    fn spawn_load(&mut self, canonical: PathBuf, kind: MediaKind) {
        let entry = MediaEntry::new_loading(kind);
        let state_arc = Arc::clone(&entry.state);
        let dirty_arc = Arc::clone(&self.dirty);
        self.entries.insert(canonical.clone(), entry);

        thread::spawn(move || {
            let loaded = load_media_sync(&canonical, kind);
            if let Ok(mut guard) = state_arc.lock() {
                *guard = loaded;
            }
            dirty_arc.store(true, Ordering::Release);
        });
    }
}

pub fn load_media_sync(path: &Path, kind: MediaKind) -> MediaLoadState {
    let file_size_bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let ext_upper = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("MEDIA")
        .to_ascii_uppercase();

    match kind {
        MediaKind::Image => load_raster_image(path, file_size_bytes, ext_upper),
        MediaKind::Gif => load_gif(path, file_size_bytes),
        MediaKind::Svg => load_svg(path, file_size_bytes),
        MediaKind::Video => load_video(path, file_size_bytes, ext_upper),
    }
}

fn downscale_if_huge(img: RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w <= MAX_RASTER_DIM && h <= MAX_RASTER_DIM {
        return img;
    }
    let scale = (MAX_RASTER_DIM as f32 / w.max(h) as f32).min(1.0);
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
}

fn load_raster_image(path: &Path, file_size_bytes: u64, format_label: String) -> MediaLoadState {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) => return MediaLoadState::Error(format!("Cannot read image: {e}")),
    };

    // Animated WebP support (multi-frame WebP plays seamlessly just like GIF).
    if format_label == "WEBP"
        && let Ok(decoder) = WebPDecoder::new(Cursor::new(&bytes))
        && decoder.has_animation()
    {
        let mut frames = Vec::new();
        let mut orig_width = 0u32;
        let mut orig_height = 0u32;
        let mut total_ms = 0u64;
        for frame_res in decoder.into_frames().take(180) {
            let Ok(frame) = frame_res else {
                break;
            };
            let (num, den) = frame.delay().numer_denom_ms();
            let delay_ms = num.checked_div(den).map_or(100, |v| v.clamp(20, 2000));
            total_ms += u64::from(delay_ms);
            let rgba = frame.into_buffer();
            if orig_width == 0 {
                let (w, h) = rgba.dimensions();
                orig_width = w;
                orig_height = h;
            }
            frames.push(MediaFrame {
                image: downscale_if_huge(rgba),
                delay_ms,
            });
        }
        if frames.len() > 1 {
            let frame_count = frames.len();
            let duration_secs = Some(total_ms as f32 / 1000.0);
            return MediaLoadState::Ready {
                frames,
                meta: MediaMetadata {
                    format_label: "WEBP (Animated)".to_string(),
                    orig_width,
                    orig_height,
                    file_size_bytes,
                    frame_count,
                    duration_secs,
                    fps: duration_secs
                        .filter(|&d| d > 0.0)
                        .map(|d| frame_count as f32 / d),
                    codec: None,
                },
            };
        }
    }

    let decoded = match image::load_from_memory(&bytes) {
        Ok(img) => img.to_rgba8(),
        Err(native_err) => {
            // Fallback via ImageMagick (`magick`) for AVIF, HEIC, TIFF, TGA, etc.
            if let Some(magick_bin) = find_binary("magick")
                && let Ok(out) = Command::new(magick_bin)
                    .arg(path)
                    .args(["-resize", "1280x1280>", "png:-"])
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .output()
                && out.status.success()
                && let Ok(img) = image::load_from_memory(&out.stdout)
            {
                img.to_rgba8()
            } else {
                return MediaLoadState::Error(format!(
                    "Failed to decode {format_label}: {native_err}"
                ));
            }
        }
    };
    let (orig_width, orig_height) = decoded.dimensions();
    let img = downscale_if_huge(decoded);
    MediaLoadState::Ready {
        frames: vec![MediaFrame {
            image: img,
            delay_ms: 0,
        }],
        meta: MediaMetadata {
            format_label,
            orig_width,
            orig_height,
            file_size_bytes,
            frame_count: 1,
            duration_secs: None,
            fps: None,
            codec: None,
        },
    }
}

fn load_gif(path: &Path, file_size_bytes: u64) -> MediaLoadState {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) => return MediaLoadState::Error(format!("Cannot read GIF: {e}")),
    };
    let decoder = match GifDecoder::new(Cursor::new(&bytes)) {
        Ok(d) => d,
        Err(e) => return MediaLoadState::Error(format!("Invalid GIF: {e}")),
    };

    let mut frames = Vec::new();
    let mut orig_width = 0u32;
    let mut orig_height = 0u32;
    let mut total_ms = 0u64;

    for frame_res in decoder.into_frames().take(240) {
        let Ok(frame) = frame_res else {
            break;
        };
        let (num, den) = frame.delay().numer_denom_ms();
        let delay_ms = num.checked_div(den).map_or(100, |v| v.clamp(20, 2000));
        total_ms += u64::from(delay_ms);
        let rgba = frame.into_buffer();
        if orig_width == 0 {
            let (w, h) = rgba.dimensions();
            orig_width = w;
            orig_height = h;
        }
        frames.push(MediaFrame {
            image: downscale_if_huge(rgba),
            delay_ms,
        });
    }

    if frames.is_empty() {
        return load_raster_image(path, file_size_bytes, "GIF".to_string());
    }

    let frame_count = frames.len();
    let duration_secs = if frame_count > 1 {
        Some(total_ms as f32 / 1000.0)
    } else {
        None
    };

    MediaLoadState::Ready {
        frames,
        meta: MediaMetadata {
            format_label: "GIF".to_string(),
            orig_width,
            orig_height,
            file_size_bytes,
            frame_count,
            duration_secs,
            fps: duration_secs
                .filter(|&d| d > 0.0)
                .map(|d| frame_count as f32 / d),
            codec: None,
        },
    }
}

fn load_svg(path: &Path, file_size_bytes: u64) -> MediaLoadState {
    // 1. Prefer `rsvg-convert` (fast librsvg rasterizer with full CSS/gradient/viewBox support).
    let png_bytes = find_binary("rsvg-convert").and_then(|bin| {
        Command::new(bin)
            .args(["-w", "640", "--keep-aspect-ratio", "-f", "png"])
            .arg(path)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success() && !o.stdout.is_empty())
            .map(|o| o.stdout)
    });

    // 2. Fallback to ImageMagick (`magick`).
    let png_bytes = png_bytes.or_else(|| {
        let bin = find_binary("magick")?;
        Command::new(bin)
            .args(["-background", "none", "-density", "180"])
            .arg(path)
            .args(["-resize", "640x640>", "png:-"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success() && !o.stdout.is_empty())
            .map(|o| o.stdout)
    });

    let Some(bytes) = png_bytes else {
        return MediaLoadState::Error(
            "SVG preview requires `rsvg-convert` or `magick` in PATH. Press `E` to edit SVG XML source."
                .to_string(),
        );
    };

    let decoded = match image::load_from_memory(&bytes) {
        Ok(img) => img.to_rgba8(),
        Err(e) => return MediaLoadState::Error(format!("SVG rasterization failed: {e}")),
    };
    let (orig_width, orig_height) = decoded.dimensions();
    MediaLoadState::Ready {
        frames: vec![MediaFrame {
            image: decoded,
            delay_ms: 0,
        }],
        meta: MediaMetadata {
            format_label: "SVG".to_string(),
            orig_width,
            orig_height,
            file_size_bytes,
            frame_count: 1,
            duration_secs: None,
            fps: None,
            codec: Some("vector".to_string()),
        },
    }
}

fn load_video(path: &Path, file_size_bytes: u64, format_label: String) -> MediaLoadState {
    let Some(ffmpeg_bin) = find_binary("ffmpeg") else {
        return MediaLoadState::Error(
            "Video preview requires `ffmpeg` in PATH (install via brew/apt/pacman).".to_string(),
        );
    };

    let (mut orig_w, mut orig_h, duration_secs, fps, codec) = probe_video_metadata(path);

    let filter = format!("fps={VIDEO_PREVIEW_FPS},scale=320:-2:flags=bilinear");
    let output = match Command::new(ffmpeg_bin)
        .args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-vf",
            &filter,
            "-frames:v",
            &MAX_VIDEO_FRAMES.to_string(),
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "-",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(o) => o,
        Err(e) => return MediaLoadState::Error(format!("Failed to launch ffmpeg: {e}")),
    };

    if !output.status.success() || output.stdout.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr.trim();
        return MediaLoadState::Error(if msg.is_empty() {
            "ffmpeg could not decode any video frames.".to_string()
        } else {
            format!("ffmpeg error: {msg}")
        });
    }

    let raw_pngs = split_concatenated_pngs(&output.stdout);
    let delay_ms = (1000.0 / VIDEO_PREVIEW_FPS).round() as u32;
    let mut frames = Vec::with_capacity(raw_pngs.len());
    for png in raw_pngs {
        if let Ok(img) = image::load_from_memory(png) {
            let rgba = img.to_rgba8();
            if orig_w == 0 {
                let (w, h) = rgba.dimensions();
                orig_w = w;
                orig_h = h;
            }
            frames.push(MediaFrame {
                image: rgba,
                delay_ms,
            });
        }
    }

    if frames.is_empty() {
        return MediaLoadState::Error("No decodable PNG frames returned by ffmpeg.".to_string());
    }

    let frame_count = frames.len();
    MediaLoadState::Ready {
        frames,
        meta: MediaMetadata {
            format_label,
            orig_width: orig_w,
            orig_height: orig_h,
            file_size_bytes,
            frame_count,
            duration_secs: duration_secs.or(Some(frame_count as f32 / VIDEO_PREVIEW_FPS)),
            fps: fps.or(Some(VIDEO_PREVIEW_FPS)),
            codec,
        },
    }
}

fn probe_video_metadata(path: &Path) -> (u32, u32, Option<f32>, Option<f32>, Option<String>) {
    let Some(ffprobe_bin) = find_binary("ffprobe") else {
        return (0, 0, None, None, None);
    };
    let Ok(out) = Command::new(ffprobe_bin)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,codec_name,r_frame_rate:format=duration",
            "-of",
            "default=noprint_wrappers=1",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return (0, 0, None, None, None);
    };
    if !out.status.success() {
        return (0, 0, None, None, None);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut w = 0u32;
    let mut h = 0u32;
    let mut duration = None;
    let mut fps = None;
    let mut codec = None;

    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim() {
            "width" => w = v.parse().unwrap_or(0),
            "height" => h = v.parse().unwrap_or(0),
            "duration" => duration = v.parse::<f32>().ok().filter(|d| *d > 0.0),
            "codec_name" if !v.is_empty() => codec = Some(v.to_string()),
            "r_frame_rate" => {
                if let Some((n, d)) = v.split_once('/')
                    && let (Ok(nf), Ok(df)) = (n.parse::<f32>(), d.parse::<f32>())
                    && df > 0.0
                {
                    fps = Some(nf / df);
                }
            }
            _ => {}
        }
    }
    (w, h, duration, fps, codec)
}

/// Splits a stream of concatenated PNG images (`ffmpeg -f image2pipe -vcodec png -`) by PNG signature.
fn split_concatenated_pngs(buf: &[u8]) -> Vec<&[u8]> {
    const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut starts = Vec::new();
    let mut i = 0;
    while i + PNG_SIG.len() <= buf.len() {
        if buf[i..i + PNG_SIG.len()] == PNG_SIG {
            starts.push(i);
            i += PNG_SIG.len();
        } else {
            i += 1;
        }
    }
    let mut slices = Vec::with_capacity(starts.len());
    for (idx, &start) in starts.iter().enumerate() {
        let end = starts.get(idx + 1).copied().unwrap_or(buf.len());
        if end > start {
            slices.push(&buf[start..end]);
        }
    }
    slices
}

pub fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    if bytes as f64 >= MB {
        format!("{:.2} MB", bytes as f64 / MB)
    } else if bytes as f64 >= KB {
        format!("{:.1} KB", bytes as f64 / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame, Rgba};

    #[test]
    fn detects_all_supported_media_extensions_and_ignores_code() {
        assert_eq!(
            detect_media_kind(Path::new("hero.png")),
            Some(MediaKind::Image)
        );
        assert_eq!(
            detect_media_kind(Path::new("photo.JPEG")),
            Some(MediaKind::Image)
        );
        assert_eq!(
            detect_media_kind(Path::new("cap.webp")),
            Some(MediaKind::Image)
        );
        assert_eq!(
            detect_media_kind(Path::new("logo.svg")),
            Some(MediaKind::Svg)
        );
        assert_eq!(
            detect_media_kind(Path::new("demo.gif")),
            Some(MediaKind::Gif)
        );
        assert_eq!(
            detect_media_kind(Path::new("clip.mp4")),
            Some(MediaKind::Video)
        );
        assert_eq!(
            detect_media_kind(Path::new("rec.webm")),
            Some(MediaKind::Video)
        );
        assert_eq!(detect_media_kind(Path::new("main.rs")), None);
        assert_eq!(detect_media_kind(Path::new("Vault.sol")), None);
    }

    #[test]
    fn loads_png_and_multiframe_gif_cleanly() {
        let dir =
            std::env::temp_dir().join(format!("nimodo_media_unit_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);

        // 1. Write & decode a PNG image.
        let png_path = dir.join("sample.png");
        let img = RgbaImage::from_pixel(16, 12, Rgba([122, 162, 247, 255]));
        img.save(&png_path).expect("save png");

        match load_media_sync(&png_path, MediaKind::Image) {
            MediaLoadState::Ready { frames, meta } => {
                assert_eq!(frames.len(), 1);
                assert_eq!(meta.orig_width, 16);
                assert_eq!(meta.orig_height, 12);
                assert_eq!(meta.format_label, "PNG");
            }
            other => panic!("expected Ready PNG, got {other:?}"),
        }

        // 2. Write & decode a 3-frame animated GIF.
        let gif_path = dir.join("anim.gif");
        {
            let file = fs::File::create(&gif_path).expect("create gif");
            let mut enc = GifEncoder::new(file);
            for c in [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]] {
                let buf = RgbaImage::from_pixel(8, 8, Rgba(c));
                let frame = Frame::from_parts(buf, 0, 0, Delay::from_numer_denom_ms(80, 1));
                enc.encode_frame(frame).expect("encode gif frame");
            }
        }

        match load_media_sync(&gif_path, MediaKind::Gif) {
            MediaLoadState::Ready { frames, meta } => {
                assert_eq!(frames.len(), 3);
                assert_eq!(meta.frame_count, 3);
                assert_eq!(meta.format_label, "GIF");
            }
            other => panic!("expected Ready GIF, got {other:?}"),
        }

        // 3. Test SVG rasterization on real repo logo if rsvg-convert/magick exists.
        let svg_path = dir.join("icon.svg");
        fs::write(
            &svg_path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" fill="#191D2E"/><rect x="16" y="16" width="32" height="32" fill="#FFFFFF"/></svg>"##,
        )
        .expect("write svg");
        if find_binary("rsvg-convert").is_some() || find_binary("magick").is_some() {
            match load_media_sync(&svg_path, MediaKind::Svg) {
                MediaLoadState::Ready { frames, meta } => {
                    assert_eq!(frames.len(), 1);
                    assert!(meta.orig_width >= 64);
                    assert_eq!(meta.format_label, "SVG");
                }
                other => panic!("expected Ready SVG, got {other:?}"),
            }
        }

        // 4. Test real MP4 video decoding when `ffmpeg` is available on PATH.
        if let Some(ffmpeg_bin) = find_binary("ffmpeg") {
            let mp4_path = dir.join("clip.mp4");
            let status = Command::new(ffmpeg_bin)
                .args([
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=0x7aa2f7:s=64x48:d=0.4",
                    "-r",
                    "10",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&mp4_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if status.is_ok_and(|s| s.success()) {
                match load_media_sync(&mp4_path, MediaKind::Video) {
                    MediaLoadState::Ready { frames, meta } => {
                        assert!(!frames.is_empty());
                        assert_eq!(meta.format_label, "MP4");
                        assert!(meta.orig_width >= 64);
                    }
                    other => panic!("expected Ready MP4 video, got {other:?}"),
                }
            }
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn splits_concatenated_png_stream_accurately() {
        let mut stream = Vec::new();
        for color in [[255, 0, 0, 255], [0, 255, 0, 255]] {
            let img = RgbaImage::from_pixel(4, 4, Rgba(color));
            let mut cur = Cursor::new(Vec::new());
            img.write_to(&mut cur, image::ImageFormat::Png)
                .expect("png");
            stream.extend_from_slice(&cur.into_inner());
        }
        let parts = split_concatenated_pngs(&stream);
        assert_eq!(parts.len(), 2);
        for p in parts {
            assert!(image::load_from_memory(p).is_ok());
        }
    }
}
