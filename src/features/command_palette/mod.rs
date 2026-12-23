pub mod view;

use crate::core::actions::Action;
use crate::core::theme::ThemeId;
use crate::features::extensions::InstalledThemeEntry;
use crate::shared::fuzzy::{FuzzyMatch, fuzzy_match};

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
pub enum OverlayKind {
    CommandPalette,
    GoToLine,
    ShortcutsHelp,
    QuitConfirm,
}

/// VS Code Command Palette (`Ctrl+Shift+P` / `F1`), Go to Line (`Ctrl+G`), Help (`F2`), & Quit Confirm.
pub struct CommandPaletteState {
    pub open: Option<OverlayKind>,
    pub query: String,
    pub selected: usize,
    pub scroll: usize,
    base_commands: Vec<PaletteCommand>,
    custom_theme_commands: Vec<PaletteCommand>,
    pub filtered: Vec<FilteredCommand>,
    pub unsaved_files: Vec<String>,
}

impl Default for CommandPaletteState {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandPaletteState {
    pub fn new() -> Self {
        let mut base_commands = vec![
            cmd("File", "Quick Open File", "Ctrl+P", Action::OpenQuickOpen),
            cmd("File", "New Untitled File", "Ctrl+N", Action::NewFile),
            cmd("File", "Save Current File", "Ctrl+S", Action::Save),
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
                "Ctrl+Space",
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
                "LSP",
                "Jump Back to Previous Location",
                "Alt+Backspace",
                Action::JumpBack,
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
            cmd("View", "Toggle Word Wrap", "Alt+Z", Action::ToggleWordWrap),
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
            cmd("Theme", "Cycle Color Theme", "Alt+T", Action::NextTheme),
            cmd(
                "Help",
                "Keyboard Shortcuts Reference",
                "F2",
                Action::OpenShortcutsHelp,
            ),
            cmd("App", "Quit vcode", "Ctrl+Q", Action::Quit),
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

        let mut state = Self {
            open: None,
            query: String::new(),
            selected: 0,
            scroll: 0,
            base_commands,
            custom_theme_commands: Vec::new(),
            filtered: Vec::new(),
            unsaved_files: Vec::new(),
        };
        state.refresh();
        state
    }

    pub fn sync_custom_themes(&mut self, themes: &[InstalledThemeEntry]) {
        self.custom_theme_commands = themes
            .iter()
            .map(|t| PaletteCommand {
                category: "Theme (Open VSX)".to_string(),
                label: format!("{} ({})", t.label, t.extension_id),
                shortcut: String::new(),
                action: Action::ApplyCustomTheme(t.path.clone(), t.label.clone()),
            })
            .collect();
        self.refresh();
    }

    pub fn open_palette(&mut self) {
        self.open = Some(OverlayKind::CommandPalette);
        self.query.clear();
        self.selected = 0;
        self.scroll = 0;
        self.refresh();
    }

    pub fn open_goto_line(&mut self) {
        self.open = Some(OverlayKind::GoToLine);
        self.query.clear();
        self.selected = 0;
    }

    pub fn open_shortcuts_help(&mut self) {
        self.open = Some(OverlayKind::ShortcutsHelp);
        self.scroll = 0;
    }

    pub fn open_quit_confirm(&mut self, unsaved_files: Vec<String>) {
        self.unsaved_files = unsaved_files;
        self.open = Some(OverlayKind::QuitConfirm);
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
                .sort_by(|a, b| b.fuzzy.score.cmp(&a.fuzzy.score));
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
        if self.open == Some(OverlayKind::ShortcutsHelp) {
            self.scroll = self.scroll.saturating_add(1);
        } else if self.selected + 1 < self.filtered.len() {
            self.selected += 1;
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

fn cmd(category: &str, label: &str, shortcut: &str, action: Action) -> PaletteCommand {
    PaletteCommand {
        category: category.to_string(),
        label: label.to_string(),
        shortcut: shortcut.to_string(),
        action,
    }
}
