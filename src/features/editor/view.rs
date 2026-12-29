use std::collections::HashMap;
use std::path::Path;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::core::theme::Theme;
use crate::features::blockchain::InlineWeb3Lens;
use crate::features::diagnostics::{Diagnostic, Severity};
use crate::features::editor::buffer::Position;
use crate::features::editor::highlight::StyledSegment;
use crate::features::editor::{EditorState, TabHit, WelcomeAction};
use crate::features::git::{GitBlameInfo, GitLineDiff};
use crate::features::media_viewer::MediaViewerState;
use crate::features::media_viewer::graphics::NativeImageProtocol;
use crate::features::media_viewer::view::render_media_viewer;
use crate::shared::icon_theme::VsCodeIconTheme;
use crate::shared::icons::{
    IconMode, IconTint, activity_palette_icon, activity_terminal_icon, default_file_icon, dir_icon,
    file_icon, search_icon,
};

/// Renders the VS Code editor pane: Tab Bar, Breadcrumbs, Gutter + Syntax-Highlighted Canvas,
/// optional inline Find/Replace bar, or the stylized Welcome Dashboard when no tab is open.
#[allow(clippy::too_many_arguments)]
pub fn render_editor(
    frame: &mut Frame,
    area: Rect,
    editor: &mut EditorState,
    media: &mut MediaViewerState,
    workspace_root: &Path,
    file_diags: &[&Diagnostic],
    web3_lenses: &[InlineWeb3Lens],
    cursor_blame: Option<&GitBlameInfo>,
    error_lens: bool,
    theme: &Theme,
    focused: bool,
    allow_native_media: bool,
    icon_mode: IconMode,
    icon_theme: Option<&VsCodeIconTheme>,
) -> Option<(u16, u16)> {
    editor.geometry.tab_hits.clear();
    editor.geometry.welcome_actions.clear();
    editor.geometry.quit_button_rect = Rect::default();
    editor.geometry.h_scrollbar_rect = Rect::default();
    editor.geometry.max_scroll_x = 0;
    media.geometry = Default::default();

    if editor.docs.is_empty() {
        editor.geometry.tab_bar_area = Rect::default();
        editor.geometry.text_area = area;
        render_welcome(frame, area, editor, theme, icon_mode);
        return None;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Tab bar
            Constraint::Length(1), // Breadcrumb bar
            Constraint::Min(1),    // Main code canvas
        ])
        .split(area);

    editor.geometry.tab_bar_area = chunks[0];
    render_tab_bar(frame, chunks[0], editor, theme, icon_mode, icon_theme);
    render_breadcrumbs(frame, chunks[1], editor, workspace_root, theme, icon_mode);

    let canvas_area = chunks[2];
    editor.geometry.secondary_area = Rect::default();

    let (primary_area, secondary_area) =
        if editor.split_open && canvas_area.width >= 50 && !editor.docs.is_empty() {
            let split = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(canvas_area);
            if editor.active_on_right {
                (split[1], Some(split[0]))
            } else {
                (split[0], Some(split[1]))
            }
        } else {
            (canvas_area, None)
        };

    editor.geometry.text_area = primary_area;

    let use_native_media =
        allow_native_media && media.native_protocol == NativeImageProtocol::Kitty;

    if let Some(sec_rect) = secondary_area {
        editor.geometry.secondary_area = sec_rect;
        render_secondary_split_pane(frame, sec_rect, editor, media, theme, use_native_media);
    }

    // Core Media Viewer tab: render images, SVG, animated GIFs, or video frames right in the pane.
    if let Some(active_doc) = editor.active_doc()
        && active_doc.media_preview
        && let Some(path) = active_doc.path.clone()
    {
        let file_name = active_doc.title.clone();
        if let Some(entry) = media.get_mut(&path) {
            let (geom, pending) = render_media_viewer(
                frame,
                primary_area,
                entry,
                &path,
                &file_name,
                theme,
                use_native_media,
                1,
            );
            media.geometry = geom;
            if let Some(img) = pending {
                media.queue_native_image(img);
            }
            return None;
        }
    }

    let cursor_pos = render_code_canvas(
        frame,
        primary_area,
        editor,
        file_diags,
        web3_lenses,
        cursor_blame,
        error_lens,
        theme,
        focused,
        icon_mode,
    );

    if editor.find.open {
        let find_cursor = render_find_bar(frame, primary_area, editor, theme);
        if find_cursor.is_some() {
            return find_cursor;
        }
    }

    cursor_pos
}

