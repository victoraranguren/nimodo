use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use crate::core::theme::Theme;
use crate::features::editor::highlight::SyntaxHighlighter;
use crate::features::quick_open::{QuickOpenState, SearchModalMode};
use crate::shared::icons::{IconMode, file_icon, search_icon};
use crate::shared::rect_ext::centered_rect;

/// Renders the Telescope-inspired floating Quick Open (`Ctrl+P`) / Global Search (`Ctrl+Shift+F`)
/// modal with a live syntax-highlighted right-hand preview pane.
pub fn render_quick_open(
    frame: &mut Frame,
    area: Rect,
    state: &mut QuickOpenState,
    highlighter: &SyntaxHighlighter,
    theme: &Theme,
    icon_mode: IconMode,
) -> Option<(u16, u16)> {
    if !state.open {
        return None;
    }

    let modal_area = centered_rect(82, 76, area);
    frame.render_widget(Clear, modal_area);

    let title = match state.mode {
        SearchModalMode::QuickOpen => format!(
            " Quick Open ({} files) — Esc to close ",
            state.file_results.len()
        ),
        SearchModalMode::GlobalSearch => {
            let mode_tag = if state.regex_mode {
                "[.* Regex]"
            } else {
                "[aa Text]"
            };
            let status = if state.searching {
                "Searching..."
            } else {
                "Alt+R: Regex"
            };
            format!(
                " Search Workspace ({} matches) {mode_tag} · {status} ",
                state.grep_results.len()
            )
        }
    };

    let outer = Block::default()
        .title(Span::styled(
            title,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));

    let inner = outer.inner(modal_area);
    frame.render_widget(outer, modal_area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(3)])
        .split(inner);

    // Search input box.
    let s_icon = search_icon(icon_mode);
    let clean_prefix = match state.mode {
        SearchModalMode::QuickOpen => format!(" {s_icon} "),
        SearchModalMode::GlobalSearch => format!(" {s_icon} grep: "),
    };

    let input_block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg_modal));
    let input_inner = input_block.inner(rows[0]);
    frame.render_widget(input_block, rows[0]);

    let input_line = Line::from(vec![
        Span::styled(clean_prefix.clone(), Style::default().fg(theme.accent)),
        Span::styled(state.query.clone(), Style::default().fg(theme.fg)),
    ]);
    frame.render_widget(Paragraph::new(input_line), input_inner);

    // Split results (left) and syntax-highlighted preview (right).
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(rows[1]);

    render_results_list(frame, cols[0], state, theme, icon_mode);
    render_preview_pane(frame, cols[1], state, highlighter, theme);

    let cx = input_inner.x + (clean_prefix.chars().count() + state.query.chars().count()) as u16;
    Some((
        cx.min(input_inner.x + input_inner.width.saturating_sub(1)),
        input_inner.y,
    ))
}

