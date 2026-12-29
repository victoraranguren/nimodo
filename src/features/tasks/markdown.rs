use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::core::theme::Theme;

/// Renders Markdown task content into word-wrapped styled `Span` rows suitable for the Tasks sidebar.
pub fn render_markdown_lines(
    source: &str,
    max_width: usize,
    base_style: Style,
    bg: Color,
    theme: &Theme,
    done: bool,
) -> Vec<Vec<Span<'static>>> {
    let w = max_width.max(1);
    let mut out: Vec<Vec<Span<'static>>> = Vec::new();
    let mut in_code_block = false;
    let mut last_was_blank = false;

    let done_style = |mut style: Style| -> Style {
        if done {
            style = style.fg(theme.fg_dim).add_modifier(Modifier::CROSSED_OUT);
        }
        style
    };

    for raw_line in source.split('\n') {
        let trimmed_end = raw_line.trim_end_matches('\r');
        let trimmed = trimmed_end.trim_start();

        if trimmed.starts_with("```") {
            in_code_block = !in_code_block;
            last_was_blank = false;
            continue;
        }

        if in_code_block {
            last_was_blank = false;
            let code_bg = if bg == theme.bg_sidebar { theme.bg } else { bg };
            let style = done_style(
                Style::default()
                    .fg(if done {
                        theme.fg_dim
                    } else {
                        theme.accent_secondary
                    })
                    .bg(code_bg),
            );
            let wrapped = wrap_styled_runs(vec![(trimmed_end.to_string(), style)], w, 0, bg);
            out.extend(wrapped);
            continue;
        }

        if trimmed.is_empty() {
            if !last_was_blank && !out.is_empty() {
                out.push(Vec::new());
                last_was_blank = true;
            }
            continue;
        }
        last_was_blank = false;

        // Horizontal rules: ---, ***, ___
        if is_horizontal_rule(trimmed) {
            let rule = "─".repeat(w.clamp(3, 16));
            out.push(vec![Span::styled(
                rule,
                Style::default().fg(theme.border).bg(bg),
            )]);
            continue;
        }

        // Headings: # / ## / ###
        if let Some((level, body)) = parse_heading(trimmed) {
            let h_fg = if done {
                theme.fg_dim
            } else if level == 1 {
                theme.accent
            } else {
                theme.accent_secondary
            };
            let h_style = done_style(
                Style::default()
                    .fg(h_fg)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            );
            let runs = parse_inline_runs(body, h_style, bg, theme, done);
            out.extend(wrap_styled_runs(runs, w, 0, bg));
            continue;
        }

        // Checklists: `- [ ] `, `- [x] `, `* [X] `
        if let Some((indent, checked, body)) = parse_checklist(trimmed_end) {
            let pad = " ".repeat(indent.min(4));
            let marker = if checked { "☑ " } else { "☐ " };
            let marker_fg = if done || checked {
                theme.git_added
            } else {
                theme.accent
            };
            let marker_style = Style::default().fg(marker_fg).bg(bg);
            let item_base = if done || checked {
                base_style
                    .fg(theme.fg_dim)
                    .add_modifier(Modifier::CROSSED_OUT)
            } else {
                base_style
            };
            let prefix_text = format!("{pad}{marker}");
            let prefix_w = prefix_text.width();
            let mut runs = vec![(prefix_text, marker_style)];
            runs.extend(parse_inline_runs(
                body,
                item_base,
                bg,
                theme,
                done || checked,
            ));
            out.extend(wrap_styled_runs(runs, w, prefix_w, bg));
            continue;
        }

        // Unordered list: `- `, `* `, `+ `
        if let Some((indent, body)) = parse_unordered_list(trimmed_end) {
            let pad = " ".repeat(indent.min(4));
            let prefix_text = format!("{pad}• ");
            let prefix_w = prefix_text.width();
            let bullet_style = Style::default()
                .fg(if done { theme.fg_dim } else { theme.accent })
                .bg(bg);
            let mut runs = vec![(prefix_text, bullet_style)];
            runs.extend(parse_inline_runs(
                body,
                done_style(base_style),
                bg,
                theme,
                done,
            ));
            out.extend(wrap_styled_runs(runs, w, prefix_w, bg));
            continue;
        }

        // Ordered list: `1. `, `2. `, ...
        if let Some((indent, num_prefix, body)) = parse_ordered_list(trimmed_end) {
            let pad = " ".repeat(indent.min(4));
            let prefix_text = format!("{pad}{num_prefix} ");
            let prefix_w = prefix_text.width();
            let num_style = Style::default()
                .fg(if done { theme.fg_dim } else { theme.accent })
                .bg(bg);
            let mut runs = vec![(prefix_text, num_style)];
            runs.extend(parse_inline_runs(
                body,
                done_style(base_style),
                bg,
                theme,
                done,
            ));
            out.extend(wrap_styled_runs(runs, w, prefix_w, bg));
            continue;
        }

        // Blockquote: `> `
        if let Some(body) = trimmed
            .strip_prefix("> ")
            .or_else(|| if trimmed == ">" { Some("") } else { None })
        {
            let prefix_text = "▎ ".to_string();
            let prefix_w = prefix_text.width();
            let bar_style = Style::default()
                .fg(if done {
                    theme.fg_dim
                } else {
                    theme.accent_secondary
                })
                .bg(bg);
            let q_style = done_style(
                Style::default()
                    .fg(theme.fg_dim)
                    .bg(bg)
                    .add_modifier(Modifier::ITALIC),
            );
            let mut runs = vec![(prefix_text, bar_style)];
            runs.extend(parse_inline_runs(body, q_style, bg, theme, done));
            out.extend(wrap_styled_runs(runs, w, prefix_w, bg));
            continue;
        }

        // Normal paragraph
        let runs = parse_inline_runs(trimmed_end, done_style(base_style), bg, theme, done);
        out.extend(wrap_styled_runs(runs, w, 0, bg));
    }

    if out.is_empty() {
        out.push(vec![Span::styled(String::new(), base_style)]);
    }
    out
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    let bytes = trimmed.as_bytes();
    if bytes.len() < 3 {
        return false;
    }
    let ch = bytes[0];
    if !matches!(ch, b'-' | b'*' | b'_') {
        return false;
    }
    bytes.iter().all(|&b| b == ch || b == b' ') && bytes.iter().filter(|&&b| b == ch).count() >= 3
}

