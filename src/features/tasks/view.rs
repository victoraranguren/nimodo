use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::core::theme::Theme;
use crate::features::tasks::markdown::render_markdown_lines;
use crate::features::tasks::{TaskPriority, TaskPrompt, TaskRowHit, TasksState};
use crate::shared::icons::{IconMode, branch_icon};

/// Renders the local Focus & Tasks vertical sidebar panel with Markdown cards and priorities.
#[allow(clippy::too_many_arguments)]
pub fn render_tasks_sidebar(
    frame: &mut Frame,
    area: Rect,
    tasks: &mut TasksState,
    theme: &Theme,
    focused: bool,
    resizing_border: bool,
    icon_mode: IconMode,
) -> Option<(u16, u16)> {
    tasks.geometry.sidebar_area = area;
    tasks.geometry.resize_border_rect = Rect::new(
        area.x + area.width.saturating_sub(2),
        area.y,
        2.min(area.width),
        area.height,
    );
    tasks.geometry.row_hits.clear();
    tasks.geometry.commit_picker_hits.clear();
    tasks.geometry.prompt_priority_hits.clear();

    let border_color = if resizing_border {
        theme.accent_secondary
    } else if focused {
        theme.border_focused
    } else {
        theme.border
    };

    let title = format!(" TASKS · {}/{} ", tasks.done_count, tasks.total_count);
    let block = Block::default()
        .title(Span::styled(
            title,
            Style::default()
                .fg(if focused { theme.accent } else { theme.fg_dim })
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::RIGHT)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.bg_sidebar));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let prompt_inner_w = inner.width.saturating_sub(2).max(1) as usize;
    let prompt_lines = match &tasks.prompt {
        Some(TaskPrompt::NewTask { input, .. } | TaskPrompt::EditTask { input, .. }) => {
            Some(wrap_prompt_lines(input, prompt_inner_w))
        }
        _ => None,
    };
    let is_task_editor = matches!(
        tasks.prompt,
        Some(TaskPrompt::NewTask { .. } | TaskPrompt::EditTask { .. })
    );
    let prompt_height = match &tasks.prompt {
        Some(TaskPrompt::NewTask { .. } | TaskPrompt::EditTask { .. }) => {
            let max_lines = inner.height.saturating_sub(8).clamp(1, 8) as usize;
            let visible = prompt_lines
                .as_ref()
                .map_or(1, |lines| lines.len().clamp(1, max_lines));
            (visible as u16) + 3
        }
        Some(TaskPrompt::AttachCommit { .. }) => 9,
        None => 0,
    };
    let hint_height: u16 = if is_task_editor { 2 } else { 1 };

    let constraints = if prompt_height > 0 {
        vec![
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(prompt_height),
            Constraint::Length(hint_height),
        ]
    } else {
        vec![
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ]
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(inner);

    render_tasks_toolbar(frame, chunks[0], tasks, theme);
    render_progress_bar(frame, chunks[1], tasks, theme);

    let list_area = chunks[2];
    tasks.geometry.list_area = list_area;
    let visible_height = list_area.height as usize;
    tasks.ensure_selected_visible(visible_height);

    if tasks.items.is_empty() {
        let msg = if tasks.total_count == 0 {
            "No tasks yet. Press 'a' or [+Task]"
        } else {
            "No tasks match this filter."
        };
        let empty = Paragraph::new(vec![
            Line::raw(""),
            Line::from(Span::styled(
                format!(" {msg}"),
                Style::default().fg(theme.fg_dim),
            )),
            Line::from(Span::styled(
                " Saved locally for this project.",
                Style::default().fg(theme.fg_dim),
            )),
        ])
        .style(Style::default().bg(theme.bg_sidebar));
        frame.render_widget(empty, list_area);
    } else {
        let git_ic = branch_icon(icon_mode);
        let mut lines: Vec<Line> = Vec::with_capacity(visible_height);
        let mut y = list_area.y;
        let max_y = list_area.y.saturating_add(list_area.height);
        let max_w = list_area.width as usize;

        for (idx, item) in tasks.items.iter().enumerate().skip(tasks.scroll) {
            if y >= max_y {
                break;
            }
            let is_selected = idx == tasks.selected;
            let bg = if is_selected && focused {
                theme.bg_modal_selected
            } else if is_selected {
                theme.bg_cursor_line
            } else {
                theme.bg_sidebar
            };

            let check_str = if item.done { " [✓] " } else { " [ ] " };
            let check_w = check_str.width() as u16;
            let check_color = if item.done {
                theme.git_added
            } else {
                theme.accent
            };

            let delete_str = " ×";
            let del_w = if is_selected { 2 } else { 0 };
            let avail_first = max_w.saturating_sub(check_w as usize + del_w + 1).max(1);
            let row_start_y = y;

            let mut title_style = Style::default()
                .fg(if item.done { theme.fg_dim } else { theme.fg })
                .bg(bg);
            if item.done {
                title_style = title_style.add_modifier(Modifier::CROSSED_OUT);
            }

            let md_lines =
                render_markdown_lines(&item.title, avail_first, title_style, bg, theme, item.done);
            let max_title_lines = if is_selected { 10usize } else { 6usize };
            let mut rendered_title_rows = 0u16;
            for (t_idx, raw_spans) in md_lines.iter().take(max_title_lines).enumerate() {
                if y >= max_y {
                    break;
                }
                let is_last_clipped =
                    t_idx + 1 == max_title_lines && md_lines.len() > max_title_lines;
                let mut display_spans = if is_last_clipped {
                    append_ellipsis_to_spans(raw_spans.clone(), avail_first, title_style)
                } else {
                    raw_spans.clone()
                };
                let content_w: usize = display_spans.iter().map(|s| s.content.width()).sum();
                if t_idx == 0 {
                    let used = check_w as usize + content_w + del_w;
                    let pad = max_w.saturating_sub(used);
                    let mut spans = Vec::with_capacity(display_spans.len() + 3);
                    spans.push(Span::styled(
                        check_str,
                        Style::default()
                            .fg(check_color)
                            .bg(bg)
                            .add_modifier(Modifier::BOLD),
                    ));
                    spans.append(&mut display_spans);
                    if pad > 0 {
                        spans.push(Span::styled(" ".repeat(pad), Style::default().bg(bg)));
                    }
                    if is_selected {
                        spans.push(Span::styled(
                            delete_str,
                            Style::default().fg(theme.git_deleted).bg(bg),
                        ));
                    }
                    lines.push(Line::from(spans));
                } else {
                    let indent = " ".repeat(check_w as usize);
                    let used = check_w as usize + content_w;
                    let pad = max_w.saturating_sub(used);
                    let mut spans = Vec::with_capacity(display_spans.len() + 2);
                    spans.push(Span::styled(indent, Style::default().bg(bg)));
                    spans.append(&mut display_spans);
                    if pad > 0 {
                        spans.push(Span::styled(" ".repeat(pad), Style::default().bg(bg)));
                    }
                    lines.push(Line::from(spans));
                }
                y += 1;
                rendered_title_rows += 1;
            }

            let row_rect = Rect::new(
                list_area.x,
                row_start_y,
                list_area.width,
                rendered_title_rows.max(1),
            );
            let check_rect = Rect::new(list_area.x, row_start_y, check_w.min(list_area.width), 1);
            let delete_rect = if is_selected && list_area.width >= 2 {
                Rect::new(list_area.x + list_area.width - 2, row_start_y, 2, 1)
            } else {
                Rect::default()
            };

            let mut priority_rect = Rect::default();
            let mut commit_rect = Rect::default();

            // Compact metadata row: priority badge + optional attached commit.
            if y < max_y {
                let indent_str = " ".repeat(check_w as usize);
                let prio_label = format!("● {}", item.priority.label());
                let prio_w = prio_label.width();
                let prio_style = priority_style(item.priority, theme, bg, item.done);

                let mut meta_spans = vec![
                    Span::styled(indent_str, Style::default().bg(bg)),
                    Span::styled(prio_label, prio_style),
                ];
                let mut used_w = check_w as usize + prio_w;
                if check_w < list_area.width {
                    priority_rect = Rect::new(
                        list_area.x + check_w,
                        y,
                        (prio_w as u16).min(list_area.width.saturating_sub(check_w)),
                        1,
                    );
                }

                if let Some(hash) = &item.commit_hash {
                    let avail_commit = max_w.saturating_sub(used_w);
                    if avail_commit >= 4 {
                        let sep = " · ";
                        let subj = item.commit_subject.as_deref().unwrap_or("");
                        let raw_commit = if subj.is_empty() {
                            format!("{git_ic} {hash}")
                        } else {
                            format!("{git_ic} {hash} {subj}")
                        };
                        let commit_txt =
                            truncate_text(&raw_commit, avail_commit.saturating_sub(sep.width()));
                        let commit_x = list_area.x + (used_w + sep.width()) as u16;
                        let commit_w = commit_txt.width() as u16;
                        meta_spans
                            .push(Span::styled(sep, Style::default().fg(theme.fg_dim).bg(bg)));
                        meta_spans.push(Span::styled(
                            commit_txt,
                            Style::default()
                                .fg(if item.done {
                                    theme.fg_dim
                                } else {
                                    theme.accent_secondary
                                })
                                .bg(bg),
                        ));
                        used_w += sep.width() + commit_w as usize;
                        commit_rect = Rect::new(commit_x, y, commit_w, 1);
                    }
                }

                let meta_pad = max_w.saturating_sub(used_w);
                if meta_pad > 0 {
                    meta_spans.push(Span::styled(" ".repeat(meta_pad), Style::default().bg(bg)));
                }
                lines.push(Line::from(meta_spans));
                y += 1;
            }

            tasks.geometry.row_hits.push(TaskRowHit {
                task_id: item.id,
                row_rect,
                check_rect,
                priority_rect,
                commit_rect,
                delete_rect,
            });
        }

        frame.render_widget(
            Paragraph::new(lines).style(Style::default().bg(theme.bg_sidebar)),
            list_area,
        );
    }

    let mut cursor = None;
    let hint_area = if let Some(prompt) = &tasks.prompt {
        let prompt_area = chunks[3];
        match prompt {
            TaskPrompt::NewTask { priority, .. } | TaskPrompt::EditTask { priority, .. } => {
                let active_priority = *priority;
                let title_lbl = if matches!(prompt, TaskPrompt::NewTask { .. }) {
                    " New Task (Markdown) "
                } else {
                    " Edit Task (Markdown) "
                };
                let pblock = Block::default()
                    .title(Span::styled(
                        title_lbl,
                        Style::default()
                            .fg(theme.accent)
                            .add_modifier(Modifier::BOLD),
                    ))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(theme.border_focused))
                    .style(Style::default().bg(theme.bg_modal));
                let pinner = pblock.inner(prompt_area);
                frame.render_widget(pblock, prompt_area);

                if pinner.height >= 1 {
                    // Row 0: interactive priority selector bar.
                    let mut px = pinner.x;
                    let plimit = pinner.x + pinner.width;
                    let mut pill_spans: Vec<Span> = Vec::new();
                    for prio in TaskPriority::ALL {
                        let label = if pinner.width < 25 {
                            match prio {
                                TaskPriority::Low => "Baja",
                                TaskPriority::Medium => "Med",
                                TaskPriority::High => "Alta",
                                TaskPriority::Urgent => "Urg",
                            }
                        } else {
                            prio.label()
                        };
                        let is_active = prio == active_priority;
                        let pill_text = if is_active {
                            format!("●{label}")
                        } else {
                            label.to_string()
                        };
                        let pw = pill_text.width() as u16;
                        if px + pw > plimit {
                            break;
                        }
                        let pill_style = if is_active {
                            priority_style(prio, theme, theme.bg_modal_selected, false)
                                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                        } else {
                            Style::default().fg(theme.fg_dim).bg(theme.bg_modal)
                        };
                        tasks
                            .geometry
                            .prompt_priority_hits
                            .push((Rect::new(px, pinner.y, pw, 1), prio));
                        pill_spans.push(Span::styled(pill_text, pill_style));
                        px += pw;
                        if px < plimit {
                            pill_spans.push(Span::styled(" ", Style::default().bg(theme.bg_modal)));
                            px += 1;
                        }
                    }
                    let used = px.saturating_sub(pinner.x) as usize;
                    let pad = (pinner.width as usize).saturating_sub(used);
                    if pad > 0 {
                        pill_spans.push(Span::styled(
                            " ".repeat(pad),
                            Style::default().bg(theme.bg_modal),
                        ));
                    }
                    frame.render_widget(
                        Paragraph::new(Line::from(pill_spans))
                            .style(Style::default().bg(theme.bg_modal)),
                        Rect::new(pinner.x, pinner.y, pinner.width, 1),
                    );
                }

                if pinner.height >= 2 {
                    let text_area = Rect::new(
                        pinner.x,
                        pinner.y + 1,
                        pinner.width,
                        pinner.height.saturating_sub(1),
                    );
                    let all_lines = prompt_lines.as_deref().unwrap_or(&[]);
                    let max_show = text_area.height as usize;
                    let skip = all_lines.len().saturating_sub(max_show);
                    let shown: Vec<&String> = all_lines.iter().skip(skip).collect();
                    let rendered: Vec<Line> = shown
                        .iter()
                        .map(|l| {
                            Line::from(Span::styled(l.as_str(), Style::default().fg(theme.fg)))
                        })
                        .collect();
                    frame.render_widget(
                        Paragraph::new(rendered)
                            .style(Style::default().fg(theme.fg).bg(theme.bg_modal)),
                        text_area,
                    );
                    if let Some(last) = shown.last() {
                        let cx = text_area.x
                            + (last.width() as u16).min(text_area.width.saturating_sub(1));
                        let cy = text_area.y + (shown.len().saturating_sub(1) as u16);
                        cursor = Some((cx, cy));
                    }
                }
            }
            TaskPrompt::AttachCommit {
                commits,
                selected,
                manual_input,
                ..
            } => {
                let pblock = Block::default()
                    .title(Span::styled(
                        " Attach Commit (Enter/Esc) ",
                        Style::default()
                            .fg(theme.accent_secondary)
                            .add_modifier(Modifier::BOLD),
                    ))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(theme.border_focused))
                    .style(Style::default().bg(theme.bg_modal));
                let pinner = pblock.inner(prompt_area);
                frame.render_widget(pblock, prompt_area);

                if pinner.height >= 2 {
                    let input_line = format!("Hash: {manual_input}");
                    frame.render_widget(
                        Paragraph::new(truncate_text(&input_line, pinner.width as usize))
                            .style(Style::default().fg(theme.fg).bg(theme.bg_modal)),
                        Rect::new(pinner.x, pinner.y, pinner.width, 1),
                    );
                    let list_h = (pinner.height - 1) as usize;
                    let scroll = if *selected >= list_h {
                        selected + 1 - list_h
                    } else {
                        0
                    };
                    let mut clines = Vec::with_capacity(list_h);
                    for (offset, (hash, subj)) in
                        commits.iter().skip(scroll).take(list_h).enumerate()
                    {
                        let idx = scroll + offset;
                        let is_sel = idx == *selected && manual_input.trim().is_empty();
                        let bg = if is_sel {
                            theme.bg_modal_selected
                        } else {
                            theme.bg_modal
                        };
                        let label = if hash.is_empty() {
                            subj.clone()
                        } else {
                            format!("{hash} {subj}")
                        };
                        let clipped = truncate_text(&label, pinner.width as usize);
                        let pad = (pinner.width as usize).saturating_sub(clipped.width());
                        clines.push(Line::from(vec![
                            Span::styled(
                                clipped,
                                Style::default()
                                    .fg(if hash.is_empty() {
                                        theme.git_deleted
                                    } else if is_sel {
                                        theme.fg
                                    } else {
                                        theme.fg_dim
                                    })
                                    .bg(bg),
                            ),
                            Span::styled(" ".repeat(pad), Style::default().bg(bg)),
                        ]));
                        tasks.geometry.commit_picker_hits.push((
                            Rect::new(pinner.x, pinner.y + 1 + offset as u16, pinner.width, 1),
                            idx,
                        ));
                    }
                    frame.render_widget(
                        Paragraph::new(clines).style(Style::default().bg(theme.bg_modal)),
                        Rect::new(pinner.x, pinner.y + 1, pinner.width, list_h as u16),
                    );
                    let cx =
                        pinner.x + (input_line.width() as u16).min(pinner.width.saturating_sub(1));
                    cursor = Some((cx, pinner.y));
                }
            }
        }
        chunks[4]
    } else {
        chunks[3]
    };

    if is_task_editor && hint_area.height >= 2 {
        let w = hint_area.width as usize;
        let (line1, line2) = if w >= 42 {
            (
                " Enter: Guardar · Ctrl+Enter: Salto de línea",
                " Tab: Prioridad · Esc: Cancelar (Markdown)",
            )
        } else if w >= 30 {
            (
                " Enter: Guardar · Ctrl+Enter: Salto",
                " Tab: Prioridad · Esc: Cancelar",
            )
        } else {
            (" Enter:OK ^Enter:Salto", " Tab:Prio · Esc:Salir")
        };
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled(
                    truncate_text(line1, w),
                    Style::default().fg(theme.accent),
                )),
                Line::from(Span::styled(
                    truncate_text(line2, w),
                    Style::default().fg(theme.fg_dim),
                )),
            ])
            .style(Style::default().bg(theme.bg_sidebar)),
            hint_area,
        );
    } else {
        let hint = truncate_text(
            "Space:Done a:New p:Prio c:Commit d:Del",
            hint_area.width as usize,
        );
        frame.render_widget(
            Paragraph::new(Span::styled(hint, Style::default().fg(theme.fg_dim)))
                .style(Style::default().bg(theme.bg_sidebar)),
            hint_area,
        );
    }

    cursor
}

