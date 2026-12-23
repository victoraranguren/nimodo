use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use crate::core::theme::Theme;
use crate::features::git::{DiffLineKind, GitDiffTab, GitFileStatus, GitState};
use crate::shared::icons::{IconMode, branch_icon, file_icon};
use crate::shared::rect_ext::centered_rect;

const ADDED_BG: Color = Color::Rgb(24, 48, 34);
const REMOVED_BG: Color = Color::Rgb(58, 28, 34);

/// Renders the VS Code / GitLens Source Control & Unified Diff Viewer overlay (`Ctrl+Shift+G` / `Alt+D`).
pub fn render_git_diff_modal(
    frame: &mut Frame,
    area: Rect,
    git: &mut GitState,
    theme: &Theme,
    icon_mode: IconMode,
) {
    let modal = centered_rect(90, 86, area);
    git.modal.geometry.modal_area = modal;
    frame.render_widget(Clear, modal);

    let branch = git.branch.as_deref().unwrap_or("detached");
    let b_icon = branch_icon(icon_mode);
    let title = format!(
        " {b_icon} GitLens & Diff · {branch} · {} changed ({} staged) ",
        git.changed_count(),
        git.staged_count()
    );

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
            Constraint::Length(1), // Mode tabs
            Constraint::Min(4),    // Left files/commits + Right diff viewer
            Constraint::Length(1), // Footer key hints
        ])
        .split(inner);

    render_tab_strip(
        frame,
        rows[0],
        git.modal.tab,
        &git.modal.target_label,
        theme,
    );

    let panes = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(32), Constraint::Percentage(68)])
        .split(rows[1]);

    git.modal.geometry.files_area = panes[0];
    git.modal.geometry.diff_area = panes[1];

    match git.modal.tab {
        GitDiffTab::History => render_commit_list(frame, panes[0], git, theme),
        GitDiffTab::Working | GitDiffTab::Staged => {
            render_changed_files_list(frame, panes[0], git, theme, icon_mode);
        }
    }
    render_diff_pane(frame, panes[1], git, theme);

    let footer = match git.modal.tab {
        GitDiffTab::History => {
            " ↑↓:Commits  PgUp/PgDn/Wheel:Scroll Diff  Tab:Working/Staged/History  Enter:Open File  r:Refresh  Esc:Close "
        }
        _ => {
            " ↑↓:Files  PgUp/PgDn/Wheel:Scroll Diff  s:Stage/Unstage  Tab:Working/Staged/History  Enter:Open Hunk  r:Refresh  Esc:Close "
        }
    };
    frame.render_widget(
        Paragraph::new(Span::styled(footer, Style::default().fg(theme.fg_dim)))
            .style(Style::default().bg(theme.bg_status_bar)),
        rows[2],
    );
}

fn render_tab_strip(
    frame: &mut Frame,
    area: Rect,
    active_tab: GitDiffTab,
    target_label: &str,
    theme: &Theme,
) {
    let tabs = [GitDiffTab::Working, GitDiffTab::Staged, GitDiffTab::History];
    let mut spans = vec![Span::raw(" ")];
    for tab in tabs {
        let is_active = tab == active_tab;
        spans.push(Span::styled(
            format!(" {} ", tab.label()),
            if is_active {
                Style::default()
                    .fg(theme.fg_status_accent)
                    .bg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.fg_dim).bg(theme.bg_cursor_line)
            },
        ));
        spans.push(Span::raw(" "));
    }
    spans.push(Span::styled(
        format!("  Target: {target_label}"),
        Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.bg_modal)),
        area,
    );
}

