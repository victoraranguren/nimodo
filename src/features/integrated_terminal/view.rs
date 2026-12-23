use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::core::theme::Theme;
use crate::core::zoom::zoom_percent;
use crate::features::integrated_terminal::IntegratedTerminal;

/// Renders the VS Code bottom multi-terminal panel with header buttons (`+ New`, `Alias`, `× Kill`),
/// optional `[Copy]` / `[Zoom%]` pills, inline alias rename bar, active PTY screen, and sessions list.
pub fn render_terminal(
    frame: &mut Frame,
    area: Rect,
    term: &mut IntegratedTerminal,
    theme: &Theme,
    focused: bool,
    terminal_zoom_level: i8,
) -> Option<(u16, u16)> {
    term.area = area;
    term.geometry.panel_area = area;
    term.geometry.pty_area = Rect::default();
    term.geometry.copy_btn_rect = Rect::default();
    term.geometry.zoom_btn_rect = Rect::default();
    term.geometry.session_hits.clear();
    term.geometry.new_btn_rect = Rect::default();
    term.geometry.rename_btn_rect = Rect::default();
    term.geometry.kill_btn_rect = Rect::default();
    term.geometry.list_area = Rect::default();

    let border_color = if focused {
        theme.border_focused
    } else {
        theme.border
    };

    let outer = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.bg_sidebar));
    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    if inner.width == 0 || inner.height < 2 {
        return None;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)])
        .split(inner);

    let header_area = rows[0];
    let body_area = rows[1];

    // 1. Header bar (either inline Alias rename prompt or VS Code action buttons).
    let rename_cursor = render_terminal_header(
        frame,
        header_area,
        term,
        theme,
        focused,
        terminal_zoom_level,
    );

    if let Some(err) = &term.spawn_error {
        frame.render_widget(
            Paragraph::new(Span::styled(
                format!(" Terminal error: {err}"),
                Style::default().fg(theme.git_deleted),
            )),
            body_area,
        );
        return rename_cursor;
    }

    // 2. Body split: active PTY screen (left) + VS Code Terminal Sessions sidebar (right).
    let show_sidebar = body_area.width >= 52;
    let pty_area = if show_sidebar {
        let side_w = 22u16.min(body_area.width / 3);
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(20), Constraint::Length(side_w)])
            .split(body_area);
        render_sessions_sidebar(frame, cols[1], term, theme);
        cols[0]
    } else {
        body_area
    };

    let pty_cursor = render_active_pty(
        frame,
        pty_area,
        term,
        theme,
        focused && term.rename_input.is_none(),
    );

    if rename_cursor.is_some() {
        rename_cursor
    } else {
        pty_cursor
    }
}