fn priority_style(priority: TaskPriority, theme: &Theme, bg: Color, done: bool) -> Style {
    if done {
        return Style::default().fg(theme.fg_dim).bg(bg);
    }
    match priority {
        TaskPriority::Low => Style::default().fg(theme.fg_dim).bg(bg),
        TaskPriority::Medium => Style::default().fg(theme.accent).bg(bg),
        TaskPriority::High => Style::default().fg(theme.git_modified).bg(bg),
        TaskPriority::Urgent => Style::default()
            .fg(theme.git_deleted)
            .bg(bg)
            .add_modifier(Modifier::BOLD),
    }
}

fn append_ellipsis_to_spans(
    spans: Vec<Span<'static>>,
    max_width: usize,
    fallback_style: Style,
) -> Vec<Span<'static>> {
    if max_width == 0 {
        return Vec::new();
    }
    let target = max_width.saturating_sub(1);
    let mut out = Vec::new();
    let mut used = 0usize;
    let mut style = fallback_style;
    for span in spans {
        style = span.style;
        let sw = span.content.width();
        if used + sw <= target {
            used += sw;
            out.push(span);
        } else {
            let mut clipped = String::new();
            for ch in span.content.chars() {
                let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                if used + cw > target {
                    break;
                }
                clipped.push(ch);
                used += cw;
            }
            if !clipped.is_empty() {
                out.push(Span::styled(clipped, span.style));
            }
            break;
        }
    }
    out.push(Span::styled("…".to_string(), style));
    out
}