fn render_secondary_split_pane(
    frame: &mut Frame,
    area: Rect,
    editor: &mut EditorState,
    media: &mut MediaViewerState,
    theme: &Theme,
    use_native_media: bool,
) {
    let sec_idx = editor
        .secondary_active
        .min(editor.docs.len().saturating_sub(1));
    let Some(doc) = editor.docs.get(sec_idx) else {
        return;
    };
    let title = format!(" Split: {} (Click or Ctrl+\\ to switch) ", doc.title);
    let block = Block::default()
        .title(Span::styled(title, Style::default().fg(theme.fg_dim)))
        .borders(if editor.active_on_right {
            Borders::RIGHT
        } else {
            Borders::LEFT
        })
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if doc.media_preview
        && let Some(path) = doc.path.clone()
        && let Some(entry) = media.get_mut(&path)
    {
        let file_name = doc.title.clone();
        let (_, pending) = render_media_viewer(
            frame,
            inner,
            entry,
            &path,
            &file_name,
            theme,
            use_native_media,
            2,
        );
        if let Some(img) = pending {
            media.queue_native_image(img);
        }
        return;
    }

    let visible_h = inner.height as usize;
    if visible_h == 0 || inner.width < 6 {
        return;
    }

    let line_count = doc.line_count();
    let scroll_y = doc.scroll_y.min(line_count.saturating_sub(1));
    let tab_size = doc.tab_size.max(1);
    let end_line = (scroll_y + visible_h).min(line_count).saturating_sub(1);
    let highlighted: Vec<Vec<StyledSegment>> = editor
        .highlighter
        .highlighted_lines(doc, &theme.syntect_theme, end_line, theme.fg)
        .to_vec();

    let digits = line_count.to_string().len().max(3);
    let code_w = inner.width.saturating_sub((digits + 4) as u16) as usize;
    let mut lines = Vec::with_capacity(visible_h);
    for row in 0..visible_h {
        let line_idx = scroll_y + row;
        if line_idx >= line_count {
            lines.push(Line::from(Span::styled(
                format!("{:>width$} ", "~", width = digits + 1),
                Style::default().fg(theme.border).bg(theme.bg),
            )));
            continue;
        }
        let mut spans = vec![
            Span::styled(
                format!("{:>width$} ", line_idx + 1, width = digits),
                Style::default().fg(theme.fg_gutter).bg(theme.bg),
            ),
            Span::styled("│ ", Style::default().fg(theme.border).bg(theme.bg)),
        ];
        let mut col_used = 0usize;
        if let Some(segs) = highlighted.get(line_idx) {
            for seg in segs {
                if col_used >= code_w {
                    break;
                }
                let expanded = seg.text.replace('\t', &" ".repeat(tab_size));
                let avail = code_w.saturating_sub(col_used);
                let clipped: String = expanded.chars().take(avail).collect();
                col_used += clipped.chars().count();
                spans.push(Span::styled(
                    clipped,
                    Style::default().fg(seg.fg).bg(theme.bg),
                ));
            }
        }
        lines.push(Line::from(spans));
    }
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg)),
        inner,
    );
}

fn render_tab_bar(
    frame: &mut Frame,
    area: Rect,
    editor: &mut EditorState,
    theme: &Theme,
    icon_mode: IconMode,
    icon_theme: Option<&VsCodeIconTheme>,
) {
    let mut spans: Vec<Span> = Vec::new();
    let mut cursor_x = area.x;

    // Reserve right corner of the tab bar for an always-accessible clickable `[× Quit]` button.
    let quit_label = " × Quit ";
    let quit_w = quit_label.width() as u16;
    let tabs_max_x = area.x.saturating_add(area.width.saturating_sub(quit_w));

    for (idx, doc) in editor.docs.iter().enumerate() {
        let is_active = idx == editor.active;
        let bg = if is_active {
            theme.bg_tab_active
        } else {
            theme.bg_tab_bar
        };
        let fg = if is_active { theme.fg } else { theme.fg_dim };
        let (icon, icon_color) = doc
            .path
            .as_deref()
            .and_then(|p| icon_theme.and_then(|it| it.resolve_file(p, icon_mode)))
            .unwrap_or_else(|| {
                let (ic, tint) = doc
                    .path
                    .as_deref()
                    .map_or((default_file_icon(icon_mode), IconTint::Default), |p| {
                        file_icon(p, icon_mode)
                    });
                (ic.to_string(), tint.color())
            });

        let active_bar = if is_active { "▎" } else { " " };
        let icon_txt = format!("{icon} ");
        let title_txt = doc.title.clone();
        let dirty_txt = if doc.is_dirty() { " ●" } else { "" };
        let close_txt = " × ";

        let bar_w = active_bar.width() as u16;
        let icon_w = icon_txt.width() as u16;
        let title_w = title_txt.width() as u16;
        let dirty_w = dirty_txt.width() as u16;
        let close_w = close_txt.width() as u16;
        let full_w = bar_w + icon_w + title_w + dirty_w + close_w;

        if cursor_x.saturating_add(full_w) > tabs_max_x {
            break;
        }

        let full_rect = Rect::new(cursor_x, area.y, full_w, 1);
        let close_x = cursor_x + bar_w + icon_w + title_w + dirty_w;
        let close_rect = Rect::new(close_x, area.y, close_w, 1);
        editor.geometry.tab_hits.push(TabHit {
            tab_index: idx,
            full_rect,
            close_rect,
        });

        spans.push(Span::styled(
            active_bar,
            Style::default().fg(theme.accent).bg(bg),
        ));
        spans.push(Span::styled(
            icon_txt,
            Style::default().fg(icon_color).bg(bg),
        ));
        spans.push(Span::styled(
            title_txt,
            Style::default().fg(fg).bg(bg).add_modifier(if is_active {
                Modifier::BOLD
            } else {
                Modifier::empty()
            }),
        ));
        if !dirty_txt.is_empty() {
            spans.push(Span::styled(
                dirty_txt,
                Style::default().fg(theme.git_modified).bg(bg),
            ));
        }
        spans.push(Span::styled(
            close_txt,
            Style::default().fg(theme.fg_dim).bg(bg),
        ));

        cursor_x = cursor_x.saturating_add(full_w);
    }

    let bar = Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.bg_tab_bar));
    frame.render_widget(bar, area);

    if area.width >= quit_w {
        let quit_rect = Rect::new(area.x + area.width - quit_w, area.y, quit_w, 1);
        editor.geometry.quit_button_rect = quit_rect;
        frame.render_widget(
            Paragraph::new(Span::styled(
                quit_label,
                Style::default()
                    .fg(theme.git_deleted)
                    .bg(theme.bg_tab_bar)
                    .add_modifier(Modifier::BOLD),
            )),
            quit_rect,
        );
    }
}