fn parse_heading(trimmed: &str) -> Option<(usize, &str)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &trimmed[hashes..];
    rest.strip_prefix(' ').map(|body| (hashes, body.trim()))
}

fn parse_checklist(line: &str) -> Option<(usize, bool, &str)> {
    let indent = line.bytes().take_while(|&b| b == b' ').count();
    let rest = &line[indent..];
    for prefix in ["- [ ] ", "* [ ] "] {
        if let Some(body) = rest.strip_prefix(prefix) {
            return Some((indent, false, body));
        }
    }
    for prefix in ["- [x] ", "- [X] ", "* [x] ", "* [X] "] {
        if let Some(body) = rest.strip_prefix(prefix) {
            return Some((indent, true, body));
        }
    }
    None
}

fn parse_unordered_list(line: &str) -> Option<(usize, &str)> {
    let indent = line.bytes().take_while(|&b| b == b' ').count();
    let rest = &line[indent..];
    for prefix in ["- ", "* ", "+ "] {
        if let Some(body) = rest.strip_prefix(prefix) {
            return Some((indent, body));
        }
    }
    None
}

fn parse_ordered_list(line: &str) -> Option<(usize, &str, &str)> {
    let indent = line.bytes().take_while(|&b| b == b' ').count();
    let rest = &line[indent..];
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let after = &rest[digits..];
    let body = after.strip_prefix(". ")?;
    Some((indent, &rest[..digits + 1], body))
}

