use std::path::Path;

use ratatui::style::Color;

/// Icon rendering mode selectable via CLI (`--icons`) or Command Palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconMode {
    /// Rich Nerd Font devicons (requires Nerd Font or Symbols Nerd Font fallback).
    Nerd,
    /// Clean universal Unicode symbols that render in Konsole/any terminal with zero extra fonts.
    Unicode,
    /// Strict ASCII fallback.
    Ascii,
}

impl IconMode {
    pub fn next(self) -> Self {
        match self {
            Self::Nerd => Self::Unicode,
            Self::Unicode => Self::Ascii,
            Self::Ascii => Self::Nerd,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Nerd => "Nerd Fonts",
            Self::Unicode => "Unicode",
            Self::Ascii => "ASCII",
        }
    }
}

/// Semantic icon tint that stays legible across all dark themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconTint {
    Rust,
    TypeScript,
    JavaScript,
    React,
    Json,
    Toml,
    Markdown,
    Python,
    Go,
    Solidity,
    Web,
    Shell,
    Git,
    Media,
    Video,
    Folder,
    Default,
}

impl IconTint {
    pub fn color(self) -> Color {
        match self {
            Self::Rust => Color::Rgb(247, 118, 142),
            Self::TypeScript => Color::Rgb(122, 162, 247),
            Self::JavaScript => Color::Rgb(224, 175, 104),
            Self::React => Color::Rgb(125, 207, 255),
            Self::Json => Color::Rgb(224, 175, 104),
            Self::Toml => Color::Rgb(187, 154, 247),
            Self::Markdown => Color::Rgb(137, 221, 255),
            Self::Python => Color::Rgb(158, 206, 106),
            Self::Go => Color::Rgb(115, 218, 202),
            Self::Solidity => Color::Rgb(187, 154, 247),
            Self::Web => Color::Rgb(255, 158, 100),
            Self::Shell => Color::Rgb(158, 206, 106),
            Self::Git => Color::Rgb(247, 118, 142),
            Self::Media => Color::Rgb(187, 154, 247),
            Self::Video => Color::Rgb(247, 118, 142),
            Self::Folder => Color::Rgb(122, 162, 247),
            Self::Default => Color::Rgb(169, 177, 214),
        }
    }
}

fn pick(
    mode: IconMode,
    nerd: &'static str,
    unicode: &'static str,
    ascii: &'static str,
) -> &'static str {
    match mode {
        IconMode::Nerd => nerd,
        IconMode::Unicode => unicode,
        IconMode::Ascii => ascii,
    }
}

pub fn file_icon(path: &Path, mode: IconMode) -> (&'static str, IconTint) {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();

    if file_name == "cargo.toml" || file_name == "cargo.lock" {
        return (pick(mode, "\u{e7a8}", "⚙", "R"), IconTint::Rust);
    }
    if file_name == "package.json"
        || file_name == "package-lock.json"
        || file_name == "pnpm-lock.yaml"
    {
        return (pick(mode, "\u{e71e}", "⬢", "N"), IconTint::Json);
    }
    if file_name.starts_with(".git") {
        return (pick(mode, "\u{e702}", "⎇", "G"), IconTint::Git);
    }
    if file_name == "dockerfile" || file_name.starts_with("docker-compose") {
        return (pick(mode, "\u{f308}", "▣", "D"), IconTint::TypeScript);
    }
    if file_name == "readme.md" {
        return (pick(mode, "\u{f48a}", "§", "M"), IconTint::Markdown);
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        "rs" => (pick(mode, "\u{e7a8}", "◈", "r"), IconTint::Rust),
        "ts" | "mts" | "cts" => (pick(mode, "\u{e628}", "◆", "t"), IconTint::TypeScript),
        "tsx" | "jsx" => (pick(mode, "\u{e7ba}", "⚛", "x"), IconTint::React),
        "js" | "mjs" | "cjs" => (pick(mode, "\u{e74e}", "◆", "j"), IconTint::JavaScript),
        "sol" => (pick(mode, "\u{e656}", "◇", "s"), IconTint::Solidity),
        "json" | "jsonc" => (pick(mode, "\u{e60b}", "{}", "{"), IconTint::Json),
        "toml" | "yaml" | "yml" | "ini" | "env" | "lock" => {
            (pick(mode, "\u{e615}", "⚙", "c"), IconTint::Toml)
        }
        "md" | "mdx" => (pick(mode, "\u{e73e}", "§", "m"), IconTint::Markdown),
        "py" => (pick(mode, "\u{e73c}", "λ", "p"), IconTint::Python),
        "go" => (pick(mode, "\u{e627}", "◎", "g"), IconTint::Go),
        "html" | "htm" => (pick(mode, "\u{e736}", "◇", "<"), IconTint::Web),
        "css" | "scss" | "sass" => (pick(mode, "\u{e749}", "#", "#"), IconTint::TypeScript),
        "sh" | "bash" | "zsh" | "fish" => (pick(mode, "\u{f489}", "❯", "$"), IconTint::Shell),
        "sql" | "prisma" => (pick(mode, "\u{e706}", "▤", "d"), IconTint::Go),
        "lua" => (pick(mode, "\u{e620}", "☾", "l"), IconTint::TypeScript),
        "c" | "h" | "cpp" | "hpp" => (pick(mode, "\u{e61e}", "◈", "C"), IconTint::TypeScript),
        "svg" => (pick(mode, "\u{f0721}", "◈", "S"), IconTint::Web),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "avif" | "tiff" | "tif"
        | "tga" | "heic" | "heif" => (pick(mode, "\u{f1c5}", "▣", "I"), IconTint::Media),
        "mp4" | "webm" | "mkv" | "mov" | "avi" | "m4v" | "ogv" | "flv" | "wmv" | "mpeg" | "mpg" => {
            (pick(mode, "\u{f03d}", "▶", "V"), IconTint::Video)
        }
        _ => (pick(mode, "\u{f15b}", "▪", "·"), IconTint::Default),
    }
}

pub fn default_file_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f15b}", "▪", "·")
}

pub fn dir_icon(expanded: bool, mode: IconMode) -> &'static str {
    if expanded {
        pick(mode, "\u{f07c}", "▫", "v")
    } else {
        pick(mode, "\u{f07b}", "▪", ">")
    }
}

pub fn chevron_icon(expanded: bool, mode: IconMode) -> &'static str {
    if expanded {
        pick(mode, "\u{f078}", "▾", "v")
    } else {
        pick(mode, "\u{f054}", "▸", ">")
    }
}

pub fn branch_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{e725}", "⎇", "git:")
}

pub fn search_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f422}", "⌕", "/")
}

pub fn activity_explorer_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f07b}", "▤", "EX")
}

pub fn activity_tasks_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f046}", "☑", "TK")
}

pub fn activity_search_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f422}", "⌕", "SR")
}

pub fn activity_palette_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f120}", "⌘", "CM")
}

pub fn activity_terminal_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f489}", ">_", ">_")
}

pub fn activity_theme_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f1fc}", "◐", "TH")
}

pub fn activity_help_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f059}", "?", "??")
}

pub fn activity_extensions_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f487}", "⊞", "EX")
}

pub fn activity_problems_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f071}", "▲", "PR")
}

pub fn activity_quit_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f011}", "⏻", "QQ")
}

pub fn activity_blockchain_icon(mode: IconMode) -> &'static str {
    pick(mode, "\u{f0c1}", "◈", "W3")
}