fn render_breadcrumbs(
    frame: &mut Frame,
    area: Rect,
    editor: &EditorState,
    workspace_root: &Path,
    theme: &Theme,
    icon_mode: IconMode,
) {
    let Some(doc) = editor.active_doc() else {
        return;
    };
    let rel_display = match &doc.path {
        Some(p) => p
            .strip_prefix(workspace_root)
            .unwrap_or(p)
            .to_string_lossy()
            .into_owned(),
        None => doc.title.clone(),
    };

    let sep = match icon_mode {
        IconMode::Nerd => " \u{e0b1} ",
        IconMode::Unicode => " › ",
        IconMode::Ascii => " > ",
    };
    let parts: Vec<&str> = rel_display
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .collect();
    let mut spans = vec![Span::styled("  ", Style::default().bg(theme.bg))];

    for (i, part) in parts.iter().enumerate() {
        let is_last = i + 1 == parts.len();
        spans.push(Span::styled(
            (*part).to_string(),
            Style::default()
                .fg(if is_last { theme.fg } else { theme.fg_dim })
                .bg(theme.bg),
        ));
        if !is_last {
            spans.push(Span::styled(
                sep,
                Style::default().fg(theme.border).bg(theme.bg),
            ));
        }
    }

    if !doc.media_preview
        && doc
            .path
            .as_deref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        spans.push(Span::styled(
            "   [Alt+V: SVG Visual Preview]",
            Style::default()
                .fg(theme.accent)
                .bg(theme.bg)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let paragraph = Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.bg));
    frame.render_widget(paragraph, area);
}