fn render_tasks_toolbar(frame: &mut Frame, area: Rect, tasks: &mut TasksState, theme: &Theme) {
    frame.render_widget(
        Paragraph::new(" ".repeat(area.width as usize))
            .style(Style::default().bg(theme.bg_tab_bar)),
        area,
    );

    let filter_lbl = format!(" {} ", tasks.filter.label());
    let btns = [
        ("new", " +Task ", theme.fg_status_accent, theme.git_added),
        ("filter", &filter_lbl, theme.fg, theme.bg_status_secondary),
        (
            "commit",
            " ⎇ ",
            theme.accent_secondary,
            theme.bg_status_secondary,
        ),
        ("del", " × ", theme.git_deleted, theme.bg_status_secondary),
    ];

    tasks.geometry.new_btn_rect = Rect::default();
    tasks.geometry.filter_btn_rect = Rect::default();
    tasks.geometry.commit_btn_rect = Rect::default();
    tasks.geometry.delete_btn_rect = Rect::default();

    let mut x = area.x;
    let limit = area.x + area.width;
    for (id, label, fg, bg) in btns {
        let w = label.width() as u16;
        if x + w > limit {
            break;
        }
        let rect = Rect::new(x, area.y, w, 1);
        match id {
            "new" => tasks.geometry.new_btn_rect = rect,
            "filter" => tasks.geometry.filter_btn_rect = rect,
            "commit" => tasks.geometry.commit_btn_rect = rect,
            "del" => tasks.geometry.delete_btn_rect = rect,
            _ => {}
        }
        frame.render_widget(
            Paragraph::new(Span::styled(
                label,
                Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
            )),
            rect,
        );
        x += w + 1;
    }
}

