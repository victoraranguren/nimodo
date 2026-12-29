use std::path::Path;

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::core::theme::Theme;
use crate::features::blockchain::pda_map::evaluate_web3_converter;
use crate::features::blockchain::{BlockchainState, BlockchainTab, SecuritySeverity};
use crate::shared::rect_ext::centered_rect;

/// Renders the interactive 4-tab Blockchain Security, IX/PDA Map, Selectors & Converter modal (`Ctrl+Shift+B`).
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

    let modal = centered_rect(90, 84, area);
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
        .constraints([
            Constraint::Length(1),
            Constraint::Min(5),
            Constraint::Length(1),
        ])
        .split(inner);

    render_tab_strip(frame, rows[0], state, theme);

    match state.tab {
        BlockchainTab::Findings => {
            let cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(56), Constraint::Percentage(44)])
                .split(rows[1]);
            render_findings_list(frame, cols[0], state, workspace_root, theme);
            render_finding_detail_and_layouts(frame, cols[1], state, workspace_root, theme);
        }
        BlockchainTab::IxPdaMap => {
            let cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
                .split(rows[1]);
            render_ix_audit_list(frame, cols[0], state, workspace_root, theme);
            render_pda_accounts_panel(frame, cols[1], state, theme);
        }
        BlockchainTab::SelectorsLayouts => {
            let cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(56), Constraint::Percentage(44)])
                .split(rows[1]);
            render_signatures_list(frame, cols[0], state, workspace_root, theme);
            render_layouts_only(frame, cols[1], state, workspace_root, theme);
        }
        BlockchainTab::Converter => {
            render_converter_panel(frame, rows[1], state, theme);
        }
    }

    render_footer(frame, rows[2], state.tab, theme);
}

fn render_tab_strip(frame: &mut Frame, area: Rect, state: &BlockchainState, theme: &Theme) {
    let tabs = [
        (
            BlockchainTab::Findings,
            format!(" [1] Findings ({}) ", state.findings.len()),
        ),
        (
            BlockchainTab::IxPdaMap,
            format!(
                " [2] IX & PDA Map ({}/{}) ",
                state.instructions.len(),
                state.pdas.len()
            ),
        ),
        (
            BlockchainTab::SelectorsLayouts,
            format!(" [3] Selectors & Rent ({}) ", state.signatures.len()),
        ),
        (BlockchainTab::Converter, " [4] Web3 Calc ".to_string()),
    ];

    let mut spans = Vec::new();
    for (tab, label) in tabs {
        let active = state.tab == tab;
        spans.push(Span::styled(
            label,
            if active {
                Style::default()
                    .fg(theme.fg_status_accent)
                    .bg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.fg_dim).bg(theme.bg_sidebar)
            },
        ));
        spans.push(Span::styled(" ", Style::default().bg(theme.bg_sidebar)));
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.bg_sidebar)),
        area,
    );
}

