use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use crate::core::keymap::SHORTCUT_REFERENCE;
use crate::core::theme::Theme;
use crate::features::command_palette::{
    BrowserEntryKind, CommandPaletteState, OverlayKind, ThemePickerChoice,
};
use crate::shared::rect_ext::{centered_rect, top_centered_rect};

pub fn render_overlay(
    frame: &mut Frame,
    area: Rect,
    state: &mut CommandPaletteState,
    theme: &Theme,
) -> Option<(u16, u16)> {
    match state.open? {
        OverlayKind::CommandPalette => render_palette(frame, area, state, theme),
        OverlayKind::ThemePicker => render_theme_picker(frame, area, state, theme),
        OverlayKind::IconThemePicker => render_icon_theme_picker(frame, area, state, theme),
        OverlayKind::OpenFile | OverlayKind::OpenFolder => {
            render_file_browser(frame, area, state, theme)
        }
        OverlayKind::GoToLine => render_goto_line(frame, area, state, theme),
        OverlayKind::ExpoRoutes => render_expo_routes(frame, area, state, theme),
        OverlayKind::ShortcutsHelp => {
            render_shortcuts_help(frame, area, state, theme);
            None
        }
        OverlayKind::QuitConfirm => {
            render_quit_confirm(frame, area, state, theme);
            None
        }
    }
}

fn render_file_browser(
    frame: &mut Frame,
    area: Rect,
    state: &mut CommandPaletteState,
    theme: &Theme,
) -> Option<(u16, u16)> {
    let is_folder = state.open == Some(OverlayKind::OpenFolder);
    let modal = centered_rect(76, 76, area);
    state.modal_area = modal;
    state.browser_confirm_btn_rect = Rect::default();
    frame.render_widget(Clear, modal);

    let title = if is_folder {
        " Open Folder (Switch Workspace) · Enter to browse · Ctrl+Enter to open "
    } else {
        " Open File from Disk · Enter to open file/folder · Backspace to go up "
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
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Current path banner
            Constraint::Length(2), // Filter / direct path input
            Constraint::Min(3),    // Directory entries
            Constraint::Length(1), // Footer with clickable Confirm Folder button
        ])
        .split(inner);

    let dir_display = state.browser_dir.display().to_string();
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                " Dir: ",
                Style::default()
                    .fg(theme.accent_secondary)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(dir_display, Style::default().fg(theme.fg)),
        ]))
        .style(Style::default().bg(theme.bg_sidebar)),
        chunks[0],
    );

    let input_block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg_modal));
    let input_inner = input_block.inner(chunks[1]);
    frame.render_widget(input_block, chunks[1]);

    let prompt = " Path / Filter: ";
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                prompt,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(state.query.clone(), Style::default().fg(theme.fg)),
        ])),
        input_inner,
    );

    let list_area = chunks[2];
    state.list_area = list_area;
    let visible = list_area.height as usize;
    if visible > 0 {
        if state.selected < state.scroll {
            state.scroll = state.selected;
        } else if state.selected >= state.scroll + visible {
            state.scroll = state.selected + 1 - visible;
        }
    }

    let mut lines = Vec::with_capacity(visible);
    if state.browser_entries.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No matching entries in this directory.",
            Style::default().fg(theme.fg_dim),
        )));
    } else {
        for row in 0..visible {
            let idx = state.scroll + row;
            let Some(entry) = state.browser_entries.get(idx) else {
                break;
            };
            let is_sel = idx == state.selected;
            let bg = if is_sel {
                theme.bg_modal_selected
            } else {
                theme.bg_modal
            };
            let (badge, color) = match entry.kind {
                BrowserEntryKind::ConfirmCurrentFolder => (" ✓ ", theme.git_added),
                BrowserEntryKind::ParentDir => (" ↰ ", theme.accent_secondary),
                BrowserEntryKind::Directory => (" ▸ ", theme.accent),
                BrowserEntryKind::File => (" · ", theme.fg),
            };
            lines.push(Line::from(vec![
                Span::styled(
                    if is_sel { "▎" } else { " " },
                    Style::default().fg(theme.accent).bg(bg),
                ),
                Span::styled(
                    badge,
                    Style::default()
                        .fg(color)
                        .bg(bg)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    entry.label.clone(),
                    Style::default()
                        .fg(if entry.kind == BrowserEntryKind::ConfirmCurrentFolder {
                            theme.git_added
                        } else {
                            theme.fg
                        })
                        .bg(bg)
                        .add_modifier(
                            if is_sel || entry.kind == BrowserEntryKind::ConfirmCurrentFolder {
                                Modifier::BOLD
                            } else {
                                Modifier::empty()
                            },
                        ),
                ),
            ]));
        }
    }
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        list_area,
    );

    let footer_area = chunks[3];
    if is_folder {
        let btn = " [ ✓ Open This Folder ] ";
        let btn_w = btn.chars().count() as u16;
        state.browser_confirm_btn_rect = Rect::new(
            footer_area.x + 1,
            footer_area.y,
            btn_w.min(footer_area.width),
            1,
        );
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::raw(" "),
                Span::styled(
                    btn,
                    Style::default()
                        .fg(theme.fg_status_accent)
                        .bg(theme.git_added)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "  [Enter] Enter Folder  [Backspace] Parent  [Esc] Cancel",
                    Style::default().fg(theme.fg_dim),
                ),
            ]))
            .style(Style::default().bg(theme.bg_sidebar)),
            footer_area,
        );
    } else {
        frame.render_widget(
            Paragraph::new(Line::from(vec![Span::styled(
                " [Enter/Click] Open File or Enter Folder  [Backspace] Parent  [Type ~/path] Jump  [Esc] Cancel",
                Style::default().fg(theme.fg_dim),
            )]))
            .style(Style::default().bg(theme.bg_sidebar)),
            footer_area,
        );
    }

    let cx = input_inner.x + (prompt.chars().count() + state.query.chars().count()) as u16;
    Some((
        cx.min(input_inner.x + input_inner.width.saturating_sub(1)),
        input_inner.y,
    ))
}