fn render_progress_bar(frame: &mut Frame, area: Rect, tasks: &TasksState, theme: &Theme) {
    if let Some(err) = &tasks.last_error {
        let clipped = truncate_text(&format!(" Storage error: {err}"), area.width as usize);
        frame.render_widget(
            Paragraph::new(Span::styled(
                clipped,
                Style::default().fg(theme.git_deleted),
            ))
            .style(Style::default().bg(theme.bg_sidebar)),
            area,
        );
        return;
    }
    let text = if let Some(pct) = (tasks.done_count * 100).checked_div(tasks.total_count) {
        let bar_w = (area.width as usize).saturating_sub(14).clamp(4, 12);
        let filled = (tasks.done_count * bar_w)
            .checked_div(tasks.total_count)
            .unwrap_or(0);
        let bar = format!(
            "{}{}",
            "━".repeat(filled),
            "─".repeat(bar_w.saturating_sub(filled))
        );
        let left = tasks.pending_count();
        format!(" {bar} {pct}% · {left} left")
    } else {
        " Stay focused · 0 tasks".to_string()
    };
    let clipped = truncate_text(&text, area.width as usize);
    frame.render_widget(
        Paragraph::new(Span::styled(
            clipped,
            Style::default().fg(if tasks.total_count > 0 && tasks.pending_count() == 0 {
                theme.git_added
            } else {
                theme.fg_dim
            }),
        ))
        .style(Style::default().bg(theme.bg_sidebar)),
        area,
    );
}

