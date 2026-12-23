use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use ratatui::style::Color;
use serde_json::Value;

use crate::core::theme::parse_hex_color;
use crate::shared::icons::{IconMode, dir_icon, file_icon};

#[derive(Debug, Clone)]
struct RawIconDef {
    icon_path: Option<String>,
    font_char: Option<String>,
    font_color: Option<Color>,
}

/// Loaded VS Code / Open VSX File Icon Theme (`contributes.iconThemes`).
/// Supports both font-glyph themes (`fontCharacter` + `fontColor`) and SVG-based themes
/// (like Material Icon Theme, vscode-icons, Catppuccin Icons, Symbols) by resolving exact
/// file/folder mappings and extracting authentic SVG accent colors lazily.
#[derive(Debug, Clone)]
pub struct VsCodeIconTheme {
    pub name: String,
    base_dir: PathBuf,
    icon_defs: HashMap<String, RawIconDef>,
    file_names: HashMap<String, String>,
    file_extensions: HashMap<String, String>,
    folder_names: HashMap<String, String>,
    folder_names_expanded: HashMap<String, String>,
    default_file_id: Option<String>,
    default_folder_id: Option<String>,
    default_folder_expanded_id: Option<String>,
    svg_color_cache: RefCell<HashMap<String, Option<Color>>>,
}

impl VsCodeIconTheme {
    /// Parses a VS Code icon theme JSON/JSONC file (e.g. `dist/material-icons.json`).
    pub fn load(path: &Path, fallback_name: &str) -> Option<Self> {
        let raw = fs::read_to_string(path).ok()?;
        let cleaned = strip_jsonc_simple(&raw);
        let val: Value = serde_json::from_str(&cleaned).ok()?;
        let base_dir = path.parent()?.to_path_buf();

        let mut icon_defs = HashMap::new();
        if let Some(defs) = val.get("iconDefinitions").and_then(Value::as_object) {
            for (id, obj) in defs {
                let icon_path = obj
                    .get("iconPath")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let font_char = obj
                    .get("fontCharacter")
                    .and_then(Value::as_str)
                    .and_then(decode_css_font_char);
                let font_color = obj
                    .get("fontColor")
                    .and_then(Value::as_str)
                    .and_then(parse_hex_color);
                icon_defs.insert(
                    id.clone(),
                    RawIconDef {
                        icon_path,
                        font_char,
                        font_color,
                    },
                );
            }
        }

        if icon_defs.is_empty() {
            return None;
        }

        let file_names = parse_lowercase_map(val.get("fileNames"));
        let file_extensions = parse_lowercase_map(val.get("fileExtensions"));
        let folder_names = parse_lowercase_map(val.get("folderNames"));
        let folder_names_expanded = parse_lowercase_map(val.get("folderNamesExpanded"));

        let default_file_id = val
            .get("file")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let default_folder_id = val
            .get("folder")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let default_folder_expanded_id = val
            .get("folderExpanded")
            .and_then(Value::as_str)
            .map(ToString::to_string);

        Some(Self {
            name: fallback_name.to_string(),
            base_dir,
            icon_defs,
            file_names,
            file_extensions,
            folder_names,
            folder_names_expanded,
            default_file_id,
            default_folder_id,
            default_folder_expanded_id,
            svg_color_cache: RefCell::new(HashMap::new()),
        })
    }

