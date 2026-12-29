use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::core::theme::Theme;
use crate::features::explorer::{ActivityIcon, ExplorerPromptKind, ExplorerState};
use crate::features::git::{GitFileStatus, GitState};
use crate::shared::icon_theme::VsCodeIconTheme;
use crate::shared::icons::{
    IconMode, IconTint, activity_blockchain_icon, activity_explorer_icon, activity_extensions_icon,
    activity_help_icon, activity_palette_icon, activity_problems_icon, activity_quit_icon,
    activity_search_icon, activity_tasks_icon, activity_terminal_icon, activity_theme_icon,
    branch_icon, chevron_icon, dir_icon, file_icon,
};

pub const ACTIVITY_BAR_WIDTH: u16 = 4;

/// Renders the VS Code vertical Activity Bar on the far left (with Quit pinned at the bottom).
#[allow(clippy::too_many_arguments)]
pub fn render_activity_bar(
    frame: &mut Frame,
    area: Rect,
    explorer: &mut ExplorerState,
    explorer_active: bool,
    tasks_open: bool,
    pending_tasks: usize,
    git_open: bool,
    git_changes: usize,
    terminal_open: bool,
    problems_open: bool,
    extensions_open: bool,
    blockchain_active: bool,
    theme_picker_open: bool,
    theme: &Theme,
    icon_mode: IconMode,
) {
    explorer.geometry.activity_bar_area = area;
    explorer.geometry.activity_hits.clear();

    frame.render_widget(
        Block::default().style(Style::default().bg(theme.bg_activity_bar)),
        area,
    );

    let items = [
        (
            ActivityIcon::Explorer,
            activity_explorer_icon(icon_mode),
            explorer_active,
        ),
        (
            ActivityIcon::Tasks,
            activity_tasks_icon(icon_mode),
            tasks_open,
        ),
        (ActivityIcon::Search, activity_search_icon(icon_mode), false),
        (ActivityIcon::Git, branch_icon(icon_mode), git_open),
        (
            ActivityIcon::Extensions,
            activity_extensions_icon(icon_mode),
            extensions_open,
        ),
        (
            ActivityIcon::Problems,
            activity_problems_icon(icon_mode),
            problems_open,
        ),
        (
            ActivityIcon::Blockchain,
            activity_blockchain_icon(icon_mode),
            blockchain_active,
        ),
        (
            ActivityIcon::CommandPalette,
            activity_palette_icon(icon_mode),
            false,
        ),
        (
            ActivityIcon::Terminal,
            activity_terminal_icon(icon_mode),
            terminal_open,
        ),
        (
            ActivityIcon::Theme,
            activity_theme_icon(icon_mode),
            theme_picker_open,
        ),
        (ActivityIcon::Help, activity_help_icon(icon_mode), false),
    ];

    let max_y_for_top = area.y + area.height.saturating_sub(2);
    for (idx, (kind, icon, active)) in items.into_iter().enumerate() {
        let y = area.y + (idx as u16) * 2 + 1;
        if y >= max_y_for_top {
            break;
        }
        let rect = Rect::new(area.x, y, area.width, 1);
        explorer.geometry.activity_hits.push((rect, kind));

        let indicator = if active { "▎" } else { " " };
        let fg = if active {
            theme.accent
        } else if kind == ActivityIcon::Tasks && pending_tasks > 0 {
            theme.git_added
        } else if kind == ActivityIcon::Git && git_changes > 0 {
            theme.git_modified
        } else {
            theme.fg_dim
        };
        let line = Line::from(vec![
            Span::styled(indicator, Style::default().fg(theme.accent)),
            Span::styled(
                format!("{icon:^2}"),
                Style::default().fg(fg).add_modifier(if active {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
            ),
        ]);
        frame.render_widget(
            Paragraph::new(line)
                .alignment(Alignment::Left)
                .style(Style::default().bg(theme.bg_activity_bar)),
            rect,
        );
    }

    // Always pin clickable Quit (`⏻`) icon at the bottom of the Activity Bar.
    if area.height >= 2 {
        let qy = area.y + area.height - 2;
        let qrect = Rect::new(area.x, qy, area.width, 1);
        explorer
            .geometry
            .activity_hits
            .push((qrect, ActivityIcon::Quit));
        let qicon = activity_quit_icon(icon_mode);
        let qline = Line::from(vec![
            Span::raw(" "),
            Span::styled(
                format!("{qicon:^2}"),
                Style::default()
                    .fg(theme.git_deleted)
                    .add_modifier(Modifier::BOLD),
            ),
        ]);
        frame.render_widget(
            Paragraph::new(qline)
                .alignment(Alignment::Left)
                .style(Style::default().bg(theme.bg_activity_bar)),
            qrect,
        );
    }
}

/// Renders the VS Code File Explorer sidebar (supports VS Code Icon Themes & drag-resize border).
#[allow(clippy::too_many_arguments)]
pub fn render_explorer(
    frame: &mut Frame,
    area: Rect,
    explorer: &mut ExplorerState,
    git: &GitState,
    theme: &Theme,
    focused: bool,
    resizing_border: bool,
    icon_mode: IconMode,
    icon_theme: Option<&VsCodeIconTheme>,
) -> Option<(u16, u16)> {
    explorer.geometry.sidebar_area = area;
    explorer.geometry.resize_border_rect = Rect::new(
        area.x + area.width.saturating_sub(2),
        area.y,
        2.min(area.width),
        area.height,
    );

    let root_name = explorer
        .root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("WORKSPACE")
        .to_uppercase();

    let border_color = if resizing_border {
        theme.accent_secondary
    } else if focused {
        theme.border_focused
    } else {
        theme.border
    };

    let block = Block::default()
        .title(Span::styled(
            format!(" EXPLORER · {root_name} "),
            Style::default()
                .fg(if focused { theme.accent } else { theme.fg_dim })
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::RIGHT)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.bg_sidebar));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let has_prompt = explorer.prompt.is_some();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(if has_prompt {
            vec![
                Constraint::Length(1),
                Constraint::Min(1),
                Constraint::Length(3),
                Constraint::Length(1),
            ]
        } else {
            vec![
                Constraint::Length(1),
                Constraint::Min(1),
                Constraint::Length(1),
            ]
        })
        .split(inner);

    // Top clickable VS Code-style Explorer toolbar: `[Open Dir] [File] [+F] [+D]`
    render_explorer_toolbar(frame, chunks[0], explorer, theme);

    let list_area = chunks[1];
    explorer.geometry.list_area = list_area;
    let visible_height = list_area.height as usize;
    explorer.ensure_selected_visible(visible_height);

    let mut lines: Vec<Line> = Vec::with_capacity(visible_height);
    let max_width = list_area.width as usize;

    for row in 0..visible_height {
        let idx = explorer.scroll + row;
        let Some(entry) = explorer.entries.get(idx) else {
            lines.push(Line::raw(""));
            continue;
        };

        let is_selected = idx == explorer.selected;
        let bg = if is_selected && focused {
            theme.bg_modal_selected
        } else if is_selected {
            theme.bg_cursor_line
        } else {
            theme.bg_sidebar
        };

        let indent = "  ".repeat(entry.depth);
        let git_status = git.status_for(&entry.path);
        let name_color = match git_status {
            Some(GitFileStatus::Modified) => theme.git_modified,
            Some(GitFileStatus::Untracked | GitFileStatus::Added) => theme.git_added,
            Some(GitFileStatus::Deleted) => theme.git_deleted,
            _ if entry.is_dir => theme.fg,
            _ => theme.fg,
        };

        let mut spans = vec![Span::styled(format!(" {indent}"), Style::default().bg(bg))];

        if entry.is_dir {
            let chev = chevron_icon(entry.expanded, icon_mode);
            let (folder, folder_color) = icon_theme
                .and_then(|it| it.resolve_folder(&entry.name, entry.expanded, icon_mode))
                .unwrap_or_else(|| {
                    (
                        dir_icon(entry.expanded, icon_mode).to_string(),
                        IconTint::Folder.color(),
                    )
                });
            spans.push(Span::styled(
                format!("{chev} "),
                Style::default().fg(theme.fg_dim).bg(bg),
            ));
            spans.push(Span::styled(
                format!("{folder} "),
                Style::default().fg(folder_color).bg(bg),
            ));
        } else {
            let (icon, icon_color) = icon_theme
                .and_then(|it| it.resolve_file(&entry.path, icon_mode))
                .unwrap_or_else(|| {
                    let (ic, tint) = file_icon(&entry.path, icon_mode);
                    (ic.to_string(), tint.color())
                });
            spans.push(Span::styled("  ", Style::default().bg(bg)));
            spans.push(Span::styled(
                format!("{icon} "),
                Style::default().fg(icon_color).bg(bg),
            ));
        }

        let badge = git_status.map(|s| s.badge()).unwrap_or("");
        let reserved = indent.len() + 6 + if badge.is_empty() { 1 } else { 3 };
        let avail = max_width.saturating_sub(reserved);
        let display_name = truncate_str(&entry.name, avail);

        spans.push(Span::styled(
            display_name.clone(),
            Style::default()
                .fg(name_color)
                .bg(bg)
                .add_modifier(if entry.is_dir {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        ));

        let used = indent.len() + 5 + display_name.chars().count();
        let pad = max_width.saturating_sub(used + if badge.is_empty() { 0 } else { 2 });
        if pad > 0 {
            spans.push(Span::styled(" ".repeat(pad), Style::default().bg(bg)));
        }
        if !badge.is_empty() {
            spans.push(Span::styled(
                format!("{badge} "),
                Style::default()
                    .fg(name_color)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ));
        }

        lines.push(Line::from(spans));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_sidebar)),
        list_area,
    );

    let mut prompt_cursor = None;
    if let Some(prompt) = &explorer.prompt {
        let prompt_area = chunks[2];
        let (title, body_hint) = match &prompt.kind {
            ExplorerPromptKind::NewFile(_) => (" New File ", None),
            ExplorerPromptKind::NewFolder(_) => (" New Folder ", None),
            ExplorerPromptKind::Rename(_) => (" Rename ", None),
            ExplorerPromptKind::ConfirmDelete(p) => {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("item");
                (" Delete? (Enter/Esc) ", Some(format!("Remove {name}?")))
            }
        };

        let pblock = Block::default()
            .title(Span::styled(
                title,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(theme.border_focused))
            .style(Style::default().bg(theme.bg_modal));
        let pinner = pblock.inner(prompt_area);
        frame.render_widget(pblock, prompt_area);

        if let Some(hint) = body_hint {
            frame.render_widget(
                Paragraph::new(Span::styled(hint, Style::default().fg(theme.git_deleted))),
                pinner,
            );
        } else {
            frame.render_widget(
                Paragraph::new(Span::styled(
                    prompt.input.clone(),
                    Style::default().fg(theme.fg),
                )),
                pinner,
            );
            let cx = pinner.x + prompt.input.chars().count() as u16;
            prompt_cursor = Some((cx.min(pinner.x + pinner.width.saturating_sub(1)), pinner.y));
        }
    }

    let hint_area = chunks[chunks.len() - 1];
    let hint_text = if focused {
        " n:file  N:dir  r:rename  Del:rm "
    } else {
        " Ctrl+B:hide  Ctrl+Shift+E:focus "
    };
    frame.render_widget(
        Paragraph::new(Span::styled(hint_text, Style::default().fg(theme.fg_dim)))
            .style(Style::default().bg(theme.bg_sidebar)),
        hint_area,
    );

    prompt_cursor
}

fn render_explorer_toolbar(
    frame: &mut Frame,
    area: Rect,
    explorer: &mut ExplorerState,
    theme: &Theme,
) {
    explorer.geometry.open_folder_btn_rect = Rect::default();
    explorer.geometry.open_file_btn_rect = Rect::default();
    explorer.geometry.new_file_btn_rect = Rect::default();
    explorer.geometry.new_folder_btn_rect = Rect::default();

    if area.width < 12 || area.height == 0 {
        return;
    }

    let mut x = area.x + 1;
    let max_x = area.x + area.width;
    let mut spans = vec![Span::styled(" ", Style::default().bg(theme.bg_sidebar))];

    let buttons: [(&str, ratatui::style::Color, u8); 4] = [
        ("Open Dir", theme.accent, 0),
        ("File", theme.accent_secondary, 1),
        ("+F", theme.git_added, 2),
        ("+D", theme.git_modified, 3),
    ];

    for (label, color, kind) in buttons {
        let pill = format!(" {label} ");
        let w = pill.chars().count() as u16;
        if x + w > max_x {
            break;
        }
        let rect = Rect::new(x, area.y, w, 1);
        match kind {
            0 => explorer.geometry.open_folder_btn_rect = rect,
            1 => explorer.geometry.open_file_btn_rect = rect,
            2 => explorer.geometry.new_file_btn_rect = rect,
            _ => explorer.geometry.new_folder_btn_rect = rect,
        }
        spans.push(Span::styled(
            pill,
            Style::default()
                .fg(color)
                .bg(theme.bg_cursor_line)
                .add_modifier(Modifier::BOLD),
        ));
        x += w;
        if x < max_x {
            spans.push(Span::styled(" ", Style::default().bg(theme.bg_sidebar)));
            x += 1;
        }
    }

    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.bg_sidebar)),
        area,
    );
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars > 1 {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    } else {
        "…".to_string()
    }
}