fn render_footer(frame: &mut Frame, area: Rect, tab: BlockchainTab, theme: &Theme) {
    let mut spans = vec![
        Span::styled(
            " [Tab] Switch Tab ",
            Style::default()
                .fg(theme.fg_status_accent)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ];
    match tab {
        BlockchainTab::Findings => {
            spans.push(Span::styled(
                " [Enter] Jump ",
                Style::default().fg(theme.fg).bg(theme.bg_cursor_line),
            ));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                " [F] Quick-Fix ",
                Style::default()
                    .fg(theme.git_added)
                    .bg(theme.bg_cursor_line)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                " [E] Export .md ",
                Style::default().fg(theme.accent).bg(theme.bg_cursor_line),
            ));
        }
        BlockchainTab::IxPdaMap => {
            spans.push(Span::styled(
                " [Enter] Jump to IX ",
                Style::default().fg(theme.fg).bg(theme.bg_cursor_line),
            ));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                " [C] Copy IX Discriminator ",
                Style::default()
                    .fg(theme.git_added)
                    .bg(theme.bg_cursor_line),
            ));
        }
        BlockchainTab::SelectorsLayouts => {
            spans.push(Span::styled(
                " [Enter] Jump ",
                Style::default().fg(theme.fg).bg(theme.bg_cursor_line),
            ));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                " [C] Copy Selector/Disc ",
                Style::default()
                    .fg(theme.git_added)
                    .bg(theme.bg_cursor_line),
            ));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                " [P] Auto-Pack Solidity Storage ",
                Style::default()
                    .fg(theme.git_modified)
                    .bg(theme.bg_cursor_line),
            ));
        }
        BlockchainTab::Converter => {
            spans.push(Span::styled(
                " Type expression (e.g. `1.5 sol`, `transfer(address,uint256)`, `global:initialize`) · [Ctrl+U] Clear ",
                Style::default().fg(theme.fg).bg(theme.bg_cursor_line),
            ));
        }
    }
    spans.push(Span::raw(" "));
    spans.push(Span::styled(
        " [M] Mode  [R] Rescan  [Esc] Close ",
        Style::default().fg(theme.fg_dim),
    ));

    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.bg_sidebar)),
        area,
    );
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
            format!(" Security Findings — Audit DB ({}) ", state.findings.len()),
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

