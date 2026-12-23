use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::core::theme::Theme;
use crate::features::extensions::ExtensionsState;
use crate::shared::icons::{IconMode, search_icon};
use crate::shared::rect_ext::centered_rect;

/// Renders the VS Code Extensions Marketplace (`Ctrl+Shift+X`) backed by Open VSX + Bun linters.
pub fn render_extensions_modal(
    frame: &mut Frame,
    area: Rect,
    state: &mut ExtensionsState,
    theme: &Theme,
    icon_mode: IconMode,
) -> Option<(u16, u16)> {
    if !state.open {
        return None;
    }

    let modal = centered_rect(86, 80, area);
    frame.render_widget(Clear, modal);

    let title = if state.loading {
        " Extensions — Open VSX Marketplace (Loading...) "
    } else {
        " Extensions — Open VSX Marketplace + Bun Linters (Esc: close) "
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
    let inner = outer.inner(modal);
    frame.render_widget(outer, modal);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // search input
            Constraint::Min(4),    // split list + details
            Constraint::Length(1), // status footer
        ])
        .split(inner);

    // Search input.
    let s_icon = search_icon(icon_mode);
    let prefix = format!(" {s_icon} Search Open VSX: ");
    let input_block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg_modal));
    let input_inner = input_block.inner(rows[0]);
    frame.render_widget(input_block, rows[0]);

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(prefix.clone(), Style::default().fg(theme.accent)),
            Span::styled(state.query.clone(), Style::default().fg(theme.fg)),
            Span::styled(
                if state.query.is_empty() {
                    "  (type query + Enter to search open-vsx.org, or pick below)"
                } else {
                    "  (Enter: search · Ctrl+I: install)"
                },
                Style::default().fg(theme.fg_dim),
            ),
        ])),
        input_inner,
    );

    // Split left list + right details card.
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
        .split(rows[1]);

    render_ext_list(frame, cols[0], state, theme);
    render_ext_details(frame, cols[1], state, theme);

    // Footer status line.
    frame.render_widget(
        Paragraph::new(Span::styled(
            format!(" {} ", state.status_line),
            Style::default().fg(theme.accent_secondary),
        ))
        .style(Style::default().bg(theme.bg_sidebar)),
        rows[2],
    );

    let cx = input_inner.x + (prefix.chars().count() + state.query.chars().count()) as u16;
    Some((
        cx.min(input_inner.x + input_inner.width.saturating_sub(1)),
        input_inner.y,
    ))
}

fn render_ext_list(frame: &mut Frame, area: Rect, state: &mut ExtensionsState, theme: &Theme) {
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

    let mut lines = Vec::with_capacity(visible);
    for row in 0..visible {
        let idx = state.scroll + row;
        let Some(ext) = state.results.get(idx) else {
            break;
        };
        let is_sel = idx == state.selected;
        let bg = if is_sel {
            theme.bg_modal_selected
        } else {
            theme.bg_modal
        };
        let installed = state.is_installed(&ext.id);

        let mut spans = vec![
            Span::styled(
                if is_sel { "▎ " } else { "  " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                ext.display_name.clone(),
                Style::default()
                    .fg(theme.fg)
                    .bg(bg)
                    .add_modifier(if is_sel {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
        ];

        if installed {
            spans.push(Span::styled(
                " [Installed]",
                Style::default()
                    .fg(theme.git_added)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ));
        } else {
            spans.push(Span::styled(
                format!("  [{}]", ext.category),
                Style::default().fg(theme.accent_secondary).bg(bg),
            ));
        }
        lines.push(Line::from(spans));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        inner,
    );
}

fn render_ext_details(frame: &mut Frame, area: Rect, state: &ExtensionsState, theme: &Theme) {
    let Some(ext) = state.selected_extension() else {
        return;
    };
    let installed = state.is_installed(&ext.id);

    let mut lines = vec![
        Line::from(Span::styled(
            format!(" {}", ext.display_name),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!(" {}  •  v{}  •  {}", ext.id, ext.version, ext.category),
            Style::default().fg(theme.fg_dim),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            format!(" {}", ext.description),
            Style::default().fg(theme.fg),
        )),
        Line::raw(""),
    ];

    if let Some(bun_pkg) = &ext.bun_package {
        lines.push(Line::from(vec![
            Span::styled(" Bun Engine: ", Style::default().fg(theme.accent_secondary)),
            Span::styled(
                format!("bun add -g {bun_pkg}"),
                Style::default().fg(theme.git_added),
            ),
        ]));
    }
    if ext.category == "Color Theme" {
        lines.push(Line::from(Span::styled(
            " Themes inside .vsix are loaded live and selectable in Command Palette!",
            Style::default().fg(theme.git_added),
        )));
    }

    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::styled(
            if installed {
                " [Ctrl+I / Tab] Reinstall "
            } else {
                " [Ctrl+I / Tab] Install "
            },
            Style::default()
                .fg(theme.fg_status_accent)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        if installed {
            Span::styled(
                " [Delete] Uninstall ",
                Style::default()
                    .fg(theme.fg)
                    .bg(theme.git_deleted)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled(
                " [Enter] Search / Install ",
                Style::default().fg(theme.fg_dim),
            )
        },
    ]));

    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .style(Style::default().bg(theme.bg)),
        area,
    );
}
