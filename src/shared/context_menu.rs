use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use crate::core::actions::Action;
use crate::core::theme::Theme;

/// Concrete action triggered when activating a context menu entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextMenuAction {
    Workbench(Action),
    TerminalCopy,
    TerminalPaste,
    TerminalClearSelection,
    TerminalNew,
    TerminalRename,
    ExplorerOpenOrToggle,
    ExplorerNewFile,
    ExplorerNewFolder,
    ExplorerCut,
    ExplorerCopy,
    ExplorerPaste,
    ExplorerPasteRoot,
    ExplorerDuplicate,
    ExplorerRename,
    ExplorerDelete,
    ExplorerCopyPath,
    ExplorerCopyRelativePath,
    ExplorerRefresh,
}

/// Optional Web3 context attached to an editor right-click menu.
#[derive(Debug, Clone, Default)]
pub struct EditorWeb3Context {
    pub has_quick_fix: bool,
    pub can_auto_pack: bool,
    pub has_selector: bool,
    pub has_test: bool,
}

/// Visual entry inside a floating right-click context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextMenuEntry {
    Item {
        label: &'static str,
        shortcut: &'static str,
        action: ContextMenuAction,
        enabled: bool,
    },
    Separator,
}

impl ContextMenuEntry {
    fn is_selectable(&self) -> bool {
        matches!(self, Self::Item { enabled: true, .. })
    }
}

/// Floating VS Code-style context menu anchored to the mouse right-click coordinates.
#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub anchor_x: u16,
    pub anchor_y: u16,
    pub entries: Vec<ContextMenuEntry>,
    pub selected: usize,
    pub menu_rect: Rect,
    pub inner_rect: Rect,
}

impl ContextMenuState {
    /// Builds the context menu for the code editor canvas.
    pub fn for_editor(col: u16, row: u16, has_selection: bool, web3: EditorWeb3Context) -> Self {
        let copy_label = if has_selection { "Copy" } else { "Copy Line" };
        let cut_label = if has_selection { "Cut" } else { "Cut Line" };
        let mut entries = vec![
            ContextMenuEntry::Item {
                label: cut_label,
                shortcut: "Ctrl+X",
                action: ContextMenuAction::Workbench(Action::Cut),
                enabled: true,
            },
            ContextMenuEntry::Item {
                label: copy_label,
                shortcut: "Ctrl+C",
                action: ContextMenuAction::Workbench(Action::Copy),
                enabled: true,
            },
            ContextMenuEntry::Item {
                label: "Paste",
                shortcut: "Ctrl+V",
                action: ContextMenuAction::Workbench(Action::Paste),
                enabled: true,
            },
            ContextMenuEntry::Separator,
            ContextMenuEntry::Item {
                label: "Select All",
                shortcut: "Ctrl+A",
                action: ContextMenuAction::Workbench(Action::SelectAll),
                enabled: true,
            },
            ContextMenuEntry::Item {
                label: "Add Next Occurrence",
                shortcut: "Ctrl+D",
                action: ContextMenuAction::Workbench(Action::SelectWord),
                enabled: true,
            },
            ContextMenuEntry::Item {
                label: "Toggle Comment",
                shortcut: "Ctrl+/",
                action: ContextMenuAction::Workbench(Action::ToggleComment),
                enabled: true,
            },
            ContextMenuEntry::Separator,
            ContextMenuEntry::Item {
                label: "Find in File",
                shortcut: "Ctrl+F",
                action: ContextMenuAction::Workbench(Action::OpenFind),
                enabled: true,
            },
            ContextMenuEntry::Item {
                label: "Search in Workspace",
                shortcut: "Ctrl+Shift+F",
                action: ContextMenuAction::Workbench(Action::OpenGlobalSearch),
                enabled: true,
            },
            ContextMenuEntry::Item {
                label: "Go to Definition",
                shortcut: "F12",
                action: ContextMenuAction::Workbench(Action::GoToDefinition),
                enabled: true,
            },
            ContextMenuEntry::Item {
                label: "Show Hover",
                shortcut: "F3",
                action: ContextMenuAction::Workbench(Action::ShowHover),
                enabled: true,
            },
        ];

        if web3.has_quick_fix || web3.can_auto_pack || web3.has_selector || web3.has_test {
            entries.push(ContextMenuEntry::Separator);
            if web3.has_quick_fix {
                entries.push(ContextMenuEntry::Item {
                    label: "Web3 Quick-Fix",
                    shortcut: "Alt+Enter",
                    action: ContextMenuAction::Workbench(Action::Web3QuickFix),
                    enabled: true,
                });
            }
            if web3.can_auto_pack {
                entries.push(ContextMenuEntry::Item {
                    label: "Auto-Pack Storage",
                    shortcut: "",
                    action: ContextMenuAction::Workbench(Action::Web3AutoPackStorage),
                    enabled: true,
                });
            }
            if web3.has_selector {
                entries.push(ContextMenuEntry::Item {
                    label: "Copy Selector / Disc",
                    shortcut: "",
                    action: ContextMenuAction::Workbench(Action::Web3CopySelector),
                    enabled: true,
                });
            }
            if web3.has_test {
                entries.push(ContextMenuEntry::Item {
                    label: "Run Web3 Test",
                    shortcut: "F7",
                    action: ContextMenuAction::Workbench(Action::RunWeb3Test),
                    enabled: true,
                });
            }
        }

        entries.push(ContextMenuEntry::Separator);
        entries.push(ContextMenuEntry::Item {
            label: "Command Palette...",
            shortcut: "F1",
            action: ContextMenuAction::Workbench(Action::OpenCommandPalette),
            enabled: true,
        });

        // When text is selected, highlight `Copy` by default for fastest Enter/click workflow.
        let initial_selected = if has_selection { 1 } else { 0 };
        Self::new(col, row, entries, initial_selected)
    }

