use std::path::Path;
use std::sync::Arc;

use image::RgbaImage;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::core::theme::Theme;
use crate::features::media_viewer::graphics::{
    NativePlacementKey, PendingNativeImage, prepare_kitty_png, terminal_cell_pixels,
};
use crate::features::media_viewer::{
    MediaEntry, MediaKind, MediaLoadState, MediaMetadata, MediaToolbarGeometry, format_file_size,
};

/// Renders the integrated Media Viewer for Images, SVGs, Animated GIFs, and Videos.
/// Uses the native Kitty Graphics Protocol (`f=100` lossless PNG) when supported,
/// falling back cleanly to TrueColor half-blocks (`▀`) on classic terminals.
#[allow(clippy::too_many_arguments)]
pub fn render_media_viewer(
    frame: &mut Frame,
    area: Rect,
    entry: &mut MediaEntry,
    path: &Path,
    file_name: &str,
    theme: &Theme,
    use_native_kitty: bool,
    native_id: u32,
) -> (MediaToolbarGeometry, Option<PendingNativeImage>) {
    let mut geom = MediaToolbarGeometry::default();
    let mut pending_native = None;
    if area.width < 10 || area.height < 4 {
        return (geom, None);
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(2),
            Constraint::Length(if entry.show_info { 1 } else { 0 }),
        ])
        .split(area);

    let toolbar_area = chunks[0];
    let canvas_area = chunks[1];
    let footer_area = chunks[2];
    geom.canvas_area = canvas_area;

    render_toolbar(frame, toolbar_area, entry, file_name, theme, &mut geom);

    let state_arc = Arc::clone(&entry.state);
    let Ok(guard) = state_arc.lock() else {
        return (geom, None);
    };

    match &*guard {
        MediaLoadState::Loading => {
            render_centered_message(
                frame,
                canvas_area,
                &format!("Loading {} preview for {file_name}...", entry.kind.label()),
                theme.accent,
                theme,
            );
            if entry.show_info {
                render_footer_text(
                    frame,
                    footer_area,
                    &format!(" {} · Decoding in background...", entry.kind.label()),
                    theme,
                );
            }
        }
        MediaLoadState::Error(err) => {
            render_centered_message(frame, canvas_area, err, theme.git_deleted, theme);
            if entry.show_info {
                let hint = if entry.kind == MediaKind::Svg {
                    " Press E to open SVG XML source editor"
                } else {
                    " Media preview unavailable for this file"
                };
                render_footer_text(frame, footer_area, hint, theme);
            }
        }
        MediaLoadState::Ready { frames, meta } => {
            let frame_idx = entry.current_frame.min(frames.len().saturating_sub(1));
            if let Some(active_frame) = frames.get(frame_idx) {
                if use_native_kitty {
                    frame.render_widget(
                        Paragraph::new("").style(Style::default().bg(theme.bg)),
                        canvas_area,
                    );
                    let bg_rgb = color_to_rgb(theme.bg, (30, 34, 42));
                    let key = NativePlacementKey {
                        path: path.to_path_buf(),
                        frame_idx,
                        area: canvas_area,
                        zoom_percent: entry.zoom_percent,
                        pan_x: entry.pan_x,
                        pan_y: entry.pan_y,
                        checkerboard: entry.checkerboard,
                        bg_rgb,
                    };
                    let cached = entry
                        .cached_native
                        .as_ref()
                        .filter(|(k, _, _, _, _, _)| k == &key)
                        .map(|(_, col, row, cols, rows, bytes)| {
                            (*col, *row, *cols, *rows, Arc::clone(bytes))
                        });
                    let prepared = cached.or_else(|| {
                        let (col, row, cols, rows, png) = prepare_kitty_png(
                            &active_frame.image,
                            canvas_area,
                            entry.zoom_percent,
                            entry.pan_x,
                            entry.pan_y,
                            entry.checkerboard,
                            bg_rgb,
                            terminal_cell_pixels(),
                        )?;
                        let arc = Arc::new(png);
                        entry.cached_native =
                            Some((key.clone(), col, row, cols, rows, Arc::clone(&arc)));
                        Some((col, row, cols, rows, arc))
                    });
                    if let Some((col, row, cols, rows, png_bytes)) = prepared {
                        pending_native = Some(PendingNativeImage {
                            id: native_id,
                            key,
                            col,
                            row,
                            cols,
                            rows,
                            png_bytes,
                        });
                    } else {
                        render_halfblock_canvas(
                            frame,
                            canvas_area,
                            &active_frame.image,
                            frame_idx,
                            entry,
                            theme,
                        );
                    }
                } else {
                    render_halfblock_canvas(
                        frame,
                        canvas_area,
                        &active_frame.image,
                        frame_idx,
                        entry,
                        theme,
                    );
                }
            }
            if entry.show_info {
                render_metadata_footer(
                    frame,
                    footer_area,
                    entry,
                    meta,
                    frames.len(),
                    use_native_kitty,
                    theme,
                );
            }
        }
    }

    (geom, pending_native)
}