fn render_terminal_header(
    frame: &mut Frame,
    area: Rect,
    term: &mut IntegratedTerminal,
    theme: &Theme,
    focused: bool,
    terminal_zoom_level: i8,
) -> Option<(u16, u16)> {
    if let Some(input) = &term.rename_input {
        let prefix = " Rename terminal alias: ";
        let suffix = "  (Enter: save · Esc: cancel)";
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    prefix,
                    Style::default()
                        .fg(theme.accent)
                        .bg(theme.bg_tab_bar)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    input.clone(),
                    Style::default()
                        .fg(theme.fg)
                        .bg(theme.bg_cursor_line)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    suffix,
                    Style::default().fg(theme.fg_dim).bg(theme.bg_tab_bar),
                ),
            ]))
            .style(Style::default().bg(theme.bg_tab_bar)),
            area,
        );
        let cx = area.x + (prefix.chars().count() + input.chars().count()) as u16;
        return Some((cx.min(area.x + area.width.saturating_sub(1)), area.y));
    }

    let count = term.sessions.len();
    let active_alias = term
        .active_session()
        .map_or("shell", |s| s.alias.as_str())
        .to_string();
    let scroll_off = term.active_session().map_or(0, |s| s.scrollback_offset);
    let has_sel = term.has_selection();

    let left_title = if has_sel {
        format!(
            " TERMINAL ({count}) · {active_alias}  [SELECTED · Ctrl+C / Right-click: copy · Esc: clear] "
        )
    } else if scroll_off > 0 {
        format!(
            " TERMINAL ({count}) · {active_alias}  [SCROLLBACK: -{scroll_off} · Shift+End: live] "
        )
    } else {
        format!(
            " TERMINAL ({count}) · {active_alias}  •  Drag/DblClick: select  •  F2: alias  •  Esc: editor "
        )
    };

    let copy_btn = " ⎘ Copy ";
    let zoom_btn =
        (terminal_zoom_level != 0).then(|| format!(" {}% ", zoom_percent(terminal_zoom_level)));
    let new_btn = " + New ";
    let alias_btn = " ✎ Alias ";
    let kill_btn = " × Kill ";
    let copy_w = if has_sel {
        copy_btn.chars().count() as u16 + 1
    } else {
        0
    };
    let zoom_w = zoom_btn
        .as_ref()
        .map_or(0, |b| b.chars().count() as u16 + 1);
    let btns_w = copy_w
        + zoom_w
        + (new_btn.chars().count() + alias_btn.chars().count() + kill_btn.chars().count() + 2)
            as u16;

    let left_avail = area.width.saturating_sub(btns_w) as usize;
    let clipped_left: String = left_title.chars().take(left_avail).collect();

    frame.render_widget(
        Paragraph::new(Span::styled(
            clipped_left,
            Style::default()
                .fg(if has_sel || scroll_off > 0 {
                    theme.git_modified
                } else if focused {
                    theme.accent
                } else {
                    theme.fg_dim
                })
                .bg(theme.bg_tab_bar)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme.bg_tab_bar)),
        area,
    );

    if area.width > btns_w + 4 {
        let mut x = area.x + area.width - btns_w;

        if has_sel {
            let cw = copy_btn.chars().count() as u16;
            let copy_rect = Rect::new(x, area.y, cw, 1);
            term.geometry.copy_btn_rect = copy_rect;
            frame.render_widget(
                Paragraph::new(Span::styled(
                    copy_btn,
                    Style::default()
                        .fg(theme.fg_status_accent)
                        .bg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                )),
                copy_rect,
            );
            x += cw + 1;
        }

        if let Some(zbtn) = zoom_btn {
            let zw = zbtn.chars().count() as u16;
            let zoom_rect = Rect::new(x, area.y, zw, 1);
            term.geometry.zoom_btn_rect = zoom_rect;
            frame.render_widget(
                Paragraph::new(Span::styled(
                    zbtn,
                    Style::default()
                        .fg(theme.accent)
                        .bg(theme.bg_status_secondary)
                        .add_modifier(Modifier::BOLD),
                )),
                zoom_rect,
            );
            x += zw + 1;
        }

        let nw = new_btn.chars().count() as u16;
        let new_rect = Rect::new(x, area.y, nw, 1);
        term.geometry.new_btn_rect = new_rect;
        frame.render_widget(
            Paragraph::new(Span::styled(
                new_btn,
                Style::default()
                    .fg(theme.fg_status_accent)
                    .bg(theme.git_added)
                    .add_modifier(Modifier::BOLD),
            )),
            new_rect,
        );
        x += nw + 1;

        let aw = alias_btn.chars().count() as u16;
        let alias_rect = Rect::new(x, area.y, aw, 1);
        term.geometry.rename_btn_rect = alias_rect;
        frame.render_widget(
            Paragraph::new(Span::styled(
                alias_btn,
                Style::default()
                    .fg(theme.fg)
                    .bg(theme.bg_status_secondary)
                    .add_modifier(Modifier::BOLD),
            )),
            alias_rect,
        );
        x += aw + 1;

        let kw = kill_btn.chars().count() as u16;
        let kill_rect = Rect::new(x, area.y, kw, 1);
        term.geometry.kill_btn_rect = kill_rect;
        frame.render_widget(
            Paragraph::new(Span::styled(
                kill_btn,
                Style::default()
                    .fg(theme.git_deleted)
                    .bg(theme.bg_tab_bar)
                    .add_modifier(Modifier::BOLD),
            )),
            kill_rect,
        );
    }

    None
}

