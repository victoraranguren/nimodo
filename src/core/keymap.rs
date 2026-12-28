use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::core::actions::Action;

/// Human-readable shortcut entry rendered in Help and Command Palette.
#[derive(Debug, Clone, Copy)]
pub struct ShortcutEntry {
    pub keys: &'static str,
    pub label: &'static str,
    pub category: &'static str,
}

pub const SHORTCUT_REFERENCE: &[ShortcutEntry] = &[
    ShortcutEntry {
        keys: "Ctrl+P",
        label: "Quick Open File (Fuzzy + Preview)",
        category: "Navigation",
    },
    ShortcutEntry {
        keys: "Ctrl+Shift+P / F1",
        label: "Command Palette",
        category: "Navigation",
    },
    ShortcutEntry {
        keys: "Ctrl+Shift+F",
        label: "Search Across Workspace",
        category: "Search",
    },
    ShortcutEntry {
        keys: "Ctrl+F / Ctrl+H",
        label: "Find / Replace in File",
        category: "Search",
    },
    ShortcutEntry {
        keys: "Ctrl+G",
        label: "Go to Line",
        category: "Navigation",
    },
    ShortcutEntry {
        keys: "Ctrl+B",
        label: "Toggle Explorer Sidebar",
        category: "Layout",
    },
    ShortcutEntry {
        keys: "Ctrl+` / Ctrl+J",
        label: "Toggle Integrated Terminal",
        category: "Layout",
    },
    ShortcutEntry {
        keys: "Ctrl+Shift+M",
        label: "Toggle Problems / Linters Panel",
        category: "Diagnostics",
    },
    ShortcutEntry {
        keys: "Ctrl+Shift+X",
        label: "Open VSX Extensions Marketplace",
        category: "Extensions",
    },
    ShortcutEntry {
        keys: "Ctrl+Shift+G",
        label: "GitLens Source Control & Diff Viewer",
        category: "Git",
    },
    ShortcutEntry {
        keys: "Alt+D",
        label: "Git Diff Current File",
        category: "Git",
    },
    ShortcutEntry {
        keys: "Alt+] / Alt+[",
        label: "Next / Previous Git Change Hunk",
        category: "Git",
    },
    ShortcutEntry {
        keys: "Alt+T",
        label: "Select Color Theme (Live Preview)",
        category: "Theme",
    },
    ShortcutEntry {
        keys: "Ctrl+Scroll / Ctrl+-/=",
        label: "Zoom In / Zoom Out (Ctrl+0 Reset)",
        category: "View",
    },
    ShortcutEntry {
        keys: "Alt+Shift+Left/Right",
        label: "Resize File Explorer (or Drag Border)",
        category: "Layout",
    },
    ShortcutEntry {
        keys: "Alt+B",
        label: "Toggle Standard / Blockchain Mode",
        category: "Web3",
    },
    ShortcutEntry {
        keys: "Ctrl+Shift+B",
        label: "Blockchain Security, IX/PDA Map & Calc",
        category: "Web3",
    },
    ShortcutEntry {
        keys: "Alt+Enter",
        label: "Web3 Security Quick-Fix / Auto-Pack",
        category: "Web3",
    },
    ShortcutEntry {
        keys: "F7",
        label: "Run Web3 Test at Cursor (Forge/Anchor)",
        category: "Web3",
    },
    ShortcutEntry {
        keys: "F6",
        label: "Run Linters (Bun / Cargo / Go / Forge)",
        category: "Diagnostics",
    },
    ShortcutEntry {
        keys: "Ctrl+Space",
        label: "LSP Autocomplete Suggestions",
        category: "LSP",
    },
    ShortcutEntry {
        keys: "F12 / Ctrl+Click",
        label: "LSP Go to Definition",
        category: "LSP",
    },
    ShortcutEntry {
        keys: "F3 / Alt+H",
        label: "LSP Hover Documentation",
        category: "LSP",
    },
    ShortcutEntry {
        keys: "Alt+Backspace",
        label: "Jump Back to Previous Location",
        category: "LSP",
    },
    ShortcutEntry {
        keys: "Ctrl+O / Ctrl+Shift+O",
        label: "Open File... / Open Folder (Workspace)",
        category: "File",
    },
    ShortcutEntry {
        keys: "Ctrl+S",
        label: "Save Current File",
        category: "File",
    },
    ShortcutEntry {
        keys: "Ctrl+N / Ctrl+W",
        label: "New File / Close Tab",
        category: "File",
    },
    ShortcutEntry {
        keys: "Alt+Left / Alt+Right",
        label: "Previous / Next Tab",
        category: "File",
    },
    ShortcutEntry {
        keys: "Ctrl+C / X / V",
        label: "Copy / Cut / Paste",
        category: "Editing",
    },
    ShortcutEntry {
        keys: "Ctrl+Z / Ctrl+Y",
        label: "Undo / Redo",
        category: "Editing",
    },
    ShortcutEntry {
        keys: "Ctrl+A / Ctrl+D",
        label: "Select All / Multi-Cursor Next Match",
        category: "Editing",
    },
    ShortcutEntry {
        keys: "Alt+Click / Esc",
        label: "Add Extra Cursor / Clear Multi-Cursors",
        category: "Editing",
    },
    ShortcutEntry {
        keys: "Ctrl+\\ / Alt+\\",
        label: "Toggle Split Editor / Switch Split Pane",
        category: "Layout",
    },
    ShortcutEntry {
        keys: "Shift+PgUp / Wheel",
        label: "Scroll Integrated Terminal History",
        category: "Layout",
    },
    ShortcutEntry {
        keys: "Shift+Arrows",
        label: "Select Text (Ctrl+Shift for Words)",
        category: "Editing",
    },
    ShortcutEntry {
        keys: "Ctrl+/",
        label: "Toggle Line Comment",
        category: "Editing",
    },
    ShortcutEntry {
        keys: "Alt+Up / Alt+Down",
        label: "Move Line Up / Down",
        category: "Editing",
    },
    ShortcutEntry {
        keys: "Shift+Alt+Down",
        label: "Duplicate Line Down",
        category: "Editing",
    },
    ShortcutEntry {
        keys: "Ctrl+Shift+K",
        label: "Delete Current Line",
        category: "Editing",
    },
    ShortcutEntry {
        keys: "Tab / Shift+Tab",
        label: "Indent / Outdent Selection",
        category: "Editing",
    },
    ShortcutEntry {
        keys: "Alt+Z",
        label: "Toggle Word Wrap",
        category: "View",
    },
    ShortcutEntry {
        keys: "F2",
        label: "Keyboard Shortcuts Help",
        category: "Help",
    },
    ShortcutEntry {
        keys: "Ctrl+Q / Alt+F4",
        label: "Quit nimodo (or click [× Quit])",
        category: "File",
    },
];