fn render_toolbar(
    frame: &mut Frame,
    area: Rect,
    entry: &MediaEntry,
    file_name: &str,
    theme: &Theme,
    geom: &mut MediaToolbarGeometry,
) {
    // Fill background cleanly.
    frame.render_widget(
        Paragraph::new(" ".repeat(area.width as usize))
            .style(Style::default().bg(theme.bg_tab_bar)),
        area,
    );

    let mut x = area.x;
    let right_limit = area.x + area.width;

    // Kind badge + filename.
    let badge = format!(" {} ", entry.kind.label());
    let badge_w = badge.chars().count() as u16;
    if x + badge_w <= right_limit {
        let badge_bg = match entry.kind {
            MediaKind::Image => theme.accent,
            MediaKind::Svg => theme.accent_secondary,
            MediaKind::Gif => theme.git_added,
            MediaKind::Video => theme.git_modified,
        };
        frame.render_widget(
            Paragraph::new(Span::styled(
                badge,
                Style::default()
                    .fg(theme.fg_status_accent)
                    .bg(badge_bg)
                    .add_modifier(Modifier::BOLD),
            )),
            Rect::new(x, area.y, badge_w, 1),
        );
        x += badge_w;
    }

    let name_txt = format!(" {file_name}  ");
    let name_w = (name_txt.chars().count() as u16).min(right_limit.saturating_sub(x));
    if name_w > 0 {
        let clipped: String = name_txt.chars().take(name_w as usize).collect();
        frame.render_widget(
            Paragraph::new(Span::styled(
                clipped,
                Style::default().fg(theme.fg).bg(theme.bg_tab_bar),
            )),
            Rect::new(x, area.y, name_w, 1),
        );
    }

    // Build right-aligned clickable buttons.
    let zoom_label = match entry.zoom_percent {
        None => " Fit ".to_string(),
        Some(p) => format!(" {p}% "),
    };
    let grid_label = if entry.checkerboard {
        " ▦ Grid:ON "
    } else {
        " ▦ Grid:OFF "
    };

    let mut btns: Vec<(&str, String, Color, Color)> = Vec::new();
    if entry.kind.is_animated_capable() || entry.frame_count() > 1 {
        let play_txt = if entry.playing {
            " ⏸ Pause "
        } else {
            " ▶ Play "
        };
        btns.push((
            "play",
            play_txt.to_string(),
            theme.fg_status_accent,
            theme.git_added,
        ));
        btns.push((
            "prev",
            " ◀ ".to_string(),
            theme.fg,
            theme.bg_status_secondary,
        ));
        btns.push((
            "next",
            " ▶ ".to_string(),
            theme.fg,
            theme.bg_status_secondary,
        ));
    }
    btns.push((
        "zout",
        " - ".to_string(),
        theme.fg,
        theme.bg_status_secondary,
    ));
    btns.push(("zrst", zoom_label, theme.accent, theme.bg_status_secondary));
    btns.push((
        "zin",
        " + ".to_string(),
        theme.fg,
        theme.bg_status_secondary,
    ));
    btns.push((
        "grid",
        grid_label.to_string(),
        if entry.checkerboard {
            theme.accent
        } else {
            theme.fg_dim
        },
        theme.bg_tab_bar,
    ));
    if entry.kind == MediaKind::Svg {
        btns.push((
            "code",
            " </> Code (E) ".to_string(),
            theme.fg_status_accent,
            theme.accent_secondary,
        ));
    }

    let total_btn_w: u16 = btns
        .iter()
        .map(|(_, lbl, _, _)| lbl.chars().count() as u16 + 1)
        .sum();
    if area.width <= total_btn_w + badge_w + 4 {
        return;
    }

    let mut bx = right_limit - total_btn_w;
    for (id, label, fg, bg) in btns {
        let w = label.chars().count() as u16;
        let rect = Rect::new(bx, area.y, w, 1);
        match id {
            "play" => geom.play_btn_rect = rect,
            "prev" => geom.prev_btn_rect = rect,
            "next" => geom.next_btn_rect = rect,
            "zout" => geom.zoom_out_rect = rect,
            "zrst" => geom.zoom_reset_rect = rect,
            "zin" => geom.zoom_in_rect = rect,
            "grid" => geom.grid_btn_rect = rect,
            "code" => geom.code_btn_rect = rect,
            _ => {}
        }
        frame.render_widget(
            Paragraph::new(Span::styled(
                label,
                Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
            )),
            rect,
        );
        bx += w + 1;
    }
}