fn render_icon_theme_picker(
    frame: &mut Frame,
    area: Rect,
    state: &mut CommandPaletteState,
    theme: &Theme,
) -> Option<(u16, u16)> {
    let list_rows = state.filtered_icon_themes.len().clamp(5, 14) as u16;
    let modal = top_centered_rect(66, list_rows + 5, area);
    state.modal_area = modal;
    frame.render_widget(Clear, modal);

    let block = Block::default()
        .title(Span::styled(
            " Select File Icon Theme (VS Code / Open VSX · Live Preview) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));

    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(inner);

    let input_block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg_modal));
    let input_inner = input_block.inner(chunks[0]);
    frame.render_widget(input_block, chunks[0]);

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                " Icons: ",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(state.query.clone(), Style::default().fg(theme.fg)),
        ])),
        input_inner,
    );

    let list_area = chunks[1];
    state.list_area = list_area;
    let visible = list_area.height as usize;
    if visible > 0 {
        if state.selected < state.scroll {
            state.scroll = state.selected;
        } else if state.selected >= state.scroll + visible {
            state.scroll = state.selected + 1 - visible;
        }
    }

    let max_w = list_area.width as usize;
    let mut lines = Vec::with_capacity(visible);
    for row in 0..visible {
        let idx = state.scroll + row;
        let Some(item) = state.filtered_icon_themes.get(idx) else {
            break;
        };
        let is_sel = idx == state.selected;
        let is_active = item
            .choice
            .display_name()
            .eq_ignore_ascii_case(&state.active_icon_theme_name);
        let bg = if is_sel {
            theme.bg_modal_selected
        } else {
            theme.bg_modal
        };

        let name = item.choice.display_name();
        let badge = item.choice.source_badge();
        let used = 4 + name.chars().count() + badge.chars().count() + 2;
        let pad = max_w.saturating_sub(used);

        lines.push(Line::from(vec![
            Span::styled(
                if is_sel { "▎ " } else { "  " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                if is_active { "✓ " } else { "  " },
                Style::default()
                    .fg(theme.git_added)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                name.to_string(),
                Style::default()
                    .fg(theme.fg)
                    .bg(bg)
                    .add_modifier(if is_sel {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            Span::styled(" ".repeat(pad), Style::default().bg(bg)),
            Span::styled(
                format!(" {badge} "),
                Style::default().fg(theme.fg_dim).bg(bg),
            ),
        ]));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        list_area,
    );

    let cx = input_inner.x + 8 + state.query.chars().count() as u16;
    Some((
        cx.min(input_inner.x + input_inner.width.saturating_sub(1)),
        input_inner.y,
    ))
}

fn render_theme_picker(
    frame: &mut Frame,
    area: Rect,
    state: &mut CommandPaletteState,
    theme: &Theme,
) -> Option<(u16, u16)> {
    let list_rows = state.filtered_themes.len().clamp(6, 14) as u16;
    let modal = top_centered_rect(64, list_rows + 5, area);
    state.modal_area = modal;
    frame.render_widget(Clear, modal);

    let block = Block::default()
        .title(Span::styled(
            " Select Color Theme (↑↓ Live Preview · Enter Apply · Esc Cancel) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));

    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(inner);

    let input_block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg_modal));
    let input_inner = input_block.inner(chunks[0]);
    frame.render_widget(input_block, chunks[0]);

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                " Theme: ",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(state.query.clone(), Style::default().fg(theme.fg)),
        ])),
        input_inner,
    );

    let list_area = chunks[1];
    state.list_area = list_area;
    let visible = list_area.height as usize;
    if visible > 0 {
        if state.selected < state.scroll {
            state.scroll = state.selected;
        } else if state.selected >= state.scroll + visible {
            state.scroll = state.selected + 1 - visible;
        }
    }

    let max_w = list_area.width as usize;
    let mut lines = Vec::with_capacity(visible);

    for row in 0..visible {
        let idx = state.scroll + row;
        let Some(item) = state.filtered_themes.get(idx) else {
            break;
        };
        let is_sel = idx == state.selected;
        let is_active = item
            .choice
            .display_name()
            .eq_ignore_ascii_case(&state.active_theme_name);
        let bg = if is_sel {
            theme.bg_modal_selected
        } else {
            theme.bg_modal
        };

        let mut spans = vec![
            Span::styled(
                if is_sel { "▎ " } else { "  " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                if is_active { "✓ " } else { "  " },
                Style::default()
                    .fg(theme.git_added)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
        ];

        // Visual color swatches for built-in themes.
        let mut swatch_w = 0usize;
        if let ThemePickerChoice::Builtin(id) = &item.choice {
            let p = id.palette();
            spans.push(Span::styled("██", Style::default().fg(p.bg).bg(bg)));
            spans.push(Span::styled("██", Style::default().fg(p.accent).bg(bg)));
            spans.push(Span::styled(
                "██",
                Style::default().fg(p.accent_secondary).bg(bg),
            ));
            spans.push(Span::styled("██ ", Style::default().fg(p.git_added).bg(bg)));
            swatch_w = 9;
        }

        let name = item.choice.display_name();
        let badge = item.choice.source_badge();
        spans.push(Span::styled(
            name.to_string(),
            Style::default()
                .fg(theme.fg)
                .bg(bg)
                .add_modifier(if is_sel {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        ));

        let used = 4 + swatch_w + name.chars().count() + badge.chars().count() + 2;
        let pad = max_w.saturating_sub(used);
        spans.push(Span::styled(" ".repeat(pad), Style::default().bg(bg)));
        spans.push(Span::styled(
            format!(" {badge} "),
            Style::default().fg(theme.fg_dim).bg(bg),
        ));

        lines.push(Line::from(spans));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        list_area,
    );

    let cx = input_inner.x + 8 + state.query.chars().count() as u16;
    Some((
        cx.min(input_inner.x + input_inner.width.saturating_sub(1)),
        input_inner.y,
    ))
}

fn render_palette(
    frame: &mut Frame,
    area: Rect,
    state: &mut CommandPaletteState,
    theme: &Theme,
) -> Option<(u16, u16)> {
    let modal = top_centered_rect(76, 18, area);
    frame.render_widget(Clear, modal);

    let block = Block::default()
        .title(Span::styled(
            " Command Palette — Type a command or theme ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));

    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(inner);

    let input_block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg_modal));
    let input_inner = input_block.inner(chunks[0]);
    frame.render_widget(input_block, chunks[0]);

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                " > ",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(state.query.clone(), Style::default().fg(theme.fg)),
        ])),
        input_inner,
    );

    let list_area = chunks[1];
    let visible = list_area.height as usize;
    if visible > 0 {
        if state.selected < state.scroll {
            state.scroll = state.selected;
        } else if state.selected >= state.scroll + visible {
            state.scroll = state.selected + 1 - visible;
        }
    }

    let max_w = list_area.width as usize;
    let mut lines = Vec::with_capacity(visible);

    for row in 0..visible {
        let idx = state.scroll + row;
        let Some(item) = state.filtered.get(idx) else {
            break;
        };
        let is_sel = idx == state.selected;
        let bg = if is_sel {
            theme.bg_modal_selected
        } else {
            theme.bg_modal
        };

        let left = format!("{}: {}", item.command.category, item.command.label);
        let right = item.command.shortcut.as_str();
        let used = 2 + left.chars().count() + right.chars().count() + 2;
        let pad = max_w.saturating_sub(used);

        let mut spans = vec![Span::styled(
            if is_sel { "▎ " } else { "  " },
            Style::default().fg(theme.accent).bg(bg),
        )];
        for (ci, ch) in left.chars().enumerate() {
            let matched = item.fuzzy.indices.contains(&ci);
            let is_cat = ci <= item.command.category.len();
            let fg = if matched {
                theme.match_highlight
            } else if is_cat {
                theme.accent_secondary
            } else {
                theme.fg
            };
            spans.push(Span::styled(
                ch.to_string(),
                Style::default().fg(fg).bg(bg).add_modifier(if matched {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
            ));
        }
        spans.push(Span::styled(" ".repeat(pad), Style::default().bg(bg)));
        if !right.is_empty() {
            spans.push(Span::styled(
                format!(" {right} "),
                Style::default().fg(theme.accent).bg(theme.bg_cursor_line),
            ));
        }

        lines.push(Line::from(spans));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        list_area,
    );

    let cx = input_inner.x + 3 + state.query.chars().count() as u16;
    Some((
        cx.min(input_inner.x + input_inner.width.saturating_sub(1)),
        input_inner.y,
    ))
}

fn render_expo_routes(
    frame: &mut Frame,
    area: Rect,
    state: &mut CommandPaletteState,
    theme: &Theme,
) -> Option<(u16, u16)> {
    let modal = top_centered_rect(76, 18, area);
    state.modal_area = modal;
    frame.render_widget(Clear, modal);

    let block = Block::default()
        .title(Span::styled(
            " Expo Router · Route Map (Enter to open · Esc to close) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));

    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    if inner.height < 2 {
        return None;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)])
        .split(inner);

    let prompt = format!("> {}", state.query);
    frame.render_widget(
        Paragraph::new(prompt.as_str()).style(Style::default().fg(theme.fg).bg(theme.bg_modal)),
        chunks[0],
    );

    let list_area = chunks[1];
    state.list_area = list_area;
    let visible_h = list_area.height as usize;
    if state.selected < state.scroll {
        state.scroll = state.selected;
    } else if visible_h > 0 && state.selected >= state.scroll + visible_h {
        state.scroll = state.selected + 1 - visible_h;
    }

    if state.filtered_expo_routes.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                " No Expo Router routes found (expected src/app/ or app/).",
                Style::default().fg(theme.fg_dim),
            ))
            .style(Style::default().bg(theme.bg_modal)),
            list_area,
        );
    } else {
        let mut lines = Vec::with_capacity(visible_h);
        for (offset, &route_idx) in state
            .filtered_expo_routes
            .iter()
            .skip(state.scroll)
            .take(visible_h)
            .enumerate()
        {
            let Some(route) = state.expo_routes.get(route_idx) else {
                continue;
            };
            let abs_idx = state.scroll + offset;
            let is_sel = abs_idx == state.selected;
            let bg = if is_sel {
                theme.bg_modal_selected
            } else {
                theme.bg_modal
            };
            let tag = if route.is_layout { "LAYOUT" } else { "ROUTE " };
            let tag_color = if route.is_layout {
                theme.accent_secondary
            } else {
                theme.git_added
            };
            let route_col = format!(" {:<28}", route.route);
            let avail_rel = (list_area.width as usize).saturating_sub(route_col.len() + 10);
            let rel_clipped: String = route.rel_path.chars().take(avail_rel).collect();
            let used = route_col.chars().count() + 8 + rel_clipped.chars().count();
            let pad = (list_area.width as usize).saturating_sub(used);

            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {tag} "),
                    Style::default()
                        .fg(tag_color)
                        .bg(bg)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(route_col, Style::default().fg(theme.fg).bg(bg)),
                Span::styled(rel_clipped, Style::default().fg(theme.fg_dim).bg(bg)),
                Span::styled(" ".repeat(pad), Style::default().bg(bg)),
            ]));
        }
        frame.render_widget(
            Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
            list_area,
        );
    }

    let cx = chunks[0].x + (prompt.chars().count() as u16).min(chunks[0].width.saturating_sub(1));
    Some((cx, chunks[0].y))
}