    /// Builds the context menu for the integrated PTY terminal canvas.
    pub fn for_terminal(col: u16, row: u16, has_selection: bool) -> Self {
        let entries = vec![
            ContextMenuEntry::Item {
                label: "Copy Selection",
                shortcut: "Ctrl+C",
                action: ContextMenuAction::TerminalCopy,
                enabled: has_selection,
            },
            ContextMenuEntry::Item {
                label: "Paste",
                shortcut: "Ctrl+V",
                action: ContextMenuAction::TerminalPaste,
                enabled: true,
            },
            ContextMenuEntry::Separator,
            ContextMenuEntry::Item {
                label: "Clear Selection",
                shortcut: "Esc",
                action: ContextMenuAction::TerminalClearSelection,
                enabled: has_selection,
            },
            ContextMenuEntry::Item {
                label: "New Terminal",
                shortcut: "Alt+N",
                action: ContextMenuAction::TerminalNew,
                enabled: true,
            },
            ContextMenuEntry::Item {
                label: "Rename Alias",
                shortcut: "F2",
                action: ContextMenuAction::TerminalRename,
                enabled: true,
            },
        ];

        let initial_selected = if has_selection { 0 } else { 1 };
        Self::new(col, row, entries, initial_selected)
    }

    /// Builds the context menu for the File Explorer sidebar.
    /// `target_is_dir`: `Some(false)` for a file, `Some(true)` for a folder, `None` for empty space.
    pub fn for_explorer(
        col: u16,
        row: u16,
        target_is_dir: Option<bool>,
        has_file_clipboard: bool,
    ) -> Self {
        let entries = match target_is_dir {
            Some(is_dir) => vec![
                ContextMenuEntry::Item {
                    label: if is_dir { "Toggle Folder" } else { "Open File" },
                    shortcut: "Enter",
                    action: ContextMenuAction::ExplorerOpenOrToggle,
                    enabled: true,
                },
                ContextMenuEntry::Item {
                    label: "New File...",
                    shortcut: "n",
                    action: ContextMenuAction::ExplorerNewFile,
                    enabled: true,
                },
                ContextMenuEntry::Item {
                    label: "New Folder...",
                    shortcut: "N",
                    action: ContextMenuAction::ExplorerNewFolder,
                    enabled: true,
                },
                ContextMenuEntry::Separator,
                ContextMenuEntry::Item {
                    label: "Cut",
                    shortcut: "Ctrl+X",
                    action: ContextMenuAction::ExplorerCut,
                    enabled: true,
                },
                ContextMenuEntry::Item {
                    label: "Copy",
                    shortcut: "Ctrl+C",
                    action: ContextMenuAction::ExplorerCopy,
                    enabled: true,
                },
                ContextMenuEntry::Item {
                    label: "Paste",
                    shortcut: "Ctrl+V",
                    action: ContextMenuAction::ExplorerPaste,
                    enabled: has_file_clipboard,
                },
                ContextMenuEntry::Item {
                    label: "Duplicate",
                    shortcut: "",
                    action: ContextMenuAction::ExplorerDuplicate,
                    enabled: true,
                },
                ContextMenuEntry::Separator,
                ContextMenuEntry::Item {
                    label: "Rename",
                    shortcut: "F2",
                    action: ContextMenuAction::ExplorerRename,
                    enabled: true,
                },
                ContextMenuEntry::Item {
                    label: "Delete",
                    shortcut: "Del",
                    action: ContextMenuAction::ExplorerDelete,
                    enabled: true,
                },
                ContextMenuEntry::Separator,
                ContextMenuEntry::Item {
                    label: "Copy Path",
                    shortcut: "",
                    action: ContextMenuAction::ExplorerCopyPath,
                    enabled: true,
                },
                ContextMenuEntry::Item {
                    label: "Copy Relative Path",
                    shortcut: "",
                    action: ContextMenuAction::ExplorerCopyRelativePath,
                    enabled: true,
                },
                ContextMenuEntry::Item {
                    label: "Refresh Explorer",
                    shortcut: "F5",
                    action: ContextMenuAction::ExplorerRefresh,
                    enabled: true,
                },
                ContextMenuEntry::Separator,
                ContextMenuEntry::Item {
                    label: "Open Folder...",
                    shortcut: "Ctrl+Shift+O",
                    action: ContextMenuAction::Workbench(Action::OpenFolderDialog),
                    enabled: true,
                },
                ContextMenuEntry::Item {
                    label: "Open File...",
                    shortcut: "Ctrl+O",
                    action: ContextMenuAction::Workbench(Action::OpenFileDialog),
                    enabled: true,
                },
            ],
            None => vec![
                ContextMenuEntry::Item {
                    label: "Open Folder...",
                    shortcut: "Ctrl+Shift+O",
                    action: ContextMenuAction::Workbench(Action::OpenFolderDialog),
                    enabled: true,
                },
                ContextMenuEntry::Item {
                    label: "Open File...",
                    shortcut: "Ctrl+O",
                    action: ContextMenuAction::Workbench(Action::OpenFileDialog),
                    enabled: true,
                },
                ContextMenuEntry::Separator,
                ContextMenuEntry::Item {
                    label: "New File...",
                    shortcut: "n",
                    action: ContextMenuAction::ExplorerNewFile,
                    enabled: true,
                },
                ContextMenuEntry::Item {
                    label: "New Folder...",
                    shortcut: "N",
                    action: ContextMenuAction::ExplorerNewFolder,
                    enabled: true,
                },
                ContextMenuEntry::Item {
                    label: "Paste",
                    shortcut: "Ctrl+V",
                    action: ContextMenuAction::ExplorerPasteRoot,
                    enabled: has_file_clipboard,
                },
                ContextMenuEntry::Separator,
                ContextMenuEntry::Item {
                    label: "Refresh Explorer",
                    shortcut: "F5",
                    action: ContextMenuAction::ExplorerRefresh,
                    enabled: true,
                },
            ],
        };

        Self::new(col, row, entries, 0)
    }

