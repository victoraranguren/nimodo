use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;

use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::imageops::FilterType as ResizeFilterType;
use image::{ExtendedColorType, ImageEncoder, RgbaImage};
use ratatui::layout::Rect;

const KITTY_CHUNK_SIZE: usize = 4096;
const MAX_KITTY_DIM: u32 = 3840;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NativeImageProtocol {
    #[default]
    None,
    Kitty,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativePlacementKey {
    pub path: PathBuf,
    pub frame_idx: usize,
    pub area: Rect,
    pub zoom_percent: Option<u16>,
    pub pan_x: i32,
    pub pan_y: i32,
    pub checkerboard: bool,
    pub bg_rgb: (u8, u8, u8),
}

#[derive(Debug, Clone)]
pub struct PendingNativeImage {
    pub id: u32,
    pub key: NativePlacementKey,
    pub col: u16,
    pub row: u16,
    pub cols: u16,
    pub rows: u16,
    pub png_bytes: Arc<Vec<u8>>,
}

/// Detects whether the hosting terminal supports the Kitty Graphics Protocol.
pub fn detect_native_protocol() -> NativeImageProtocol {
    if let Ok(val) = std::env::var("NIMODO_IMAGE_PROTOCOL") {
        match val.trim().to_ascii_lowercase().as_str() {
            "halfblock" | "none" | "off" => return NativeImageProtocol::None,
            "kitty" | "native" | "hd" => return NativeImageProtocol::Kitty,
            _ => {}
        }
    }

    if std::env::var_os("KONSOLE_VERSION").is_some()
        || std::env::var_os("KITTY_WINDOW_ID").is_some()
    {
        return NativeImageProtocol::Kitty;
    }

    if let Ok(term) = std::env::var("TERM") {
        let lower = term.to_ascii_lowercase();
        if lower.contains("kitty") || lower.contains("ghostty") {
            return NativeImageProtocol::Kitty;
        }
    }

    if let Ok(prog) = std::env::var("TERM_PROGRAM") {
        let lower = prog.to_ascii_lowercase();
        if lower == "wezterm" || lower == "ghostty" || lower == "kitty" || lower == "konsole" {
            return NativeImageProtocol::Kitty;
        }
    }

    NativeImageProtocol::None
}

/// Queries the pixel dimensions of a single terminal cell via `TIOCGWINSZ`.
pub fn terminal_cell_pixels() -> (u32, u32) {
    #[cfg(unix)]
    {
        let mut ws = libc::winsize {
            ws_row: 0,
            ws_col: 0,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let ret = unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut ws) };
        if ret == 0 && ws.ws_xpixel > 0 && ws.ws_ypixel > 0 && ws.ws_col > 0 && ws.ws_row > 0 {
            let cw = (ws.ws_xpixel / ws.ws_col).clamp(4, 64) as u32;
            let ch = (ws.ws_ypixel / ws.ws_row).clamp(8, 128) as u32;
            return (cw, ch);
        }
    }
    (10, 20)
}