    /// Resolves `(glyph, color)` for a file path using this VS Code icon theme.
    pub fn resolve_file(&self, path: &Path, mode: IconMode) -> Option<(String, Color)> {
        let fname = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase();

        // 1. Exact filename match (e.g. `cargo.toml`, `foundry.toml`, `next.config.mjs`).
        let mut icon_id = self.file_names.get(&fname).cloned();

        // 2. Compound extension match (e.g. `counter.t.sol` -> `t.sol`, `app.d.ts` -> `d.ts`).
        if icon_id.is_none()
            && let Some((_, rest)) = fname.split_once('.')
        {
            if let Some(found) = self.file_extensions.get(rest) {
                icon_id = Some(found.clone());
            } else if let Some((_, second)) = rest.split_once('.')
                && let Some(found) = self.file_extensions.get(second)
            {
                icon_id = Some(found.clone());
            }
        }

        // 3. Final extension match (e.g. `rs`, `sol`, `ts`).
        if icon_id.is_none()
            && let Some(ext) = path.extension().and_then(|e| e.to_str())
        {
            icon_id = self.file_extensions.get(&ext.to_lowercase()).cloned();
        }

        // 4. Theme default file icon.
        let id = icon_id.or_else(|| self.default_file_id.clone())?;
        let def = self.icon_defs.get(&id)?;

        let color = self
            .resolve_def_color(&id, def)
            .unwrap_or_else(|| file_icon(path, mode).1.color());

        if let Some(fc) = &def.font_char
            && mode == IconMode::Nerd
        {
            return Some((fc.clone(), color));
        }

        let glyph = semantic_file_glyph(&id, path, mode);
        Some((glyph.to_string(), color))
    }

    /// Resolves `(glyph, color)` for a folder name (closed or expanded).
    pub fn resolve_folder(
        &self,
        folder_name: &str,
        expanded: bool,
        mode: IconMode,
    ) -> Option<(String, Color)> {
        let lower = folder_name.to_lowercase();
        let icon_id = if expanded {
            self.folder_names_expanded
                .get(&lower)
                .or_else(|| self.folder_names.get(&lower))
                .or(self.default_folder_expanded_id.as_ref())
                .or(self.default_folder_id.as_ref())
        } else {
            self.folder_names
                .get(&lower)
                .or(self.default_folder_id.as_ref())
        }?;

        let def = self.icon_defs.get(icon_id)?;
        let color = self
            .resolve_def_color(icon_id, def)
            .unwrap_or(Color::Rgb(122, 162, 247));

        let glyph = if let Some(fc) = &def.font_char
            && mode == IconMode::Nerd
        {
            fc.clone()
        } else {
            dir_icon(expanded, mode).to_string()
        };
        Some((glyph, color))
    }

    fn resolve_def_color(&self, id: &str, def: &RawIconDef) -> Option<Color> {
        if let Some(c) = def.font_color {
            return Some(c);
        }
        let rel_svg = def.icon_path.as_deref()?;
        if let Some(cached) = self.svg_color_cache.borrow().get(id) {
            return *cached;
        }
        let svg_path = self.base_dir.join(rel_svg);
        let extracted = fs::read_to_string(&svg_path)
            .ok()
            .and_then(|txt| extract_svg_accent_color(&txt));
        self.svg_color_cache
            .borrow_mut()
            .insert(id.to_string(), extracted);
        extracted
    }
}

fn parse_lowercase_map(val: Option<&Value>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Some(obj) = val.and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                map.insert(k.to_lowercase(), s.to_string());
            }
        }
    }
    map
}

fn decode_css_font_char(raw: &str) -> Option<String> {
    if let Some(hex) = raw.strip_prefix('\\')
        && let Ok(code) = u32::from_str_radix(hex.trim(), 16)
        && let Some(ch) = char::from_u32(code)
    {
        return Some(ch.to_string());
    }
    if !raw.is_empty() {
        Some(raw.to_string())
    } else {
        None
    }
}

/// Extracts the primary non-black/non-white hex accent color from a VS Code theme `.svg` icon.
fn extract_svg_accent_color(svg: &str) -> Option<Color> {
    let bytes = svg.as_bytes();
    let mut fallback: Option<Color> = None;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            let start = i;
            let mut end = i + 1;
            while end < bytes.len() && bytes[end].is_ascii_hexdigit() && (end - start) <= 9 {
                end += 1;
            }
            let len = end - start - 1;
            if len == 6 || len == 3 {
                let hex = &svg[start..end];
                if let Some(c @ Color::Rgb(r, g, b)) = parse_hex_color(hex) {
                    let is_near_black = r < 24 && g < 24 && b < 24;
                    let is_near_white = r > 235 && g > 235 && b > 235;
                    if !is_near_black && !is_near_white {
                        return Some(c);
                    }
                    if fallback.is_none() && !is_near_black {
                        fallback = Some(c);
                    }
                }
            }
            i = end;
            continue;
        }
        i += 1;
    }
    fallback
}