fn wrap_prompt_lines(text: &str, max_width: usize) -> Vec<String> {
    let w = max_width.max(1);
    let mut lines = wrap_lines(text, w);
    if let Some(last) = lines.last()
        && last.width() >= w
    {
        lines.push(String::new());
    }
    lines
}

fn wrap_lines(text: &str, max_width: usize) -> Vec<String> {
    let w = max_width.max(1);
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut cur_w = 0usize;
    let mut last_space_byte: Option<usize> = None;

    for ch in text.chars() {
        if ch == '\n' {
            lines.push(std::mem::take(&mut current));
            cur_w = 0;
            last_space_byte = None;
            continue;
        }
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if cur_w + cw > w && !current.is_empty() {
            if let Some(sp) = last_space_byte {
                let tail = current[sp..].trim_start().to_string();
                let head = current[..sp].trim_end().to_string();
                lines.push(head);
                cur_w = tail.width();
                current = tail;
                last_space_byte = None;
                if ch == ' ' && current.is_empty() {
                    continue;
                }
            } else {
                lines.push(std::mem::take(&mut current));
                cur_w = 0;
                last_space_byte = None;
                if ch == ' ' {
                    continue;
                }
            }
        }
        if ch == ' ' {
            last_space_byte = Some(current.len());
        }
        current.push(ch);
        cur_w += cw;
    }

    lines.push(current);
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn truncate_text(s: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if s.width() <= max_width {
        return s.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    let target = max_width.saturating_sub(1);
    for ch in s.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + cw > target {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::theme::ThemeId;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::path::Path;

    #[test]
    fn wraps_prompt_lines_cleanly_at_word_boundaries() {
        assert_eq!(wrap_prompt_lines("hi", 10), vec!["hi"]);
        assert_eq!(
            wrap_prompt_lines("Hacer commit de la estructura", 16),
            vec!["Hacer commit de", "la estructura"]
        );
        assert_eq!(wrap_prompt_lines("123456", 6), vec!["123456", ""]);
    }

    #[test]
    fn prompt_box_grows_upward_for_long_task_text() {
        let theme = ThemeId::TokyoNight.palette();
        let area = Rect::new(0, 0, 26, 20);
        let backend = TestBackend::new(26, 20);
        let mut terminal = Terminal::new(backend).expect("backend");

        let find_title_y = |term: &Terminal<TestBackend>| -> u16 {
            let buf = term.backend().buffer();
            (0..20)
                .find(|&y| {
                    let row: String = (0..26).map(|x| buf[(x, y)].symbol()).collect();
                    row.contains("New Task")
                })
                .expect("New Task border row")
        };

        let mut tasks = TasksState::open_in_memory(Path::new("/tmp/nimodo_wrap_test"));
        tasks.prompt = Some(TaskPrompt::NewTask {
            input: "Short".to_string(),
            priority: TaskPriority::Medium,
        });
        let mut short_cursor = None;
        terminal
            .draw(|f| {
                short_cursor = render_tasks_sidebar(
                    f,
                    area,
                    &mut tasks,
                    &theme,
                    true,
                    false,
                    IconMode::Unicode,
                );
            })
            .expect("draw short");
        let short_top_y = find_title_y(&terminal);
        let short_cur_y = short_cursor.expect("short cursor").1;

        let buf_text: String = (0..20)
            .map(|y| {
                (0..26)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            buf_text.contains("Enter") && buf_text.contains("Salto"),
            "expected save/newline hint below prompt:\n{buf_text}"
        );

        tasks.prompt = Some(TaskPrompt::NewTask {
            input: "Hacer commit de la estructura inicial y revisar todos los estilos".to_string(),
            priority: TaskPriority::Medium,
        });
        let mut long_cursor = None;
        terminal
            .draw(|f| {
                long_cursor = render_tasks_sidebar(
                    f,
                    area,
                    &mut tasks,
                    &theme,
                    true,
                    false,
                    IconMode::Unicode,
                );
            })
            .expect("draw long");
        let long_top_y = find_title_y(&terminal);
        let long_cur_y = long_cursor.expect("long cursor").1;

        assert!(
            long_top_y < short_top_y,
            "expected prompt top border to move upward ({long_top_y} < {short_top_y})"
        );
        assert_eq!(long_cur_y, short_cur_y);
    }
}
