use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::core::theme::Theme;
use crate::features::integrated_terminal::IntegratedTerminal;

/// Renders the VS Code bottom integrated terminal panel and returns cursor coordinates when focused.
pub fn render_terminal(
    frame: &mut Frame,
    area: Rect,
    term: &mut IntegratedTerminal,
    theme: &Theme,
    focused: bool,
) -> Option<(u16, u16)> {
    term.area = area;

    let border_color = if focused {
        theme.border_focused
    } else {
        theme.border
    };

    let title = if term.scrollback_offset > 0 {
        format!(
            " TERMINAL ({})  [SCROLLBACK: -{} lines · Shift+End: live] ",
            term.shell_label, term.scrollback_offset
        )
    } else {
        format!(
            " TERMINAL ({})  •  Shift+PgUp/Wheel: scrollback  •  Ctrl+` toggle  •  Esc: editor ",
            term.shell_label
        )
    };

    let block = Block::default()
        .title(Span::styled(
            title,
            Style::default()
                .fg(if focused { theme.accent } else { theme.fg_dim })
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::TOP)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.bg_sidebar));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width == 0 || inner.height == 0 {
        return None;
    }

    if let Some(err) = &term.spawn_error {
        frame.render_widget(
            Paragraph::new(Span::styled(
                format!(" Terminal error: {err}"),
                Style::default().fg(theme.git_deleted),
            )),
            inner,
        );
        return None;
    }

    term.resize_if_needed(inner.height, inner.width);

    let parser_arc = term.parser()?;
    let Ok(parser) = parser_arc.lock() else {
        return None;
    };
    let screen = parser.screen();

    let mut lines: Vec<Line> = Vec::with_capacity(inner.height as usize);
    for row in 0..inner.height {
        let mut spans: Vec<Span> = Vec::new();
        let mut current_style: Option<Style> = None;
        let mut run = String::new();

        for col in 0..inner.width {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            let fg = map_vt_color(cell.fgcolor(), theme.fg);
            let bg = map_vt_color(cell.bgcolor(), theme.bg_sidebar);
            let (fg, bg) = if cell.inverse() { (bg, fg) } else { (fg, bg) };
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
        inner,
    );

    if focused && term.scrollback_offset == 0 && !screen.hide_cursor() {
        let (crow, ccol) = screen.cursor_position();
        let cx = inner.x + ccol.min(inner.width.saturating_sub(1));
        let cy = inner.y + crow.min(inner.height.saturating_sub(1));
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
