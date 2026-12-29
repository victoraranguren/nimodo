use std::collections::HashMap;
use std::path::Path;

use ratatui::style::Color;
use syntect::easy::HighlightLines;
use syntect::highlighting::{Style as SyntectStyle, Theme as SyntectTheme, ThemeSet};
use syntect::parsing::{SyntaxDefinition, SyntaxReference, SyntaxSet};

use crate::core::theme::builtin_one_dark_pro_syntect_theme;
use crate::features::editor::buffer::Document;

const SOLIDITY_SYNTAX: &str = include_str!("syntaxes/solidity.sublime-syntax");
const JSX_SYNTAX: &str = include_str!("syntaxes/jsx.sublime-syntax");
const JSX_SYNTAX_NAME: &str = "JSX / TSX (React)";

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
        if let Ok(jsx) = SyntaxDefinition::load_from_str(JSX_SYNTAX, true, Some(JSX_SYNTAX_NAME)) {
            syntax_builder.add(jsx);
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
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            // Built-in `nimodo.jsx-highlight` Core Extension takes priority over syntect's legacy JS grammar
            // so JSX, TSX, TypeScript, and modern React/Next.js files always get full native highlighting.
            if matches!(
                ext.as_str(),
                "jsx" | "tsx" | "ts" | "mts" | "cts" | "js" | "mjs" | "cjs"
            ) && let Some(syntax) = self.syntax_set.find_syntax_by_name(JSX_SYNTAX_NAME)
            {
                return syntax;
            }
            if let Ok(Some(syntax)) = self.syntax_set.find_syntax_for_file(p) {
                return syntax;
            }
            // Friendly extension fallbacks for modern web3/fullstack files not bundled in syntect defaults.
            let fallback_ext = match ext.as_str() {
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

    #[test]
    fn loads_default_jsx_tsx_syntax_for_all_react_and_ts_extensions() {
        let hl = SyntaxHighlighter::new();
        for file in [
            "src/App.jsx",
            "src/Hero.tsx",
            "src/utils.ts",
            "src/config.mts",
            "src/legacy.cts",
            "src/index.js",
            "src/cli.mjs",
            "src/plugin.cjs",
        ] {
            let path = PathBuf::from(file);
            let syntax = hl.find_syntax(Some(&path));
            assert_eq!(
                syntax.name, JSX_SYNTAX_NAME,
                "expected JSX/TSX syntax for {file}"
            );
        }
    }

    #[test]
    fn highlights_jsx_tsx_components_props_expressions_and_antigravity_palette() {
        let hl = SyntaxHighlighter::new();
        let tsx_path = PathBuf::from("src/components/HeroCard.tsx");

        let code = r##""use client";
import React, { useState, type ReactNode } from "react";
interface HeroProps { title: string; count?: number; children: ReactNode; }
const MAX_COUNT = 100;
export default function HeroCard({ title, count = 0, children }: HeroProps) {
  const [active, setActive] = useState<boolean>(false);
  const label = `Mounted: ${title}`;
  return (
    <>
      <section className="rounded-xl p-6" data-testid="hero">
        {/* Header comment */}
        <Header.Title size="lg" highlighted>
          {title} — Don't break "quotes" &nbsp;
        </Header.Title>
        <div style={{ opacity: active ? 1 : 0.5 }}>
          {count < MAX_COUNT && (
            <Button onClick={() => setActive((prev) => !prev)}>
              <DataTable<User> rows={items} />
            </Button>
          )}
        </div>
      </section>
    </>
  );
}
"##;

        let default_fg = Color::Rgb(171, 178, 191);
        let lines = hl.highlight_preview(&tsx_path, code, "nimodo-one-dark-pro", 30, default_fg);

        let purple = Color::Rgb(198, 120, 221);
        let cyan = Color::Rgb(86, 182, 194);
        let blue = Color::Rgb(97, 175, 239);
        let gold = Color::Rgb(229, 192, 123);
        let green = Color::Rgb(152, 195, 121);
        let orange = Color::Rgb(209, 154, 102);
        let coral = Color::Rgb(224, 108, 117);
        let fg = Color::Rgb(171, 178, 191);
        let comment = Color::Rgb(127, 132, 142);

        let seg_fg = |line_idx: usize, needle: &str| -> Option<Color> {
            lines[line_idx]
                .iter()
                .find(|s| s.text == needle)
                .map(|s| s.fg)
        };

        // Line 0: `"use client";`
        assert!(
            lines[0]
                .iter()
                .any(|s| s.text.contains("use client") && s.fg == green),
            "line 0: {:?}",
            lines[0]
        );

        // Line 1: `import`, `type`, `from` purple; `"react"` green.
        assert_eq!(seg_fg(1, "import"), Some(purple));
        assert_eq!(seg_fg(1, "type"), Some(purple));
        assert_eq!(seg_fg(1, "from"), Some(purple));
        assert!(
            lines[1]
                .iter()
                .any(|s| s.text.contains("react") && s.fg == green)
        );

        // Line 2: `interface` purple; `HeroProps`, `string`, `number`, `ReactNode` gold.
        assert_eq!(seg_fg(2, "interface"), Some(purple));
        assert_eq!(seg_fg(2, "HeroProps"), Some(gold));
        assert_eq!(seg_fg(2, "string"), Some(gold));
        assert_eq!(seg_fg(2, "number"), Some(gold));
        assert_eq!(seg_fg(2, "ReactNode"), Some(gold));

        // Line 3: `const` purple, `MAX_COUNT` & `100` orange.
        assert_eq!(seg_fg(3, "const"), Some(purple));
        assert_eq!(seg_fg(3, "MAX_COUNT"), Some(orange));
        assert_eq!(seg_fg(3, "100"), Some(orange));

        // Line 4: `HeroCard` blue, `HeroProps` gold.
        assert_eq!(seg_fg(4, "export"), Some(purple));
        assert_eq!(seg_fg(4, "function"), Some(purple));
        assert_eq!(seg_fg(4, "HeroCard"), Some(blue));
        assert_eq!(seg_fg(4, "HeroProps"), Some(gold));

        // Line 5: `useState<boolean>(false)` — generic hook call NOT misparsed as JSX!
        assert_eq!(seg_fg(5, "useState"), Some(blue));
        assert_eq!(seg_fg(5, "boolean"), Some(gold));
        assert_eq!(seg_fg(5, "false"), Some(orange));

        // Line 6: template literal interpolation `` `Mounted: ${title}` ``.
        assert_eq!(seg_fg(6, "${"), Some(purple));
        assert_eq!(seg_fg(6, "title"), Some(coral));
        assert!(
            lines[6]
                .iter()
                .any(|s| s.text.contains("Mounted:") && s.fg == green)
        );

        // Line 9: `<section className="rounded-xl p-6" data-testid="hero">`
        assert_eq!(seg_fg(9, "section"), Some(coral));
        assert_eq!(seg_fg(9, "className"), Some(orange));
        assert_eq!(seg_fg(9, "data-testid"), Some(orange));
        assert_eq!(seg_fg(9, "="), Some(cyan));
        assert!(
            lines[9]
                .iter()
                .any(|s| s.text.contains("rounded-xl p-6") && s.fg == green)
        );

        // Line 10: `{/* Header comment */}`
        assert_eq!(seg_fg(10, "{"), Some(purple));
        assert!(
            lines[10]
                .iter()
                .any(|s| s.text.contains("Header comment") && s.fg == comment && s.italic),
            "line 10: {:?}",
            lines[10]
        );

        // Line 11: `<Header.Title size="lg" highlighted>` -> component gold, props orange.
        assert_eq!(seg_fg(11, "Header.Title"), Some(gold));
        assert_eq!(seg_fg(11, "size"), Some(orange));
        assert_eq!(seg_fg(11, "highlighted"), Some(orange));

        // Line 12: JSX text with apostrophe + quotes stays fg (never opens a runaway string), `&nbsp;` coral.
        assert_eq!(seg_fg(12, "{"), Some(purple));
        assert_eq!(seg_fg(12, "title"), Some(coral));
        assert!(
            lines[12]
                .iter()
                .any(|s| s.text.contains("Don't break") && s.fg == fg),
            "apostrophe broke JSX text: {:?}",
            lines[12]
        );
        assert!(
            lines[12]
                .iter()
                .any(|s| s.text.contains("nbsp") && s.fg == coral),
            "HTML entity not highlighted: {:?}",
            lines[12]
        );

        // Line 13: closing `</Header.Title>` still highlights cleanly as gold after apostrophe!
        assert_eq!(seg_fg(13, "Header.Title"), Some(gold));

        // Line 14: `<div style={{ opacity: active ? 1 : 0.5 }}>` — nested object braces stay balanced!
        assert_eq!(seg_fg(14, "div"), Some(coral));
        assert_eq!(seg_fg(14, "style"), Some(orange));
        assert_eq!(seg_fg(14, "opacity"), Some(coral));
        assert_eq!(seg_fg(14, "?"), Some(purple));
        assert_eq!(seg_fg(14, "1"), Some(orange));
        assert_eq!(seg_fg(14, "0.5"), Some(orange));

        // Line 15: `{count < MAX_COUNT && (` — `<` comparison is cyan, NOT a JSX tag!
        assert_eq!(seg_fg(15, "count"), Some(coral));
        assert_eq!(seg_fg(15, "<"), Some(cyan));
        assert_eq!(seg_fg(15, "MAX_COUNT"), Some(orange));
        assert_eq!(seg_fg(15, "&&"), Some(cyan));

        // Line 16: `<Button onClick={() => setActive((prev) => !prev)}>`
        assert_eq!(seg_fg(16, "Button"), Some(gold));
        assert_eq!(seg_fg(16, "onClick"), Some(orange));
        assert_eq!(seg_fg(16, "=>"), Some(purple));
        assert_eq!(seg_fg(16, "setActive"), Some(blue));
        assert_eq!(seg_fg(16, "prev"), Some(coral));

        // Line 17: `<DataTable<User> rows={items} />` — generic JSX component!
        assert_eq!(seg_fg(17, "DataTable"), Some(gold));
        assert_eq!(seg_fg(17, "User"), Some(gold));
        assert_eq!(seg_fg(17, "rows"), Some(orange));
        assert_eq!(seg_fg(17, "items"), Some(coral));
    }

    #[test]
    fn handles_generic_arrow_functions_and_function_type_arguments_without_breaking_jsx() {
        let hl = SyntaxHighlighter::new();
        let tsx_path = PathBuf::from("src/hooks/useData.tsx");
        let code = "const identity = <T,>(value: T): T => value;\nconst [cb, setCb] = useState<(id: string) => void>(() => {});\nconst [map, setMap] = useState<Record<string, User[]>>({});\nexport const Badge = () => <span className=\"ok\">Done</span>;\n";
        let lines = hl.highlight_preview(
            &tsx_path,
            code,
            "nimodo-one-dark-pro",
            10,
            Color::Rgb(171, 178, 191),
        );

        let purple = Color::Rgb(198, 120, 221);
        let blue = Color::Rgb(97, 175, 239);
        let gold = Color::Rgb(229, 192, 123);
        let coral = Color::Rgb(224, 108, 117);
        let orange = Color::Rgb(209, 154, 102);

        // `identity` arrow function generic `<T,>` must NOT enter JSX mode.
        assert_eq!(
            lines[0].iter().find(|s| s.text == "identity").map(|s| s.fg),
            Some(blue)
        );
        assert_eq!(
            lines[0].iter().find(|s| s.text == "=>").map(|s| s.fg),
            Some(purple)
        );

        // `useState<(id: string) => void>` — `=>` inside type arguments must NOT pop early!
        assert_eq!(
            lines[1].iter().find(|s| s.text == "useState").map(|s| s.fg),
            Some(blue)
        );
        assert_eq!(
            lines[1].iter().find(|s| s.text == "string").map(|s| s.fg),
            Some(gold)
        );
        assert_eq!(
            lines[1].iter().find(|s| s.text == "void").map(|s| s.fg),
            Some(gold)
        );

        // Nested generics `useState<Record<string, User[]>>({})` keep hook blue and types gold.
        assert_eq!(
            lines[2].iter().find(|s| s.text == "useState").map(|s| s.fg),
            Some(blue)
        );
        assert_eq!(
            lines[2].iter().find(|s| s.text == "Record").map(|s| s.fg),
            Some(gold)
        );
        assert_eq!(
            lines[2].iter().find(|s| s.text == "string").map(|s| s.fg),
            Some(gold)
        );
        assert_eq!(
            lines[2].iter().find(|s| s.text == "User").map(|s| s.fg),
            Some(gold)
        );

        // Subsequent JSX component still highlights cleanly!
        assert_eq!(
            lines[3].iter().find(|s| s.text == "Badge").map(|s| s.fg),
            Some(blue)
        );
        assert_eq!(
            lines[3].iter().find(|s| s.text == "span").map(|s| s.fg),
            Some(coral)
        );
        assert_eq!(
            lines[3]
                .iter()
                .find(|s| s.text == "className")
                .map(|s| s.fg),
            Some(orange)
        );
    }

    #[test]
    fn jsx_scopes_match_real_antigravity_one_dark_pro_darker_json_theme() {
        use crate::core::theme::Theme;

        // Subset of Victor's exact Antigravity `OneDark-Pro-darker.json` tokenColors.
        let token_colors: serde_json::Value = serde_json::json!([
            { "scope": "entity.name.tag", "settings": { "foreground": "#e06c75" } },
            { "scope": "support.class, entity.name.type.class", "settings": { "foreground": "#e5c07b" } },
            { "scope": "entity.other.attribute-name", "settings": { "foreground": "#d19a66" } },
            { "scope": "punctuation.section.embedded.begin,punctuation.section.embedded.end", "settings": { "foreground": "#c678dd" } },
            { "scope": "string", "settings": { "foreground": "#98c379" } },
            { "scope": "entity.name.function", "settings": { "foreground": "#61afef" } },
            { "scope": "support.type.primitive.tsx,support.type.builtin.tsx", "settings": { "foreground": "#e5c07b" } },
            { "scope": "keyword.operator.assignment", "settings": { "foreground": "#56b6c2" } }
        ]);
        let colors = serde_json::Map::new();
        let (ui_theme, syntect_opt) = Theme::from_vscode_json(
            "One Dark Pro Darker".to_string(),
            "test-one-dark-pro-darker".to_string(),
            &colors,
            token_colors.as_array().expect("tokenColors array"),
        );

        let mut hl = SyntaxHighlighter::new();
        hl.register_theme(
            ui_theme.syntect_theme.clone(),
            syntect_opt.expect("syntect theme built"),
        );

        let path = PathBuf::from("src/App.jsx");
        let code = "<Card title=\"Cubico\"><div onClick={handleClick}>Hi</div></Card>\n";
        let lines = hl.highlight_preview(
            &path,
            code,
            &ui_theme.syntect_theme,
            5,
            Color::Rgb(171, 178, 191),
        );

        let seg = |t: &str| lines[0].iter().find(|s| s.text == t).map(|s| s.fg);
        assert_eq!(seg("Card"), Some(Color::Rgb(229, 192, 123)));
        assert_eq!(seg("title"), Some(Color::Rgb(209, 154, 102)));
        assert_eq!(seg("div"), Some(Color::Rgb(224, 108, 117)));
        assert_eq!(seg("onClick"), Some(Color::Rgb(209, 154, 102)));
        assert_eq!(seg("{"), Some(Color::Rgb(198, 120, 221)));
    }

    #[test]
    fn fragments_and_self_closing_tags_never_bleed_into_subsequent_tsx_lines() {
        let hl = SyntaxHighlighter::new();
        let path = PathBuf::from("src/App.tsx");
        let code = r#"  if (status === 'loading') {
    return (
      <div className="app-shell items-center justify-center">
        <motion.div
          initial={{ opacity: 0, scale: 0.92 }}
          animate={{ opacity: 1, scale: 1 }}
          transition={{ duration: 0.28, ease: EASE_OUT }}
        >
          <SolaraLogo size={56} />
        </motion.div>
      </div>
    );
  }

  if (status === 'onboarding') {
    return (
      <>
        <Toast toast={toast} />
        <Onboarding />
      </>
    );
  }

  if (status === 'locked') {
    return (
      <>
        <Toast toast={toast} />
        <Unlock />
      </>
    );
  }

  const tabs: Array<{ id: TabId; label: string; icon: typeof Wallet }> = [
    { id: 'portfolio', label: 'Cartera', icon: Wallet },
  ];

  return (
    <div className="app-shell">
      <Toast toast={toast} />
      <main className="flex-1 flex flex-col">
        <AnimatePresence mode="popLayout" initial={false} custom={tabDirection}>
          <motion.div key={activeTab}>
            Literal text / with slashes & 'quotes' and "double quotes"
          </motion.div>
        </AnimatePresence>
      </main>
    </div>
  );
"#;

        let default_fg = Color::Rgb(171, 178, 191);
        let lines = hl.highlight_preview(&path, code, "nimodo-one-dark-pro", 60, default_fg);

        let purple = Color::Rgb(198, 120, 221);
        let gold = Color::Rgb(229, 192, 123);
        let orange = Color::Rgb(209, 154, 102);
        let coral = Color::Rgb(224, 108, 117);
        let green = Color::Rgb(152, 195, 121);
        let fg = Color::Rgb(171, 178, 191);

        let seg_fg = |line_idx: usize, needle: &str| -> Option<Color> {
            lines[line_idx]
                .iter()
                .find(|s| s.text == needle)
                .map(|s| s.fg)
        };

        // Line 3: `<motion.div` (multiline component tag) -> gold!
        assert_eq!(seg_fg(3, "motion.div"), Some(gold));
        // Line 4: `initial={{ opacity: 0, scale: 0.92 }}` -> prop orange, key coral, number orange!
        assert_eq!(seg_fg(4, "initial"), Some(orange));
        assert_eq!(seg_fg(4, "opacity"), Some(coral));
        assert_eq!(seg_fg(4, "0.92"), Some(orange));
        // Line 8: `<SolaraLogo size={56} />`
        assert_eq!(seg_fg(8, "SolaraLogo"), Some(gold));
        assert_eq!(seg_fg(8, "size"), Some(orange));
        assert_eq!(seg_fg(8, "56"), Some(orange));

        // Line 17-19: `<>`, `<Toast toast={toast} />`, `<Onboarding />`, `</>`
        assert_eq!(seg_fg(17, "Toast"), Some(gold));
        assert_eq!(seg_fg(17, "toast"), Some(orange));
        assert_eq!(seg_fg(18, "Onboarding"), Some(gold));

        // Line 23: AFTER `</>` of onboarding, `if (status === 'locked')` MUST stay purple/coral/green (NOT green regex bleed!).
        assert_eq!(seg_fg(23, "if"), Some(purple));
        assert_eq!(seg_fg(23, "status"), Some(coral));
        assert!(
            lines[23]
                .iter()
                .any(|s| s.text.contains("locked") && s.fg == green)
        );

        // Line 27: `<Unlock />` inside second fragment -> gold!
        assert_eq!(seg_fg(27, "Unlock"), Some(gold));

        // Line 32: `const tabs: Array<{ id: TabId; label: string; icon: typeof Wallet }> = [`
        assert_eq!(seg_fg(32, "const"), Some(purple));
        assert_eq!(seg_fg(32, "Array"), Some(gold));
        assert_eq!(seg_fg(32, "TabId"), Some(gold));
        assert_eq!(seg_fg(32, "string"), Some(gold));
        assert_eq!(seg_fg(32, "typeof"), Some(purple));
        assert_eq!(seg_fg(32, "Wallet"), Some(gold));

        // Line 37-42: `<div className="app-shell">`, `<main>`, `<AnimatePresence>`, literal text with slashes & quotes!
        assert_eq!(seg_fg(37, "div"), Some(coral));
        assert_eq!(seg_fg(37, "className"), Some(orange));
        assert_eq!(seg_fg(39, "main"), Some(coral));
        assert_eq!(seg_fg(40, "AnimatePresence"), Some(gold));
        assert_eq!(seg_fg(40, "mode"), Some(orange));
        assert_eq!(seg_fg(40, "false"), Some(orange));
        assert!(
            lines[42]
                .iter()
                .any(|s| s.text.contains("Literal text / with slashes") && s.fg == fg),
            "line 42: {:?}",
            lines[42]
        );
        // Line 43-45: closing tags still highlight properly after literal text with slashes/quotes!
        assert_eq!(seg_fg(43, "motion.div"), Some(gold));
        assert_eq!(seg_fg(44, "AnimatePresence"), Some(gold));
        assert_eq!(seg_fg(45, "main"), Some(coral));
    }
}
