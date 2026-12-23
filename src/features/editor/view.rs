use std::collections::HashMap;
use std::path::Path;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use crate::core::theme::Theme;
use crate::features::blockchain::InlineWeb3Lens;
use crate::features::diagnostics::{Diagnostic, Severity};
use crate::features::editor::buffer::Position;
use crate::features::editor::highlight::StyledSegment;
use crate::features::editor::{EditorState, TabHit, WelcomeAction};
use crate::features::git::{GitBlameInfo, GitLineDiff};
use crate::shared::icons::{
    IconMode, IconTint, activity_palette_icon, activity_terminal_icon, default_file_icon,
    file_icon, search_icon,
};

/// Renders the VS Code editor pane: Tab Bar, Breadcrumbs, Gutter + Syntax-Highlighted Canvas,
/// optional inline Find/Replace bar, or the stylized Welcome Dashboard when no tab is open.
#[allow(clippy::too_many_arguments)]
pub fn render_editor(
    frame: &mut Frame,
    area: Rect,
    editor: &mut EditorState,
    workspace_root: &Path,
    file_diags: &[&Diagnostic],
    web3_lenses: &[InlineWeb3Lens],
    cursor_blame: Option<&GitBlameInfo>,
    error_lens: bool,
    theme: &Theme,
    focused: bool,
    icon_mode: IconMode,
) -> Option<(u16, u16)> {
    editor.geometry.tab_hits.clear();
    editor.geometry.welcome_actions.clear();
    editor.geometry.quit_button_rect = Rect::default();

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
    render_tab_bar(frame, chunks[0], editor, theme, icon_mode);
    render_breadcrumbs(frame, chunks[1], editor, workspace_root, theme, icon_mode);

    let canvas_area = chunks[2];
    editor.geometry.text_area = canvas_area;

    let cursor_pos = render_code_canvas(
        frame,
        canvas_area,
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
        let find_cursor = render_find_bar(frame, canvas_area, editor, theme);
        if find_cursor.is_some() {
            return find_cursor;
        }
    }

    cursor_pos
}