fn render_sessions_sidebar(
    frame: &mut Frame,
    area: Rect,
    term: &mut IntegratedTerminal,
    theme: &Theme,
) {
    let block = Block::default()
        .borders(Borders::LEFT)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg_activity_bar));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    term.geometry.list_area = inner;

    let visible = inner.height as usize;
    let max_w = inner.width as usize;
    let mut lines = Vec::with_capacity(visible);

    for (idx, sess) in term.sessions.iter().enumerate().take(visible) {
        let is_active = idx == term.active;
        let bg = if is_active {
            theme.bg_modal_selected
        } else {
            theme.bg_activity_bar
        };
        let row_y = inner.y + idx as u16;
        let row_rect = Rect::new(inner.x, row_y, inner.width, 1);
        let close_rect = Rect::new(inner.x + inner.width.saturating_sub(2), row_y, 2, 1);
        term.geometry.session_hits.push((row_rect, close_rect, idx));

        let label = format!("{}: {}", idx + 1, sess.alias);
        let avail = max_w.saturating_sub(6);
        let clipped: String = label.chars().take(avail).collect();
        let pad = max_w.saturating_sub(4 + clipped.chars().count() + 2);

        lines.push(Line::from(vec![
            Span::styled(
                if is_active { "▎" } else { " " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                " > ",
                Style::default()
                    .fg(if is_active {
                        theme.git_added
                    } else {
                        theme.fg_dim
                    })
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                clipped,
                Style::default()
                    .fg(if is_active { theme.fg } else { theme.fg_dim })
                    .bg(bg)
                    .add_modifier(if is_active {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            Span::styled(" ".repeat(pad), Style::default().bg(bg)),
            Span::styled("× ", Style::default().fg(theme.fg_dim).bg(bg)),
        ]));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_activity_bar)),
        inner,
    );
}

fn render_active_pty(
    frame: &mut Frame,
    area: Rect,
    term: &mut IntegratedTerminal,
    theme: &Theme,
    focused: bool,
) -> Option<(u16, u16)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    term.geometry.pty_area = area;
    let selection = term.selection;
    let session = term.active_session_mut()?;
    session.resize_if_needed(area.height, area.width);
    let scroll_off = session.scrollback_offset;
    let parser_arc = session.parser()?;
    let Ok(parser) = parser_arc.lock() else {
        return None;
    };
    let screen = parser.screen();

    let mut lines: Vec<Line> = Vec::with_capacity(area.height as usize);
    for row in 0..area.height {
        let mut spans: Vec<Span> = Vec::new();
        let mut current_style: Option<Style> = None;
        let mut run = String::new();

        for col in 0..area.width {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            let selected = selection.is_some_and(|sel| sel.contains(row, col));
            let (fg, bg) = if selected {
                (theme.fg, theme.bg_selection)
            } else {
                let fg = map_vt_color(cell.fgcolor(), theme.fg);
                let bg = map_vt_color(cell.bgcolor(), theme.bg_sidebar);
                if cell.inverse() { (bg, fg) } else { (fg, bg) }
            };
            let mut mods = Modifier::empty();
            if cell.bold() {
                mods |= Modifier::BOLD;
            }
            if cell.italic() {
                mods |= Modifier::ITALIC;
            }
            if cell.underline() {
                mods |= Modifier::UNDERLINED;
            }
            let style = Style::default().fg(fg).bg(bg).add_modifier(mods);
            let ch = if cell.has_contents() {
                cell.contents()
            } else {
                " ".to_string()
            };

            if current_style == Some(style) {
                run.push_str(&ch);
            } else {
                if let Some(prev) = current_style {
                    spans.push(Span::styled(std::mem::take(&mut run), prev));
                }
                current_style = Some(style);
                run.push_str(&ch);
            }
        }
        if let Some(style) = current_style {
            spans.push(Span::styled(run, style));
        }
        lines.push(Line::from(spans));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_sidebar)),
        area,
    );

    if focused && scroll_off == 0 && !screen.hide_cursor() {
        let (crow, ccol) = screen.cursor_position();
        let cx = area.x + ccol.min(area.width.saturating_sub(1));
        let cy = area.y + crow.min(area.height.saturating_sub(1));
        return Some((cx, cy));
    }
    None
}

fn map_vt_color(color: vt100::Color, default: Color) -> Color {
    match color {
        vt100::Color::Default => default,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}
