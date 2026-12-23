use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::core::theme::Theme;
use crate::core::zoom::zoom_percent;
use crate::features::blockchain::WorkbenchMode;
use crate::features::editor::buffer::Document;
use crate::features::git::GitState;
use crate::features::status_bar::{StatusBarState, ToastKind};
use crate::shared::icons::{IconMode, branch_icon};

/// Hit-test regions recorded on the Status Bar for mouse clicking.
#[derive(Debug, Default, Clone, Copy)]
pub struct StatusBarGeometry {
    pub mode_rect: Rect,
    pub git_rect: Rect,
    pub problems_rect: Rect,
    pub zoom_rect: Rect,
    pub theme_rect: Rect,
}

/// Renders a sleek hybrid Lualine + VS Code bottom status bar with clickable mode, git, diagnostics, zoom, & theme pills.
#[allow(clippy::too_many_arguments)]
pub fn render_status_bar(
    frame: &mut Frame,
    area: Rect,
    status: &mut StatusBarState,
    doc: Option<&Document>,
    git: &GitState,
    diag_counts: (usize, usize),
    linting: bool,
    lsp_server: Option<&str>,
    zoom_level: i8,
    zoom_scope: &str,
    mode: WorkbenchMode,
    focus_label: &str,
    theme: &Theme,
    icon_mode: IconMode,
) -> StatusBarGeometry {
    let mut geom = StatusBarGeometry::default();
    let mut left_spans: Vec<Span> = Vec::new();
    let mut left_len = 0usize;

    // Accent pill (clickable to toggle Standard <-> Blockchain mode!).
    let mode_pill = format!(" NIMODO · {} · {focus_label} ", mode.pill());
    let mode_w = mode_pill.chars().count() as u16;
    geom.mode_rect = Rect::new(area.x, area.y, mode_w, 1);
    left_len += mode_w as usize;
    let mode_bg = match mode {
        WorkbenchMode::Standard => theme.bg_status_accent,
        WorkbenchMode::Blockchain => theme.accent_secondary,
    };
    left_spans.push(Span::styled(
        mode_pill,
        Style::default()
            .fg(theme.fg_status_accent)
            .bg(mode_bg)
            .add_modifier(Modifier::BOLD),
    ));

    // Git branch + changed files pill (clickable -> opens GitLens & Diff Viewer!).
    if let Some(branch) = &git.branch {
        let icon = branch_icon(icon_mode);
        let changed = git.changed_count();
        let git_txt = if changed > 0 {
            format!(" {icon} {branch} · {changed}* ")
        } else {
            format!(" {icon} {branch} ")
        };
        let git_w = git_txt.chars().count() as u16;
        geom.git_rect = Rect::new(area.x + left_len as u16, area.y, git_w, 1);
        left_len += git_w as usize;
        left_spans.push(Span::styled(
            git_txt,
            Style::default().fg(theme.fg).bg(theme.bg_status_secondary),
        ));
    }

    // Diagnostics counter pill (clickable to toggle Problems panel!).
    let (errors, warnings) = diag_counts;
    let diag_start_x = area.x + left_len as u16;
    let diag_txt = if linting {
        " … Linting ".to_string()
    } else {
        let (e_ic, w_ic) = match icon_mode {
            IconMode::Nerd => ("\u{f057}", "\u{f071}"),
            IconMode::Unicode => ("✖", "▲"),
            IconMode::Ascii => ("E:", "W:"),
        };
        format!(" {e_ic} {errors}  {w_ic} {warnings} ")
    };
    let diag_w = diag_txt.chars().count() as u16;
    geom.problems_rect = Rect::new(diag_start_x, area.y, diag_w, 1);
    left_len += diag_w as usize;
    let diag_fg = if errors > 0 {
        theme.git_deleted
    } else if warnings > 0 {
        theme.git_modified
    } else {
        theme.git_added
    };
    left_spans.push(Span::styled(
        diag_txt,
        Style::default()
            .fg(diag_fg)
            .bg(theme.bg_status_bar)
            .add_modifier(Modifier::BOLD),
    ));

    // Active toast or helpful hint (always displays Ctrl+Q: Quit!).
    if let Some(toast) = status.active_toast() {
        let fg = match toast.kind {
            ToastKind::Info => theme.accent,
            ToastKind::Success => theme.git_added,
            ToastKind::Warning => theme.git_modified,
            ToastKind::Error => theme.git_deleted,
        };
        let msg = format!(" {} ", toast.text);
        left_len += msg.chars().count();
        left_spans.push(Span::styled(
            msg,
            Style::default()
                .fg(fg)
                .bg(theme.bg_status_bar)
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        let hint = " Ctrl+P:Files  F1:Palette  Ctrl+Shift+X:Ext  Ctrl+Q:Quit ";
        left_len += hint.chars().count();
        left_spans.push(Span::styled(
            hint,
            Style::default().fg(theme.fg_dim).bg(theme.bg_status_bar),
        ));
    }

    // Right-hand VS Code indicators (Ln/Col, Selection, Spaces, UTF-8, Language, Theme).
    let mut right_spans: Vec<Span> = Vec::new();
    let mut right_len = 0usize;

    if let Some(d) = doc {
        let sel_info = d
            .selected_text()
            .map(|s| format!(" ({} sel)", s.chars().count()))
            .unwrap_or_default();
        let pos_txt = format!(
            " Ln {}, Col {}{} ",
            d.cursor.line + 1,
            d.cursor.col + 1,
            sel_info
        );
        let indent_txt = format!(" Spaces: {} ", d.tab_size);
        let lang_txt = format!(" {} ", d.language_name());

        right_len +=
            pos_txt.chars().count() + indent_txt.chars().count() + lang_txt.chars().count() + 7;

        right_spans.push(Span::styled(
            pos_txt,
            Style::default().fg(theme.fg).bg(theme.bg_status_bar),
        ));
        right_spans.push(Span::styled(
            indent_txt,
            Style::default().fg(theme.fg_dim).bg(theme.bg_status_bar),
        ));
        right_spans.push(Span::styled(
            " UTF-8 ",
            Style::default().fg(theme.fg_dim).bg(theme.bg_status_bar),
        ));
        right_spans.push(Span::styled(
            lang_txt,
            Style::default()
                .fg(theme.fg)
                .bg(theme.bg_status_secondary)
                .add_modifier(Modifier::BOLD),
        ));
    }

    if let Some(srv) = lsp_server {
        let lsp_txt = format!(" ● LSP:{srv} ");
        right_len += lsp_txt.chars().count();
        right_spans.push(Span::styled(
            lsp_txt,
            Style::default()
                .fg(theme.git_added)
                .bg(theme.bg_status_bar)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let mut zoom_pill_w = 0u16;
    if zoom_level != 0 {
        let zoom_txt = format!(" {zoom_scope} {}% ", zoom_percent(zoom_level));
        zoom_pill_w = zoom_txt.chars().count() as u16;
        right_len += zoom_pill_w as usize;
        right_spans.push(Span::styled(
            zoom_txt,
            Style::default()
                .fg(theme.accent)
                .bg(theme.bg_status_secondary)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let theme_pill = format!(" {} ▾ ", theme.display_name);
    let theme_w = theme_pill.chars().count() as u16;
    right_len += theme_w as usize;
    if area.width >= theme_w {
        geom.theme_rect = Rect::new(area.x + area.width - theme_w, area.y, theme_w, 1);
    }
    if zoom_pill_w > 0 && area.width >= theme_w + zoom_pill_w {
        geom.zoom_rect = Rect::new(
            area.x + area.width - theme_w - zoom_pill_w,
            area.y,
            zoom_pill_w,
            1,
        );
    }
    right_spans.push(Span::styled(
        theme_pill,
        Style::default()
            .fg(Color::Rgb(21, 22, 30))
            .bg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD),
    ));

    let total_w = area.width as usize;
    let spacer = total_w.saturating_sub(left_len + right_len);

    let mut all = left_spans;
    all.push(Span::styled(
        " ".repeat(spacer),
        Style::default().bg(theme.bg_status_bar),
    ));
    all.extend(right_spans);

    frame.render_widget(
        Paragraph::new(Line::from(all)).style(Style::default().bg(theme.bg_status_bar)),
        area,
    );
    geom
}
