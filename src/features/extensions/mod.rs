pub mod view;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use serde_json::Value;
use syntect::highlighting::Theme as SyntectTheme;

use crate::core::config::UserConfig;
use crate::core::theme::Theme;

#[derive(Debug, Clone)]
pub struct MarketplaceExtension {
    pub id: String, // e.g. "biomejs.biome"
    pub namespace: String,
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub version: String,
    pub download_url: Option<String>,
    pub bun_package: Option<String>,
    pub linter_tag: Option<String>,
    pub category: String,
}

#[derive(Debug, Clone)]
pub struct InstalledThemeEntry {
    pub label: String,
    pub path: PathBuf,
    pub extension_id: String,
}

#[derive(Debug, Clone)]
pub struct InstalledIconThemeEntry {
    pub label: String,
    pub path: PathBuf,
    pub extension_id: String,
}

enum ExtensionEvent {
    SearchResults {
        req_id: u64,
        items: Vec<MarketplaceExtension>,
        error: Option<String>,
    },
    InstallFinished {
        ext_id: String,
        ok: bool,
        message: String,
        linter_tag: Option<String>,
        discovered_themes: Vec<InstalledThemeEntry>,
        discovered_icon_themes: Vec<InstalledIconThemeEntry>,
    },
}

/// Open VSX Marketplace (`open-vsx.org`) + Bun-powered Linter Installer + `.vsix` Color & Icon Theme Loader.
pub struct ExtensionsState {
    pub open: bool,
    pub query: String,
    pub selected: usize,
    pub scroll: usize,
    pub loading: bool,
    pub status_line: String,
    pub results: Vec<MarketplaceExtension>,
    pub installed_ids: Vec<String>,
    pub installed_themes: Vec<InstalledThemeEntry>,
    pub installed_icon_themes: Vec<InstalledIconThemeEntry>,
    req_counter: u64,
    tx: mpsc::Sender<ExtensionEvent>,
    rx: mpsc::Receiver<ExtensionEvent>,
    dirty: Arc<AtomicBool>,
}

impl Default for ExtensionsState {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionsState {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let mut state = Self {
            open: false,
            query: String::new(),
            selected: 0,
            scroll: 0,
            loading: false,
            status_line: "Curated Linters (Bun/Rust/Go/Solidity) & Open VSX Themes — Type to search open-vsx.org".to_string(),
            results: curated_extensions(),
            installed_ids: Vec::new(),
            installed_themes: Vec::new(),
            installed_icon_themes: Vec::new(),
            req_counter: 0,
            tx,
            rx,
            dirty: Arc::new(AtomicBool::new(false)),
        };
        state.rescan_installed();
        state
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn open_modal(&mut self) {
        self.open = true;
        self.rescan_installed();
        if self.query.trim().is_empty() {
            self.results = curated_extensions();
            self.selected = 0;
            self.scroll = 0;
        }
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn is_installed(&self, ext_id: &str) -> bool {
        self.installed_ids
            .iter()
            .any(|id| id.eq_ignore_ascii_case(ext_id))
    }

    pub fn move_up(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if self.selected + 1 < self.results.len() {
            self.selected += 1;
        }
    }

    pub fn selected_extension(&self) -> Option<&MarketplaceExtension> {
        self.results.get(self.selected)
    }

    pub fn rescan_installed(&mut self) {
        self.installed_ids.clear();
        self.installed_ids.push("nimodo.jsx-highlight".to_string());
        self.installed_ids.push("nimodo.media-viewer".to_string());
        self.installed_ids.push("nimodo.expo-tools".to_string());
        self.installed_themes.clear();
        self.installed_icon_themes.clear();

        // 1. Scan extensions installed directly inside nimodo (~/.config/nimodo/extensions)
        //    plus legacy ~/.config/vcode/extensions so existing installs keep working.
        for ext_dir in [
            UserConfig::extensions_dir(),
            UserConfig::legacy_config_dir().join("extensions"),
        ] {
            if let Ok(entries) = fs::read_dir(&ext_dir) {
                for entry in entries.flatten() {
                    if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                        continue;
                    }
                    let ext_id = entry.file_name().to_string_lossy().into_owned();
                    self.installed_ids.push(ext_id.clone());
                    self.installed_themes
                        .extend(scan_themes_in_extension(&entry.path(), &ext_id));
                    self.installed_icon_themes
                        .extend(scan_icon_themes_in_extension(&entry.path(), &ext_id));
                }
            }
        }
        self.installed_ids.sort();
        self.installed_ids.dedup();

        // 2. Auto-discover Antigravity & VS Code color & icon themes already installed on this machine
        //    (~/.antigravity/extensions, ~/.vscode/extensions, and ~/.vscode-oss/extensions).
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            for (source_label, ide_ext_root) in [
                ("Antigravity", home.join(".antigravity").join("extensions")),
                ("VS Code", home.join(".vscode").join("extensions")),
                ("VS Code", home.join(".vscode-oss").join("extensions")),
            ] {
                if let Ok(entries) = fs::read_dir(&ide_ext_root) {
                    let mut dirs: Vec<_> = entries
                        .flatten()
                        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                        .collect();
                    // Sort descending so newer extension versions appear first.
                    dirs.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
                    for entry in dirs {
                        let folder = entry.file_name().to_string_lossy().into_owned();
                        let tag = format!("{source_label} · {folder}");
                        self.installed_themes
                            .extend(scan_themes_in_vscode_dir(&entry.path(), &tag));
                        self.installed_icon_themes
                            .extend(scan_icon_themes_in_vscode_dir(&entry.path(), &tag));
                    }
                }
            }
        }