fn render_changed_files_list(
    frame: &mut Frame,
    area: Rect,
    git: &mut GitState,
    theme: &Theme,
    icon_mode: IconMode,
) {
    let block = Block::default()
        .title(Span::styled(
            format!(" Changes ({}) ", git.changed_files.len()),
            Style::default().fg(theme.fg).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg_sidebar));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let visible = inner.height as usize;
    if visible == 0 {
        return;
    }

    if git.changed_files.is_empty() {
        frame.render_widget(
            Paragraph::new(vec![
                Line::raw(""),
                Line::from(Span::styled(
                    "  Working tree clean ✓",
                    Style::default().fg(theme.git_added),
                )),
                Line::from(Span::styled(
                    "  Press Tab for File History",
                    Style::default().fg(theme.fg_dim),
                )),
            ]),
            inner,
        );
        return;
    }

    if git.modal.selected_file < git.modal.files_scroll {
        git.modal.files_scroll = git.modal.selected_file;
    } else if git.modal.selected_file >= git.modal.files_scroll + visible {
        git.modal.files_scroll = git.modal.selected_file + 1 - visible;
    }

    let max_w = inner.width as usize;
    let mut lines = Vec::with_capacity(visible);
    for row in 0..visible {
        let idx = git.modal.files_scroll + row;
        let Some(entry) = git.changed_files.get(idx) else {
            break;
        };
        let is_sel = idx == git.modal.selected_file;
        let bg = if is_sel {
            theme.bg_modal_selected
        } else {
            theme.bg_sidebar
        };

        let status_color = match entry.status {
            GitFileStatus::Modified => theme.git_modified,
            GitFileStatus::Added | GitFileStatus::Untracked => theme.git_added,
            GitFileStatus::Deleted => theme.git_deleted,
            GitFileStatus::Renamed => theme.accent,
        };
        let (f_icon, f_tint) = file_icon(&entry.path, icon_mode);
        let stage_dot = if entry.staged { "●" } else { "○" };
        let stage_color = if entry.staged {
            theme.git_added
        } else {
            theme.fg_dim
        };
        let stats_txt = if entry.added_lines > 0 || entry.removed_lines > 0 {
            format!(" +{} -{}", entry.added_lines, entry.removed_lines)
        } else {
            String::new()
        };

        let reserved = 9 + stats_txt.chars().count();
        let avail = max_w.saturating_sub(reserved);
        let display = truncate_middle(&entry.rel_path, avail);
        let pad = max_w.saturating_sub(7 + display.chars().count() + stats_txt.chars().count());

        let mut spans = vec![
            Span::styled(
                if is_sel { "▎" } else { " " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                format!("{stage_dot} "),
                Style::default().fg(stage_color).bg(bg),
            ),
            Span::styled(
                format!("{} ", entry.status.badge()),
                Style::default()
                    .fg(status_color)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{f_icon} "),
                Style::default().fg(f_tint.color()).bg(bg),
            ),
            Span::styled(
                display,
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
        ];

        if entry.added_lines > 0 {
            spans.push(Span::styled(
                format!("+{}", entry.added_lines),
                Style::default().fg(theme.git_added).bg(bg),
            ));
        }
        if entry.removed_lines > 0 {
            spans.push(Span::styled(
                format!(" -{}", entry.removed_lines),
                Style::default().fg(theme.git_deleted).bg(bg),
            ));
        }

        lines.push(Line::from(spans));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_sidebar)),
        inner,
    );
}

fn render_commit_list(frame: &mut Frame, area: Rect, git: &mut GitState, theme: &Theme) {
    let block = Block::default()
        .title(Span::styled(
            format!(" Commits ({}) ", git.modal.commits.len()),
            Style::default().fg(theme.fg).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg_sidebar));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let visible = inner.height as usize;
    if visible == 0 {
        return;
    }

    if git.modal.commits.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "  No Git commits found for this path.",
                Style::default().fg(theme.fg_dim),
            )),
            inner,
        );
        return;
    }

    if git.modal.selected_commit < git.modal.commits_scroll {
        git.modal.commits_scroll = git.modal.selected_commit;
    } else if git.modal.selected_commit >= git.modal.commits_scroll + visible {
        git.modal.commits_scroll = git.modal.selected_commit + 1 - visible;
    }

    let max_w = inner.width as usize;
    let mut lines = Vec::with_capacity(visible);
    for row in 0..visible {
        let idx = git.modal.commits_scroll + row;
        let Some(c) = git.modal.commits.get(idx) else {
            break;
        };
        let is_sel = idx == git.modal.selected_commit;
        let bg = if is_sel {
            theme.bg_modal_selected
        } else {
            theme.bg_sidebar
        };
        let prefix = format!("{} ", c.short_hash);
        let avail = max_w.saturating_sub(prefix.chars().count() + 3);
        let summary = truncate_tail(
            &format!("{} · {} ({})", c.summary, c.author, c.relative_time),
            avail,
        );
        let pad = max_w.saturating_sub(prefix.chars().count() + summary.chars().count() + 2);

        lines.push(Line::from(vec![
            Span::styled(
                if is_sel { "▎ " } else { "  " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                prefix,
                Style::default()
                    .fg(theme.accent_secondary)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(summary, Style::default().fg(theme.fg).bg(bg)),
            Span::styled(" ".repeat(pad), Style::default().bg(bg)),
        ]));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_sidebar)),
        inner,
    );
}