fn parse_inline_runs(
    input: &str,
    base_style: Style,
    bg: Color,
    theme: &Theme,
    done: bool,
) -> Vec<(String, Style)> {
    let mut runs: Vec<(String, Style)> = Vec::new();
    let mut plain = String::new();
    let flush = |buf: &mut String, out: &mut Vec<(String, Style)>, style: Style| {
        if !buf.is_empty() {
            out.push((std::mem::take(buf), style));
        }
    };

    let mut i = 0usize;
    let bytes = input.as_bytes();
    while i < bytes.len() {
        let rest = &input[i..];

        // Markdown link: [label](url)
        if rest.starts_with('[')
            && let Some(mid) = rest.find("](")
            && mid > 1
            && let Some(end_rel) = rest[mid + 2..].find(')')
        {
            let label = &rest[1..mid];
            let url = &rest[mid + 2..mid + 2 + end_rel];
            if !url.is_empty() && !url.contains(' ') {
                flush(&mut plain, &mut runs, base_style);
                let mut link_style = base_style
                    .fg(if done { theme.fg_dim } else { theme.accent })
                    .add_modifier(Modifier::UNDERLINED);
                if done {
                    link_style = link_style.add_modifier(Modifier::CROSSED_OUT);
                }
                runs.push((label.to_string(), link_style));
                runs.push(("↗".to_string(), Style::default().fg(theme.fg_dim).bg(bg)));
                i += mid + 2 + end_rel + 1;
                continue;
            }
        }

        // Bare URL: https://... or http://...
        if (rest.starts_with("https://") || rest.starts_with("http://"))
            && (i == 0 || bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b'(')
        {
            let end_rel = rest
                .find(|c: char| c.is_whitespace() || c == ')' || c == '>')
                .unwrap_or(rest.len());
            let mut url = &rest[..end_rel];
            while url.ends_with(['.', ',', ';', ':']) && url.len() > 8 {
                url = &url[..url.len() - 1];
            }
            if url.len() > 8 {
                flush(&mut plain, &mut runs, base_style);
                let mut link_style = base_style
                    .fg(if done { theme.fg_dim } else { theme.accent })
                    .add_modifier(Modifier::UNDERLINED);
                if done {
                    link_style = link_style.add_modifier(Modifier::CROSSED_OUT);
                }
                runs.push((url.to_string(), link_style));
                i += url.len();
                continue;
            }
        }

        // Inline code: `code`
        if rest.starts_with('`')
            && let Some(end_rel) = rest[1..].find('`')
            && end_rel > 0
        {
            flush(&mut plain, &mut runs, base_style);
            let code_bg = if bg == theme.bg_sidebar { theme.bg } else { bg };
            let mut code_style = base_style
                .fg(if done {
                    theme.fg_dim
                } else {
                    theme.accent_secondary
                })
                .bg(code_bg);
            if done {
                code_style = code_style.add_modifier(Modifier::CROSSED_OUT);
            }
            runs.push((rest[1..1 + end_rel].to_string(), code_style));
            i += end_rel + 2;
            continue;
        }

        // Bold + Italic: ***text***
        if rest.starts_with("***")
            && let Some(end_rel) = rest[3..].find("***")
            && end_rel > 0
        {
            flush(&mut plain, &mut runs, base_style);
            let style = base_style.add_modifier(Modifier::BOLD | Modifier::ITALIC);
            runs.extend(parse_inline_runs(
                &rest[3..3 + end_rel],
                style,
                bg,
                theme,
                done,
            ));
            i += end_rel + 6;
            continue;
        }

        // Bold: **text** or __text__
        for delim in ["**", "__"] {
            if rest.starts_with(delim)
                && let Some(end_rel) = rest[2..].find(delim)
                && end_rel > 0
            {
                flush(&mut plain, &mut runs, base_style);
                let style = base_style.add_modifier(Modifier::BOLD);
                runs.extend(parse_inline_runs(
                    &rest[2..2 + end_rel],
                    style,
                    bg,
                    theme,
                    done,
                ));
                i += end_rel + 4;
                break;
            }
        }
        if i < bytes.len() && &input[i..] != rest {
            continue;
        }

        // Strikethrough: ~~text~~
        if rest.starts_with("~~")
            && let Some(end_rel) = rest[2..].find("~~")
            && end_rel > 0
        {
            flush(&mut plain, &mut runs, base_style);
            let style = base_style.add_modifier(Modifier::CROSSED_OUT);
            runs.extend(parse_inline_runs(
                &rest[2..2 + end_rel],
                style,
                bg,
                theme,
                done,
            ));
            i += end_rel + 4;
            continue;
        }

        // Italic: *text* or _text_
        let mut matched_italic = false;
        for delim in ["*", "_"] {
            if rest.starts_with(delim)
                && rest.len() > 2
                && !rest[1..].starts_with(' ')
                && let Some(end_rel) = rest[1..].find(delim)
                && end_rel > 0
                && !rest[..1 + end_rel].ends_with(' ')
            {
                // Avoid splitting snake_case identifiers with `_`.
                if delim == "_" && i > 0 && input[..i].ends_with(|c: char| c.is_alphanumeric()) {
                    continue;
                }
                flush(&mut plain, &mut runs, base_style);
                let style = base_style.add_modifier(Modifier::ITALIC);
                runs.extend(parse_inline_runs(
                    &rest[1..1 + end_rel],
                    style,
                    bg,
                    theme,
                    done,
                ));
                i += end_rel + 2;
                matched_italic = true;
                break;
            }
        }
        if matched_italic {
            continue;
        }

        if let Some(ch) = rest.chars().next() {
            plain.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    flush(&mut plain, &mut runs, base_style);
    runs
}

/// Wraps styled text runs at word boundaries while preserving styles and hanging indents.
fn wrap_styled_runs(
    runs: Vec<(String, Style)>,
    max_width: usize,
    hanging_indent: usize,
    bg: Color,
) -> Vec<Vec<Span<'static>>> {
    let w = max_width.max(1);
    let indent_w = hanging_indent.min(w.saturating_sub(1));
    let mut lines: Vec<Vec<Span<'static>>> = Vec::new();
    let mut cur_line: Vec<(String, Style)> = Vec::new();
    let mut cur_w = 0usize;

    let push_run = |line: &mut Vec<(String, Style)>, text: String, style: Style| {
        if text.is_empty() {
            return;
        }
        if let Some((last_t, last_s)) = line.last_mut()
            && *last_s == style
        {
            last_t.push_str(&text);
            return;
        }
        line.push((text, style));
    };

    let flush_line = |line: &mut Vec<(String, Style)>, out: &mut Vec<Vec<Span<'static>>>| {
        // Trim trailing whitespace on wrapped break without losing explicit prefix-only lines.
        if line.len() > 1
            && let Some((last_t, _)) = line.last_mut()
        {
            let trimmed = last_t.trim_end().to_string();
            *last_t = trimmed;
        }
        let spans = line
            .drain(..)
            .filter(|(t, _)| !t.is_empty())
            .map(|(t, s)| Span::styled(t, s))
            .collect();
        out.push(spans);
    };

    // Tokenize into alternating whitespace / non-whitespace segments carrying style.
    let mut tokens: Vec<(String, Style, bool)> = Vec::new();
    for (text, style) in runs {
        let mut buf = String::new();
        let mut buf_ws: Option<bool> = None;
        for ch in text.chars() {
            let is_ws = ch.is_whitespace();
            if buf_ws == Some(is_ws) {
                buf.push(ch);
            } else {
                if let Some(prev_ws) = buf_ws {
                    tokens.push((std::mem::take(&mut buf), style, prev_ws));
                }
                buf.push(ch);
                buf_ws = Some(is_ws);
            }
        }
        if let Some(prev_ws) = buf_ws {
            tokens.push((buf, style, prev_ws));
        }
    }

    for (tok, style, is_ws) in tokens {
        let tok_w = tok.width();
        if is_ws {
            if (lines.is_empty() || cur_w > indent_w) && cur_w + tok_w <= w {
                push_run(&mut cur_line, tok, style);
                cur_w += tok_w;
            }
            continue;
        }

        if cur_w > indent_w && cur_w + tok_w > w {
            flush_line(&mut cur_line, &mut lines);
            cur_w = 0;
            if indent_w > 0 {
                push_run(&mut cur_line, " ".repeat(indent_w), Style::default().bg(bg));
                cur_w = indent_w;
            }
        }

        if cur_w + tok_w <= w {
            push_run(&mut cur_line, tok, style);
            cur_w += tok_w;
        } else {
            // Break overlong token (e.g. URL) cleanly across rows.
            let mut chunk = String::new();
            for ch in tok.chars() {
                let cw = ch.width().unwrap_or(0);
                if cur_w + cw > w && !chunk.is_empty() {
                    push_run(&mut cur_line, std::mem::take(&mut chunk), style);
                    flush_line(&mut cur_line, &mut lines);
                    cur_w = 0;
                    if indent_w > 0 {
                        push_run(&mut cur_line, " ".repeat(indent_w), Style::default().bg(bg));
                        cur_w = indent_w;
                    }
                } else if cur_w + cw > w && cur_w > indent_w {
                    flush_line(&mut cur_line, &mut lines);
                    cur_w = 0;
                    if indent_w > 0 {
                        push_run(&mut cur_line, " ".repeat(indent_w), Style::default().bg(bg));
                        cur_w = indent_w;
                    }
                }
                chunk.push(ch);
                cur_w += cw;
            }
            push_run(&mut cur_line, chunk, style);
        }
    }

    if !cur_line.is_empty() || lines.is_empty() {
        let spans = cur_line
            .into_iter()
            .map(|(t, s)| Span::styled(t, s))
            .collect();
        lines.push(spans);
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::theme::ThemeId;

    fn joined_text(lines: &[Vec<Span<'static>>]) -> String {
        lines
            .iter()
            .map(|l| l.iter().map(|s| s.content.as_ref()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn renders_headings_lists_checklists_and_links() {
        let theme = ThemeId::TokyoNight.palette();
        let src = "# Release v1\n- item one\n1. step two\n- [x] shipped\n- [ ] pending\nRead [docs](https://example.com) and https://nimodo.dev";
        let base = Style::default().fg(theme.fg).bg(theme.bg_sidebar);
        let lines = render_markdown_lines(src, 40, base, theme.bg_sidebar, &theme, false);
        let txt = joined_text(&lines);
        assert!(txt.contains("Release v1"), "missing heading in: {txt}");
        assert!(txt.contains("• item one"), "missing bullet in: {txt}");
        assert!(
            txt.contains("1. step two"),
            "missing ordered item in: {txt}"
        );
        assert!(txt.contains("☑ shipped"), "missing checked item in: {txt}");
        assert!(
            txt.contains("☐ pending"),
            "missing unchecked item in: {txt}"
        );
        assert!(txt.contains("docs↗"), "missing markdown link in: {txt}");
        assert!(
            txt.contains("https://nimodo.dev"),
            "missing bare url in: {txt}"
        );

        let has_bold_heading = lines[0].iter().any(|s| {
            s.content.contains("Release") && s.style.add_modifier.contains(Modifier::BOLD)
        });
        assert!(has_bold_heading);

        let has_underlined_link = lines.iter().flatten().any(|s| {
            s.content.contains("docs") && s.style.add_modifier.contains(Modifier::UNDERLINED)
        });
        assert!(has_underlined_link);
    }

    #[test]
    fn renders_inline_styles_code_fences_and_done_strikethrough() {
        let theme = ThemeId::TokyoNight.palette();
        let src = "**bold** *ital* `code` ~~old~~\n```\nlet x = 1;\n```";
        let base = Style::default().fg(theme.fg).bg(theme.bg_sidebar);
        let lines = render_markdown_lines(src, 40, base, theme.bg_sidebar, &theme, false);
        assert!(
            lines[0]
                .iter()
                .any(|s| s.content == "bold" && s.style.add_modifier.contains(Modifier::BOLD))
        );
        assert!(
            lines[0]
                .iter()
                .any(|s| s.content == "ital" && s.style.add_modifier.contains(Modifier::ITALIC))
        );
        assert!(
            lines[0]
                .iter()
                .any(|s| s.content == "code" && s.style.fg == Some(theme.accent_secondary))
        );
        assert!(
            lines[0]
                .iter()
                .any(|s| s.content == "old" && s.style.add_modifier.contains(Modifier::CROSSED_OUT))
        );
        assert!(joined_text(&lines).contains("let x = 1;"));

        let done_lines =
            render_markdown_lines("finish **PR**", 30, base, theme.bg_sidebar, &theme, true);
        assert!(done_lines.iter().flatten().all(|s| {
            s.content.trim().is_empty() || s.style.add_modifier.contains(Modifier::CROSSED_OUT)
        }));
    }

    #[test]
    fn wraps_long_markdown_lines_and_preserves_hanging_indent() {
        let theme = ThemeId::TokyoNight.palette();
        let src = "- Check verylongtokenwithoutspacesthatmustwrap cleanly";
        let base = Style::default().fg(theme.fg).bg(theme.bg_sidebar);
        let lines = render_markdown_lines(src, 18, base, theme.bg_sidebar, &theme, false);
        assert!(lines.len() >= 3);
        let second: String = lines[1].iter().map(|s| s.content.as_ref()).collect();
        assert!(
            second.starts_with("  "),
            "expected hanging indent in: {second:?}"
        );
    }
}