fn render_finding_detail_and_layouts(
    frame: &mut Frame,
    area: Rect,
    state: &BlockchainState,
    workspace_root: &Path,
    theme: &Theme,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(48), Constraint::Percentage(52)])
        .split(area);

    let mut detail_lines = vec![Line::from(Span::styled(
        " Selected Finding & Remediation ",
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
        detail_lines.push(Line::raw(""));
        detail_lines.push(Line::from(Span::styled(
            " Press [F] to apply automatic Quick-Fix (or [Enter] to jump).",
            Style::default().fg(theme.fg_dim),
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

    render_layouts_only(frame, chunks[1], state, workspace_root, theme);
}

fn render_ix_audit_list(
    frame: &mut Frame,
    area: Rect,
    state: &mut BlockchainState,
    workspace_root: &Path,
    theme: &Theme,
) {
    let block = Block::default()
        .title(Span::styled(
            format!(
                " Anchor Instructions Evaluated ({}) ",
                state.instructions.len()
            ),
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

    if state.instructions.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "  No Anchor instructions (`pub fn ix(ctx: Context<...>)`) found in workspace.",
                Style::default().fg(theme.fg_dim),
            ))
            .style(Style::default().bg(theme.bg_modal)),
            inner,
        );
        return;
    }

    if state.ix_selected < state.ix_scroll {
        state.ix_scroll = state.ix_selected;
    } else if state.ix_selected >= state.ix_scroll + visible {
        state.ix_scroll = state.ix_selected + 1 - visible;
    }

    let mut lines = Vec::with_capacity(visible);
    for row in 0..visible {
        let idx = state.ix_scroll + row;
        let Some(ix) = state.instructions.get(idx) else {
            break;
        };
        let sel = idx == state.ix_selected;
        let bg = if sel {
            theme.bg_modal_selected
        } else {
            theme.bg_modal
        };
        let st_color = match ix.status.as_str() {
            "FAIL" => theme.git_deleted,
            "WARN" => theme.git_modified,
            _ => theme.git_added,
        };
        let rel = ix
            .path
            .strip_prefix(workspace_root)
            .unwrap_or(&ix.path)
            .to_string_lossy();
        let issues = if ix.finding_ids.is_empty() {
            "clean".to_string()
        } else {
            ix.finding_ids.join(",")
        };
        lines.push(Line::from(vec![
            Span::styled(
                if sel { "▎ " } else { "  " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                format!("[{}] ", ix.status),
                Style::default()
                    .fg(st_color)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{} ", ix.name),
                Style::default()
                    .fg(theme.fg)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{} ", ix.discriminator_hex),
                Style::default().fg(theme.accent_secondary).bg(bg),
            ),
            Span::styled(
                format!("({issues}) {rel}:{}", ix.line + 1),
                Style::default().fg(theme.fg_dim).bg(bg),
            ),
        ]));
    }
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        inner,
    );
}

fn render_pda_accounts_panel(
    frame: &mut Frame,
    area: Rect,
    state: &BlockchainState,
    theme: &Theme,
) {
    let mut lines = vec![Line::from(Span::styled(
        " Linked Accounts & PDA Seeds Map ",
        Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD),
    ))];

    let filter_struct = state
        .selected_instruction()
        .and_then(|ix| ix.accounts_struct.as_deref());

    if let Some(ix) = state.selected_instruction() {
        lines.push(Line::from(vec![
            Span::styled(" IX: ", Style::default().fg(theme.fg_dim)),
            Span::styled(
                format!("global:{} ", ix.name),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                ix.discriminator_bytes.clone(),
                Style::default().fg(theme.fg_dim),
            ),
        ]));
        lines.push(Line::raw(""));
    }

    let matching: Vec<_> = state
        .pdas
        .iter()
        .filter(|p| filter_struct.is_none_or(|s| p.struct_name == s))
        .collect();

    if matching.is_empty() {
        lines.push(Line::from(Span::styled(
            " No `#[derive(Accounts)]` fields mapped for this selection.",
            Style::default().fg(theme.fg_dim),
        )));
    } else {
        for p in matching {
            let role = if p.is_signer {
                "SIGNER"
            } else if p.seeds.is_some() {
                "PDA"
            } else if p.is_mut {
                "MUT"
            } else {
                "ACC"
            };
            let role_col = if p.is_signer {
                theme.git_added
            } else if p.seeds.is_some() {
                theme.accent_secondary
            } else {
                theme.fg_dim
            };
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" [{role}] "),
                    Style::default().fg(role_col).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("{}.{}", p.struct_name, p.field_name),
                    Style::default().fg(theme.fg).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" : {}", p.field_type),
                    Style::default().fg(theme.fg_dim),
                ),
            ]));
            if let Some(seeds) = &p.seeds {
                let bump_badge = if p.has_bump {
                    "bump ✓"
                } else {
                    "NO BUMP ⚠"
                };
                lines.push(Line::from(vec![
                    Span::styled("   seeds=", Style::default().fg(theme.fg_dim)),
                    Span::styled(seeds.clone(), Style::default().fg(theme.accent)),
                    Span::styled(
                        format!("  ({bump_badge})"),
                        Style::default().fg(if p.has_bump {
                            theme.git_added
                        } else {
                            theme.git_deleted
                        }),
                    ),
                ]));
            }
            if !p.constraints.is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("   constraints: {}", p.constraints.join(", ")),
                    Style::default().fg(theme.fg_dim),
                )));
            }
        }
    }

    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .style(Style::default().bg(theme.bg)),
        area,
    );
}