fn render_goto_line(
    frame: &mut Frame,
    area: Rect,
    state: &CommandPaletteState,
    theme: &Theme,
) -> Option<(u16, u16)> {
    let modal = top_centered_rect(44, 3, area);
    frame.render_widget(Clear, modal);

    let block = Block::default()
        .title(Span::styled(
            " Go to Line (Enter to jump) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" Line #: ", Style::default().fg(theme.accent)),
            Span::styled(state.query.clone(), Style::default().fg(theme.fg)),
        ])),
        inner,
    );

    let cx = inner.x + 9 + state.query.chars().count() as u16;
    Some((cx.min(inner.x + inner.width.saturating_sub(1)), inner.y))
}

fn render_shortcuts_help(
    frame: &mut Frame,
    area: Rect,
    state: &mut CommandPaletteState,
    theme: &Theme,
) {
    let modal = centered_rect(68, 78, area);
    frame.render_widget(Clear, modal);

    let block = Block::default()
        .title(Span::styled(
            " nimodo Keyboard Shortcuts (100% VS Code — Zero Vim Modes) — Esc to close ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let visible = inner.height as usize;
    let max_scroll = SHORTCUT_REFERENCE.len().saturating_sub(visible);
    if state.scroll > max_scroll {
        state.scroll = max_scroll;
    }

    let mut lines = Vec::with_capacity(visible);
    for entry in SHORTCUT_REFERENCE.iter().skip(state.scroll).take(visible) {
        lines.push(Line::from(vec![
            Span::styled(
                format!(" {:<11} ", entry.category),
                Style::default().fg(theme.accent_secondary),
            ),
            Span::styled(
                format!(" {:<20} ", entry.keys),
                Style::default()
                    .fg(theme.accent)
                    .bg(theme.bg_cursor_line)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("  {}", entry.label), Style::default().fg(theme.fg)),
        ]));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        inner,
    );
}

fn render_quit_confirm(frame: &mut Frame, area: Rect, state: &CommandPaletteState, theme: &Theme) {
    let modal = top_centered_rect(64, (8 + state.unsaved_files.len().min(6)) as u16, area);
    frame.render_widget(Clear, modal);

    let block = Block::default()
        .title(Span::styled(
            " Unsaved Changes — Quit nimodo? ",
            Style::default()
                .fg(theme.git_modified)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.git_modified))
        .style(Style::default().bg(theme.bg_modal));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let mut lines = vec![Line::from(Span::styled(
        " You have unsaved changes in:",
        Style::default().fg(theme.fg),
    ))];
    for f in state.unsaved_files.iter().take(6) {
        lines.push(Line::from(Span::styled(
            format!("   ● {f}"),
            Style::default()
                .fg(theme.git_modified)
                .add_modifier(Modifier::BOLD),
        )));
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::raw(" "),
        Span::styled(
            " [S] Save All & Quit ",
            Style::default()
                .fg(theme.fg_status_accent)
                .bg(theme.git_added)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            " [D / Enter] Discard & Quit ",
            Style::default()
                .fg(theme.fg)
                .bg(theme.git_deleted)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            " [Esc] Cancel ",
            Style::default().fg(theme.fg).bg(theme.bg_cursor_line),
        ),
    ]));

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        inner,
    );
}
