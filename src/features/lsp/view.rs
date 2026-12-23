use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::core::theme::Theme;
use crate::features::lsp::protocol::CompletionKind;
use crate::features::lsp::{CompletionPopup, HoverPopup};

/// Renders a VS Code / nvim-cmp style floating completion menu anchored right next to the cursor.
pub fn render_completion_popup(
    frame: &mut Frame,
    root_area: Rect,
    cursor: (u16, u16),
    popup: &mut CompletionPopup,
    theme: &Theme,
) {
    if popup.filtered.is_empty() {
        return;
    }

    let max_items = popup.filtered.len().min(9);
    let height = (max_items as u16) + 2;
    let width = 52u16.min(root_area.width.saturating_sub(4)).max(24);

    let (cx, cy) = cursor;
    let space_below = root_area
        .y
        .saturating_add(root_area.height)
        .saturating_sub(cy + 2);
    let y = if space_below >= height {
        cy + 1
    } else {
        cy.saturating_sub(height)
    };
    let x = cx.min(root_area.x + root_area.width.saturating_sub(width + 1));
    let rect = Rect::new(x, y, width, height);

    frame.render_widget(Clear, rect);

    let selected_doc = popup
        .selected_candidate()
        .map(|c| c.documentation.lines().next().unwrap_or("").trim())
        .filter(|s| !s.is_empty());

    let mut block = Block::default()
        .title(Span::styled(
            format!(" LSP Completions ({}) — Tab/Enter ", popup.filtered.len()),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));
    if let Some(doc_line) = selected_doc {
        let clipped: String = doc_line
            .chars()
            .take((width as usize).saturating_sub(4))
            .collect();
        block = block.title_bottom(Span::styled(
            format!(" {clipped} "),
            Style::default().fg(theme.fg_dim),
        ));
    }
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let visible = inner.height as usize;
    if visible == 0 {
        return;
    }
    if popup.selected < popup.scroll {
        popup.scroll = popup.selected;
    } else if popup.selected >= popup.scroll + visible {
        popup.scroll = popup.selected + 1 - visible;
    }

    let max_w = inner.width as usize;
    let mut lines = Vec::with_capacity(visible);

    for row in 0..visible {
        let list_idx = popup.scroll + row;
        let Some(&item_idx) = popup.filtered.get(list_idx) else {
            break;
        };
        let item = &popup.items[item_idx];
        let is_sel = list_idx == popup.selected;
        let bg = if is_sel {
            theme.bg_modal_selected
        } else {
            theme.bg_modal
        };

        let kind_color = match item.kind {
            CompletionKind::Function | CompletionKind::Method => theme.accent,
            CompletionKind::Struct | CompletionKind::Enum => theme.accent_secondary,
            CompletionKind::Keyword => theme.git_deleted,
            CompletionKind::Constant => theme.git_modified,
            _ => theme.git_added,
        };

        let badge = format!(" {} ", item.kind.badge());
        let label_limit = (max_w / 2).max(12);
        let label: String = item.label.chars().take(label_limit).collect();
        let used = badge.chars().count() + 1 + label.chars().count();
        let detail_avail = max_w.saturating_sub(used + 2);
        let detail: String = item.detail.chars().take(detail_avail).collect();
        let pad = max_w.saturating_sub(used + detail.chars().count() + 1);

        lines.push(Line::from(vec![
            Span::styled(
                badge,
                Style::default()
                    .fg(kind_color)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ", Style::default().bg(bg)),
            Span::styled(
                label,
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
            Span::styled(detail, Style::default().fg(theme.fg_dim).bg(bg)),
            Span::styled(" ", Style::default().bg(bg)),
        ]));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        inner,
    );
}

/// Renders a floating LSP Hover Documentation card (`F3` / `Alt+H`) anchored near the cursor.
pub fn render_hover_popup(
    frame: &mut Frame,
    root_area: Rect,
    cursor: (u16, u16),
    hover: &HoverPopup,
    theme: &Theme,
) {
    let width = 66u16.min(root_area.width.saturating_sub(4)).max(28);
    let content_lines = hover.content.lines().count().clamp(2, 12) as u16;
    let height = (content_lines + 2).min(root_area.height.saturating_sub(4));

    let (cx, cy) = cursor;
    let space_above = cy.saturating_sub(root_area.y + 1);
    let y = if space_above >= height {
        cy.saturating_sub(height)
    } else {
        (cy + 1).min(root_area.y + root_area.height.saturating_sub(height))
    };
    let x = cx.min(root_area.x + root_area.width.saturating_sub(width + 1));
    let rect = Rect::new(x, y, width, height);

    frame.render_widget(Clear, rect);

    let block = Block::default()
        .title(Span::styled(
            format!(" {} — Esc to close ", hover.title),
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    frame.render_widget(
        Paragraph::new(hover.content.clone())
            .wrap(Wrap { trim: false })
            .style(Style::default().fg(theme.fg).bg(theme.bg_modal)),
        inner,
    );
}