/// Translates a terminal key event into a VS Code workbench action.
/// Supports both modern Kitty Keyboard Protocol events and classic terminal encodings.
pub fn map_editor_key(event: KeyEvent) -> Option<Action> {
    if event.kind == KeyEventKind::Release {
        return None;
    }

    let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    let shift = event.modifiers.contains(KeyModifiers::SHIFT);
    let alt = event.modifiers.contains(KeyModifiers::ALT);

    // Function keys (always work reliably across every terminal).
    match event.code {
        KeyCode::F(1) => return Some(Action::OpenCommandPalette),
        KeyCode::F(2) => return Some(Action::OpenShortcutsHelp),
        KeyCode::F(3) => return Some(Action::ShowHover),
        KeyCode::F(4) if alt => return Some(Action::Quit),
        KeyCode::F(5) => return Some(Action::RefreshExplorer),
        KeyCode::F(6) => return Some(Action::RunLinter),
        KeyCode::F(7) => return Some(Action::RunWeb3Test),
        KeyCode::F(12) => return Some(Action::GoToDefinition),
        KeyCode::Null => return Some(Action::TriggerCompletion),
        _ => {}
    }

    // Ctrl + Shift combinations.
    if ctrl && shift && !alt {
        match event.code {
            KeyCode::Char('p') | KeyCode::Char('P') => return Some(Action::OpenCommandPalette),
            KeyCode::Char('f') | KeyCode::Char('F') => return Some(Action::OpenGlobalSearch),
            KeyCode::Char('e') | KeyCode::Char('E') => return Some(Action::FocusExplorer),
            KeyCode::Char('g') | KeyCode::Char('G') => return Some(Action::OpenGitDiff),
            KeyCode::Char('x') | KeyCode::Char('X') => return Some(Action::OpenExtensions),
            KeyCode::Char('m') | KeyCode::Char('M') => return Some(Action::ToggleProblems),
            KeyCode::Char('b') | KeyCode::Char('B') => return Some(Action::OpenBlockchainPanel),
            KeyCode::Char('s') | KeyCode::Char('S') => return Some(Action::SaveAll),
            KeyCode::Char('o') | KeyCode::Char('O') => return Some(Action::OpenFolderDialog),
            KeyCode::Char('z') | KeyCode::Char('Z') => return Some(Action::Redo),
            KeyCode::Char('k') | KeyCode::Char('K') => return Some(Action::DeleteLine),
            KeyCode::Tab | KeyCode::BackTab => return Some(Action::PrevTab),
            KeyCode::Left => return Some(Action::MoveWordLeft { select: true }),
            KeyCode::Right => return Some(Action::MoveWordRight { select: true }),
            KeyCode::Home => return Some(Action::MoveDocStart { select: true }),
            KeyCode::End => return Some(Action::MoveDocEnd { select: true }),
            _ => {}
        }
    }

    // Ctrl combinations (without Alt).
    if ctrl && !alt {
        match event.code {
            // Classic terminals send uppercase 'P' with Ctrl+Shift+P without SHIFT bit set
            KeyCode::Char('P') => return Some(Action::OpenCommandPalette),
            KeyCode::Char('F') => return Some(Action::OpenGlobalSearch),
            KeyCode::Char('E') => return Some(Action::FocusExplorer),
            KeyCode::Char('G') => return Some(Action::OpenGitDiff),
            KeyCode::Char('X') => return Some(Action::OpenExtensions),
            KeyCode::Char('M') => return Some(Action::ToggleProblems),
            KeyCode::Char('B') => return Some(Action::OpenBlockchainPanel),
            KeyCode::Char('K') => return Some(Action::DeleteLine),
            KeyCode::Char('Z') => return Some(Action::Redo),
            KeyCode::Char('S') => return Some(Action::SaveAll),
            KeyCode::Char('O') => return Some(Action::OpenFolderDialog),

            KeyCode::Char('o') => return Some(Action::OpenFileDialog),
            KeyCode::Char('p') => return Some(Action::OpenQuickOpen),
            KeyCode::Char('f') => return Some(Action::OpenFind),
            KeyCode::Char('h') => return Some(Action::OpenReplace),
            KeyCode::Char('g') => return Some(Action::OpenGoToLine),
            KeyCode::Char('b') => return Some(Action::ToggleSidebar),
            KeyCode::Char('`') | KeyCode::Char('j') => return Some(Action::ToggleTerminal),
            KeyCode::Char('\\') => return Some(Action::ToggleSplitEditor),
            KeyCode::Char(' ') => return Some(Action::TriggerCompletion),
            KeyCode::Char('=' | '+') => return Some(Action::ZoomIn),
            KeyCode::Char('-') => return Some(Action::ZoomOut),
            KeyCode::Char('0') => return Some(Action::ZoomReset),
            KeyCode::Char('s') => return Some(Action::Save),
            KeyCode::Char('q') => return Some(Action::Quit),
            KeyCode::Char('n') => return Some(Action::NewFile),
            KeyCode::Char('w') => return Some(Action::CloseTab),
            KeyCode::Char('c') => return Some(Action::Copy),
            KeyCode::Char('x') => return Some(Action::Cut),
            KeyCode::Char('v') => return Some(Action::Paste),
            KeyCode::Char('z') => return Some(Action::Undo),
            KeyCode::Char('y') => return Some(Action::Redo),
            KeyCode::Char('a') => return Some(Action::SelectAll),
            KeyCode::Char('d') => return Some(Action::SelectWord),
            // Terminals encode Ctrl+/ as Char('/'), Char('_'), or Char('7') with Ctrl.
            KeyCode::Char('/') | KeyCode::Char('_') | KeyCode::Char('7') => {
                return Some(Action::ToggleComment);
            }
            KeyCode::Tab => return Some(Action::NextTab),
            KeyCode::BackTab => return Some(Action::PrevTab),
            KeyCode::Backspace => return Some(Action::DeleteWordBack),
            KeyCode::Delete => return Some(Action::DeleteWordForward),
            KeyCode::Left => return Some(Action::MoveWordLeft { select: shift }),
            KeyCode::Right => return Some(Action::MoveWordRight { select: shift }),
            KeyCode::Home => return Some(Action::MoveDocStart { select: shift }),
            KeyCode::End => return Some(Action::MoveDocEnd { select: shift }),
            _ => {}
        }
    }

    // Alt combinations (line manipulation, tab switching, word wrap).
    if alt && !ctrl {
        match event.code {
            KeyCode::Up if shift => return Some(Action::DuplicateLineDown),
            KeyCode::Down if shift => return Some(Action::DuplicateLineDown),
            KeyCode::Left if shift => return Some(Action::NarrowSidebar),
            KeyCode::Right if shift => return Some(Action::WidenSidebar),
            KeyCode::Up => return Some(Action::MoveLineUp),
            KeyCode::Down => return Some(Action::MoveLineDown),
            KeyCode::Left => return Some(Action::PrevTab),
            KeyCode::Right => return Some(Action::NextTab),
            KeyCode::Backspace => return Some(Action::JumpBack),
            KeyCode::Enter => return Some(Action::Web3QuickFix),
            KeyCode::Char('h') | KeyCode::Char('H') => return Some(Action::ShowHover),
            KeyCode::Char('z') | KeyCode::Char('Z') => return Some(Action::ToggleWordWrap),
            KeyCode::Char('b') | KeyCode::Char('B') => return Some(Action::ToggleBlockchainMode),
            KeyCode::Char('d') | KeyCode::Char('D') => return Some(Action::OpenFileGitDiff),
            KeyCode::Char(']') => return Some(Action::NextGitHunk),
            KeyCode::Char('[') => return Some(Action::PrevGitHunk),
            KeyCode::Char('t') | KeyCode::Char('T') => return Some(Action::OpenThemePicker),
            KeyCode::Char('\\') => return Some(Action::FocusOtherSplit),
            KeyCode::Char('p') | KeyCode::Char('P') => return Some(Action::OpenCommandPalette),
            _ => {}
        }
    }

    // Standard modeless editing & navigation keys.
    if !ctrl && !alt {
        match event.code {
            KeyCode::Left => return Some(Action::MoveLeft { select: shift }),
            KeyCode::Right => return Some(Action::MoveRight { select: shift }),
            KeyCode::Up => return Some(Action::MoveUp { select: shift }),
            KeyCode::Down => return Some(Action::MoveDown { select: shift }),
            KeyCode::Home => return Some(Action::MoveLineStart { select: shift }),
            KeyCode::End => return Some(Action::MoveLineEnd { select: shift }),
            KeyCode::PageUp => return Some(Action::PageUp { select: shift }),
            KeyCode::PageDown => return Some(Action::PageDown { select: shift }),
            KeyCode::Backspace => return Some(Action::Backspace),
            KeyCode::Delete => return Some(Action::Delete),
            KeyCode::Enter => return Some(Action::InsertNewline),
            KeyCode::Esc => return Some(Action::ClearExtraCursors),
            KeyCode::Tab => return Some(Action::Indent),
            KeyCode::BackTab => return Some(Action::Outdent),
            KeyCode::Char(c) => return Some(Action::InsertChar(c)),
            _ => {}
        }
    }

    if alt && !ctrl {
        match event.code {
            KeyCode::Left if shift => return Some(Action::NarrowSidebar),
            KeyCode::Right if shift => return Some(Action::WidenSidebar),
            KeyCode::Char('t') | KeyCode::Char('T') => return Some(Action::OpenThemePicker),
            KeyCode::Char('d') | KeyCode::Char('D') => return Some(Action::OpenFileGitDiff),
            KeyCode::Char('\\') => return Some(Action::FocusOtherSplit),
            _ => {}
        }
    }

    None
}

