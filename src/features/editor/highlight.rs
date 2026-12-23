use std::collections::HashMap;
use std::path::Path;

use ratatui::style::Color;
use syntect::easy::HighlightLines;
use syntect::highlighting::{Style as SyntectStyle, Theme as SyntectTheme, ThemeSet};
use syntect::parsing::{SyntaxDefinition, SyntaxReference, SyntaxSet};

use crate::core::theme::builtin_one_dark_pro_syntect_theme;
use crate::features::editor::buffer::Document;

const SOLIDITY_SYNTAX: &str = include_str!("syntaxes/solidity.sublime-syntax");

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
        let mut syntax_builder = SyntaxSet::load_defaults_newlines().into_builder();
        if let Ok(solidity) =
            SyntaxDefinition::load_from_str(SOLIDITY_SYNTAX, true, Some("Solidity"))
        {
            syntax_builder.add(solidity);
        }
        let syntax_set = syntax_builder.build();

        let mut theme_set = ThemeSet::load_defaults();
        theme_set.themes.insert(
            "nimodo-one-dark-pro".to_string(),
            builtin_one_dark_pro_syntect_theme(),
        );
        Self {
            syntax_set,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn loads_dedicated_solidity_syntax_and_highlights_keywords_and_types() {
        let hl = SyntaxHighlighter::new();
        let sol_path = PathBuf::from("src/Counter.sol");
        let syntax = hl.find_syntax(Some(&sol_path));
        assert_eq!(syntax.name, "Solidity");

        let code = "pragma solidity ^0.8.28;\ncontract Counter {\n    mapping(address => uint256) public balances;\n    uint256 public constant MAX_SUPPLY = 1_000 ether;\n    function setNumber(uint256 x) external { require(msg.sender != address(0)); }\n}\n";
        let lines = hl.highlight_preview(
            &sol_path,
            code,
            "nimodo-one-dark-pro",
            10,
            Color::Rgb(171, 178, 191),
        );
        assert_eq!(lines.len(), 6);

        // `pragma` purple (#C678DD), `solidity` cyan (#56B6C2), `0.8.28` orange (#D19A66).
        assert_eq!(
            lines[0].iter().find(|s| s.text == "pragma").map(|s| s.fg),
            Some(Color::Rgb(198, 120, 221))
        );
        assert_eq!(
            lines[0].iter().find(|s| s.text == "solidity").map(|s| s.fg),
            Some(Color::Rgb(86, 182, 194))
        );
        assert_eq!(
            lines[0].iter().find(|s| s.text == "0.8.28").map(|s| s.fg),
            Some(Color::Rgb(209, 154, 102))
        );

        // `contract` purple (#C678DD) and `Counter` gold (#E5C07B).
        let contract_seg = lines[1].iter().find(|s| s.text == "contract");
        let counter_seg = lines[1].iter().find(|s| s.text == "Counter");
        assert_eq!(contract_seg.map(|s| s.fg), Some(Color::Rgb(198, 120, 221)));
        assert_eq!(counter_seg.map(|s| s.fg), Some(Color::Rgb(229, 192, 123)));

        // `mapping` & `public` purple (#C678DD), `address` & `uint256` gold (#E5C07B).
        assert_eq!(
            lines[2].iter().find(|s| s.text == "mapping").map(|s| s.fg),
            Some(Color::Rgb(198, 120, 221))
        );
        assert_eq!(
            lines[2].iter().find(|s| s.text == "address").map(|s| s.fg),
            Some(Color::Rgb(229, 192, 123))
        );
        assert_eq!(
            lines[2].iter().find(|s| s.text == "uint256").map(|s| s.fg),
            Some(Color::Rgb(229, 192, 123))
        );
        assert_eq!(
            lines[2].iter().find(|s| s.text == "public").map(|s| s.fg),
            Some(Color::Rgb(198, 120, 221))
        );

        // `MAX_SUPPLY` and `ether` orange (#D19A66).
        assert_eq!(
            lines[3]
                .iter()
                .find(|s| s.text == "MAX_SUPPLY")
                .map(|s| s.fg),
            Some(Color::Rgb(209, 154, 102))
        );
        assert_eq!(
            lines[3].iter().find(|s| s.text == "ether").map(|s| s.fg),
            Some(Color::Rgb(209, 154, 102))
        );

        // `setNumber` and `require` blue (#61AFEF), `msg` coral (#E06C75).
        let fn_seg = lines[4].iter().find(|s| s.text == "setNumber");
        let req_seg = lines[4].iter().find(|s| s.text == "require");
        let msg_seg = lines[4].iter().find(|s| s.text == "msg");
        assert_eq!(fn_seg.map(|s| s.fg), Some(Color::Rgb(97, 175, 239)));
        assert_eq!(req_seg.map(|s| s.fg), Some(Color::Rgb(97, 175, 239)));
        assert_eq!(msg_seg.map(|s| s.fg), Some(Color::Rgb(224, 108, 117)));
    }
}