fn render_results_list(
    frame: &mut Frame,
    area: Rect,
    state: &mut QuickOpenState,
    theme: &Theme,
    icon_mode: IconMode,
) {
    let block = Block::default()
        .borders(Borders::RIGHT)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg_modal));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let visible = inner.height as usize;
    if visible == 0 {
        return;
    }

    if state.selected < state.scroll {
        state.scroll = state.selected;
    } else if state.selected >= state.scroll + visible {
        state.scroll = state.selected + 1 - visible;
    }

    let mut lines: Vec<Line> = Vec::with_capacity(visible);
    match state.mode {
        SearchModalMode::QuickOpen => {
            for row in 0..visible {
                let idx = state.scroll + row;
                let Some(item) = state.file_results.get(idx) else {
                    break;
                };
                let selected = idx == state.selected;
                let bg = if selected {
                    theme.bg_modal_selected
                } else {
                    theme.bg_modal
                };
                let (icon, tint) = file_icon(&item.abs_path, icon_mode);

                let mut spans = vec![
                    Span::styled(
                        if selected { "▎" } else { " " },
                        Style::default().fg(theme.accent).bg(bg),
                    ),
                    Span::styled(
                        format!(" {icon} "),
                        Style::default().fg(tint.color()).bg(bg),
                    ),
                ];

                // Highlight fuzzy-matched characters in bright accent color.
                for (ci, ch) in item.rel_path.chars().enumerate() {
                    let matched = item.fuzzy.indices.contains(&ci);
                    spans.push(Span::styled(
                        ch.to_string(),
                        Style::default()
                            .fg(if matched {
                                theme.match_highlight
                            } else {
                                theme.fg
                            })
                            .bg(bg)
                            .add_modifier(if matched {
                                Modifier::BOLD
                            } else {
                                Modifier::empty()
                            }),
                    ));
                }
                lines.push(Line::from(spans));
            }
        }
        SearchModalMode::GlobalSearch => {
            if let Some(err) = &state.regex_error {
                lines.push(Line::from(Span::styled(
                    format!("  {err}"),
                    Style::default().fg(theme.git_deleted),
                )));
            } else if state.query.trim().len() < 2 {
                lines.push(Line::from(Span::styled(
                    "  Type at least 2 characters (Alt+R toggles Regex)...",
                    Style::default().fg(theme.fg_dim),
                )));
            } else if state.searching && state.grep_results.is_empty() {
                lines.push(Line::from(Span::styled(
                    "  Searching workspace in background...",
                    Style::default().fg(theme.accent),
                )));
            } else if state.grep_results.is_empty() {
                lines.push(Line::from(Span::styled(
                    "  No matches found in workspace.",
                    Style::default().fg(theme.fg_dim),
                )));
            } else {
                for row in 0..visible {
                    let idx = state.scroll + row;
                    let Some(hit) = state.grep_results.get(idx) else {
                        break;
                    };
                    let selected = idx == state.selected;
                    let bg = if selected {
                        theme.bg_modal_selected
                    } else {
                        theme.bg_modal
                    };
                    lines.push(Line::from(vec![
                        Span::styled(
                            if selected { "▎ " } else { "  " },
                            Style::default().fg(theme.accent).bg(bg),
                        ),
                        Span::styled(
                            format!("{}:{} ", hit.rel_path, hit.line_number),
                            Style::default()
                                .fg(theme.accent)
                                .bg(bg)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            hit.line_preview.clone(),
                            Style::default().fg(theme.fg).bg(bg),
                        ),
                    ]));
                }
            }
        }
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        inner,
    );
}

fn render_preview_pane(
    frame: &mut Frame,
    area: Rect,
    state: &mut QuickOpenState,
    highlighter: &SyntaxHighlighter,
    theme: &Theme,
) {
    let Some((path, content, focus_line)) = state.preview_content() else {
        frame.render_widget(
            Paragraph::new(Span::styled("  Preview", Style::default().fg(theme.fg_dim)))
                .style(Style::default().bg(theme.bg)),
            area,
        );
        return;
    };

    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Preview");

    let block = Block::default()
        .title(Span::styled(
            format!(" Preview · {name} "),
            Style::default().fg(theme.accent_secondary),
        ))
        .borders(Borders::NONE)
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let max_rows = inner.height as usize;
    let start_line = focus_line
        .map(|ln| ln.saturating_sub(max_rows / 2 + 1))
        .unwrap_or(0);

    let highlighted = highlighter.highlight_preview(
        &path,
        &content,
        &theme.syntect_theme,
        start_line + max_rows + 2,
        theme.fg,
    );

    let mut lines = Vec::with_capacity(max_rows);
    for row in 0..max_rows {
        let idx = start_line + row;
        let Some(segs) = highlighted.get(idx) else {
            break;
        };
        let is_target = focus_line == Some(idx + 1);
        let bg = if is_target {
            theme.bg_cursor_line
        } else {
            theme.bg
        };

        let mut spans = vec![Span::styled(
            format!(" {:>3} ", idx + 1),
            Style::default()
                .fg(if is_target {
                    theme.accent
                } else {
                    theme.fg_gutter
                })
                .bg(bg),
        )];

        for seg in segs {
            spans.push(Span::styled(
                seg.text.clone(),
                Style::default().fg(seg.fg).bg(bg),
            ));
        }
        lines.push(Line::from(spans));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg)),
        inner,
    );
}