    fn new(
        anchor_x: u16,
        anchor_y: u16,
        entries: Vec<ContextMenuEntry>,
        preferred_selected: usize,
    ) -> Self {
        let selected = if entries
            .get(preferred_selected)
            .is_some_and(ContextMenuEntry::is_selectable)
        {
            preferred_selected
        } else {
            entries
                .iter()
                .position(ContextMenuEntry::is_selectable)
                .unwrap_or(0)
        };
        Self {
            anchor_x,
            anchor_y,
            entries,
            selected,
            menu_rect: Rect::default(),
            inner_rect: Rect::default(),
        }
    }

    pub fn move_down(&mut self) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        for step in 1..=len {
            let idx = (self.selected + step) % len;
            if self.entries[idx].is_selectable() {
                self.selected = idx;
                return;
            }
        }
    }

    pub fn move_up(&mut self) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        for step in 1..=len {
            let idx = (self.selected + len - step) % len;
            if self.entries[idx].is_selectable() {
                self.selected = idx;
                return;
            }
        }
    }

    pub fn selected_action(&self) -> Option<ContextMenuAction> {
        match self.entries.get(self.selected) {
            Some(ContextMenuEntry::Item {
                action,
                enabled: true,
                ..
            }) => Some(action.clone()),
            _ => None,
        }
    }

    /// Returns the index of a selectable menu item at screen coordinates `(col, row)`.
    pub fn item_index_at(&self, col: u16, row: u16) -> Option<usize> {
        let r = self.inner_rect;
        if r.width == 0
            || r.height == 0
            || col < r.x
            || col >= r.x + r.width
            || row < r.y
            || row >= r.y + r.height
        {
            return None;
        }
        let idx = (row - r.y) as usize;
        if self
            .entries
            .get(idx)
            .is_some_and(ContextMenuEntry::is_selectable)
        {
            Some(idx)
        } else {
            None
        }
    }

    pub fn hover_at(&mut self, col: u16, row: u16) {
        if let Some(idx) = self.item_index_at(col, row) {
            self.selected = idx;
        }
    }
}