fn render_diff_pane(frame: &mut Frame, area: Rect, git: &mut GitState, theme: &Theme) {
    let added = git
        .modal
        .diff_lines
        .iter()
        .filter(|l| l.kind == DiffLineKind::Added)
        .count();
    let removed = git
        .modal
        .diff_lines
        .iter()
        .filter(|l| l.kind == DiffLineKind::Removed)
        .count();

    let title = if git.modal.diff_lines.is_empty() {
        format!(" Diff · {} ", git.modal.target_label)
    } else {
        format!(" Diff · {}  +{added} -{removed} ", git.modal.target_label)
    };

    let block = Block::default()
        .title(Span::styled(
            title,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let visible = inner.height as usize;
    if visible == 0 {
        return;
    }

    if git.modal.diff_lines.is_empty() {
        let msg = match git.modal.tab {
            GitDiffTab::Staged => {
                "  No staged diff for this file. Press 's' to stage it or Tab to switch."
            }
            GitDiffTab::Working => {
                "  No working-tree diff for this file. Press Tab to inspect Staged or File History."
            }
            GitDiffTab::History => "  No diff available for selected commit.",
        };
        frame.render_widget(
            Paragraph::new(vec![
                Line::raw(""),
                Line::from(Span::styled(msg, Style::default().fg(theme.fg_dim))),
            ]),
            inner,
        );
        return;
    }

    let max_scroll = git.modal.diff_lines.len().saturating_sub(visible);
    if git.modal.diff_scroll > max_scroll {
        git.modal.diff_scroll = max_scroll;
    }

    let max_w = inner.width as usize;
    let mut lines = Vec::with_capacity(visible);

    for diff_line in git
        .modal
        .diff_lines
        .iter()
        .skip(git.modal.diff_scroll)
        .take(visible)
    {
        match diff_line.kind {
            DiffLineKind::HunkHeader => {
                let txt = truncate_tail(&diff_line.text, max_w.saturating_sub(1));
                let pad = max_w.saturating_sub(txt.chars().count() + 1);
                lines.push(Line::from(vec![
                    Span::styled(
                        format!(" {txt}"),
                        Style::default()
                            .fg(theme.accent)
                            .bg(theme.bg_cursor_line)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(" ".repeat(pad), Style::default().bg(theme.bg_cursor_line)),
                ]));
            }
            DiffLineKind::Meta => {
                let txt = truncate_tail(&diff_line.text, max_w.saturating_sub(1));
                lines.push(Line::from(Span::styled(
                    format!(" {txt}"),
                    Style::default()
                        .fg(theme.fg_dim)
                        .bg(theme.bg)
                        .add_modifier(Modifier::ITALIC),
                )));
            }
            DiffLineKind::Added | DiffLineKind::Removed | DiffLineKind::Context => {
                let old_s = diff_line
                    .old_line
                    .map_or_else(|| "    ".to_string(), |n| format!("{n:>4}"));
                let new_s = diff_line
                    .new_line
                    .map_or_else(|| "    ".to_string(), |n| format!("{n:>4}"));

                let (sign, fg, bg) = match diff_line.kind {
                    DiffLineKind::Added => ("+", theme.git_added, ADDED_BG),
                    DiffLineKind::Removed => ("-", theme.git_deleted, REMOVED_BG),
                    _ => (" ", theme.fg, theme.bg),
                };

                let prefix_len = 13; // `1234 1234 │ +`
                let avail = max_w.saturating_sub(prefix_len);
                let body = truncate_tail(&diff_line.text.replace('\t', "    "), avail);
                let pad = max_w.saturating_sub(prefix_len + body.chars().count());

                lines.push(Line::from(vec![
                    Span::styled(
                        format!("{old_s} {new_s} "),
                        Style::default().fg(theme.fg_gutter).bg(bg),
                    ),
                    Span::styled("│ ", Style::default().fg(theme.border).bg(bg)),
                    Span::styled(
                        sign,
                        Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(body, Style::default().fg(fg).bg(bg)),
                    Span::styled(" ".repeat(pad), Style::default().bg(bg)),
                ]));
            }
        }
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg)),
        inner,
    );
}

fn truncate_tail(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if s.chars().count() <= max_chars {
        s.to_string()
    } else if max_chars > 1 {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    } else {
        "…".to_string()
    }
}

fn truncate_middle(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    if max_chars <= 3 {
        return truncate_tail(s, max_chars);
    }
    let tail_len = max_chars - 2;
    let tail: String = s.chars().skip(count - tail_len).collect();
    format!("…/{tail}")
}
