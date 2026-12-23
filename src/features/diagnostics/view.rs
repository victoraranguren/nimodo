use std::path::Path;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::core::theme::Theme;
use crate::features::diagnostics::{DiagnosticsState, Severity};
use crate::shared::icons::IconMode;

/// Renders the VS Code bottom `PROBLEMS` panel listing workspace linter diagnostics.
pub fn render_problems_panel(
    frame: &mut Frame,
    area: Rect,
    diag: &mut DiagnosticsState,
    workspace_root: &Path,
    theme: &Theme,
    focused: bool,
    icon_mode: IconMode,
) {
    let (errors, warnings) = diag.counts();
    let status_note = if diag.running {
        " Linting... ".to_string()
    } else if diag.last_runner.is_empty() {
        " Press F6 or Ctrl+S to lint ".to_string()
    } else {
        format!(
            " {} · {} errors, {} warnings ",
            diag.last_runner, errors, warnings
        )
    };

    let border_color = if focused {
        theme.border_focused
    } else {
        theme.border
    };

    let block = Block::default()
        .title(Span::styled(
            format!(
                " PROBLEMS ({}) —{}• Enter/Click to jump • Esc: editor ",
                diag.items.len(),
                status_note
            ),
            Style::default()
                .fg(if focused { theme.accent } else { theme.fg_dim })
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::TOP)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.bg_sidebar));

    let inner = block.inner(area);
    frame.render_widget(block, area);
    diag.list_area = inner;

    let visible = inner.height as usize;
    if visible == 0 {
        return;
    }

    if diag.items.is_empty() {
        let msg = if diag.running {
            "  Running linters in background..."
        } else {
            "  ✓ No problems detected in workspace. Save a file (Ctrl+S) or press F6 to lint."
        };
        frame.render_widget(
            Paragraph::new(Span::styled(msg, Style::default().fg(theme.git_added)))
                .style(Style::default().bg(theme.bg_sidebar)),
            inner,
        );
        return;
    }

    if diag.selected < diag.scroll {
        diag.scroll = diag.selected;
    } else if diag.selected >= diag.scroll + visible {
        diag.scroll = diag.selected + 1 - visible;
    }

    let mut lines = Vec::with_capacity(visible);
    for row in 0..visible {
        let idx = diag.scroll + row;
        let Some(item) = diag.items.get(idx) else {
            break;
        };
        let is_sel = idx == diag.selected;
        let bg = if is_sel && focused {
            theme.bg_modal_selected
        } else if is_sel {
            theme.bg_cursor_line
        } else {
            theme.bg_sidebar
        };

        let (sym, color) = match item.severity {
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
            Severity::Info => (
                match icon_mode {
                    IconMode::Nerd => "\u{f05a}",
                    IconMode::Unicode => "i",
                    IconMode::Ascii => "I",
                },
                theme.accent,
            ),
        };

        let rel = item
            .path
            .strip_prefix(workspace_root)
            .unwrap_or(&item.path)
            .to_string_lossy();
        let code_str = item
            .code
            .as_deref()
            .map(|c| format!(" [{c}]"))
            .unwrap_or_default();

        lines.push(Line::from(vec![
            Span::styled(
                if is_sel { "▎" } else { " " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                format!(" {sym} "),
                Style::default()
                    .fg(color)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{rel}:{}:{} ", item.line + 1, item.col + 1),
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                format!("({}{code_str}) ", item.source),
                Style::default().fg(theme.fg_dim).bg(bg),
            ),
            Span::styled(item.message.clone(), Style::default().fg(theme.fg).bg(bg)),
        ]));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_sidebar)),
        inner,
    );
}
