use std::collections::HashMap;
use std::path::Path;

use ratatui::style::Color;
use syntect::easy::HighlightLines;
use syntect::highlighting::{Style as SyntectStyle, Theme as SyntectTheme, ThemeSet};
use syntect::parsing::{SyntaxReference, SyntaxSet};

use crate::core::theme::builtin_one_dark_pro_syntect_theme;
use crate::features::editor::buffer::Document;

/// Styled text segment for a single line.
#[derive(Debug, Clone)]
pub struct StyledSegment {
    pub fg: Color,
    pub bold: bool,
    pub italic: bool,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    doc_id: usize,
    version: u64,
    theme_name: String,
}

/// Syntax highlighting engine powered by `syntect` with per-document line caching
/// and dynamic VS Code `tokenColors` theme registration.
pub struct SyntaxHighlighter {
    syntax_set: SyntaxSet,
    theme_set: ThemeSet,
    cache: HashMap<CacheKey, Vec<Vec<StyledSegment>>>,
}

impl Default for SyntaxHighlighter {
    fn default() -> Self {
        Self::new()
    }
}

impl SyntaxHighlighter {
    pub fn new() -> Self {
        let mut theme_set = ThemeSet::load_defaults();
        theme_set.themes.insert(
            "vcode-one-dark-pro".to_string(),
            builtin_one_dark_pro_syntect_theme(),
        );
        Self {
            syntax_set: SyntaxSet::load_defaults_newlines(),
            theme_set,
            cache: HashMap::new(),
        }
    }

    /// Registers a dynamically loaded VS Code JSON theme (`tokenColors`) for live syntax highlighting.
    pub fn register_theme(&mut self, key: String, theme: SyntectTheme) {
        self.theme_set.themes.insert(key, theme);
        self.cache.clear();
    }

    /// Ensures lines `0..=max_line` for `doc` are highlighted and returns the cached slice.
    pub fn highlighted_lines(
        &mut self,
        doc: &Document,
        theme_name: &str,
        max_line: usize,
        default_fg: Color,
    ) -> &[Vec<StyledSegment>] {
        let key = CacheKey {
            doc_id: doc.id,
            version: doc.version,
            theme_name: theme_name.to_string(),
        };

        // Drop stale entries for this document when version or theme changes.
        if !self.cache.contains_key(&key) {
            self.cache.retain(|k, _| k.doc_id != doc.id);
        }

        let target_len = (max_line + 1).min(doc.line_count());
        let needs_more = self
            .cache
            .get(&key)
            .is_none_or(|lines| lines.len() < target_len);

        if needs_more {
            // Chunk ahead by 400 lines so scrolling smoothly across 100/500/2000+ line files never stutters.
            let chunk_len = (target_len + 400).min(doc.line_count());
            let lines = self.compute_lines(doc, theme_name, chunk_len, default_fg);
            self.cache.insert(key.clone(), lines);
        }

        self.cache.get(&key).map_or(&[], Vec::as_slice)
    }

    /// Highlights a raw string preview (used by Quick Open & Global Search preview panes).
    pub fn highlight_preview(
        &self,
        path: &Path,
        content: &str,
        theme_name: &str,
        max_lines: usize,
        default_fg: Color,
    ) -> Vec<Vec<StyledSegment>> {
        let syntax = self.find_syntax(Some(path));
        let Some(theme) = self
            .theme_set
            .themes
            .get(theme_name)
            .or_else(|| self.theme_set.themes.values().next())
        else {
            return content
                .lines()
                .take(max_lines)
                .map(|l| {
                    vec![StyledSegment {
                        fg: default_fg,
                        bold: false,
                        italic: false,
                        text: l.to_string(),
                    }]
                })
                .collect();
        };

        let mut highlighter = HighlightLines::new(syntax, theme);
        let mut out = Vec::with_capacity(max_lines);

        for raw_line in content.lines().take(max_lines) {
            let line_nl = format!("{raw_line}\n");
            let segments = match highlighter.highlight_line(&line_nl, &self.syntax_set) {
                Ok(ranges) => ranges
                    .into_iter()
                    .map(|(style, s)| convert_segment(style, s.trim_end_matches('\n')))
                    .filter(|seg| !seg.text.is_empty())
                    .collect(),
                Err(_) => vec![StyledSegment {
                    fg: default_fg,
                    bold: false,
                    italic: false,
                    text: raw_line.to_string(),
                }],
            };
            out.push(segments);
        }
        out
    }

    fn compute_lines(
        &self,
        doc: &Document,
        theme_name: &str,
        count: usize,
        default_fg: Color,
    ) -> Vec<Vec<StyledSegment>> {
        let syntax = self.find_syntax(doc.path.as_deref());
        let Some(theme) = self
            .theme_set
            .themes
            .get(theme_name)
            .or_else(|| self.theme_set.themes.values().next())
        else {
            return (0..count)
                .map(|i| {
                    vec![StyledSegment {
                        fg: default_fg,
                        bold: false,
                        italic: false,
                        text: doc.line_string(i),
                    }]
                })
                .collect();
        };

        let mut highlighter = HighlightLines::new(syntax, theme);
        let mut out = Vec::with_capacity(count);

        for line_idx in 0..count {
            let mut line_str = doc.line_string(line_idx);
            line_str.push('\n');
            let segments = match highlighter.highlight_line(&line_str, &self.syntax_set) {
                Ok(ranges) => ranges
                    .into_iter()
                    .map(|(style, s)| convert_segment(style, s.trim_end_matches('\n')))
                    .filter(|seg| !seg.text.is_empty())
                    .collect(),
                Err(_) => vec![StyledSegment {
                    fg: default_fg,
                    bold: false,
                    italic: false,
                    text: doc.line_string(line_idx),
                }],
            };
            out.push(segments);
        }
        out
    }

    fn find_syntax(&self, path: Option<&Path>) -> &SyntaxReference {
        if let Some(p) = path {
            if let Ok(Some(syntax)) = self.syntax_set.find_syntax_for_file(p) {
                return syntax;
            }
            // Friendly extension fallbacks for modern web3/fullstack files not bundled in syntect defaults.
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            let fallback_ext = match ext.as_str() {
                "ts" | "tsx" | "mts" | "cts" | "jsx" => Some("js"),
                "sol" => Some("cpp"),
                "toml" | "env" => Some("ini"),
                "prisma" => Some("rs"),
                "mdx" => Some("md"),
                "zsh" => Some("sh"),
                _ => None,
            };
            if let Some(fb) = fallback_ext
                && let Some(syntax) = self.syntax_set.find_syntax_by_extension(fb)
            {
                return syntax;
            }
        }
        self.syntax_set.find_syntax_plain_text()
    }
}

fn convert_segment(style: SyntectStyle, text: &str) -> StyledSegment {
    use syntect::highlighting::FontStyle;
    StyledSegment {
        fg: Color::Rgb(style.foreground.r, style.foreground.g, style.foreground.b),
        bold: style.font_style.contains(FontStyle::BOLD),
        italic: style.font_style.contains(FontStyle::ITALIC),
        text: text.to_string(),
    }
}