fn render_tab_bar(
    frame: &mut Frame,
    area: Rect,
    editor: &mut EditorState,
    theme: &Theme,
    icon_mode: IconMode,
) {
    let mut spans: Vec<Span> = Vec::new();
    let mut cursor_x = area.x;

    // Reserve right corner of the tab bar for an always-accessible clickable `[× Quit]` button.
    let quit_label = " × Quit ";
    let quit_w = quit_label.chars().count() as u16;
    let tabs_max_x = area.x.saturating_add(area.width.saturating_sub(quit_w));

    for (idx, doc) in editor.docs.iter().enumerate() {
        let is_active = idx == editor.active;
        let bg = if is_active {
            theme.bg_tab_active
        } else {
            theme.bg_tab_bar
        };
        let fg = if is_active { theme.fg } else { theme.fg_dim };
        let (icon, tint) = doc
            .path
            .as_deref()
            .map_or((default_file_icon(icon_mode), IconTint::Default), |p| {
                file_icon(p, icon_mode)
            });

        let dirty_mark = if doc.is_dirty() { "● " } else { "" };
        let label = format!(
            " {icon} {}{} ",
            doc.title,
            if doc.is_dirty() { " " } else { "" }
        );
        let close_txt = "× ";
        let full_w =
            (label.chars().count() + dirty_mark.chars().count() + close_txt.chars().count() + 1)
                as u16;

        if cursor_x.saturating_add(full_w) > tabs_max_x {
            break;
        }

        let full_rect = Rect::new(cursor_x, area.y, full_w, 1);
        let close_x = cursor_x + full_w.saturating_sub(3);
        let close_rect = Rect::new(close_x, area.y, 2, 1);
        editor.geometry.tab_hits.push(TabHit {
            tab_index: idx,
            full_rect,
            close_rect,
        });

        let active_bar = if is_active { "▎" } else { " " };
        spans.push(Span::styled(
            active_bar,
            Style::default().fg(theme.accent).bg(bg),
        ));
        spans.push(Span::styled(
            format!("{icon} "),
            Style::default().fg(tint.color()).bg(bg),
        ));
        spans.push(Span::styled(
            doc.title.clone(),
            Style::default().fg(fg).bg(bg).add_modifier(if is_active {
                Modifier::BOLD
            } else {
                Modifier::empty()
            }),
        ));
        if doc.is_dirty() {
            spans.push(Span::styled(
                " ●",
                Style::default().fg(theme.git_modified).bg(bg),
            ));
        }
        spans.push(Span::styled(
            " × ",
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
    let visible_height = area.height as usize;
    if visible_height == 0 || area.width == 0 {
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

    let (line_count, gutter_width) = {
        let doc = editor.active_doc()?;
        let lc = doc.line_count();
        let digits = lc.to_string().len().max(3);
        // Format: ` ` + git_sign(1) + ` ` + line_num(digits) + ` │ `
        (lc, (digits + 5) as u16)
    };
    let show_scrollbar = line_count > visible_height && area.width > gutter_width + 4;
    let scrollbar_w: u16 = if show_scrollbar { 1 } else { 0 };
    editor.geometry.gutter_width = gutter_width;
    let code_width = area.width.saturating_sub(gutter_width + scrollbar_w) as usize;

    let (scroll_y, scroll_x, cursor, selection, bracket_pair, git_diffs, end_line) = {
        let doc = editor.active_doc_mut()?;
        doc.ensure_cursor_visible(visible_height, code_width.max(1));
        let end = (doc.scroll_y + visible_height)
            .min(line_count)
            .saturating_sub(1);
        (
            doc.scroll_y,
            doc.scroll_x,
            doc.cursor,
            doc.selection_range(),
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
    let num_digits = (gutter_width as usize).saturating_sub(5);

    for screen_row in 0..visible_height {
        let line_idx = scroll_y + screen_row;
        if line_idx >= line_count {
            let tilde = format!("{:>width$} ", "~", width = num_digits + 2);
            rendered_lines.push(Line::from(Span::styled(
                tilde,
                Style::default().fg(theme.border).bg(theme.bg),
            )));
            continue;
        }

        let is_cursor_line = line_idx == cursor.line;
        let line_bg = if is_cursor_line {
            theme.bg_cursor_line
        } else {
            theme.bg
        };

        let mut spans: Vec<Span> = Vec::new();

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

        // Line number.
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

        // Flatten highlighted segments into per-character styles so selection, search, and brackets overlay cleanly.
        let mut char_cells: Vec<(char, Color, Modifier)> = Vec::new();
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
                        for _ in 0..4 {
                            char_cells.push((' ', seg.fg, m));
                        }
                    } else {
                        char_cells.push((ch, seg.fg, m));
                    }
                }
            }
        }

        let visible_end = (scroll_x + code_width).min(char_cells.len());
        let visible_start = scroll_x.min(char_cells.len());

        // Group adjacent cells with identical Style into Spans for high FPS rendering.
        let mut current_style: Option<Style> = None;
        let mut run = String::new();

        for (col, &(ch, fg, modifier)) in char_cells
            .iter()
            .enumerate()
            .take(visible_end)
            .skip(visible_start)
        {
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

            // Selection highlight (highest priority).
            if let Some((sel_start, sel_end)) = selection
                && is_in_selection(Position::new(line_idx, col), sel_start, sel_end)
            {
                bg = theme.bg_selection;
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

        // Error Lens virtual text inline (or Web3 Rent / Storage Slot Lens when in Blockchain Mode!).
        let mut drawn_cols = visible_end.saturating_sub(visible_start);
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

        // Fill remaining line width with cursor-line highlight so the whole row lights up like VS Code.
        if is_cursor_line && drawn_cols < code_width {
            spans.push(Span::styled(
                " ".repeat(code_width - drawn_cols),
                Style::default().bg(line_bg),
            ));
        }

        rendered_lines.push(Line::from(spans));
    }

    let canvas_rect = Rect::new(
        area.x,
        area.y,
        area.width.saturating_sub(scrollbar_w),
        area.height,
    );
    let canvas = Paragraph::new(rendered_lines).style(Style::default().bg(theme.bg));
    frame.render_widget(canvas, canvas_rect);

    if show_scrollbar {
        let sb_rect = Rect::new(
            area.x + area.width.saturating_sub(1),
            area.y,
            1,
            area.height,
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

    if focused
        && !editor.find.open
        && cursor.line >= scroll_y
        && cursor.line < scroll_y + visible_height
        && cursor.col >= scroll_x
        && cursor.col <= scroll_x + code_width
    {
        let rel_y = cursor.line - scroll_y;
        let rel_x = cursor.col - scroll_x;
        let cx = area.x + gutter_width + rel_x as u16;
        let cy = area.y + rel_y as u16;
        return Some((
            cx.min(canvas_rect.x + canvas_rect.width.saturating_sub(1)),
            cy,
        ));
    }
    None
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
        "██╗   ██╗ ██████╗ ██████╗ ██████╗ ███████╗",
        "██║   ██║██╔════╝██╔═══██╗██╔══██╗██╔════╝",
        "██║   ██║██║     ██║   ██║██║  ██║█████╗  ",
        "╚██╗ ██╔╝██║     ██║   ██║██║  ██║██╔══╝  ",
        " ╚████╔╝ ╚██████╗╚██████╔╝██████╔╝███████╗",
        "  ╚═══╝   ╚═════╝ ╚═════╝ ╚═════╝ ╚══════╝",
    ];

    let subtitle = "VS Code workflow in your terminal  •  Zero Vim modes  •  Rust TUI";
    let actions = [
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
            WelcomeAction::NewFile,
            default_file_icon(icon_mode),
            "New Untitled File",
            "Ctrl+N",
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