fn semantic_file_glyph(icon_id: &str, path: &Path, mode: IconMode) -> &'static str {
    let lower = icon_id.to_lowercase();
    let pick = |nerd: &'static str, uni: &'static str, asc: &'static str| match mode {
        IconMode::Nerd => nerd,
        IconMode::Unicode => uni,
        IconMode::Ascii => asc,
    };
    if lower.contains("rust") || lower.contains("cargo") {
        return pick("\u{e7a8}", "◈", "r");
    }
    if lower.contains("solidity") {
        return pick("\u{e656}", "◇", "s");
    }
    if lower.contains("react") {
        return pick("\u{e7ba}", "⚛", "x");
    }
    if lower.contains("typescript") {
        return pick("\u{e628}", "◆", "t");
    }
    if lower.contains("javascript") || lower.contains("nodejs") {
        return pick("\u{e74e}", "◆", "j");
    }
    if lower.contains("docker") {
        return pick("\u{f308}", "▣", "D");
    }
    if lower.contains("git") {
        return pick("\u{e702}", "⎇", "G");
    }
    if lower.contains("go")
        && (lower == "go" || lower.starts_with("go-") || lower.starts_with("go_"))
    {
        return pick("\u{e627}", "◎", "g");
    }
    if lower.contains("python") {
        return pick("\u{e73c}", "λ", "p");
    }
    if lower.contains("markdown") || lower.contains("readme") {
        return pick("\u{e73e}", "§", "m");
    }
    if lower.contains("json") {
        return pick("\u{e60b}", "{}", "{");
    }
    if lower.contains("toml") || lower.contains("yaml") || lower.contains("settings") {
        return pick("\u{e615}", "⚙", "c");
    }
    if lower.contains("lock") {
        return pick("\u{f023}", "⚿", "L");
    }
    if lower.contains("test") {
        return pick("\u{f0c3}", "⚗", "T");
    }
    file_icon(path, mode).0
}

fn strip_jsonc_simple(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_str = false;
    let mut escape = false;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if in_str {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_vscode_icon_theme_and_extracts_svg_colors_for_files_and_folders() {
        let dir = std::env::temp_dir().join(format!("nimodo_icontheme_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("icons")).expect("mkdir");
        fs::write(
            dir.join("icons/solidity.svg"),
            r##"<svg><path fill="#0288d1"/></svg>"##,
        )
        .expect("write sol svg");
        fs::write(
            dir.join("icons/folder-src.svg"),
            r##"<svg><path fill="#4caf50"/></svg>"##,
        )
        .expect("write folder svg");
        let theme_json = dir.join("theme.json");
        fs::write(
            &theme_json,
            r#"{
              "iconDefinitions": {
                "solidity": { "iconPath": "./icons/solidity.svg" },
                "folder-src": { "iconPath": "./icons/folder-src.svg" }
              },
              "fileExtensions": { "sol": "solidity" },
              "folderNames": { "src": "folder-src" }
            }"#,
        )
        .expect("write json");

        let theme = VsCodeIconTheme::load(&theme_json, "Material Test").expect("load theme");
        let (sol_glyph, sol_color) = theme
            .resolve_file(Path::new("src/Counter.sol"), IconMode::Unicode)
            .expect("sol icon");
        assert_eq!(sol_glyph, "◇");
        assert_eq!(sol_color, Color::Rgb(2, 136, 209));

        let (_, folder_color) = theme
            .resolve_folder("src", false, IconMode::Unicode)
            .expect("src folder");
        assert_eq!(folder_color, Color::Rgb(76, 175, 80));

        let _ = fs::remove_dir_all(&dir);
    }
}