#[allow(clippy::too_many_arguments)]
fn render_code_canvas(
    frame: &mut Frame,
    area: Rect,
    editor: &mut EditorState,
    file_diags: &[&Diagnostic],
    web3_lenses: &[InlineWeb3Lens],
    cursor_blame: Option<&GitBlameInfo>,
    error_lens: bool,
    theme: &Theme,
    focused: bool,
    icon_mode: IconMode,
) -> Option<(u16, u16)> {
    if area.height == 0 || area.width == 0 {
        return None;
    }

    let mut line_diags: HashMap<usize, &Diagnostic> = HashMap::new();
    for &d in file_diags {
        line_diags
            .entry(d.line)
            .and_modify(|existing| {
                if d.severity < existing.severity {
                    *existing = d;
                }
            })
            .or_insert(d);
    }

    let mut line_lenses: HashMap<usize, &InlineWeb3Lens> = HashMap::new();
    for lens in web3_lenses {
        line_lenses.insert(lens.line, lens);
    }

    let word_wrap = editor.word_wrap;
    let (line_count, gutter_width, tab_size, max_line_w) = {
        let doc = editor.active_doc()?;
        let lc = doc.line_count();
        let digits = lc.to_string().len().max(3);
        // Format: ` ` + git_sign(1) + ` ` + line_num(digits) + ` │ `
        (
            lc,
            (digits + 5) as u16,
            doc.tab_size.max(1),
            doc.max_visual_line_width(),
        )
    };
    let prelim_v_sb = line_count > area.height as usize && area.width > gutter_width + 4;
    let prelim_sb_w: u16 = if prelim_v_sb { 1 } else { 0 };
    let prelim_code_w = (area.width.saturating_sub(gutter_width + prelim_sb_w) as usize).max(1);
    let show_h_scrollbar = !word_wrap
        && max_line_w > prelim_code_w
        && area.height > 2
        && area.width > gutter_width + 4;
    let h_sb_h: u16 = if show_h_scrollbar { 1 } else { 0 };
    let visible_height = area.height.saturating_sub(h_sb_h) as usize;
    if visible_height == 0 {
        return None;
    }

    let show_scrollbar = line_count > visible_height && area.width > gutter_width + 4;
    let scrollbar_w: u16 = if show_scrollbar { 1 } else { 0 };
    editor.geometry.gutter_width = gutter_width;
    let code_width = (area.width.saturating_sub(gutter_width + scrollbar_w) as usize).max(1);
    let max_scroll_x = if show_h_scrollbar {
        max_line_w.saturating_sub(code_width).saturating_add(4)
    } else {
        0
    };
    editor.geometry.max_scroll_x = max_scroll_x;

    let (scroll_y, scroll_x, cursor, selections, extra_cursors, bracket_pair, git_diffs, end_line) = {
        let doc = editor.active_doc_mut()?;
        if word_wrap {
            doc.scroll_x = 0;
        }
        doc.ensure_cursor_visible(visible_height, code_width);
        if !word_wrap {
            doc.scroll_x = doc.scroll_x.min(max_scroll_x);
        }
        let end = (doc.scroll_y + visible_height)
            .min(line_count)
            .saturating_sub(1);
        (
            doc.scroll_y,
            if word_wrap { 0 } else { doc.scroll_x },
            doc.cursor,
            doc.all_selection_ranges(),
            doc.extra_cursor_positions(),
            doc.matching_bracket(),
            doc.git_diffs.clone(),
            end,
        )
    };

    // Highlight up to bottom visible line.
    let highlighted: Vec<Vec<StyledSegment>> = {
        let doc = editor.docs.get(editor.active)?;
        editor
            .highlighter
            .highlighted_lines(doc, &theme.syntect_theme, end_line, theme.fg)
            .to_vec()
    };

    let find_matches = editor.find.matches.clone();
    let current_find_idx = editor.find.current;
    let find_open = editor.find.open;

    let mut rendered_lines: Vec<Line> = Vec::with_capacity(visible_height);
    let mut row_map: Vec<(usize, usize)> = Vec::with_capacity(visible_height);
    let num_digits = (gutter_width as usize).saturating_sub(5);
    let mut hardware_cursor: Option<(u16, u16)> = None;

    let mut line_idx = scroll_y;
    while rendered_lines.len() < visible_height {
        if line_idx >= line_count {
            let tilde = format!("{:>width$} ", "~", width = num_digits + 2);
            rendered_lines.push(Line::from(Span::styled(
                tilde,
                Style::default().fg(theme.border).bg(theme.bg),
            )));
            row_map.push((line_count.saturating_sub(1), 0));
            line_idx += 1;
            continue;
        }

        let is_cursor_line = line_idx == cursor.line;
        let line_bg = if is_cursor_line {
            theme.bg_cursor_line
        } else {
            theme.bg
        };

        // Flatten highlighted segments into visual cells carrying `(char, doc_char_col, fg, mod)`.
        let mut char_cells: Vec<(char, usize, Color, Modifier)> = Vec::new();
        let mut src_col = 0usize;
        if let Some(segs) = highlighted.get(line_idx) {
            for seg in segs {
                let mut m = Modifier::empty();
                if seg.bold {
                    m |= Modifier::BOLD;
                }
                if seg.italic {
                    m |= Modifier::ITALIC;
                }
                for ch in seg.text.chars() {
                    if ch == '\t' {
                        for _ in 0..tab_size {
                            char_cells.push((' ', src_col, seg.fg, m));
                        }
                    } else {
                        char_cells.push((ch, src_col, seg.fg, m));
                    }
                    src_col += 1;
                }
            }
        }
        let line_char_len = src_col;

        // Build visual row slices (1 row when unwrapped, 1+ chunks when `word_wrap` is ON).
        let row_ranges: Vec<(usize, usize)> = if word_wrap {
            if char_cells.is_empty() {
                vec![(0, 0)]
            } else {
                let mut chunks = Vec::new();
                let mut start = 0;
                while start < char_cells.len() {
                    let end = (start + code_width).min(char_cells.len());
                    chunks.push((start, end));
                    start = end;
                }
                chunks
            }
        } else {
            let v_start = scroll_x.min(char_cells.len());
            let v_end = (scroll_x + code_width).min(char_cells.len());
            vec![(v_start, v_end)]
        };

        for (wrap_idx, (visible_start, visible_end)) in row_ranges.into_iter().enumerate() {
            if rendered_lines.len() >= visible_height {
                break;
            }
            let screen_row = rendered_lines.len();
            let row_start_char_col = char_cells.get(visible_start).map_or(line_char_len, |c| c.1);
            row_map.push((line_idx, row_start_char_col));

            let mut spans: Vec<Span> = Vec::new();
            if wrap_idx == 0 {
                // Gutter marker: Diagnostic icon takes priority over Git diff sign.
                let (gutter_sym, gutter_color) = if let Some(diag) = line_diags.get(&line_idx) {
                    match diag.severity {
                        Severity::Error => (
                            match icon_mode {
                                IconMode::Nerd => "\u{f057}",
                                IconMode::Unicode => "✖",
                                IconMode::Ascii => "E",
                            },
                            theme.git_deleted,
                        ),
                        Severity::Warning => (
                            match icon_mode {
                                IconMode::Nerd => "\u{f071}",
                                IconMode::Unicode => "▲",
                                IconMode::Ascii => "W",
                            },
                            theme.git_modified,
                        ),
                        Severity::Info => ("i", theme.accent),
                    }
                } else {
                    match git_diffs.get(&line_idx) {
                        Some(GitLineDiff::Added) => ("▎", theme.git_added),
                        Some(GitLineDiff::Modified) => ("▎", theme.git_modified),
                        Some(GitLineDiff::Deleted) => ("▁", theme.git_deleted),
                        None => (" ", theme.bg),
                    }
                };
                spans.push(Span::styled(
                    gutter_sym,
                    Style::default().fg(gutter_color).bg(theme.bg),
                ));

                let num_str = format!(" {:>width$} ", line_idx + 1, width = num_digits);
                spans.push(Span::styled(
                    num_str,
                    Style::default()
                        .fg(if is_cursor_line {
                            theme.fg_gutter_active
                        } else {
                            theme.fg_gutter
                        })
                        .bg(theme.bg)
                        .add_modifier(if is_cursor_line {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                ));
                spans.push(Span::styled(
                    "│ ",
                    Style::default().fg(theme.border).bg(line_bg),
                ));
            } else {
                // Wrapped continuation row gutter.
                let cont = format!("  {:>width$} ", "↪", width = num_digits);
                spans.push(Span::styled(
                    cont,
                    Style::default().fg(theme.fg_dim).bg(theme.bg),
                ));
                spans.push(Span::styled(
                    "│ ",
                    Style::default().fg(theme.border).bg(line_bg),
                ));
            }

            // Compute hardware cursor coordinates if primary cursor lands on this visual row.
            if focused && !editor.find.open && is_cursor_line && hardware_cursor.is_none() {
                let visual_cur = char_cells
                    .iter()
                    .position(|c| c.1 >= cursor.col)
                    .unwrap_or(char_cells.len());
                let row_covers_cur = if word_wrap {
                    (visual_cur >= visible_start && visual_cur < visible_end)
                        || (visual_cur == visible_end
                            && (visible_end == char_cells.len()
                                || (visible_end - visible_start) < code_width))
                } else {
                    visual_cur >= scroll_x && visual_cur <= scroll_x + code_width
                };
                if row_covers_cur {
                    let rel_x = visual_cur.saturating_sub(visible_start);
                    let cx = (area.x + gutter_width + rel_x as u16)
                        .min(area.x + area.width.saturating_sub(scrollbar_w + 1));
                    let cy = area.y + screen_row as u16;
                    hardware_cursor = Some((cx, cy));
                }
            }

            // Group adjacent cells with identical Style into Spans for high FPS rendering.
            let mut current_style: Option<Style> = None;
            let mut run = String::new();

            for &(ch, col, fg, modifier) in &char_cells[visible_start..visible_end] {
                let mut bg = line_bg;
                let mut cell_fg = fg;
                let mut cell_mod = modifier;

                // Matching bracket highlight.
                if let Some((b1, b2)) = bracket_pair
                    && ((b1.line == line_idx && b1.col == col)
                        || (b2.line == line_idx && b2.col == col))
                {
                    bg = theme.bracket_match_bg;
                    cell_mod |= Modifier::BOLD;
                }

                // Search match highlight.
                if find_open {
                    for (m_idx, m) in find_matches.iter().enumerate() {
                        if m.line == line_idx && col >= m.start_col && col < m.end_col {
                            if Some(m_idx) == current_find_idx {
                                bg = theme.bg_search_current;
                                cell_fg = Color::Rgb(20, 20, 26);
                                cell_mod |= Modifier::BOLD;
                            } else {
                                bg = theme.bg_search_match;
                            }
                            break;
                        }
                    }
                }

                // Multi-cursor & primary selection highlight.
                if selections
                    .iter()
                    .any(|&(s, e)| is_in_selection(Position::new(line_idx, col), s, e))
                {
                    bg = theme.bg_selection;
                }

                // Secondary (multi-cursor) visual caret highlight.
                if extra_cursors
                    .iter()
                    .any(|c| c.line == line_idx && c.col == col)
                {
                    bg = theme.accent_secondary;
                    cell_fg = theme.bg;
                    cell_mod |= Modifier::BOLD;
                }

                let style = Style::default().fg(cell_fg).bg(bg).add_modifier(cell_mod);
                if current_style == Some(style) {
                    run.push(ch);
                } else {
                    if let Some(prev) = current_style {
                        spans.push(Span::styled(std::mem::take(&mut run), prev));
                    }
                    current_style = Some(style);
                    run.push(ch);
                }
            }

            if let Some(style) = current_style {
                spans.push(Span::styled(run, style));
            }

            let mut drawn_cols = visible_end.saturating_sub(visible_start);

            // Render EOL multi-cursor caret when a secondary cursor sits at the end of this line.
            let is_last_wrap = visible_end == char_cells.len();
            if is_last_wrap
                && extra_cursors
                    .iter()
                    .any(|c| c.line == line_idx && c.col >= line_char_len)
                && drawn_cols < code_width
            {
                spans.push(Span::styled(
                    " ",
                    Style::default().fg(theme.bg).bg(theme.accent_secondary),
                ));
                drawn_cols += 1;
            }

            // Inline lenses appear only on the final visual segment of the line.
            if is_last_wrap {
                if error_lens
                    && let Some(diag) = line_diags.get(&line_idx)
                    && drawn_cols + 4 < code_width
                {
                    let avail = code_width.saturating_sub(drawn_cols + 3);
                    let badge = match diag.severity {
                        Severity::Error => "●",
                        Severity::Warning => "▲",
                        Severity::Info => "i",
                    };
                    let color = match diag.severity {
                        Severity::Error => theme.git_deleted,
                        Severity::Warning => theme.git_modified,
                        Severity::Info => theme.accent,
                    };
                    let code_suffix = diag
                        .code
                        .as_deref()
                        .map(|c| format!(" [{c}]"))
                        .unwrap_or_default();
                    let raw_msg = format!("   {badge} {}{code_suffix}", diag.message);
                    let clipped: String = raw_msg.chars().take(avail).collect();
                    drawn_cols += clipped.chars().count();
                    spans.push(Span::styled(
                        clipped,
                        Style::default()
                            .fg(color)
                            .bg(line_bg)
                            .add_modifier(Modifier::ITALIC),
                    ));
                } else if let Some(lens) = line_lenses.get(&line_idx)
                    && drawn_cols + 4 < code_width
                {
                    let avail = code_width.saturating_sub(drawn_cols + 3);
                    let raw_msg = format!("   {}", lens.text);
                    let clipped: String = raw_msg.chars().take(avail).collect();
                    drawn_cols += clipped.chars().count();
                    spans.push(Span::styled(
                        clipped,
                        Style::default()
                            .fg(if lens.is_warning {
                                theme.git_modified
                            } else {
                                theme.accent_secondary
                            })
                            .bg(line_bg)
                            .add_modifier(Modifier::ITALIC),
                    ));
                } else if is_cursor_line
                    && let Some(blame) = cursor_blame
                    && drawn_cols + 5 < code_width
                {
                    let avail = code_width.saturating_sub(drawn_cols + 3);
                    let raw_msg = format!("   {}", blame.inline_lens(icon_mode));
                    let clipped: String = raw_msg.chars().take(avail).collect();
                    drawn_cols += clipped.chars().count();
                    spans.push(Span::styled(
                        clipped,
                        Style::default()
                            .fg(theme.fg_dim)
                            .bg(line_bg)
                            .add_modifier(Modifier::ITALIC),
                    ));
                }
            }

            if is_cursor_line && drawn_cols < code_width {
                spans.push(Span::styled(
                    " ".repeat(code_width - drawn_cols),
                    Style::default().bg(line_bg),
                ));
            }

            rendered_lines.push(Line::from(spans));
        }

        line_idx += 1;
    }

    editor.geometry.row_map = row_map;

    let canvas_rect = Rect::new(
        area.x,
        area.y,
        area.width.saturating_sub(scrollbar_w),
        visible_height as u16,
    );
    let canvas = Paragraph::new(rendered_lines).style(Style::default().bg(theme.bg));
    frame.render_widget(canvas, canvas_rect);

    if show_scrollbar {
        let sb_rect = Rect::new(
            area.x + area.width.saturating_sub(1),
            area.y,
            1,
            visible_height as u16,
        );
        let thumb_h =
            ((visible_height * visible_height) / line_count.max(1)).clamp(1, visible_height);
        let max_scroll = line_count.saturating_sub(1).max(1);
        let max_top = visible_height.saturating_sub(thumb_h);
        let thumb_top = (scroll_y * max_top) / max_scroll;
        let sb_lines: Vec<Line> = (0..visible_height)
            .map(|r| {
                let in_thumb = r >= thumb_top && r < thumb_top + thumb_h;
                Line::from(Span::styled(
                    if in_thumb { "┃" } else { "│" },
                    Style::default()
                        .fg(if in_thumb { theme.accent } else { theme.border })
                        .bg(theme.bg),
                ))
            })
            .collect();
        frame.render_widget(Paragraph::new(sb_lines), sb_rect);
    }

    if show_h_scrollbar {
        let h_y = area.y + visible_height as u16;
        let gutter_corner = Rect::new(area.x, h_y, gutter_width, 1);
        frame.render_widget(
            Paragraph::new(" ".repeat(gutter_width as usize)).style(Style::default().bg(theme.bg)),
            gutter_corner,
        );

        let h_track_rect = Rect::new(area.x + gutter_width, h_y, code_width as u16, 1);
        editor.geometry.h_scrollbar_rect = h_track_rect;
        let track_w = code_width;
        let content_w = max_line_w.max(1);
        let thumb_w = (track_w * track_w)
            .checked_div(content_w)
            .unwrap_or(track_w)
            .clamp(2.min(track_w), track_w);
        let max_left = track_w.saturating_sub(thumb_w);
        let thumb_left = (scroll_x * max_left).checked_div(max_scroll_x).unwrap_or(0);
        let mut h_spans: Vec<Span> = Vec::with_capacity(3);
        if thumb_left > 0 {
            h_spans.push(Span::styled(
                "─".repeat(thumb_left),
                Style::default().fg(theme.border).bg(theme.bg),
            ));
        }
        if thumb_w > 0 {
            h_spans.push(Span::styled(
                "━".repeat(thumb_w),
                Style::default().fg(theme.accent).bg(theme.bg),
            ));
        }
        let right_len = track_w.saturating_sub(thumb_left + thumb_w);
        if right_len > 0 {
            h_spans.push(Span::styled(
                "─".repeat(right_len),
                Style::default().fg(theme.border).bg(theme.bg),
            ));
        }
        frame.render_widget(
            Paragraph::new(Line::from(h_spans)).style(Style::default().bg(theme.bg)),
            h_track_rect,
        );

        if show_scrollbar {
            let br_corner = Rect::new(area.x + area.width.saturating_sub(1), h_y, 1, 1);
            frame.render_widget(
                Paragraph::new(" ").style(Style::default().bg(theme.bg)),
                br_corner,
            );
        }
    }

    hardware_cursor
}

fn render_find_bar(
    frame: &mut Frame,
    canvas_area: Rect,
    editor: &EditorState,
    theme: &Theme,
) -> Option<(u16, u16)> {
    let height = if editor.find.replace_mode { 5 } else { 3 };
    let width = 48u16.min(canvas_area.width.saturating_sub(2));
    if width < 20 || canvas_area.height < height {
        return None;
    }

    let x = canvas_area.x + canvas_area.width.saturating_sub(width + 1);
    let y = canvas_area.y;
    let rect = Rect::new(x, y, width, height);

    frame.render_widget(Clear, rect);

    let count_text = if editor.find.query.is_empty() {
        String::new()
    } else if editor.find.matches.is_empty() {
        "No results".to_string()
    } else {
        format!(
            "{}/{}",
            editor.find.current.map_or(0, |i| i + 1),
            editor.find.matches.len()
        )
    };

    let case_badge = if editor.find.case_sensitive {
        "[Aa]"
    } else {
        " aa "
    };
    let title = if editor.find.replace_mode {
        format!(" Find & Replace {case_badge} {count_text} ")
    } else {
        format!(" Find {case_badge} {count_text} ")
    };

    let block = Block::default()
        .title(Span::styled(
            title,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));

    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let find_active = !editor.find.focus_replace;
    let mut lines = vec![Line::from(vec![
        Span::styled(
            "Find:    ",
            Style::default().fg(if find_active {
                theme.accent
            } else {
                theme.fg_dim
            }),
        ),
        Span::styled(editor.find.query.clone(), Style::default().fg(theme.fg)),
    ])];

    if editor.find.replace_mode {
        lines.push(Line::from(vec![
            Span::styled(
                "Replace: ",
                Style::default().fg(if !find_active {
                    theme.accent
                } else {
                    theme.fg_dim
                }),
            ),
            Span::styled(
                editor.find.replacement.clone(),
                Style::default().fg(theme.fg),
            ),
        ]));
        lines.push(Line::from(Span::styled(
            "Enter: next  Ctrl+R: replace  Ctrl+A: all  Esc: close",
            Style::default().fg(theme.fg_dim),
        )));
    }

    frame.render_widget(Paragraph::new(lines), inner);

    if find_active {
        let cx = inner.x + 9 + editor.find.query.chars().count() as u16;
        Some((cx.min(inner.x + inner.width.saturating_sub(1)), inner.y))
    } else {
        let cx = inner.x + 9 + editor.find.replacement.chars().count() as u16;
        Some((cx.min(inner.x + inner.width.saturating_sub(1)), inner.y + 1))
    }
}

fn render_welcome(
    frame: &mut Frame,
    area: Rect,
    editor: &mut EditorState,
    theme: &Theme,
    icon_mode: IconMode,
) {
    let bg_block = Block::default().style(Style::default().bg(theme.bg));
    frame.render_widget(bg_block, area);

    // Always-accessible clickable `[× Quit]` button on Welcome Screen too!
    let quit_label = " × Quit (Ctrl+Q) ";
    let quit_w = quit_label.chars().count() as u16;
    if area.width >= quit_w {
        let quit_rect = Rect::new(area.x + area.width - quit_w, area.y, quit_w, 1);
        editor.geometry.quit_button_rect = quit_rect;
        frame.render_widget(
            Paragraph::new(Span::styled(
                quit_label,
                Style::default()
                    .fg(theme.git_deleted)
                    .bg(theme.bg_tab_bar)
                    .add_modifier(Modifier::BOLD),
            )),
            quit_rect,
        );
    }

    let logo = [
        "███╗   ██╗██╗███╗   ███╗ ██████╗ ██████╗  ██████╗ ",
        "████╗  ██║██║████╗ ████║██╔═══██╗██╔══██╗██╔═══██╗",
        "██╔██╗ ██║██║██╔████╔██║██║   ██║██║  ██║██║   ██║",
        "██║╚██╗██║██║██║╚██╔╝██║██║   ██║██║  ██║██║   ██║",
        "██║ ╚████║██║██║ ╚═╝ ██║╚██████╔╝██████╔╝╚██████╔╝",
        "╚═╝  ╚═══╝╚═╝╚═╝     ╚═╝ ╚═════╝ ╚═════╝  ╚═════╝ ",
    ];

    let subtitle = "VS Code workflow in your terminal  •  Zero Vim modes  •  Rust TUI";
    let actions = [
        (
            WelcomeAction::OpenFolder,
            dir_icon(true, icon_mode),
            "Open Folder (Switch Workspace)...",
            "Ctrl+Shift+O",
        ),
        (
            WelcomeAction::OpenFile,
            default_file_icon(icon_mode),
            "Open File from Disk...",
            "Ctrl+O",
        ),
        (
            WelcomeAction::NewFile,
            default_file_icon(icon_mode),
            "New Untitled File",
            "Ctrl+N",
        ),
        (
            WelcomeAction::QuickOpen,
            search_icon(icon_mode),
            "Quick Open File (Fuzzy + Preview)",
            "Ctrl+P",
        ),
        (
            WelcomeAction::CommandPalette,
            activity_palette_icon(icon_mode),
            "Command Palette & Themes",
            "Ctrl+Shift+P / F1",
        ),
        (
            WelcomeAction::GlobalSearch,
            search_icon(icon_mode),
            "Search Across Project",
            "Ctrl+Shift+F",
        ),
        (
            WelcomeAction::ToggleTerminal,
            activity_terminal_icon(icon_mode),
            "Toggle Integrated Terminal",
            "Ctrl+` / Ctrl+J",
        ),
    ];

    let total_height = (logo.len() + 4 + actions.len() + 3) as u16;
    let start_y = area.y + area.height.saturating_sub(total_height) / 2;

    let mut y = start_y;
    for line_txt in logo {
        if y >= area.y + area.height {
            break;
        }
        let p = Paragraph::new(Span::styled(
            line_txt,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .alignment(Alignment::Center);
        frame.render_widget(p, Rect::new(area.x, y, area.width, 1));
        y += 1;
    }

    y += 1;
    if y < area.y + area.height {
        let p = Paragraph::new(Span::styled(
            subtitle,
            Style::default().fg(theme.accent_secondary),
        ))
        .alignment(Alignment::Center);
        frame.render_widget(p, Rect::new(area.x, y, area.width, 1));
    }

    y += 2;
    let row_w = 56u16.min(area.width.saturating_sub(4));
    let row_x = area.x + area.width.saturating_sub(row_w) / 2;

    for (action, icon, label, key) in actions {
        if y >= area.y + area.height {
            break;
        }
        let rect = Rect::new(row_x, y, row_w, 1);
        editor.geometry.welcome_actions.push((rect, action));

        let padding = row_w.saturating_sub(
            (icon.chars().count() + label.chars().count() + key.chars().count() + 4) as u16,
        ) as usize;

        let line = Line::from(vec![
            Span::styled(format!(" {icon} "), Style::default().fg(theme.accent)),
            Span::styled(label, Style::default().fg(theme.fg)),
            Span::raw(" ".repeat(padding)),
            Span::styled(
                format!(" {key} "),
                Style::default()
                    .fg(theme.accent_secondary)
                    .bg(theme.bg_cursor_line),
            ),
        ]);
        frame.render_widget(Paragraph::new(line), rect);
        y += 1;
    }

    y += 2;
    if y < area.y + area.height {
        let tip = Paragraph::new(Span::styled(
            "Tip: Click any file in the sidebar, press F2 for shortcuts, or Alt+T to cycle themes",
            Style::default().fg(theme.fg_dim),
        ))
        .alignment(Alignment::Center);
        frame.render_widget(tip, Rect::new(area.x, y, area.width, 1));
    }
}

fn is_in_selection(pos: Position, start: Position, end: Position) -> bool {
    pos >= start && pos < end
}