/// Checks global workbench shortcuts that should work even while focus is in the Explorer
/// (or partially in the terminal).
pub fn map_global_shortcut(event: KeyEvent) -> Option<Action> {
    if event.kind == KeyEventKind::Release {
        return None;
    }
    let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    let shift = event.modifiers.contains(KeyModifiers::SHIFT);
    let alt = event.modifiers.contains(KeyModifiers::ALT);

    match event.code {
        KeyCode::F(1) => return Some(Action::OpenCommandPalette),
        KeyCode::F(2) => return Some(Action::OpenShortcutsHelp),
        KeyCode::F(4) if alt => return Some(Action::Quit),
        KeyCode::F(6) => return Some(Action::RunLinter),
        KeyCode::F(7) => return Some(Action::RunWeb3Test),
        _ => {}
    }

    if ctrl && !alt {
        match event.code {
            KeyCode::Char('p') if shift => return Some(Action::OpenCommandPalette),
            KeyCode::Char('P') => return Some(Action::OpenCommandPalette),
            KeyCode::Char('p') => return Some(Action::OpenQuickOpen),
            KeyCode::Char('f') if shift => return Some(Action::OpenGlobalSearch),
            KeyCode::Char('F') => return Some(Action::OpenGlobalSearch),
            KeyCode::Char('x') if shift => return Some(Action::OpenExtensions),
            KeyCode::Char('X') => return Some(Action::OpenExtensions),
            KeyCode::Char('g') if shift => return Some(Action::OpenGitDiff),
            KeyCode::Char('G') => return Some(Action::OpenGitDiff),
            KeyCode::Char('m') if shift => return Some(Action::ToggleProblems),
            KeyCode::Char('M') => return Some(Action::ToggleProblems),
            KeyCode::Char('b') if shift => return Some(Action::OpenBlockchainPanel),
            KeyCode::Char('B') => return Some(Action::OpenBlockchainPanel),
            KeyCode::Char('b') => return Some(Action::ToggleSidebar),
            KeyCode::Char('`') | KeyCode::Char('j') => return Some(Action::ToggleTerminal),
            KeyCode::Char('\\') => return Some(Action::ToggleSplitEditor),
            KeyCode::Char('=' | '+') => return Some(Action::ZoomIn),
            KeyCode::Char('-') => return Some(Action::ZoomOut),
            KeyCode::Char('0') => return Some(Action::ZoomReset),
            KeyCode::Char('q') => return Some(Action::Quit),
            KeyCode::Char('s') if shift => return Some(Action::SaveAll),
            KeyCode::Char('S') => return Some(Action::SaveAll),
            KeyCode::Char('s') => return Some(Action::Save),
            KeyCode::Char('o') if shift => return Some(Action::OpenFolderDialog),
            KeyCode::Char('O') => return Some(Action::OpenFolderDialog),
            KeyCode::Char('o') => return Some(Action::OpenFileDialog),
            _ => {}
        }
    }

    if alt && !ctrl {
        match event.code {
            KeyCode::Left if shift => return Some(Action::NarrowSidebar),
            KeyCode::Right if shift => return Some(Action::WidenSidebar),
            KeyCode::Char('t') | KeyCode::Char('T') => return Some(Action::OpenThemePicker),
            KeyCode::Char('d') | KeyCode::Char('D') => return Some(Action::OpenFileGitDiff),
            KeyCode::Char('\\') => return Some(Action::FocusOtherSplit),
            _ => {}
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_vscode_core_shortcuts() {
        let ctrl_s = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
        assert_eq!(map_editor_key(ctrl_s), Some(Action::Save));

        let ctrl_shift_p = KeyEvent::new(
            KeyCode::Char('p'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        );
        assert_eq!(
            map_editor_key(ctrl_shift_p),
            Some(Action::OpenCommandPalette)
        );

        let shift_right = KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT);
        assert_eq!(
            map_editor_key(shift_right),
            Some(Action::MoveRight { select: true })
        );

        let plain_char = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
        assert_eq!(map_editor_key(plain_char), Some(Action::InsertChar('a')));
    }
}