        let mut seen = std::collections::HashSet::new();
        self.installed_themes
            .retain(|t| seen.insert(t.path.clone()));
        let mut seen_icons = std::collections::HashSet::new();
        self.installed_icon_themes
            .retain(|t| seen_icons.insert(t.label.to_lowercase()));
    }

    pub fn trigger_search(&mut self) {
        let q = self.query.trim().to_string();
        if q.is_empty() {
            self.results = curated_extensions();
            self.selected = 0;
            self.scroll = 0;
            self.loading = false;
            self.status_line =
                "Curated Linters & Open VSX Themes — Press Enter to search open-vsx.org"
                    .to_string();
            return;
        }

        self.req_counter = self.req_counter.wrapping_add(1);
        let req_id = self.req_counter;
        self.loading = true;
        self.status_line = format!("Searching open-vsx.org for '{q}'...");

        let tx = self.tx.clone();
        let dirty = Arc::clone(&self.dirty);

        thread::spawn(move || {
            let res = search_open_vsx(&q);
            match res {
                Ok(items) => {
                    let _ = tx.send(ExtensionEvent::SearchResults {
                        req_id,
                        items,
                        error: None,
                    });
                }
                Err(err) => {
                    let _ = tx.send(ExtensionEvent::SearchResults {
                        req_id,
                        items: Vec::new(),
                        error: Some(err),
                    });
                }
            }
            dirty.store(true, Ordering::Release);
        });
    }

    pub fn install_selected(&mut self) {
        let Some(ext) = self.selected_extension().cloned() else {
            return;
        };
        if ext.id == "nimodo.jsx-highlight" {
            self.status_line =
                "nimodo JSX / TSX Highlight is built into the core editor and always active ✓"
                    .to_string();
            return;
        }
        if ext.id == "nimodo.media-viewer" {
            self.status_line =
                "nimodo Media Viewer is built into the core editor and always active ✓".to_string();
            return;
        }
        if ext.id == "nimodo.expo-tools" {
            self.status_line =
                "nimodo Expo Tools is built into the core editor and always active ✓".to_string();
            return;
        }
        self.loading = true;
        self.status_line = format!("Installing {} ({})...", ext.display_name, ext.id);

        let tx = self.tx.clone();
        let dirty = Arc::clone(&self.dirty);

        thread::spawn(move || {
            let outcome = install_extension_blocking(&ext);
            match outcome {
                Ok((msg, themes, icon_themes)) => {
                    let _ = tx.send(ExtensionEvent::InstallFinished {
                        ext_id: ext.id,
                        ok: true,
                        message: msg,
                        linter_tag: ext.linter_tag,
                        discovered_themes: themes,
                        discovered_icon_themes: icon_themes,
                    });
                }
                Err(err) => {
                    let _ = tx.send(ExtensionEvent::InstallFinished {
                        ext_id: ext.id,
                        ok: false,
                        message: err,
                        linter_tag: None,
                        discovered_themes: Vec::new(),
                        discovered_icon_themes: Vec::new(),
                    });
                }
            }
            dirty.store(true, Ordering::Release);
        });
    }

