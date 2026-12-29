pub mod view;

use std::fs;
use std::path::{Path, PathBuf};

use ratatui::layout::Rect;

use crate::core::actions::Action;
use crate::core::theme::ThemeId;
use crate::features::expo::ExpoRoute;
use crate::features::extensions::{InstalledIconThemeEntry, InstalledThemeEntry};
use crate::shared::fuzzy::{FuzzyMatch, fuzzy_match};

#[derive(Debug, Clone)]
pub enum IconThemeChoice {
    Builtin,
    VsCode {
        label: String,
        extension_id: String,
        path: PathBuf,
    },
}

impl IconThemeChoice {
    pub fn display_name(&self) -> &str {
        match self {
            Self::Builtin => "Built-in nimodo Icons",
            Self::VsCode { label, .. } => label.as_str(),
        }
    }

    pub fn source_badge(&self) -> String {
        match self {
            Self::Builtin => "Built-in".to_string(),
            Self::VsCode { extension_id, .. } => extension_id.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FilteredIconThemeChoice {
    pub choice: IconThemeChoice,
    pub fuzzy: FuzzyMatch,
}

#[derive(Debug, Clone)]
pub enum ThemePickerChoice {
    Builtin(ThemeId),
    Custom {
        label: String,
        extension_id: String,
        path: PathBuf,
    },
}

impl ThemePickerChoice {
    pub fn display_name(&self) -> &str {
        match self {
            Self::Builtin(id) => id.name(),
            Self::Custom { label, .. } => label.as_str(),
        }
    }

    pub fn source_badge(&self) -> String {
        match self {
            Self::Builtin(_) => "Built-in".to_string(),
            Self::Custom { extension_id, .. } => format!("Open VSX · {extension_id}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FilteredThemeChoice {
    pub choice: ThemePickerChoice,
    pub fuzzy: FuzzyMatch,
}

#[derive(Debug, Clone)]
pub struct PaletteCommand {
    pub category: String,
    pub label: String,
    pub shortcut: String,
    pub action: Action,
}

#[derive(Debug, Clone)]
pub struct FilteredCommand {
    pub command: PaletteCommand,
    pub fuzzy: FuzzyMatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserEntryKind {
    ConfirmCurrentFolder,
    ParentDir,
    Directory,
    File,
}

#[derive(Debug, Clone)]
pub struct BrowserEntry {
    pub kind: BrowserEntryKind,
    pub label: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserSelection {
    OpenFile(PathBuf),
    OpenFolder(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    CommandPalette,
    ThemePicker,
    IconThemePicker,
    OpenFile,
    OpenFolder,
    GoToLine,
    ExpoRoutes,
    ShortcutsHelp,
    QuitConfirm,
}

/// VS Code Command Palette (`Ctrl+Shift+P` / `F1`), Theme Selector (`Alt+T`), Icon Theme Selector,
/// Go to Line (`Ctrl+G`), Help (`F2`), & Quit Confirm.
pub struct CommandPaletteState {
    pub open: Option<OverlayKind>,
    pub query: String,
    pub selected: usize,
    pub scroll: usize,
    base_commands: Vec<PaletteCommand>,
    custom_theme_commands: Vec<PaletteCommand>,
    pub filtered: Vec<FilteredCommand>,
    pub theme_choices: Vec<ThemePickerChoice>,
    pub filtered_themes: Vec<FilteredThemeChoice>,
    pub active_theme_name: String,
    pub icon_theme_choices: Vec<IconThemeChoice>,
    pub filtered_icon_themes: Vec<FilteredIconThemeChoice>,
    pub active_icon_theme_name: String,
    pub modal_area: Rect,
    pub list_area: Rect,
    pub browser_dir: PathBuf,
    pub browser_entries: Vec<BrowserEntry>,
    pub browser_confirm_btn_rect: Rect,
    pub unsaved_files: Vec<String>,
    pub expo_routes: Vec<ExpoRoute>,
    pub filtered_expo_routes: Vec<usize>,
}

impl Default for CommandPaletteState {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandPaletteState {
    pub fn new() -> Self {
        let mut base_commands = vec![
            cmd(
                "File",
                "Open Folder (Switch Workspace)...",
                "Ctrl+Shift+O",
                Action::OpenFolderDialog,
            ),
            cmd(
                "File",
                "Open File from Disk...",
                "Ctrl+O",
                Action::OpenFileDialog,
            ),
            cmd("File", "Quick Open File", "Ctrl+P", Action::OpenQuickOpen),
            cmd("File", "New Untitled File", "Ctrl+N", Action::NewFile),
            cmd("File", "Save Current File", "Ctrl+S", Action::Save),
            cmd(
                "Tasks",
                "Toggle Focus Tasks Panel (SQLite)",
                "Ctrl+Shift+T",
                Action::ToggleTasks,
            ),
            cmd(
                "Editor",
                "Format Document (Biome / Prettier / rustfmt)",
                "Alt+Shift+F",
                Action::FormatDocument,
            ),
            cmd(
                "Editor",
                "Toggle Format on Save",
                "",
                Action::ToggleFormatOnSave,
            ),
            cmd("Expo", "Expo: Start Dev Server", "", Action::ExpoStart),
            cmd(
                "Expo",
                "Expo: Start Dev Server (Clear Cache -c)",
                "",
                Action::ExpoStartClear,
            ),
            cmd("Expo", "Expo: Run Android", "", Action::ExpoRunAndroid),
            cmd("Expo", "Expo: Run iOS", "", Action::ExpoRunIos),
            cmd("Expo", "Expo: Start Web", "", Action::ExpoStartWeb),
            cmd(
                "Expo",
                "Expo: Doctor (Check Project Health)",
                "",
                Action::ExpoDoctor,
            ),
            cmd(
                "Expo",
                "Expo: Route Map (Expo Router)",
                "",
                Action::ExpoRouteMap,
            ),
            cmd(
                "File",
                "Save All Open Files",
                "Ctrl+Shift+S",
                Action::SaveAll,
            ),
            cmd("File", "Close Active Tab", "Ctrl+W", Action::CloseTab),
            cmd(
                "Extensions",
                "Open VSX Marketplace & Bun Linters",
                "Ctrl+Shift+X",
                Action::OpenExtensions,
            ),
            cmd(
                "Git",
                "Open GitLens Source Control & Diff Viewer",
                "Ctrl+Shift+G",
                Action::OpenGitDiff,
            ),
            cmd(
                "Git",
                "Diff Current File Against Git HEAD",
                "Alt+D",
                Action::OpenFileGitDiff,
            ),
            cmd(
                "Git",
                "Jump to Next Change Hunk",
                "Alt+]",
                Action::NextGitHunk,
            ),
            cmd(
                "Git",
                "Jump to Previous Change Hunk",
                "Alt+[",
                Action::PrevGitHunk,
            ),
            cmd(
                "Git",
                "Toggle GitLens Inline Blame",
                "",
                Action::ToggleGitBlame,
            ),
            cmd(
                "Web3",
                "Toggle Standard / Blockchain Mode (Solana + EVM Shield)",
                "Alt+B",
                Action::ToggleBlockchainMode,
            ),
            cmd(
                "Web3",
                "Open Blockchain Security, Rent & Storage Inspector",
                "Ctrl+Shift+B",
                Action::OpenBlockchainPanel,
            ),
            cmd(
                "Web3",
                "Export Blockchain Pre-Audit Report (audit-report.md)",
                "",
                Action::ExportAuditReport,
            ),
            cmd(
                "Diagnostics",
                "Toggle Problems Panel",
                "Ctrl+Shift+M",
                Action::ToggleProblems,
            ),
            cmd(
                "Diagnostics",
                "Run Linters Now (Bun / Cargo / Go / Forge)",
                "F6",
                Action::RunLinter,
            ),
            cmd(
                "Diagnostics",
                "Toggle Inline Error Lens",
                "",
                Action::ToggleErrorLens,
            ),
            cmd(
                "LSP",
                "Trigger Autocomplete Suggestions",
                "Ctrl+Space / Alt+/",
                Action::TriggerCompletion,
            ),
            cmd(
                "LSP",
                "Go to Definition",
                "F12 / Ctrl+Click",
                Action::GoToDefinition,
            ),
            cmd(
                "LSP",
                "Show Hover Documentation",
                "F3 / Alt+H",
                Action::ShowHover,
            ),
            cmd(
                "Navigation",
                "Jump Back to Previous Location",
                "Mouse Back / Alt+,",
                Action::JumpBack,
            ),
            cmd(
                "Navigation",
                "Navigate Forward in History",
                "Mouse Forward / Alt+.",
                Action::JumpForward,
            ),
            cmd(
                "Explorer",
                "Create New File in Explorer",
                "",
                Action::NewExplorerFile,
            ),
            cmd(
                "Explorer",
                "Create New Folder in Explorer",
                "",
                Action::NewExplorerFolder,
            ),
            cmd(
                "Explorer",
                "Refresh Workspace Tree & Git Status",
                "F5",
                Action::RefreshExplorer,
            ),
            cmd("Search", "Find in Current File", "Ctrl+F", Action::OpenFind),
            cmd(
                "Search",
                "Find and Replace in Current File",
                "Ctrl+H",
                Action::OpenReplace,
            ),
            cmd(
                "Search",
                "Search Across Workspace (Grep)",
                "Ctrl+Shift+F",
                Action::OpenGlobalSearch,
            ),
            cmd(
                "Navigation",
                "Go to Line...",
                "Ctrl+G",
                Action::OpenGoToLine,
            ),
            cmd(
                "View",
                "Toggle Explorer Sidebar",
                "Ctrl+B",
                Action::ToggleSidebar,
            ),
            cmd(
                "View",
                "Focus File Explorer",
                "Ctrl+Shift+E",
                Action::FocusExplorer,
            ),
            cmd("View", "Focus Code Editor", "Esc", Action::FocusEditor),
            cmd(
                "View",
                "Toggle Integrated Terminal",
                "Ctrl+` / Ctrl+J",
                Action::ToggleTerminal,
            ),
            cmd(
                "Terminal",
                "Create New Terminal Session",
                "",
                Action::NewTerminal,
            ),
            cmd(
                "Terminal",
                "Rename Active Terminal Alias",
                "F2",
                Action::RenameTerminal,
            ),
            cmd(
                "View",
                "Widen File Explorer Sidebar",
                "Alt+Shift+Right",
                Action::WidenSidebar,
            ),
            cmd(
                "View",
                "Narrow File Explorer Sidebar",
                "Alt+Shift+Left",
                Action::NarrowSidebar,
            ),
            cmd("View", "Zoom In", "Ctrl+= / Ctrl+ScrollUp", Action::ZoomIn),
            cmd(
                "View",
                "Zoom Out",
                "Ctrl+- / Ctrl+ScrollDown",
                Action::ZoomOut,
            ),
            cmd("View", "Reset Zoom (100%)", "Ctrl+0", Action::ZoomReset),
            cmd("View", "Toggle Word Wrap", "Alt+Z", Action::ToggleWordWrap),
            cmd(
                "View",
                "Toggle Split Editor Panes",
                "Ctrl+\\",
                Action::ToggleSplitEditor,
            ),
            cmd(
                "View",
                "Switch Active Split Pane",
                "Alt+\\",
                Action::FocusOtherSplit,
            ),
            cmd(
                "View",
                "Cycle Icon Style (Nerd Fonts / Unicode / ASCII)",
                "",
                Action::CycleIconMode,
            ),
            cmd(
                "Edit",
                "Toggle Line Comment",
                "Ctrl+/",
                Action::ToggleComment,
            ),
            cmd(
                "Edit",
                "Duplicate Line Down",
                "Shift+Alt+Down",
                Action::DuplicateLineDown,
            ),
            cmd(
                "Edit",
                "Delete Current Line",
                "Ctrl+Shift+K",
                Action::DeleteLine,
            ),
            cmd(
                "Theme",
                "Select Color Theme (Live Preview)",
                "Alt+T",
                Action::OpenThemePicker,
            ),
            cmd(
                "Icon Theme",
                "Select VS Code File Icon Theme (Live Preview)",
                "",
                Action::OpenIconThemePicker,
            ),
            cmd("Theme", "Cycle Color Theme", "", Action::NextTheme),
            cmd(
                "Web3",
                "Apply Web3 Security Quick-Fix at Cursor",
                "Alt+Enter",
                Action::Web3QuickFix,
            ),
            cmd(
                "Web3",
                "Auto-Pack Solidity Storage Slots",
                "",
                Action::Web3AutoPackStorage,
            ),
            cmd(
                "Web3",
                "Copy EVM 4B Selector / Anchor 8B Discriminator",
                "",
                Action::Web3CopySelector,
            ),
            cmd(
                "Web3",
                "Run Web3 Test at Cursor (Forge / Anchor)",
                "F7",
                Action::RunWeb3Test,
            ),
            cmd(
                "Help",
                "Keyboard Shortcuts Reference",
                "F2",
                Action::OpenShortcutsHelp,
            ),
            cmd("App", "Quit nimodo", "Ctrl+Q", Action::Quit),
            cmd(
                "App",
                "Force Quit (Discard Unsaved Changes)",
                "",
                Action::ForceQuit,
            ),
        ];

        for theme_id in ThemeId::ALL {
            base_commands.push(cmd(
                "Theme",
                theme_id.name(),
                "",
                Action::SetTheme(theme_id),
            ));
        }

        let theme_choices: Vec<ThemePickerChoice> = ThemeId::ALL
            .into_iter()
            .map(ThemePickerChoice::Builtin)
            .collect();

        let mut state = Self {
            open: None,
            query: String::new(),
            selected: 0,
            scroll: 0,
            base_commands,
            custom_theme_commands: Vec::new(),
            filtered: Vec::new(),
            theme_choices,
            filtered_themes: Vec::new(),
            active_theme_name: ThemeId::OneDarkPro.name().to_string(),
            icon_theme_choices: vec![IconThemeChoice::Builtin],
            filtered_icon_themes: Vec::new(),
            active_icon_theme_name: "Built-in nimodo Icons".to_string(),
            modal_area: Rect::default(),
            list_area: Rect::default(),
            browser_dir: PathBuf::from("."),
            browser_entries: Vec::new(),
            browser_confirm_btn_rect: Rect::default(),
            unsaved_files: Vec::new(),
            expo_routes: Vec::new(),
            filtered_expo_routes: Vec::new(),
        };
        state.refresh();
        state
    }

    pub fn sync_custom_themes(
        &mut self,
        themes: &[InstalledThemeEntry],
        icon_themes: &[InstalledIconThemeEntry],
    ) {
        self.custom_theme_commands = themes
            .iter()
            .map(|t| PaletteCommand {
                category: "Theme (Open VSX)".to_string(),
                label: format!("{} ({})", t.label, t.extension_id),
                shortcut: String::new(),
                action: Action::ApplyCustomTheme(t.path.clone(), t.label.clone()),
            })
            .chain(icon_themes.iter().map(|it| PaletteCommand {
                category: "Icon Theme (VS Code)".to_string(),
                label: format!("{} ({})", it.label, it.extension_id),
                shortcut: String::new(),
                action: Action::ApplyIconTheme(Some((it.path.clone(), it.label.clone()))),
            }))
            .collect();

        self.theme_choices = ThemeId::ALL
            .into_iter()
            .map(ThemePickerChoice::Builtin)
            .chain(themes.iter().map(|t| ThemePickerChoice::Custom {
                label: t.label.clone(),
                extension_id: t.extension_id.clone(),
                path: t.path.clone(),
            }))
            .collect();

        self.icon_theme_choices = std::iter::once(IconThemeChoice::Builtin)
            .chain(icon_themes.iter().map(|t| IconThemeChoice::VsCode {
                label: t.label.clone(),
                extension_id: t.extension_id.clone(),
                path: t.path.clone(),
            }))
            .collect();

        self.refresh();
    }

    pub fn open_icon_theme_picker(&mut self, current_name: &str) {
        self.open = Some(OverlayKind::IconThemePicker);
        self.active_icon_theme_name = current_name.to_string();
        self.query.clear();
        self.scroll = 0;
        self.refresh_icon_themes();
        if let Some(idx) = self
            .filtered_icon_themes
            .iter()
            .position(|t| t.choice.display_name().eq_ignore_ascii_case(current_name))
        {
            self.selected = idx;
        } else {
            self.selected = 0;
        }
    }

    pub fn refresh_icon_themes(&mut self) {
        self.filtered_icon_themes.clear();
        self.selected = 0;
        self.scroll = 0;
        for choice in &self.icon_theme_choices {
            let haystack = format!("{} {}", choice.display_name(), choice.source_badge());
            if let Some(m) = fuzzy_match(&self.query, &haystack) {
                self.filtered_icon_themes.push(FilteredIconThemeChoice {
                    choice: choice.clone(),
                    fuzzy: m,
                });
            }
        }
        if !self.query.trim().is_empty() {
            self.filtered_icon_themes
                .sort_by_key(|a| std::cmp::Reverse(a.fuzzy.score));
        }
    }

    pub fn selected_icon_theme_choice(&self) -> Option<&IconThemeChoice> {
        self.filtered_icon_themes
            .get(self.selected)
            .map(|f| &f.choice)
    }

    pub fn open_palette(&mut self) {
        self.open = Some(OverlayKind::CommandPalette);
        self.query.clear();
        self.selected = 0;
        self.scroll = 0;
        self.refresh();
    }

    pub fn open_theme_picker(&mut self, current_theme_name: &str) {
        self.open = Some(OverlayKind::ThemePicker);
        self.active_theme_name = current_theme_name.to_string();
        self.query.clear();
        self.scroll = 0;
        self.refresh_themes();
        if let Some(idx) = self.filtered_themes.iter().position(|t| {
            t.choice
                .display_name()
                .eq_ignore_ascii_case(current_theme_name)
        }) {
            self.selected = idx;
        } else {
            self.selected = 0;
        }
    }

    pub fn refresh_themes(&mut self) {
        self.filtered_themes.clear();
        self.selected = 0;
        self.scroll = 0;

        for choice in &self.theme_choices {
            let haystack = format!("{} {}", choice.display_name(), choice.source_badge());
            if let Some(m) = fuzzy_match(&self.query, &haystack) {
                self.filtered_themes.push(FilteredThemeChoice {
                    choice: choice.clone(),
                    fuzzy: m,
                });
            }
        }
        if !self.query.trim().is_empty() {
            self.filtered_themes
                .sort_by_key(|a| std::cmp::Reverse(a.fuzzy.score));
        }
    }

    pub fn selected_theme_choice(&self) -> Option<&ThemePickerChoice> {
        self.filtered_themes.get(self.selected).map(|f| &f.choice)
    }

    pub fn open_goto_line(&mut self) {
        self.open = Some(OverlayKind::GoToLine);
        self.query.clear();
        self.selected = 0;
    }

    pub fn open_file_dialog(&mut self, start_dir: &Path) {
        self.open = Some(OverlayKind::OpenFile);
        self.browser_dir = start_dir
            .canonicalize()
            .unwrap_or_else(|_| start_dir.to_path_buf());
        self.query.clear();
        self.selected = 0;
        self.scroll = 0;
        self.refresh_browser();
    }

    pub fn open_folder_dialog(&mut self, start_dir: &Path) {
        self.open = Some(OverlayKind::OpenFolder);
        self.browser_dir = start_dir
            .canonicalize()
            .unwrap_or_else(|_| start_dir.to_path_buf());
        self.query.clear();
        self.selected = 0;
        self.scroll = 0;
        self.refresh_browser();
    }

    pub fn browser_go_parent(&mut self) {
        if let Some(parent) = self.browser_dir.parent() {
            self.browser_dir = parent.to_path_buf();
            self.query.clear();
            self.refresh_browser();
        }
    }

    pub fn refresh_browser(&mut self) {
        self.browser_entries.clear();
        self.selected = 0;
        self.scroll = 0;

        let is_folder_mode = self.open == Some(OverlayKind::OpenFolder);
        let (browse_dir, filter) = resolve_browser_dir_and_filter(&self.browser_dir, &self.query);

        if is_folder_mode && filter.is_empty() {
            let folder_name = browse_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("/");
            self.browser_entries.push(BrowserEntry {
                kind: BrowserEntryKind::ConfirmCurrentFolder,
                label: format!("Open Current Folder ({folder_name})"),
                path: browse_dir.clone(),
            });
        }

        if let Some(parent) = browse_dir.parent()
            && filter.is_empty()
        {
            self.browser_entries.push(BrowserEntry {
                kind: BrowserEntryKind::ParentDir,
                label: "..  (Parent Directory)".to_string(),
                path: parent.to_path_buf(),
            });
        }

        let Ok(read_dir) = fs::read_dir(&browse_dir) else {
            return;
        };

        let filter_lower = filter.to_lowercase();
        let mut items: Vec<(bool, String, PathBuf)> = read_dir
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                if is_folder_mode && !is_dir {
                    return None;
                }
                let name = e.file_name().to_string_lossy().into_owned();
                if !filter_lower.is_empty() && !name.to_lowercase().contains(&filter_lower) {
                    return None;
                }
                Some((is_dir, name, path))
            })
            .collect();

        items.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
        });

        for (is_dir, name, path) in items {
            self.browser_entries.push(BrowserEntry {
                kind: if is_dir {
                    BrowserEntryKind::Directory
                } else {
                    BrowserEntryKind::File
                },
                label: if is_dir { format!("{name}/") } else { name },
                path,
            });
        }
    }

    pub fn browser_confirm_current_folder(&mut self) -> Option<BrowserSelection> {
        let (browse_dir, _) = resolve_browser_dir_and_filter(&self.browser_dir, &self.query);
        let dir = if browse_dir.is_dir() {
            browse_dir
        } else {
            self.browser_dir.clone()
        };
        self.close();
        Some(BrowserSelection::OpenFolder(dir))
    }

    pub fn browser_activate_selected(&mut self) -> Option<BrowserSelection> {
        let is_folder_mode = self.open == Some(OverlayKind::OpenFolder);

        // Support typing or pasting a direct path like `~/Dev/project` or `/etc/hosts`.
        let q = self.query.trim();
        if !q.is_empty() && (q.starts_with('/') || q.starts_with('~')) {
            let expanded = expand_tilde(q);
            if expanded.is_file() && !is_folder_mode {
                self.close();
                return Some(BrowserSelection::OpenFile(expanded));
            }
            if expanded.is_dir() && self.browser_entries.is_empty() {
                if is_folder_mode {
                    self.close();
                    return Some(BrowserSelection::OpenFolder(expanded));
                }
                self.browser_dir = expanded;
                self.query.clear();
                self.refresh_browser();
                return None;
            }
        }

        let entry = self.browser_entries.get(self.selected)?.clone();
        match entry.kind {
            BrowserEntryKind::ConfirmCurrentFolder => {
                self.close();
                Some(BrowserSelection::OpenFolder(entry.path))
            }
            BrowserEntryKind::ParentDir | BrowserEntryKind::Directory => {
                self.browser_dir = entry.path;
                self.query.clear();
                self.refresh_browser();
                None
            }
            BrowserEntryKind::File => {
                self.close();
                Some(BrowserSelection::OpenFile(entry.path))
            }
        }
    }

    pub fn open_shortcuts_help(&mut self) {
        self.open = Some(OverlayKind::ShortcutsHelp);
        self.scroll = 0;
    }

    pub fn open_quit_confirm(&mut self, unsaved_files: Vec<String>) {
        self.unsaved_files = unsaved_files;
        self.open = Some(OverlayKind::QuitConfirm);
    }

    pub fn open_expo_routes(&mut self, routes: Vec<ExpoRoute>) {
        self.open = Some(OverlayKind::ExpoRoutes);
        self.query.clear();
        self.selected = 0;
        self.scroll = 0;
        self.expo_routes = routes;
        self.refilter_expo_routes();
    }

    pub fn refilter_expo_routes(&mut self) {
        let q = self.query.trim().to_lowercase();
        self.filtered_expo_routes = self
            .expo_routes
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                q.is_empty()
                    || r.route.to_lowercase().contains(&q)
                    || r.rel_path.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect();
        if self.selected >= self.filtered_expo_routes.len() {
            self.selected = self.filtered_expo_routes.len().saturating_sub(1);
        }
    }

    pub fn selected_expo_route(&self) -> Option<&ExpoRoute> {
        let idx = *self.filtered_expo_routes.get(self.selected)?;
        self.expo_routes.get(idx)
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    pub fn refresh(&mut self) {
        self.filtered.clear();
        self.selected = 0;
        self.scroll = 0;

        for cmd in self
            .base_commands
            .iter()
            .chain(self.custom_theme_commands.iter())
        {
            let full = format!("{}: {}", cmd.category, cmd.label);
            if let Some(m) = fuzzy_match(&self.query, &full) {
                self.filtered.push(FilteredCommand {
                    command: cmd.clone(),
                    fuzzy: m,
                });
            }
        }
        if !self.query.trim().is_empty() {
            self.filtered
                .sort_by_key(|a| std::cmp::Reverse(a.fuzzy.score));
        }
    }

    pub fn move_up(&mut self) {
        if self.open == Some(OverlayKind::ShortcutsHelp) {
            self.scroll = self.scroll.saturating_sub(1);
        } else if self.selected > 0 {
            self.selected -= 1;
        }
    }

    pub fn move_down(&mut self) {
        match self.open {
            Some(OverlayKind::ShortcutsHelp) => {
                self.scroll = self.scroll.saturating_add(1);
            }
            Some(OverlayKind::ThemePicker) => {
                if self.selected + 1 < self.filtered_themes.len() {
                    self.selected += 1;
                }
            }
            Some(OverlayKind::IconThemePicker) => {
                if self.selected + 1 < self.filtered_icon_themes.len() {
                    self.selected += 1;
                }
            }
            Some(OverlayKind::ExpoRoutes) => {
                if self.selected + 1 < self.filtered_expo_routes.len() {
                    self.selected += 1;
                }
            }
            Some(OverlayKind::OpenFile | OverlayKind::OpenFolder) => {
                if self.selected + 1 < self.browser_entries.len() {
                    self.selected += 1;
                }
            }
            _ => {
                if self.selected + 1 < self.filtered.len() {
                    self.selected += 1;
                }
            }
        }
    }

    pub fn take_selected_action(&mut self) -> Option<Action> {
        let action = self
            .filtered
            .get(self.selected)
            .map(|f| f.command.action.clone());
        self.close();
        action
    }
}

fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    if raw == "~"
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home);
    }
    PathBuf::from(raw)
}

fn resolve_browser_dir_and_filter(current_dir: &Path, query: &str) -> (PathBuf, String) {
    let q = query.trim();
    if q.is_empty() {
        return (current_dir.to_path_buf(), String::new());
    }
    if q.starts_with('/') || q.starts_with('~') {
        let expanded = expand_tilde(q);
        if expanded.is_dir() && (q.ends_with('/') || q == "~") {
            return (expanded, String::new());
        }
        if let Some(parent) = expanded.parent()
            && parent.is_dir()
        {
            let filter = expanded
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            return (parent.to_path_buf(), filter);
        }
    }
    (current_dir.to_path_buf(), q.to_string())
}

fn cmd(category: &str, label: &str, shortcut: &str, action: Action) -> PaletteCommand {
    PaletteCommand {
        category: category.to_string(),
        label: label.to_string(),
        shortcut: shortcut.to_string(),
        action,
    }
}