fn render_halfblock_canvas(
    frame: &mut Frame,
    area: Rect,
    img: &RgbaImage,
    frame_idx: usize,
    entry: &mut MediaEntry,
    theme: &Theme,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let (src_w, src_h) = img.dimensions();
    if src_w == 0 || src_h == 0 {
        return;
    }

    // Half-block grid: each terminal cell = 1 pixel wide x 2 pixels tall.
    let max_px_w = u32::from(area.width);
    let max_px_h = u32::from(area.height) * 2;

    let fit_scale = (max_px_w as f32 / src_w as f32).min(max_px_h as f32 / src_h as f32);
    let scale = match entry.zoom_percent {
        None => fit_scale,
        Some(pct) => fit_scale * (f32::from(pct) / 100.0),
    };

    let dst_w = ((src_w as f32 * scale).round() as u32).clamp(1, 1024);
    let dst_h = ((src_h as f32 * scale).round() as u32).clamp(2, 1024);

    // Use cached Triangle-filtered downsampling so images/SVGs render crisply without jagged aliasing.
    let cache_valid = entry
        .cached_scaled
        .as_ref()
        .is_some_and(|(fi, cw, ch, _)| *fi == frame_idx && *cw == dst_w && *ch == dst_h);
    if !cache_valid {
        let resized =
            image::imageops::resize(img, dst_w, dst_h, image::imageops::FilterType::Triangle);
        entry.cached_scaled = Some((frame_idx, dst_w, dst_h, resized));
    }
    let scaled_img = entry.cached_scaled.as_ref().map_or(img, |(_, _, _, im)| im);

    let bg_rgb = color_to_rgb(theme.bg, (30, 34, 42));
    let mut lines: Vec<Line> = Vec::with_capacity(area.height as usize);

    // Center the scaled image inside the half-block viewport, applying pan offset.
    let offset_x = (max_px_w as i32 - dst_w as i32) / 2 + entry.pan_x;
    let offset_y = (max_px_h as i32 - dst_h as i32) / 2 + entry.pan_y;

    for row in 0..area.height {
        let py_top = i32::from(row) * 2;
        let py_bot = py_top + 1;
        let mut spans: Vec<Span> = Vec::with_capacity(area.width as usize);
        let mut run = String::new();
        let mut cur_style: Option<Style> = None;

        for col in 0..area.width {
            let px = i32::from(col);
            let top_in = px >= offset_x
                && px < offset_x + dst_w as i32
                && py_top >= offset_y
                && py_top < offset_y + dst_h as i32;
            let bot_in = px >= offset_x
                && px < offset_x + dst_w as i32
                && py_bot >= offset_y
                && py_bot < offset_y + dst_h as i32;

            let (ch, style) = if !top_in && !bot_in {
                (' ', Style::default().bg(theme.bg))
            } else {
                let top_c = if top_in {
                    sample_pixel(
                        scaled_img,
                        (px - offset_x) as u32,
                        (py_top - offset_y) as u32,
                        entry.checkerboard,
                        bg_rgb,
                    )
                } else {
                    bg_rgb
                };
                let bot_c = if bot_in {
                    sample_pixel(
                        scaled_img,
                        (px - offset_x) as u32,
                        (py_bot - offset_y) as u32,
                        entry.checkerboard,
                        bg_rgb,
                    )
                } else {
                    bg_rgb
                };
                (
                    '▀',
                    Style::default()
                        .fg(Color::Rgb(top_c.0, top_c.1, top_c.2))
                        .bg(Color::Rgb(bot_c.0, bot_c.1, bot_c.2)),
                )
            };

            if cur_style == Some(style) {
                run.push(ch);
            } else {
                if let Some(prev) = cur_style {
                    spans.push(Span::styled(std::mem::take(&mut run), prev));
                }
                cur_style = Some(style);
                run.push(ch);
            }
        }
        if let Some(prev) = cur_style {
            spans.push(Span::styled(run, prev));
        }
        lines.push(Line::from(spans));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg)),
        area,
    );
}