    pub fn uninstall_selected(&mut self) -> Option<String> {
        let ext = self.selected_extension()?.clone();
        if ext.id == "nimodo.jsx-highlight" {
            self.status_line =
                "nimodo JSX / TSX Highlight is a built-in core extension and cannot be uninstalled"
                    .to_string();
            return None;
        }
        if ext.id == "nimodo.media-viewer" {
            self.status_line =
                "nimodo Media Viewer is a built-in core extension and cannot be uninstalled"
                    .to_string();
            return None;
        }
        if ext.id == "nimodo.expo-tools" {
            self.status_line =
                "nimodo Expo Tools is a built-in core extension and cannot be uninstalled"
                    .to_string();
            return None;
        }
        let target = UserConfig::extensions_dir().join(&ext.id);
        if target.exists() {
            let _ = fs::remove_dir_all(&target);
            self.rescan_installed();
            self.status_line = format!("Uninstalled {}", ext.display_name);
            return Some(ext.id);
        }
        None
    }

    /// Polls background Open VSX search/install tasks.
    /// Returns `Some((toast_msg, is_ok, optional_linter_tag, first_color_theme, first_icon_theme))`.
    #[allow(clippy::type_complexity)]
    pub fn poll(
        &mut self,
    ) -> Option<(
        String,
        bool,
        Option<String>,
        Option<InstalledThemeEntry>,
        Option<InstalledIconThemeEntry>,
    )> {
        let mut toast_out = None;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                ExtensionEvent::SearchResults {
                    req_id,
                    items,
                    error,
                } => {
                    if req_id != self.req_counter {
                        continue;
                    }
                    self.loading = false;
                    if let Some(err) = error {
                        self.status_line = format!("Open VSX error: {err}");
                    } else {
                        self.status_line = format!(
                            "Open VSX: {} extension(s) found — Enter: install  Del: uninstall",
                            items.len()
                        );
                        self.results = items;
                        self.selected = 0;
                        self.scroll = 0;
                    }
                }
                ExtensionEvent::InstallFinished {
                    ext_id,
                    ok,
                    message,
                    linter_tag,
                    discovered_themes,
                    discovered_icon_themes,
                } => {
                    self.loading = false;
                    self.status_line = message.clone();
                    if ok {
                        self.rescan_installed();
                        let first_theme = discovered_themes.into_iter().next();
                        let first_icon_theme = discovered_icon_themes.into_iter().next();
                        toast_out = Some((
                            format!("{ext_id}: {message}"),
                            true,
                            linter_tag,
                            first_theme,
                            first_icon_theme,
                        ));
                    } else {
                        toast_out = Some((format!("{ext_id}: {message}"), false, None, None, None));
                    }
                }
            }
        }
        toast_out
    }
}

/// Loads a VS Code JSON/JSONC color theme file with `"include"` inheritance,
/// producing both the UI `Theme` and a full `syntect::highlighting::Theme` from `tokenColors`.
pub fn load_vscode_theme_file(
    path: &Path,
    fallback_name: &str,
) -> Option<(Theme, Option<SyntectTheme>)> {
    let mut merged_colors = serde_json::Map::new();
    let mut merged_tokens: Vec<Value> = Vec::new();
    let mut resolved_name = fallback_name.to_string();

    load_theme_recursive(
        path,
        0,
        &mut merged_colors,
        &mut merged_tokens,
        &mut resolved_name,
    )?;

    let key = format!("vscode::{}", path.display());
    Some(Theme::from_vscode_json(
        resolved_name,
        key,
        &merged_colors,
        &merged_tokens,
    ))
}

fn load_theme_recursive(
    path: &Path,
    depth: usize,
    colors: &mut serde_json::Map<String, Value>,
    tokens: &mut Vec<Value>,
    name_out: &mut String,
) -> Option<()> {
    if depth > 4 {
        return Some(());
    }
    let raw = fs::read_to_string(path).ok()?;
    let cleaned = strip_jsonc(&raw);
    let val: Value = serde_json::from_str(&cleaned).ok()?;

    // Resolve parent theme first so child rules cleanly override parent rules.
    if let Some(inc) = val.get("include").and_then(Value::as_str)
        && let Some(parent_dir) = path.parent()
    {
        let parent_path = parent_dir.join(inc);
        let _ = load_theme_recursive(&parent_path, depth + 1, colors, tokens, name_out);
    }

    if depth == 0
        && let Some(n) = val.get("name").and_then(Value::as_str)
        && !n.trim().is_empty()
    {
        *name_out = n.to_string();
    }

    if let Some(obj) = val.get("colors").and_then(Value::as_object) {
        for (k, v) in obj {
            colors.insert(k.clone(), v.clone());
        }
    }

    if let Some(arr) = val.get("tokenColors").and_then(Value::as_array) {
        tokens.extend(arr.iter().cloned());
    }
    Some(())
}

