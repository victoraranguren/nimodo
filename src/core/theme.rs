use std::str::FromStr;

use ratatui::style::Color;
use syntect::highlighting::{
    Color as SyntectColor, FontStyle, ScopeSelectors, StyleModifier, Theme as SyntectTheme,
    ThemeItem, ThemeSettings,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    OneDarkPro,
    TokyoNight,
    VsCodeDarkPlus,
    CatppuccinMocha,
    Dracula,
    GruvboxDark,
    OneDarkProDarker,
}

impl ThemeId {
    pub const ALL: [ThemeId; 7] = [
        ThemeId::OneDarkPro,
        ThemeId::TokyoNight,
        ThemeId::VsCodeDarkPlus,
        ThemeId::CatppuccinMocha,
        ThemeId::Dracula,
        ThemeId::GruvboxDark,
        ThemeId::OneDarkProDarker,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::OneDarkPro => "One Dark Pro",
            Self::TokyoNight => "Tokyo Night (Neovim)",
            Self::VsCodeDarkPlus => "VS Code Dark+",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::Dracula => "Dracula",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::OneDarkProDarker => "One Dark Pro Darker",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::OneDarkPro => Self::TokyoNight,
            Self::TokyoNight => Self::VsCodeDarkPlus,
            Self::VsCodeDarkPlus => Self::CatppuccinMocha,
            Self::CatppuccinMocha => Self::Dracula,
            Self::Dracula => Self::GruvboxDark,
            Self::GruvboxDark => Self::OneDarkProDarker,
            Self::OneDarkProDarker => Self::OneDarkPro,
        }
    }

    pub fn palette(self) -> Theme {
        match self {
            Self::OneDarkPro => Theme {
                display_name: self.name().to_string(),
                bg: Color::Rgb(40, 44, 52),
                bg_sidebar: Color::Rgb(33, 37, 43),
                bg_activity_bar: Color::Rgb(28, 31, 37),
                bg_tab_bar: Color::Rgb(33, 37, 43),
                bg_tab_active: Color::Rgb(40, 44, 52),
                bg_cursor_line: Color::Rgb(44, 49, 60),
                bg_selection: Color::Rgb(62, 68, 81),
                bg_search_match: Color::Rgb(82, 90, 108),
                bg_search_current: Color::Rgb(229, 192, 123),
                bg_modal: Color::Rgb(33, 37, 43),
                bg_modal_selected: Color::Rgb(50, 56, 68),
                bg_status_bar: Color::Rgb(33, 37, 43),
                bg_status_accent: Color::Rgb(97, 175, 239),
                bg_status_secondary: Color::Rgb(50, 56, 68),
                fg: Color::Rgb(171, 178, 191),
                fg_dim: Color::Rgb(92, 99, 112),
                fg_gutter: Color::Rgb(75, 82, 99),
                fg_gutter_active: Color::Rgb(171, 178, 191),
                fg_status_accent: Color::Rgb(24, 26, 31),
                border: Color::Rgb(52, 58, 70),
                border_focused: Color::Rgb(97, 175, 239),
                accent: Color::Rgb(97, 175, 239),
                accent_secondary: Color::Rgb(198, 120, 221),
                git_added: Color::Rgb(152, 195, 121),
                git_modified: Color::Rgb(229, 192, 123),
                git_deleted: Color::Rgb(224, 108, 117),
                match_highlight: Color::Rgb(209, 154, 102),
                bracket_match_bg: Color::Rgb(72, 79, 96),
                syntect_theme: "nimodo-one-dark-pro".to_string(),
            },
            Self::TokyoNight => Theme {
                display_name: self.name().to_string(),
                bg: Color::Rgb(26, 27, 38),
                bg_sidebar: Color::Rgb(22, 22, 30),
                bg_activity_bar: Color::Rgb(18, 19, 26),
                bg_tab_bar: Color::Rgb(22, 22, 30),
                bg_tab_active: Color::Rgb(26, 27, 38),
                bg_cursor_line: Color::Rgb(36, 40, 59),
                bg_selection: Color::Rgb(46, 60, 100),
                bg_search_match: Color::Rgb(92, 74, 42),
                bg_search_current: Color::Rgb(224, 175, 104),
                bg_modal: Color::Rgb(24, 25, 36),
                bg_modal_selected: Color::Rgb(41, 46, 66),
                bg_status_bar: Color::Rgb(22, 22, 30),
                bg_status_accent: Color::Rgb(122, 162, 247),
                bg_status_secondary: Color::Rgb(59, 66, 97),
                fg: Color::Rgb(192, 202, 245),
                fg_dim: Color::Rgb(86, 95, 137),
                fg_gutter: Color::Rgb(70, 77, 112),
                fg_gutter_active: Color::Rgb(122, 162, 247),
                fg_status_accent: Color::Rgb(21, 22, 30),
                border: Color::Rgb(41, 46, 66),
                border_focused: Color::Rgb(122, 162, 247),
                accent: Color::Rgb(122, 162, 247),
                accent_secondary: Color::Rgb(187, 154, 247),
                git_added: Color::Rgb(158, 206, 106),
                git_modified: Color::Rgb(224, 175, 104),
                git_deleted: Color::Rgb(247, 118, 142),
                match_highlight: Color::Rgb(255, 158, 100),
                bracket_match_bg: Color::Rgb(65, 72, 104),
                syntect_theme: "base16-ocean.dark".to_string(),
            },
            Self::VsCodeDarkPlus => Theme {
                display_name: self.name().to_string(),
                bg: Color::Rgb(30, 30, 30),
                bg_sidebar: Color::Rgb(37, 37, 38),
                bg_activity_bar: Color::Rgb(51, 51, 51),
                bg_tab_bar: Color::Rgb(37, 37, 38),
                bg_tab_active: Color::Rgb(30, 30, 30),
                bg_cursor_line: Color::Rgb(40, 40, 40),
                bg_selection: Color::Rgb(38, 79, 120),
                bg_search_match: Color::Rgb(81, 92, 106),
                bg_search_current: Color::Rgb(234, 156, 70),
                bg_modal: Color::Rgb(37, 37, 38),
                bg_modal_selected: Color::Rgb(4, 57, 94),
                bg_status_bar: Color::Rgb(0, 122, 204),
                bg_status_accent: Color::Rgb(22, 130, 93),
                bg_status_secondary: Color::Rgb(0, 95, 163),
                fg: Color::Rgb(212, 212, 212),
                fg_dim: Color::Rgb(133, 133, 133),
                fg_gutter: Color::Rgb(110, 118, 129),
                fg_gutter_active: Color::Rgb(198, 198, 198),
                fg_status_accent: Color::Rgb(255, 255, 255),
                border: Color::Rgb(60, 60, 60),
                border_focused: Color::Rgb(0, 122, 204),
                accent: Color::Rgb(79, 193, 255),
                accent_secondary: Color::Rgb(197, 134, 192),
                git_added: Color::Rgb(129, 184, 139),
                git_modified: Color::Rgb(226, 192, 141),
                git_deleted: Color::Rgb(199, 78, 57),
                match_highlight: Color::Rgb(255, 204, 102),
                bracket_match_bg: Color::Rgb(68, 68, 68),
                syntect_theme: "base16-eighties.dark".to_string(),
            },
            Self::CatppuccinMocha => Theme {
                display_name: self.name().to_string(),
                bg: Color::Rgb(30, 30, 46),
                bg_sidebar: Color::Rgb(24, 24, 37),
                bg_activity_bar: Color::Rgb(17, 17, 27),
                bg_tab_bar: Color::Rgb(24, 24, 37),
                bg_tab_active: Color::Rgb(30, 30, 46),
                bg_cursor_line: Color::Rgb(42, 43, 60),
                bg_selection: Color::Rgb(69, 71, 90),
                bg_search_match: Color::Rgb(88, 91, 112),
                bg_search_current: Color::Rgb(249, 226, 175),
                bg_modal: Color::Rgb(24, 24, 37),
                bg_modal_selected: Color::Rgb(49, 50, 68),
                bg_status_bar: Color::Rgb(24, 24, 37),
                bg_status_accent: Color::Rgb(203, 166, 247),
                bg_status_secondary: Color::Rgb(49, 50, 68),
                fg: Color::Rgb(205, 214, 244),
                fg_dim: Color::Rgb(108, 112, 134),
                fg_gutter: Color::Rgb(88, 91, 112),
                fg_gutter_active: Color::Rgb(203, 166, 247),
                fg_status_accent: Color::Rgb(17, 17, 27),
                border: Color::Rgb(49, 50, 68),
                border_focused: Color::Rgb(137, 180, 250),
                accent: Color::Rgb(137, 180, 250),
                accent_secondary: Color::Rgb(203, 166, 247),
                git_added: Color::Rgb(166, 227, 161),
                git_modified: Color::Rgb(249, 226, 175),
                git_deleted: Color::Rgb(243, 139, 168),
                match_highlight: Color::Rgb(250, 179, 135),
                bracket_match_bg: Color::Rgb(69, 71, 90),
                syntect_theme: "base16-mocha.dark".to_string(),
            },
            Self::Dracula => Theme {
                display_name: self.name().to_string(),
                bg: Color::Rgb(40, 42, 54),
                bg_sidebar: Color::Rgb(33, 34, 44),
                bg_activity_bar: Color::Rgb(25, 26, 33),
                bg_tab_bar: Color::Rgb(33, 34, 44),
                bg_tab_active: Color::Rgb(40, 42, 54),
                bg_cursor_line: Color::Rgb(52, 55, 70),
                bg_selection: Color::Rgb(68, 71, 90),
                bg_search_match: Color::Rgb(86, 89, 112),
                bg_search_current: Color::Rgb(241, 250, 140),
                bg_modal: Color::Rgb(33, 34, 44),
                bg_modal_selected: Color::Rgb(68, 71, 90),
                bg_status_bar: Color::Rgb(25, 26, 33),
                bg_status_accent: Color::Rgb(189, 147, 249),
                bg_status_secondary: Color::Rgb(68, 71, 90),
                fg: Color::Rgb(248, 248, 242),
                fg_dim: Color::Rgb(98, 114, 164),
                fg_gutter: Color::Rgb(98, 114, 164),
                fg_gutter_active: Color::Rgb(255, 121, 198),
                fg_status_accent: Color::Rgb(25, 26, 33),
                border: Color::Rgb(68, 71, 90),
                border_focused: Color::Rgb(189, 147, 249),
                accent: Color::Rgb(189, 147, 249),
                accent_secondary: Color::Rgb(255, 121, 198),
                git_added: Color::Rgb(80, 250, 123),
                git_modified: Color::Rgb(241, 250, 140),
                git_deleted: Color::Rgb(255, 85, 85),
                match_highlight: Color::Rgb(255, 184, 108),
                bracket_match_bg: Color::Rgb(82, 86, 112),
                syntect_theme: "base16-ocean.dark".to_string(),
            },
            Self::GruvboxDark => Theme {
                display_name: self.name().to_string(),
                bg: Color::Rgb(40, 40, 40),
                bg_sidebar: Color::Rgb(29, 32, 33),
                bg_activity_bar: Color::Rgb(24, 26, 27),
                bg_tab_bar: Color::Rgb(29, 32, 33),
                bg_tab_active: Color::Rgb(40, 40, 40),
                bg_cursor_line: Color::Rgb(60, 56, 54),
                bg_selection: Color::Rgb(80, 73, 69),
                bg_search_match: Color::Rgb(102, 92, 84),
                bg_search_current: Color::Rgb(250, 189, 47),
                bg_modal: Color::Rgb(29, 32, 33),
                bg_modal_selected: Color::Rgb(60, 56, 54),
                bg_status_bar: Color::Rgb(29, 32, 33),
                bg_status_accent: Color::Rgb(250, 189, 47),
                bg_status_secondary: Color::Rgb(80, 73, 69),
                fg: Color::Rgb(235, 219, 178),
                fg_dim: Color::Rgb(146, 131, 116),
                fg_gutter: Color::Rgb(124, 111, 100),
                fg_gutter_active: Color::Rgb(250, 189, 47),
                fg_status_accent: Color::Rgb(29, 32, 33),
                border: Color::Rgb(60, 56, 54),
                border_focused: Color::Rgb(250, 189, 47),
                accent: Color::Rgb(131, 165, 152),
                accent_secondary: Color::Rgb(250, 189, 47),
                git_added: Color::Rgb(184, 187, 38),
                git_modified: Color::Rgb(250, 189, 47),
                git_deleted: Color::Rgb(251, 73, 52),
                match_highlight: Color::Rgb(254, 128, 25),
                bracket_match_bg: Color::Rgb(90, 82, 76),
                syntect_theme: "base16-eighties.dark".to_string(),
            },
            Self::OneDarkProDarker => Theme {
                display_name: self.name().to_string(),
                bg: Color::Rgb(35, 39, 46),
                bg_sidebar: Color::Rgb(30, 34, 39),
                bg_activity_bar: Color::Rgb(35, 39, 46),
                bg_tab_bar: Color::Rgb(30, 34, 39),
                bg_tab_active: Color::Rgb(35, 39, 46),
                bg_cursor_line: Color::Rgb(44, 49, 60),
                bg_selection: Color::Rgb(62, 68, 81),
                bg_search_match: Color::Rgb(75, 82, 99),
                bg_search_current: Color::Rgb(209, 154, 102),
                bg_modal: Color::Rgb(30, 34, 39),
                bg_modal_selected: Color::Rgb(44, 49, 58),
                bg_status_bar: Color::Rgb(30, 34, 39),
                bg_status_accent: Color::Rgb(77, 120, 204),
                bg_status_secondary: Color::Rgb(44, 49, 58),
                fg: Color::Rgb(171, 178, 191),
                fg_dim: Color::Rgb(127, 132, 142),
                fg_gutter: Color::Rgb(73, 81, 98),
                fg_gutter_active: Color::Rgb(171, 178, 191),
                fg_status_accent: Color::Rgb(248, 250, 253),
                border: Color::Rgb(62, 68, 82),
                border_focused: Color::Rgb(97, 175, 239),
                accent: Color::Rgb(97, 175, 239),
                accent_secondary: Color::Rgb(198, 120, 221),
                git_added: Color::Rgb(152, 195, 121),
                git_modified: Color::Rgb(229, 192, 123),
                git_deleted: Color::Rgb(224, 108, 117),
                match_highlight: Color::Rgb(209, 154, 102),
                bracket_match_bg: Color::Rgb(81, 90, 107),
                syntect_theme: "nimodo-one-dark-pro".to_string(),
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub display_name: String,
    pub bg: Color,
    pub bg_sidebar: Color,
    pub bg_activity_bar: Color,
    pub bg_tab_bar: Color,
    pub bg_tab_active: Color,
    pub bg_cursor_line: Color,
    pub bg_selection: Color,
    pub bg_search_match: Color,
    pub bg_search_current: Color,
    pub bg_modal: Color,
    pub bg_modal_selected: Color,
    pub bg_status_bar: Color,
    pub bg_status_accent: Color,
    pub bg_status_secondary: Color,
    pub fg: Color,
    pub fg_dim: Color,
    pub fg_gutter: Color,
    pub fg_gutter_active: Color,
    pub fg_status_accent: Color,
    pub border: Color,
    pub border_focused: Color,
    pub accent: Color,
    pub accent_secondary: Color,
    pub git_added: Color,
    pub git_modified: Color,
    pub git_deleted: Color,
    pub match_highlight: Color,
    pub bracket_match_bg: Color,
    pub syntect_theme: String,
}

impl Theme {
    /// Builds a `Theme` + optional full `syntect::highlighting::Theme` from a VS Code JSON color theme
    /// (`colors` + `tokenColors`).
    pub fn from_vscode_json(
        name: String,
        syntect_key: String,
        colors: &serde_json::Map<String, serde_json::Value>,
        token_colors: &[serde_json::Value],
    ) -> (Self, Option<SyntectTheme>) {
        let mut base = ThemeId::VsCodeDarkPlus.palette();
        base.display_name = name.clone();

        let pick = |keys: &[&str]| -> Option<Color> {
            for k in keys {
                if let Some(hex) = colors.get(*k).and_then(|v| v.as_str())
                    && let Some(c) = parse_hex_color(hex)
                {
                    return Some(c);
                }
            }
            None
        };

        if let Some(c) = pick(&["editor.background"]) {
            base.bg = c;
            base.bg_tab_active = c;
        }
        if let Some(c) = pick(&["editor.foreground", "foreground"]) {
            base.fg = c;
        }
        if let Some(c) = pick(&["sideBar.background", "panel.background"]) {
            base.bg_sidebar = c;
            base.bg_modal = c;
            base.bg_tab_bar = c;
        }
        if let Some(c) = pick(&["activityBar.background", "titleBar.activeBackground"]) {
            base.bg_activity_bar = c;
        }
        if let Some(c) = pick(&["editor.lineHighlightBackground", "list.hoverBackground"]) {
            base.bg_cursor_line = c;
        }
        if let Some(c) = pick(&[
            "editor.selectionBackground",
            "list.activeSelectionBackground",
        ]) {
            base.bg_selection = c;
            base.bg_modal_selected = c;
        }
        if let Some(c) = pick(&["statusBar.background"]) {
            base.bg_status_bar = c;
        }
        if let Some(c) = pick(&[
            "button.background",
            "activityBarBadge.background",
            "focusBorder",
        ]) {
            base.accent = c;
            base.border_focused = c;
            base.bg_status_accent = c;
        }
        if let Some(c) = pick(&[
            "textLink.foreground",
            "terminal.ansiMagenta",
            "activityBar.foreground",
        ]) {
            base.accent_secondary = c;
        }
        if let Some(c) = pick(&["panel.border", "sideBar.border", "editorGroup.border"]) {
            base.border = c;
        }
        if let Some(c) = pick(&["editorLineNumber.foreground", "descriptionForeground"]) {
            base.fg_gutter = c;
            base.fg_dim = c;
        }
        if let Some(c) = pick(&["editorLineNumber.activeForeground"]) {
            base.fg_gutter_active = c;
        }
        if let Some(c) = pick(&[
            "gitDecoration.addedResourceForeground",
            "editorGutter.addedBackground",
        ]) {
            base.git_added = c;
        }
        if let Some(c) = pick(&[
            "gitDecoration.modifiedResourceForeground",
            "editorGutter.modifiedBackground",
        ]) {
            base.git_modified = c;
        }
        if let Some(c) = pick(&[
            "gitDecoration.deletedResourceForeground",
            "editorError.foreground",
        ]) {
            base.git_deleted = c;
        }

        let syntect_theme = build_syntect_theme(&name, &base, token_colors);
        if syntect_theme.is_some() {
            base.syntect_theme = syntect_key;
        }

        (base, syntect_theme)
    }
}

fn build_syntect_theme(
    name: &str,
    ui: &Theme,
    token_colors: &[serde_json::Value],
) -> Option<SyntectTheme> {
    if token_colors.is_empty() {
        return None;
    }

    let mut scopes = Vec::with_capacity(token_colors.len());
    let mut default_fg = color_to_syntect(ui.fg);
    let default_bg = color_to_syntect(ui.bg);

    for rule in token_colors {
        let Some(settings) = rule.get("settings").and_then(|s| s.as_object()) else {
            continue;
        };
        let fg = settings
            .get("foreground")
            .and_then(|v| v.as_str())
            .and_then(parse_hex_syntect);
        let bg = settings
            .get("background")
            .and_then(|v| v.as_str())
            .and_then(parse_hex_syntect);
        let font_style = settings
            .get("fontStyle")
            .and_then(|v| v.as_str())
            .map(parse_font_style);

        let scope_expr = match rule.get("scope") {
            None => {
                if let Some(f) = fg {
                    default_fg = Some(f);
                }
                continue;
            }
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Array(arr)) => arr
                .iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            _ => continue,
        };

        if scope_expr.trim().is_empty() {
            continue;
        }
        let style_mod = StyleModifier {
            foreground: fg,
            background: bg,
            font_style,
        };
        if let Ok(selector) = ScopeSelectors::from_str(&scope_expr) {
            scopes.push(ThemeItem {
                scope: selector,
                style: style_mod,
            });
        } else {
            // Some VS Code themes include CSS-like `>` child combinators in a single entry;
            // salvage all valid comma-separated sibling selectors instead of dropping the rule.
            for part in scope_expr.split(',') {
                let trimmed = part.trim();
                if !trimmed.is_empty()
                    && let Ok(selector) = ScopeSelectors::from_str(trimmed)
                {
                    scopes.push(ThemeItem {
                        scope: selector,
                        style: style_mod,
                    });
                }
            }
        }
    }

    if scopes.is_empty() {
        return None;
    }

    Some(SyntectTheme {
        name: Some(name.to_string()),
        author: None,
        settings: ThemeSettings {
            foreground: default_fg,
            background: default_bg,
            ..ThemeSettings::default()
        },
        scopes,
    })
}

fn color_to_syntect(c: Color) -> Option<SyntectColor> {
    match c {
        Color::Rgb(r, g, b) => Some(SyntectColor { r, g, b, a: 255 }),
        _ => None,
    }
}

fn parse_font_style(raw: &str) -> FontStyle {
    let mut style = FontStyle::empty();
    for tok in raw.split_whitespace() {
        match tok.to_lowercase().as_str() {
            "bold" => style |= FontStyle::BOLD,
            "italic" => style |= FontStyle::ITALIC,
            "underline" => style |= FontStyle::UNDERLINE,
            _ => {}
        }
    }
    style
}

fn parse_hex_syntect(raw: &str) -> Option<SyntectColor> {
    match parse_hex_color(raw)? {
        Color::Rgb(r, g, b) => Some(SyntectColor { r, g, b, a: 255 }),
        _ => None,
    }
}

/// Handcrafted authentic Antigravity / VS Code One Dark Pro (Darker) syntax theme for `syntect`,
/// aligned with `zhuangtongfa.material-theme` (`OneDark-Pro-darker.json`) tokenColors for JSX/TSX,
/// TypeScript, JavaScript, Rust, Solidity, and Markdown.
pub fn builtin_one_dark_pro_syntect_theme() -> SyntectTheme {
    let rules: &[(&str, &str, FontStyle)] = &[
        (
            "comment, punctuation.definition.comment",
            "#7F848E",
            FontStyle::ITALIC,
        ),
        (
            "storage.type.class.jsdoc, keyword.other.documentation",
            "#C678DD",
            FontStyle::ITALIC,
        ),
        (
            "entity.name.type.instance.jsdoc",
            "#E5C07B",
            FontStyle::ITALIC,
        ),
        (
            "meta.embedded, meta.template.expression, meta.jsx.children, meta.tag, punctuation.definition.tag, punctuation.definition.block, meta.brace, punctuation.separator.delimiter, punctuation.separator.key-value, keyword.operator.type.annotation, punctuation.accessor.tsx, punctuation.accessor.optional.tsx",
            "#ABB2BF",
            FontStyle::empty(),
        ),
        (
            "keyword, storage, storage.type, storage.modifier, keyword.control, keyword.operator.new, keyword.operator.expression, keyword.operator.ternary, keyword.operator.optional, keyword.operator.type, punctuation.section.embedded.begin, punctuation.section.embedded.end, punctuation.definition.template-expression.begin, punctuation.definition.template-expression.end",
            "#C678DD",
            FontStyle::empty(),
        ),
        (
            "keyword.operator, keyword.operator.assignment, keyword.operator.comparison, keyword.operator.relational, keyword.operator.logical, keyword.operator.arithmetic, keyword.operator.increment, keyword.operator.decrement, keyword.operator.spread, keyword.operator.assignment.compound.ts, punctuation.accessor",
            "#56B6C2",
            FontStyle::empty(),
        ),
        (
            "entity.name.function, meta.function-call, support.function, variable.function, punctuation.decorator",
            "#61AFEF",
            FontStyle::empty(),
        ),
        (
            "entity.name.type, entity.name.struct, entity.name.enum, entity.name.class, entity.name.trait, entity.other.inherited-class, support.type, support.class, support.class.component, variable.other.object, entity.name.namespace, variable.language.this.tsx, variable.language.super.tsx",
            "#E5C07B",
            FontStyle::empty(),
        ),
        (
            "string, punctuation.definition.string, string.quoted, string.template",
            "#98C379",
            FontStyle::empty(),
        ),
        (
            "constant.numeric, constant.language, constant.character, entity.other.attribute-name, variable.other.constant",
            "#D19A66",
            FontStyle::empty(),
        ),
        (
            "variable.parameter, variable.other.member, variable.other.readwrite, variable.other.property, variable.other.constant.property, meta.object-literal.key, entity.name.tag, variable.language, support.type.object.console, support.variable.dom, constant.character.entity",
            "#E06C75",
            FontStyle::empty(),
        ),
        (
            "constant.character.escape, support.constant, string.regexp",
            "#56B6C2",
            FontStyle::empty(),
        ),
        (
            "markup.heading, entity.name.section",
            "#E06C75",
            FontStyle::BOLD,
        ),
        ("markup.bold", "#D19A66", FontStyle::BOLD),
        ("markup.italic", "#C678DD", FontStyle::ITALIC),
        (
            "markup.inline.raw, markup.fenced_code",
            "#98C379",
            FontStyle::empty(),
        ),
    ];

    let scopes = rules
        .iter()
        .filter_map(|&(scope_str, hex, style)| {
            let selector = ScopeSelectors::from_str(scope_str).ok()?;
            let fg = parse_hex_syntect(hex)?;
            Some(ThemeItem {
                scope: selector,
                style: StyleModifier {
                    foreground: Some(fg),
                    background: None,
                    font_style: if style.is_empty() { None } else { Some(style) },
                },
            })
        })
        .collect();

    SyntectTheme {
        name: Some("One Dark Pro".to_string()),
        author: Some("nimodo".to_string()),
        settings: ThemeSettings {
            foreground: Some(SyntectColor {
                r: 171,
                g: 178,
                b: 191,
                a: 255,
            }),
            background: Some(SyntectColor {
                r: 40,
                g: 44,
                b: 52,
                a: 255,
            }),
            ..ThemeSettings::default()
        },
        scopes,
    }
}

pub fn parse_hex_color(raw: &str) -> Option<Color> {
    let hex = raw.trim().strip_prefix('#')?;
    if hex.len() == 6 || hex.len() == 8 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        return Some(Color::Rgb(r, g, b));
    }
    if hex.len() == 3 {
        let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
        return Some(Color::Rgb(r, g, b));
    }
    None
}
