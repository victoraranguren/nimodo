use std::path::Path;

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::core::theme::Theme;
use crate::features::blockchain::{BlockchainState, SecuritySeverity};
use crate::shared::rect_ext::centered_rect;

/// Renders the interactive Blockchain Mode Security & Rent/Storage Inspector modal (`Ctrl+Shift+B`).
pub fn render_blockchain_modal(
    frame: &mut Frame,
    area: Rect,
    state: &mut BlockchainState,
    workspace_root: &Path,
    theme: &Theme,
) {
    if !state.modal_open {
        return;
    }

    let modal = centered_rect(88, 82, area);
    frame.render_widget(Clear, modal);

    let (crit, high, med, low) = state.severity_counts();
    let title = format!(
        " {} · Grade: {} · Crit:{crit} High:{high} Med:{med} Low:{low} ",
        state.mode.name(),
        state.security_grade()
    );

    let outer = Block::default()
        .title(Span::styled(
            title,
            Style::default()
                .fg(if crit > 0 {
                    theme.git_deleted
                } else if high > 0 {
                    theme.git_modified
                } else {
                    theme.git_added
                })
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));
    let inner = outer.inner(modal);
    frame.render_widget(outer, modal);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(5), Constraint::Length(1)])
        .split(inner);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(56), Constraint::Percentage(44)])
        .split(rows[0]);

    render_findings_list(frame, cols[0], state, workspace_root, theme);
    render_layouts_and_detail(frame, cols[1], state, workspace_root, theme);

    let footer = Paragraph::new(Line::from(vec![
        Span::styled(
            " [M] Toggle Standard/Blockchain Mode ",
            Style::default()
                .fg(theme.fg_status_accent)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            " [Enter] Jump to Finding ",
            Style::default().fg(theme.fg).bg(theme.bg_cursor_line),
        ),
        Span::raw("  "),
        Span::styled(
            " [E] Export audit-report.md ",
            Style::default()
                .fg(theme.git_added)
                .bg(theme.bg_cursor_line),
        ),
        Span::raw("  "),
        Span::styled(
            " [R] Rescan  [Esc] Close ",
            Style::default().fg(theme.fg_dim),
        ),
    ]))
    .style(Style::default().bg(theme.bg_sidebar));
    frame.render_widget(footer, rows[1]);
}

fn render_findings_list(
    frame: &mut Frame,
    area: Rect,
    state: &mut BlockchainState,
    workspace_root: &Path,
    theme: &Theme,
) {
    let block = Block::default()
        .title(Span::styled(
            format!(" Security Findings ({}) ", state.findings.len()),
            Style::default().fg(theme.accent),
        ))
        .borders(Borders::RIGHT)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg_modal));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let visible = inner.height as usize;
    if visible == 0 {
        return;
    }

    if state.findings.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "  ✓ No Solana/Anchor or Solidity security issues found in workspace.",
                Style::default().fg(theme.git_added),
            ))
            .style(Style::default().bg(theme.bg_modal)),
            inner,
        );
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
        let Some(f) = state.findings.get(idx) else {
            break;
        };
        let sel = idx == state.selected;
        let bg = if sel {
            theme.bg_modal_selected
        } else {
            theme.bg_modal
        };
        let sev_color = match f.severity {
            SecuritySeverity::Critical => theme.git_deleted,
            SecuritySeverity::High => theme.match_highlight,
            SecuritySeverity::Medium => theme.git_modified,
            SecuritySeverity::Low => theme.accent,
        };
        let rel = f
            .path
            .strip_prefix(workspace_root)
            .unwrap_or(&f.path)
            .to_string_lossy();
        lines.push(Line::from(vec![
            Span::styled(
                if sel { "▎ " } else { "  " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                format!("[{}] ", f.rule_id),
                Style::default()
                    .fg(sev_color)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{rel}:{} ", f.line + 1),
                Style::default().fg(theme.accent_secondary).bg(bg),
            ),
            Span::styled(f.title.clone(), Style::default().fg(theme.fg).bg(bg)),
        ]));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        inner,
    );
}

fn render_layouts_and_detail(
    frame: &mut Frame,
    area: Rect,
    state: &BlockchainState,
    workspace_root: &Path,
    theme: &Theme,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(area);

    // Top: selected finding remediation card.
    let mut detail_lines = vec![Line::from(Span::styled(
        " Selected Finding Details ",
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    ))];
    if let Some(f) = state.selected_finding() {
        detail_lines.push(Line::from(Span::styled(
            format!(" {} · {} ({})", f.rule_id, f.severity.label(), f.chain),
            Style::default()
                .fg(theme.git_modified)
                .add_modifier(Modifier::BOLD),
        )));
        detail_lines.push(Line::from(Span::styled(
            format!(" {}", f.title),
            Style::default().fg(theme.fg),
        )));
        detail_lines.push(Line::raw(""));
        detail_lines.push(Line::from(Span::styled(
            format!(" Fix: {}", f.remediation),
            Style::default().fg(theme.git_added),
        )));
    } else {
        detail_lines.push(Line::from(Span::styled(
            " Clean workspace — keep building safe smart contracts!",
            Style::default().fg(theme.fg_dim),
        )));
    }
    frame.render_widget(
        Paragraph::new(detail_lines)
            .wrap(Wrap { trim: false })
            .block(
                Block::default()
                    .borders(Borders::BOTTOM)
                    .border_style(Style::default().fg(theme.border))
                    .style(Style::default().bg(theme.bg)),
            ),
        chunks[0],
    );

    // Bottom: Anchor Account Sizes / Rent & Solidity Storage Slot Packing table.
    let mut layout_lines = vec![Line::from(Span::styled(
        format!(" Account Rent & Storage Slots ({}) ", state.layouts.len()),
        Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD),
    ))];
    if state.layouts.is_empty() {
        layout_lines.push(Line::from(Span::styled(
            " No Anchor `#[account]` structs or Solidity state layouts found.",
            Style::default().fg(theme.fg_dim),
        )));
    } else {
        for item in &state.layouts {
            let rel = item
                .path
                .strip_prefix(workspace_root)
                .unwrap_or(&item.path)
                .to_string_lossy();
            layout_lines.push(Line::from(vec![
                Span::styled(
                    format!(" {} ", item.name),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("({rel}:{}) ", item.line + 1),
                    Style::default().fg(theme.fg_dim),
                ),
            ]));
            layout_lines.push(Line::from(Span::styled(
                format!("   {}", item.summary),
                Style::default().fg(theme.fg),
            )));
            if let Some(hint) = &item.optimization_hint {
                layout_lines.push(Line::from(Span::styled(
                    format!("   ⚠ {hint}"),
                    Style::default().fg(theme.git_modified),
                )));
            }
        }
    }
    frame.render_widget(
        Paragraph::new(layout_lines)
            .wrap(Wrap { trim: false })
            .style(Style::default().bg(theme.bg)),
        chunks[1],
    );
}