fn render_signatures_list(
    frame: &mut Frame,
    area: Rect,
    state: &mut BlockchainState,
    workspace_root: &Path,
    theme: &Theme,
) {
    let block = Block::default()
        .title(Span::styled(
            format!(
                " EVM 4B Selectors & Anchor 8B Discriminators ({}) ",
                state.signatures.len()
            ),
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
    if state.signatures.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "  No Solidity functions/errors/events or Anchor instructions/accounts detected.",
                Style::default().fg(theme.fg_dim),
            ))
            .style(Style::default().bg(theme.bg_modal)),
            inner,
        );
        return;
    }

    if state.sig_selected < state.sig_scroll {
        state.sig_scroll = state.sig_selected;
    } else if state.sig_selected >= state.sig_scroll + visible {
        state.sig_scroll = state.sig_selected + 1 - visible;
    }

    let mut lines = Vec::with_capacity(visible);
    for row in 0..visible {
        let idx = state.sig_scroll + row;
        let Some(sig) = state.signatures.get(idx) else {
            break;
        };
        let sel = idx == state.sig_selected;
        let bg = if sel {
            theme.bg_modal_selected
        } else {
            theme.bg_modal
        };
        let rel = sig
            .path
            .strip_prefix(workspace_root)
            .unwrap_or(&sig.path)
            .to_string_lossy();
        let hex_color = if sig.collision_with.is_some() {
            theme.git_deleted
        } else {
            theme.git_added
        };
        lines.push(Line::from(vec![
            Span::styled(
                if sel { "▎ " } else { "  " },
                Style::default().fg(theme.accent).bg(bg),
            ),
            Span::styled(
                format!("{} ", sig.hex_id),
                Style::default()
                    .fg(hex_color)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("[{}] ", sig.kind),
                Style::default().fg(theme.accent_secondary).bg(bg),
            ),
            Span::styled(
                format!("{} ", sig.canonical_signature),
                Style::default().fg(theme.fg).bg(bg),
            ),
            Span::styled(
                format!("({rel}:{})", sig.line + 1),
                Style::default().fg(theme.fg_dim).bg(bg),
            ),
        ]));
    }
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        inner,
    );
}

fn render_layouts_only(
    frame: &mut Frame,
    area: Rect,
    state: &BlockchainState,
    workspace_root: &Path,
    theme: &Theme,
) {
    let mut layout_lines = vec![Line::from(Span::styled(
        format!(
            " Account Rent, Storage Slots & Gas ({}) ",
            state.layouts.len()
        ),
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
    if !state.gas_reports.is_empty() {
        layout_lines.push(Line::raw(""));
        layout_lines.push(Line::from(Span::styled(
            format!(" Foundry Real Gas Report ({}) ", state.gas_reports.len()),
            Style::default()
                .fg(theme.git_added)
                .add_modifier(Modifier::BOLD),
        )));
        let mut sorted: Vec<_> = state.gas_reports.values().collect();
        sorted.sort_by_key(|a| std::cmp::Reverse(a.avg_gas));
        for g in sorted.into_iter().take(12) {
            layout_lines.push(Line::from(Span::styled(
                format!(
                    "   ⛽ {} — avg {} (min {} · max {} · {} calls)",
                    g.function_name, g.avg_gas, g.min_gas, g.max_gas, g.calls
                ),
                Style::default().fg(theme.fg),
            )));
        }
    }
    frame.render_widget(
        Paragraph::new(layout_lines)
            .wrap(Wrap { trim: false })
            .style(Style::default().bg(theme.bg)),
        area,
    );
}

fn render_converter_panel(frame: &mut Frame, area: Rect, state: &BlockchainState, theme: &Theme) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(4)])
        .split(area);

    let input_box = Paragraph::new(Line::from(vec![
        Span::styled(
            " > ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            if state.converter_input.is_empty() {
                "Type: `1.5 sol`, `25 gwei`, `transfer(address,uint256)`, `global:initialize`, `0x...`".to_string()
            } else {
                format!("{}▏", state.converter_input)
            },
            Style::default().fg(if state.converter_input.is_empty() {
                theme.fg_dim
            } else {
                theme.fg
            }),
        ),
    ]))
    .block(
        Block::default()
            .title(Span::styled(
                " Offline Web3 Converter · Units · Selectors · Discriminators · Base58 ",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(theme.border_focused))
            .style(Style::default().bg(theme.bg)),
    );
    frame.render_widget(input_box, chunks[0]);

    let results = evaluate_web3_converter(&state.converter_input);
    let mut lines = Vec::new();
    lines.push(Line::raw(""));
    for (k, v) in results {
        lines.push(Line::from(vec![
            Span::styled(
                format!("  {k:<22} "),
                Style::default()
                    .fg(theme.accent_secondary)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(v, Style::default().fg(theme.fg)),
        ]));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .style(Style::default().bg(theme.bg_modal)),
        chunks[1],
    );
}