fn sample_pixel(
    img: &RgbaImage,
    dx: u32,
    dy: u32,
    checkerboard: bool,
    bg_rgb: (u8, u8, u8),
) -> (u8, u8, u8) {
    let (w, h) = img.dimensions();
    let p = img.get_pixel(dx.min(w - 1), dy.min(h - 1)).0;
    let a = u16::from(p[3]);
    if a == 255 {
        return (p[0], p[1], p[2]);
    }
    let back = if checkerboard {
        if ((dx / 2) + (dy / 2)).is_multiple_of(2) {
            (46u8, 52u8, 66u8)
        } else {
            (32u8, 36u8, 48u8)
        }
    } else {
        bg_rgb
    };
    if a == 0 {
        return back;
    }
    let inv = 255 - a;
    let r = ((u16::from(p[0]) * a + u16::from(back.0) * inv) / 255) as u8;
    let g = ((u16::from(p[1]) * a + u16::from(back.1) * inv) / 255) as u8;
    let b = ((u16::from(p[2]) * a + u16::from(back.2) * inv) / 255) as u8;
    (r, g, b)
}

fn render_metadata_footer(
    frame: &mut Frame,
    area: Rect,
    entry: &MediaEntry,
    meta: &MediaMetadata,
    loaded_frames: usize,
    use_native_kitty: bool,
    theme: &Theme,
) {
    let size_txt = format_file_size(meta.file_size_bytes);
    let codec_txt = meta
        .codec
        .as_deref()
        .map(|c| format!(" ({c})"))
        .unwrap_or_default();
    let mode_txt = if use_native_kitty { " · HD" } else { "" };

    let timeline = if loaded_frames > 1 {
        let cur = entry.current_frame.min(loaded_frames - 1);
        let total = meta.frame_count.max(loaded_frames);
        let bar_w = 14usize;
        let filled = ((cur + 1) * bar_w) / total;
        let bar = format!(
            "[{}{}]",
            "━".repeat(filled),
            "─".repeat(bar_w.saturating_sub(filled))
        );
        let dur_txt = meta
            .duration_secs
            .map(|d| format!(" · {d:.1}s"))
            .unwrap_or_default();
        let fps_txt = meta
            .fps
            .map(|f| format!(" · {f:.0}fps"))
            .unwrap_or_default();
        format!(
            "  {bar} Frame {}/{total}{dur_txt}{fps_txt}  •  Space: Play/Pause  ←/→: Step",
            cur + 1
        )
    } else if entry.kind == MediaKind::Svg {
        "  •  E: Toggle SVG Code  •  +/-: Zoom  •  G: Grid".to_string()
    } else {
        "  •  +/-: Zoom  •  0: Fit  •  Arrows: Pan  •  G: Transparency Grid".to_string()
    };

    let full = format!(
        " {}{codec_txt}{mode_txt} · {}×{} px · {size_txt}{timeline} ",
        meta.format_label, meta.orig_width, meta.orig_height
    );
    render_footer_text(frame, area, &full, theme);
}

fn render_footer_text(frame: &mut Frame, area: Rect, text: &str, theme: &Theme) {
    let clipped: String = text.chars().take(area.width as usize).collect();
    frame.render_widget(
        Paragraph::new(Span::styled(
            clipped,
            Style::default().fg(theme.fg_dim).bg(theme.bg_tab_bar),
        ))
        .style(Style::default().bg(theme.bg_tab_bar)),
        area,
    );
}

fn render_centered_message(frame: &mut Frame, area: Rect, message: &str, fg: Color, theme: &Theme) {
    frame.render_widget(
        Paragraph::new("").style(Style::default().bg(theme.bg)),
        area,
    );
    let y = area.y + area.height / 2;
    let w = area.width as usize;
    let trimmed: String = message.chars().take(w.saturating_sub(4)).collect();
    let pad = w.saturating_sub(trimmed.chars().count()) / 2;
    frame.render_widget(
        Paragraph::new(Span::styled(
            format!("{}{trimmed}", " ".repeat(pad)),
            Style::default()
                .fg(fg)
                .bg(theme.bg)
                .add_modifier(Modifier::BOLD),
        )),
        Rect::new(area.x, y, area.width, 1),
    );
}

fn color_to_rgb(color: Color, fallback: (u8, u8, u8)) -> (u8, u8, u8) {
    match color {
        Color::Rgb(r, g, b) => (r, g, b),
        _ => fallback,
    }
}