/// Prepares a lossless PNG payload sized to real terminal pixels with exact aspect ratio.
/// Smaller images in Fit mode remain at 1:1 original pixels without upscaling blur.
#[allow(clippy::too_many_arguments)]
pub fn prepare_kitty_png(
    img: &RgbaImage,
    area: Rect,
    zoom_percent: Option<u16>,
    pan_x: i32,
    pan_y: i32,
    checkerboard: bool,
    bg_rgb: (u8, u8, u8),
    cell_px: (u32, u32),
) -> Option<(u16, u16, u16, u16, Vec<u8>)> {
    let (src_w, src_h) = img.dimensions();
    if area.width == 0 || area.height == 0 || src_w == 0 || src_h == 0 {
        return None;
    }

    let cell_w = cell_px.0.max(1);
    let cell_h = cell_px.1.max(1);
    let avail_px_w = u32::from(area.width) * cell_w;
    let avail_px_h = u32::from(area.height) * cell_h;

    let fit_scale = (avail_px_w as f32 / src_w as f32).min(avail_px_h as f32 / src_h as f32);
    let scale = match zoom_percent {
        None => fit_scale.min(1.0),
        Some(pct) => fit_scale * (f32::from(pct) / 100.0),
    };

    let dst_w = ((src_w as f32 * scale).round() as u32).clamp(1, MAX_KITTY_DIM);
    let dst_h = ((src_h as f32 * scale).round() as u32).clamp(1, MAX_KITTY_DIM);

    let scaled = if dst_w == src_w && dst_h == src_h {
        img.clone()
    } else {
        image::imageops::resize(img, dst_w, dst_h, ResizeFilterType::Lanczos3)
    };

    let mut out_img = if dst_w > avail_px_w || dst_h > avail_px_h {
        let crop_w = dst_w.min(avail_px_w);
        let crop_h = dst_h.min(avail_px_h);
        let max_ox = dst_w.saturating_sub(crop_w) as i32;
        let max_oy = dst_h.saturating_sub(crop_h) as i32;
        let ox = ((max_ox / 2) - pan_x.saturating_mul(cell_w as i32)).clamp(0, max_ox) as u32;
        let oy = ((max_oy / 2) - pan_y.saturating_mul(cell_h as i32)).clamp(0, max_oy) as u32;
        image::imageops::crop_imm(&scaled, ox, oy, crop_w, crop_h).to_image()
    } else {
        scaled
    };

    let has_transparency = out_img.pixels().any(|p| p.0[3] < 255);
    if has_transparency {
        for (x, y, px) in out_img.enumerate_pixels_mut() {
            let a = u16::from(px.0[3]);
            if a == 255 {
                continue;
            }
            let back = if checkerboard {
                if ((x / 8) + (y / 8)).is_multiple_of(2) {
                    (46u8, 52u8, 66u8)
                } else {
                    (32u8, 36u8, 48u8)
                }
            } else {
                bg_rgb
            };
            if a == 0 {
                px.0 = [back.0, back.1, back.2, 255];
            } else {
                let inv = 255 - a;
                px.0 = [
                    ((u16::from(px.0[0]) * a + u16::from(back.0) * inv) / 255) as u8,
                    ((u16::from(px.0[1]) * a + u16::from(back.1) * inv) / 255) as u8,
                    ((u16::from(px.0[2]) * a + u16::from(back.2) * inv) / 255) as u8,
                    255,
                ];
            }
        }
    }

    let (out_w, out_h) = out_img.dimensions();
    let mut bytes = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, PngFilterType::Sub);
    encoder
        .write_image(out_img.as_raw(), out_w, out_h, ExtendedColorType::Rgba8)
        .ok()?;

    let cols = out_w.div_ceil(cell_w).clamp(1, u32::from(area.width)) as u16;
    let rows = out_h.div_ceil(cell_h).clamp(1, u32::from(area.height)) as u16;
    let col = area.x + area.width.saturating_sub(cols) / 2;
    let row = area.y + area.height.saturating_sub(rows) / 2;

    Some((col, row, cols, rows, bytes))
}

/// Standard RFC 4648 base64 encoder.
pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut chunks = input.chunks_exact(3);
    for chunk in chunks.by_ref() {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push(TABLE[(n & 0x3F) as usize] as char);
    }
    let rem = chunks.remainder();
    if rem.len() == 1 {
        let n = u32::from(rem[0]) << 16;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem.len() == 2 {
        let n = (u32::from(rem[0]) << 16) | (u32::from(rem[1]) << 8);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push('=');
    }
    out
}

/// Clears all Kitty graphics placements from the terminal.
pub fn write_kitty_delete_all<W: Write>(w: &mut W) -> io::Result<()> {
    w.write_all(b"\x1B_Ga=d,d=A,q=2\x1B\\")?;
    w.flush()
}