/// Renders the floating right-click context menu clamped safely inside `root_area`.
pub fn render_context_menu(
    frame: &mut Frame,
    root_area: Rect,
    menu: &mut ContextMenuState,
    theme: &Theme,
) {
    if menu.entries.is_empty() || root_area.width < 12 || root_area.height < 4 {
        menu.menu_rect = Rect::default();
        menu.inner_rect = Rect::default();
        return;
    }

    let max_content_w = menu
        .entries
        .iter()
        .map(|entry| match entry {
            ContextMenuEntry::Item {
                label, shortcut, ..
            } => label.chars().count() + shortcut.chars().count() + 4,
            ContextMenuEntry::Separator => 10,
        })
        .max()
        .unwrap_or(20);

    let width = ((max_content_w as u16) + 4)
        .clamp(24, 38)
        .min(root_area.width.saturating_sub(2));
    // Leave the bottom 1-row status bar unobstructed when possible.
    let usable_bottom = root_area
        .y
        .saturating_add(root_area.height.saturating_sub(1));
    let max_h = usable_bottom.saturating_sub(root_area.y).max(3);
    let height = ((menu.entries.len() as u16) + 2).min(max_h);

    let max_x = root_area
        .x
        .saturating_add(root_area.width)
        .saturating_sub(width);
    let x = if menu.anchor_x.saturating_add(width) <= root_area.x.saturating_add(root_area.width) {
        menu.anchor_x
    } else {
        menu.anchor_x
            .saturating_sub(width)
            .clamp(root_area.x, max_x)
    };

    let y = if menu.anchor_y.saturating_add(height) <= usable_bottom {
        menu.anchor_y
    } else {
        menu.anchor_y
            .saturating_sub(height)
            .clamp(root_area.y, usable_bottom.saturating_sub(height))
    };

    let rect = Rect::new(x, y, width, height);
    menu.menu_rect = rect;

    frame.render_widget(Clear, rect);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .style(Style::default().bg(theme.bg_modal));
    let inner = block.inner(rect);
    menu.inner_rect = inner;
    frame.render_widget(block, rect);

    let inner_w = inner.width as usize;
    let visible_rows = inner.height as usize;
    let mut lines = Vec::with_capacity(visible_rows);

    for (idx, entry) in menu.entries.iter().take(visible_rows).enumerate() {
        match entry {
            ContextMenuEntry::Separator => {
                lines.push(Line::from(Span::styled(
                    "─".repeat(inner_w),
                    Style::default().fg(theme.border).bg(theme.bg_modal),
                )));
            }
            ContextMenuEntry::Item {
                label,
                shortcut,
                enabled,
                ..
            } => {
                let is_sel = *enabled && idx == menu.selected;
                let bg = if is_sel {
                    theme.bg_modal_selected
                } else {
                    theme.bg_modal
                };
                let fg = if *enabled { theme.fg } else { theme.fg_dim };
                let shortcut_fg = if is_sel { theme.accent } else { theme.fg_dim };

                let label_len = label.chars().count();
                let shortcut_len = shortcut.chars().count();
                let pad = inner_w.saturating_sub(label_len + shortcut_len + 2);

                lines.push(Line::from(vec![
                    Span::styled(" ", Style::default().bg(bg)),
                    Span::styled(
                        *label,
                        Style::default().fg(fg).bg(bg).add_modifier(if is_sel {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                    ),
                    Span::styled(" ".repeat(pad), Style::default().bg(bg)),
                    Span::styled(*shortcut, Style::default().fg(shortcut_fg).bg(bg)),
                    Span::styled(" ", Style::default().bg(bg)),
                ]));
            }
        }
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.bg_modal)),
        inner,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::theme::ThemeId;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn skips_separators_and_disabled_entries_on_navigation() {
        let mut term_menu = ContextMenuState::for_terminal(10, 10, false);
        // Without selection, index 0 (Copy Selection) is disabled so Paste (index 1) is selected.
        assert_eq!(
            term_menu.selected_action(),
            Some(ContextMenuAction::TerminalPaste)
        );
        // Moving down skips Separator (2) and disabled Clear Selection (3) -> lands on New Terminal (4).
        term_menu.move_down();
        assert_eq!(
            term_menu.selected_action(),
            Some(ContextMenuAction::TerminalNew)
        );
        // Moving up returns to Paste (1).
        term_menu.move_up();
        assert_eq!(
            term_menu.selected_action(),
            Some(ContextMenuAction::TerminalPaste)
        );
    }

    #[test]
    fn clamps_menu_inside_viewport_on_bottom_right_click() {
        let mut menu = ContextMenuState::for_editor(99, 29, true, EditorWeb3Context::default());
        let theme = ThemeId::OneDarkPro.palette();
        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal
            .draw(|frame| render_context_menu(frame, frame.area(), &mut menu, &theme))
            .expect("render");

        assert!(menu.menu_rect.width >= 24);
        assert!(menu.menu_rect.x + menu.menu_rect.width <= 100);
        // Leaves the 1-row status bar at row 29 untouched.
        assert!(menu.menu_rect.y + menu.menu_rect.height <= 29);
    }
}