fn scan_themes_in_vscode_dir(ext_dir: &Path, tag: &str) -> Vec<InstalledThemeEntry> {
    let pkg_path = ext_dir.join("package.json");
    scan_themes_from_package_json(&pkg_path, ext_dir, tag)
}

fn scan_themes_in_extension(ext_dir: &Path, ext_id: &str) -> Vec<InstalledThemeEntry> {
    let base = ext_dir.join("extension");
    let pkg_path = base.join("package.json");
    scan_themes_from_package_json(&pkg_path, &base, ext_id)
}

fn scan_icon_themes_in_vscode_dir(ext_dir: &Path, tag: &str) -> Vec<InstalledIconThemeEntry> {
    let pkg_path = ext_dir.join("package.json");
    scan_icon_themes_from_package_json(&pkg_path, ext_dir, tag)
}

fn scan_icon_themes_in_extension(ext_dir: &Path, ext_id: &str) -> Vec<InstalledIconThemeEntry> {
    let base = ext_dir.join("extension");
    let pkg_path = base.join("package.json");
    scan_icon_themes_from_package_json(&pkg_path, &base, ext_id)
}

fn scan_icon_themes_from_package_json(
    pkg_path: &Path,
    base_dir: &Path,
    ext_id: &str,
) -> Vec<InstalledIconThemeEntry> {
    let Ok(raw) = fs::read_to_string(pkg_path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(themes) = val
        .get("contributes")
        .and_then(|c| c.get("iconThemes"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for t in themes {
        let Some(rel_path) = t.get("path").and_then(Value::as_str) else {
            continue;
        };
        let label = t
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(ext_id)
            .to_string();
        let abs = base_dir.join(rel_path.trim_start_matches("./"));
        if abs.exists() {
            out.push(InstalledIconThemeEntry {
                label,
                path: abs,
                extension_id: ext_id.to_string(),
            });
        }
    }
    out
}

fn scan_themes_from_package_json(
    pkg_path: &Path,
    base_dir: &Path,
    ext_id: &str,
) -> Vec<InstalledThemeEntry> {
    let Ok(raw) = fs::read_to_string(pkg_path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(themes) = val
        .get("contributes")
        .and_then(|c| c.get("themes"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for t in themes {
        let Some(rel_path) = t.get("path").and_then(Value::as_str) else {
            continue;
        };
        let label = t
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(ext_id)
            .to_string();
        let abs = base_dir.join(rel_path.trim_start_matches("./"));
        if abs.exists() {
            out.push(InstalledThemeEntry {
                label,
                path: abs,
                extension_id: ext_id.to_string(),
            });
        }
    }
    out
}

fn search_open_vsx(query: &str) -> Result<Vec<MarketplaceExtension>, String> {
    let encoded = url_encode(query);
    let url = format!("https://open-vsx.org/api/-/search?query={encoded}&size=24");
    let output = Command::new("curl")
        .args(["-sSL", "--max-time", "12", &url])
        .output()
        .map_err(|e| format!("failed to run curl: {e}"))?;

    if !output.status.success() {
        return Err("network error contacting open-vsx.org".to_string());
    }

    let val: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("invalid Open VSX JSON: {e}"))?;
    let Some(arr) = val.get("extensions").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    for item in arr {
        let namespace = item
            .get("namespace")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if namespace.is_empty() || name.is_empty() {
            continue;
        }
        let id = format!("{namespace}.{name}");
        let display_name = item
            .get("displayName")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(&name)
            .to_string();
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let version = item
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("latest")
            .to_string();
        let download_url = item
            .get("files")
            .and_then(|f| f.get("download"))
            .and_then(Value::as_str)
            .map(ToString::to_string);

        let (bun_pkg, linter_tag, category) = infer_linter_hook(&id, &display_name);
        out.push(MarketplaceExtension {
            id,
            namespace,
            name,
            display_name,
            description,
            version,
            download_url,
            bun_package: bun_pkg,
            linter_tag,
            category,
        });
    }
    Ok(out)
}

#[allow(clippy::type_complexity)]
fn install_extension_blocking(
    ext: &MarketplaceExtension,
) -> Result<
    (
        String,
        Vec<InstalledThemeEntry>,
        Vec<InstalledIconThemeEntry>,
    ),
    String,
> {
    let ext_root = UserConfig::extensions_dir().join(&ext.id);
    fs::create_dir_all(&ext_root).map_err(|e| format!("mkdir failed: {e}"))?;

    let mut notes: Vec<String> = Vec::new();

    // 1. If this extension pairs with an ultra-fast Bun linter package (e.g. oxlint / biome),
    //    install it globally via `bun add -g` so linting runs natively at full speed!
    if let Some(bun_pkg) = &ext.bun_package {
        let bun_res = Command::new("bun").args(["add", "-g", bun_pkg]).output();
        match bun_res {
            Ok(out) if out.status.success() => {
                notes.push(format!("installed `{bun_pkg}` via Bun"));
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                notes.push(format!(
                    "bun install note: {}",
                    err.lines().next().unwrap_or("failed")
                ));
            }
            Err(_) => {
                notes.push("bun not found in PATH".to_string());
            }
        }
    }

    // 2. Resolve and download `.vsix` from Open VSX Registry.
    let download_url = match &ext.download_url {
        Some(u) => Some(u.clone()),
        None => resolve_open_vsx_download_url(&ext.namespace, &ext.name),
    };

    let mut discovered_themes = Vec::new();
    let mut discovered_icon_themes = Vec::new();
    if let Some(url) = download_url {
        let tmp_vsix = std::env::temp_dir().join(format!("nimodo-{}.vsix", ext.id));
        let dl = Command::new("curl")
            .args(["-sSL", "--max-time", "30", "-o"])
            .arg(&tmp_vsix)
            .arg(&url)
            .output()
            .map_err(|e| format!("curl download failed: {e}"))?;

        if dl.status.success() {
            let unzip = Command::new("unzip")
                .args(["-oq"])
                .arg(&tmp_vsix)
                .arg("-d")
                .arg(&ext_root)
                .output()
                .map_err(|e| format!("unzip failed: {e}"))?;
            let _ = fs::remove_file(&tmp_vsix);
            if unzip.status.success() {
                discovered_themes = scan_themes_in_extension(&ext_root, &ext.id);
                discovered_icon_themes = scan_icon_themes_in_extension(&ext_root, &ext.id);
                if !discovered_themes.is_empty() {
                    notes.push(format!(
                        "loaded {} VS Code color theme(s)",
                        discovered_themes.len()
                    ));
                }
                if !discovered_icon_themes.is_empty() {
                    notes.push(format!(
                        "loaded {} VS Code icon theme(s)",
                        discovered_icon_themes.len()
                    ));
                }
                if discovered_themes.is_empty() && discovered_icon_themes.is_empty() {
                    notes.push("installed .vsix from Open VSX".to_string());
                }
            }
        }
    }

    // Write marker file so even curated linter packs show as installed.
    let _ = fs::write(ext_root.join(".nimodo-installed"), &ext.id);

    if notes.is_empty() {
        notes.push("activated".to_string());
    }
    Ok((notes.join(" · "), discovered_themes, discovered_icon_themes))
}

fn resolve_open_vsx_download_url(namespace: &str, name: &str) -> Option<String> {
    let url = format!("https://open-vsx.org/api/{namespace}/{name}");
    let out = Command::new("curl")
        .args(["-sSL", "--max-time", "10", &url])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val: Value = serde_json::from_slice(&out.stdout).ok()?;
    val.get("files")
        .and_then(|f| f.get("download"))
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

fn infer_linter_hook(id: &str, display_name: &str) -> (Option<String>, Option<String>, String) {
    let lower = id.to_lowercase();
    let dlower = display_name.to_lowercase();
    if lower.contains("oxc") || lower.contains("oxlint") {
        return (
            Some("oxlint".to_string()),
            Some("oxlint".to_string()),
            "Linter (Bun)".to_string(),
        );
    }
    if lower.contains("biome") {
        return (
            Some("@biomejs/biome".to_string()),
            Some("biome".to_string()),
            "Linter (Bun)".to_string(),
        );
    }
    if lower.contains("eslint") {
        return (
            Some("eslint".to_string()),
            Some("eslint".to_string()),
            "Linter (Bun)".to_string(),
        );
    }
    if lower.contains("tailwind") || lower.contains("nativewind") {
        return (
            Some("@tailwindcss/language-server".to_string()),
            Some("tailwind-lsp".to_string()),
            "LSP (Bun)".to_string(),
        );
    }
    if lower.contains("prettier") {
        return (
            Some("prettier".to_string()),
            Some("prettier".to_string()),
            "Formatter (Bun)".to_string(),
        );
    }
    if lower.contains("rust-analyzer") || lower.contains("clippy") {
        return (
            None,
            Some("rust-analyzer".to_string()),
            "Linter (Rust)".to_string(),
        );
    }
    if lower == "golang.go" {
        return (None, Some("go".to_string()), "Linter (Go)".to_string());
    }
    if lower.contains("solidity") {
        return (
            None,
            Some("solidity".to_string()),
            "Linter (Solidity)".to_string(),
        );
    }
    if dlower.contains("icon") || lower.contains("icon") {
        return (None, None, "Icon Theme".to_string());
    }
    if dlower.contains("theme") || lower.contains("theme") {
        return (None, None, "Color Theme".to_string());
    }
    (None, None, "Open VSX".to_string())
}

fn curated_extensions() -> Vec<MarketplaceExtension> {
    vec![
        MarketplaceExtension {
            id: "vtsls.typescript-lsp".to_string(),
            namespace: "vtsls".to_string(),
            name: "typescript-lsp".to_string(),
            display_name: "TypeScript / Next.js LSP Server (via Bun)".to_string(),
            description: "Installs `typescript-language-server` via Bun for live autocomplete (Ctrl+Space), hover docs (F3), and Go to Definition (F12) on TS, TSX, JS & Next.js.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: Some("typescript-language-server".to_string()),
            linter_tag: Some("ts-lsp".to_string()),
            category: "LSP (Bun)".to_string(),
        },
        MarketplaceExtension {
            id: "NomicFoundation.solidity-lsp".to_string(),
            namespace: "NomicFoundation".to_string(),
            name: "solidity-lsp".to_string(),
            display_name: "Solidity LSP Server — Foundry/Hardhat (via Bun)".to_string(),
            description: "Installs `@nomicfoundation/solidity-language-server` via Bun for live Solidity autocomplete, hover docs, and Go to Definition.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: Some("@nomicfoundation/solidity-language-server".to_string()),
            linter_tag: Some("solidity-lsp".to_string()),
            category: "LSP (Bun)".to_string(),
        },
        MarketplaceExtension {
            id: "oxc.oxc-vscode".to_string(),
            namespace: "oxc".to_string(),
            name: "oxc-vscode".to_string(),
            display_name: "Oxlint — JS/TS/React/Next.js (via Bun)".to_string(),
            description: "Ultra-fast Rust linter for TypeScript, JavaScript, React & Next.js. Installs `oxlint` via Bun and enables instant inline Error Lens diagnostics.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: Some("oxlint".to_string()),
            linter_tag: Some("oxlint".to_string()),
            category: "Linter (Bun)".to_string(),
        },
        MarketplaceExtension {
            id: "biomejs.biome".to_string(),
            namespace: "biomejs".to_string(),
            name: "biome".to_string(),
            display_name: "Biome — TS/JS/JSX/JSON Linter (via Bun)".to_string(),
            description: "Fast all-in-one TypeScript, JavaScript, Next.js & JSON linter/formatter. Installs `@biomejs/biome` via Bun + Open VSX metadata.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: Some("@biomejs/biome".to_string()),
            linter_tag: Some("biome".to_string()),
            category: "Linter (Bun)".to_string(),
        },
        MarketplaceExtension {
            id: "rust-lang.rust-analyzer".to_string(),
            namespace: "rust-lang".to_string(),
            name: "rust-analyzer".to_string(),
            display_name: "Rust Analyzer & Clippy Linter".to_string(),
            description: "Upgrades Rust diagnostics from `cargo check` to full `cargo clippy` linting with inline Error Lens & Problems panel.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: Some("rust-analyzer".to_string()),
            category: "Linter (Rust)".to_string(),
        },
        MarketplaceExtension {
            id: "golang.go".to_string(),
            namespace: "golang".to_string(),
            name: "go".to_string(),
            display_name: "Go Linter (golangci-lint / go vet)".to_string(),
            description: "Real-time Go diagnostics powered by `golangci-lint` (if installed) with automatic `go vet` fallback.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: Some("go".to_string()),
            category: "Linter (Go)".to_string(),
        },
        MarketplaceExtension {
            id: "NomicFoundation.hardhat-solidity".to_string(),
            namespace: "NomicFoundation".to_string(),
            name: "hardhat-solidity".to_string(),
            display_name: "Solidity / Foundry Diagnostics".to_string(),
            description: "Solidity compiler diagnostics using Foundry (`forge build --format-json`) with inline Error Lens.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: Some("solidity".to_string()),
            category: "Linter (Solidity)".to_string(),
        },
        MarketplaceExtension {
            id: "nimodo.jsx-highlight".to_string(),
            namespace: "nimodo".to_string(),
            name: "jsx-highlight".to_string(),
            display_name: "nimodo JSX / TSX Highlight (Built-in Core)".to_string(),
            description: "Default native syntax highlighting for JSX, TSX, TypeScript, and React/Next.js (.jsx/.tsx/.ts/.js) using Antigravity/VS Code TextMate scopes and One Dark Pro Darker colors.".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: None,
            category: "Built-in Core".to_string(),
        },
        MarketplaceExtension {
            id: "nimodo.media-viewer".to_string(),
            namespace: "nimodo".to_string(),
            name: "media-viewer".to_string(),
            display_name: "nimodo Media Viewer (Built-in Core)".to_string(),
            description: "Integrated TrueColor viewer for PNG/JPG/WebP/BMP/ICO images, SVG preview + XML toggle (E), animated GIFs, and ffmpeg video playback inside nimodo.".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: None,
            category: "Built-in Core".to_string(),
        },
        MarketplaceExtension {
            id: "nimodo.expo-tools".to_string(),
            namespace: "nimodo".to_string(),
            name: "expo-tools".to_string(),
            display_name: "nimodo Expo & Expo Router Tools (Built-in Core)".to_string(),
            description: "Built-in React Native & Expo commands (Start, Clear Cache, Android, iOS, Web, Expo Doctor) plus Expo Router route map jumping inside Command Palette.".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: None,
            category: "Built-in Core".to_string(),
        },
        MarketplaceExtension {
            id: "bradlc.vscode-tailwindcss".to_string(),
            namespace: "bradlc".to_string(),
            name: "vscode-tailwindcss".to_string(),
            display_name: "Tailwind CSS / NativeWind LSP (via Bun)".to_string(),
            description: "Installs `@tailwindcss/language-server` via Bun for live `className` autocomplete and hover docs in React Native (NativeWind), Expo, Next.js & CSS.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: Some("@tailwindcss/language-server".to_string()),
            linter_tag: Some("tailwind-lsp".to_string()),
            category: "LSP (Bun)".to_string(),
        },
        MarketplaceExtension {
            id: "dbaeumer.vscode-eslint".to_string(),
            namespace: "dbaeumer".to_string(),
            name: "vscode-eslint".to_string(),
            display_name: "ESLint — Expo / React Hooks (via Bun)".to_string(),
            description: "Installs `eslint` via Bun and runs `eslint-config-expo` / `react-hooks` diagnostics alongside `tsc` in Error Lens & PROBLEMS.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: Some("eslint".to_string()),
            linter_tag: Some("eslint".to_string()),
            category: "Linter (Bun)".to_string(),
        },
        MarketplaceExtension {
            id: "esbenp.prettier-vscode".to_string(),
            namespace: "esbenp".to_string(),
            name: "prettier-vscode".to_string(),
            display_name: "Prettier Formatter (via Bun)".to_string(),
            description: "Installs `prettier` via Bun for `Format Document` (Alt+Shift+F) and optional `Format on Save` across TS, TSX, JS, JSON & CSS.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: Some("prettier".to_string()),
            linter_tag: Some("prettier".to_string()),
            category: "Formatter (Bun)".to_string(),
        },
        MarketplaceExtension {
            id: "PKief.material-icon-theme".to_string(),
            namespace: "PKief".to_string(),
            name: "material-icon-theme".to_string(),
            display_name: "Material Icon Theme (VS Code Icons)".to_string(),
            description: "The iconic Material Design file & folder icons for VS Code. Loads exact file/folder rules and authentic SVG colors live in nimodo.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: None,
            category: "Icon Theme".to_string(),
        },
        MarketplaceExtension {
            id: "vscode-icons-team.vscode-icons".to_string(),
            namespace: "vscode-icons-team".to_string(),
            name: "vscode-icons".to_string(),
            display_name: "vscode-icons (Open VSX Icon Theme)".to_string(),
            description: "Classic vscode-icons file & folder theme downloaded from Open VSX and applied live.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: None,
            category: "Icon Theme".to_string(),
        },
        MarketplaceExtension {
            id: "miguelsolorio.symbols".to_string(),
            namespace: "miguelsolorio".to_string(),
            name: "symbols".to_string(),
            display_name: "Symbols Icon Theme (Open VSX)".to_string(),
            description: "Minimalist Symbols file & folder icon theme compatible with VS Code and nimodo.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: None,
            category: "Icon Theme".to_string(),
        },
        MarketplaceExtension {
            id: "zhuangtongfa.material-theme".to_string(),
            namespace: "zhuangtongfa".to_string(),
            name: "material-theme".to_string(),
            display_name: "One Dark Pro (Open VSX Theme)".to_string(),
            description: "Atom's iconic One Dark theme for VS Code. Downloads `.vsix` from Open VSX and loads its colors live into nimodo.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: None,
            category: "Color Theme".to_string(),
        },
        MarketplaceExtension {
            id: "GitHub.github-vscode-theme".to_string(),
            namespace: "GitHub".to_string(),
            name: "github-vscode-theme".to_string(),
            display_name: "GitHub Theme (Open VSX Theme)".to_string(),
            description: "Official GitHub Dark Default & Dimmed VS Code themes loaded live from Open VSX `.vsix`.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: None,
            category: "Color Theme".to_string(),
        },
        MarketplaceExtension {
            id: "teabyii.ayu".to_string(),
            namespace: "teabyii".to_string(),
            name: "ayu".to_string(),
            display_name: "Ayu Dark / Mirage (Open VSX Theme)".to_string(),
            description: "Crisp modern Ayu themes downloaded straight from Open VSX and applied live.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: None,
            category: "Color Theme".to_string(),
        },
        MarketplaceExtension {
            id: "RobbOwen.synthwave-vscode".to_string(),
            namespace: "RobbOwen".to_string(),
            name: "synthwave-vscode".to_string(),
            display_name: "SynthWave '84 (Open VSX Theme)".to_string(),
            description: "Retro neon SynthWave '84 color theme downloaded live from Open VSX.".to_string(),
            version: "latest".to_string(),
            download_url: None,
            bun_package: None,
            linter_tag: None,
            category: "Color Theme".to_string(),
        },
    ]
}

fn url_encode(input: &str) -> String {
    let mut out = String::new();
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Strips `//` line comments, `/* */` block comments, and trailing commas from VS Code JSONC theme files.
fn strip_jsonc(input: &str) -> String {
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

    // Remove trailing commas before `}` or `]`.
    let chars: Vec<char> = out.chars().collect();
    let mut cleaned = String::with_capacity(out.len());
    let mut idx = 0;
    while idx < chars.len() {
        if chars[idx] == ',' {
            let mut look = idx + 1;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            if look < chars.len() && matches!(chars[look], '}' | ']') {
                idx += 1;
                continue;
            }
        }
        cleaned.push(chars[idx]);
        idx += 1;
    }
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_jsonc_comments_and_trailing_commas() {
        let raw = r##"{
            // comment
            "name": "Demo",
            /* block */
            "colors": { "editor.background": "#112233", },
        }"##;
        let cleaned = strip_jsonc(raw);
        let parsed: Result<Value, _> = serde_json::from_str(&cleaned);
        assert!(parsed.is_ok(), "cleaned json failed: {cleaned}");
    }

    #[test]
    fn built_in_jsx_highlight_extension_is_installed_by_default_and_protected() {
        let mut ext = ExtensionsState::new();
        assert!(ext.is_installed("nimodo.jsx-highlight"));
        let idx = ext
            .results
            .iter()
            .position(|e| e.id == "nimodo.jsx-highlight")
            .expect("nimodo.jsx-highlight must be in curated extensions");
        assert_eq!(ext.results[idx].category, "Built-in Core");

        ext.selected = idx;
        assert!(ext.uninstall_selected().is_none());
        assert!(ext.is_installed("nimodo.jsx-highlight"));
    }
}