/// Emits a chunked Kitty Graphics Protocol PNG transmission (`f=100`, `a=T`).
pub fn write_kitty_image<W: Write>(w: &mut W, img: &PendingNativeImage) -> io::Result<()> {
    let encoded = encode_base64(&img.png_bytes);
    let b64 = encoded.as_bytes();
    write!(w, "\x1B[s\x1B[{};{}H", img.row + 1, img.col + 1)?;

    if b64.is_empty() {
        write!(
            w,
            "\x1B_Ga=T,f=100,i={},c={},r={},C=1,q=2,m=0;\x1B\\",
            img.id, img.cols, img.rows
        )?;
    } else {
        let total_chunks = b64.len().div_ceil(KITTY_CHUNK_SIZE);
        for (idx, chunk) in b64.chunks(KITTY_CHUNK_SIZE).enumerate() {
            let more = u8::from(idx + 1 < total_chunks);
            let chunk_str = std::str::from_utf8(chunk).unwrap_or("");
            if idx == 0 {
                write!(
                    w,
                    "\x1B_Ga=T,f=100,i={},c={},r={},C=1,q=2,m={more};{chunk_str}\x1B\\",
                    img.id, img.cols, img.rows
                )?;
            } else {
                write!(w, "\x1B_Gm={more},q=2;{chunk_str}\x1B\\")?;
            }
        }
    }

    w.write_all(b"\x1B[u")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn encodes_base64_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn prepares_original_small_png_and_scales_large_image() {
        let small = RgbaImage::from_pixel(16, 16, Rgba([200, 100, 50, 255]));
        let area = Rect::new(2, 3, 60, 20);
        let (col, row, cols, rows, png) =
            prepare_kitty_png(&small, area, None, 0, 0, false, (30, 34, 42), (10, 20))
                .expect("small png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(cols <= area.width && rows <= area.height);
        assert!(col >= area.x && row >= area.y);
        let decoded = image::load_from_memory(&png).expect("decode small png");
        assert_eq!((decoded.width(), decoded.height()), (16, 16));

        let large = RgbaImage::from_pixel(2400, 1600, Rgba([40, 120, 220, 255]));
        let (_, _, lcols, lrows, lpng) =
            prepare_kitty_png(&large, area, None, 0, 0, false, (30, 34, 42), (10, 20))
                .expect("large png");
        assert!(lpng.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(lcols <= area.width && lrows <= area.height);
        let ldecoded = image::load_from_memory(&lpng).expect("decode large png");
        assert!(ldecoded.width() <= u32::from(area.width) * 10);
        assert!(ldecoded.height() <= u32::from(area.height) * 20);
    }

    #[test]
    fn emits_chunked_kitty_escape_sequences_and_delete() {
        let payload = vec![0xABu8; 5000];
        let img = PendingNativeImage {
            id: 1,
            key: NativePlacementKey {
                path: PathBuf::from("test.png"),
                frame_idx: 0,
                area: Rect::new(5, 4, 40, 15),
                zoom_percent: None,
                pan_x: 0,
                pan_y: 0,
                checkerboard: false,
                bg_rgb: (30, 34, 42),
            },
            col: 5,
            row: 4,
            cols: 20,
            rows: 10,
            png_bytes: Arc::new(payload),
        };
        let mut buf = Vec::new();
        write_kitty_image(&mut buf, &img).expect("write image");
        let s = String::from_utf8(buf).expect("ascii kitty seq");
        assert!(s.starts_with("\x1B[s\x1B[5;6H"));
        assert!(s.contains("\x1B_Ga=T,f=100,i=1,c=20,r=10,C=1,q=2,m=1;"));
        assert!(s.contains("\x1B_Gm=0,q=2;"));
        assert!(s.ends_with("\x1B[u"));

        let mut del = Vec::new();
        write_kitty_delete_all(&mut del).expect("delete");
        assert_eq!(del, b"\x1B_Ga=d,d=A,q=2\x1B\\");
    }
}
