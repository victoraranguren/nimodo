use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};

use crate::core::actions::Action;
use crate::core::clipboard::ClipboardService;
use crate::core::config::UserConfig;
use crate::core::input::AppEvent;
use crate::core::keymap::{is_toggle_terminal_key, map_editor_key, map_global_shortcut};
use crate::core::navigation::{NavLocation, NavigationHistory};
use crate::core::theme::{Theme, ThemeId};
use crate::core::zoom::{apply_terminal_zoom, clamp_zoom, zoom_percent};
use crate::features::blockchain::fixes::{apply_web3_quick_fix, auto_pack_solidity_storage};
use crate::features::blockchain::pda_map::evaluate_web3_converter;
use crate::features::blockchain::test_runner::detect_test_at_cursor;
use crate::features::blockchain::view::render_blockchain_modal;
use crate::features::blockchain::{BlockchainState, BlockchainTab, WorkbenchMode};
use crate::features::command_palette::view::render_overlay;
use crate::features::command_palette::{
    BrowserSelection, CommandPaletteState, IconThemeChoice, OverlayKind, ThemePickerChoice,
};
use crate::features::diagnostics::DiagnosticsState;
use crate::features::diagnostics::runners::format_document_content;
use crate::features::diagnostics::view::render_problems_panel;
use crate::features::editor::view::render_editor;
use crate::features::editor::{EditorState, WelcomeAction};
use crate::features::explorer::view::{ACTIVITY_BAR_WIDTH, render_activity_bar, render_explorer};
use crate::features::explorer::{ActivityIcon, ExplorerPromptKind, ExplorerState};
use crate::features::expo::{
    detect_expo_runner, is_expo_project, run_expo_doctor, scan_expo_routes,
};
use crate::features::extensions::view::render_extensions_modal;
use crate::features::extensions::{ExtensionsState, load_vscode_theme_file};
use crate::features::git::view::render_git_diff_modal;
use crate::features::git::{GitDiffTab, GitState, compute_hunks, compute_line_diffs};
use crate::features::integrated_terminal::IntegratedTerminal;
use crate::features::integrated_terminal::view::render_terminal;
use crate::features::lsp::protocol::utf16_col_to_char;
use crate::features::lsp::view::{render_completion_popup, render_hover_popup};
use crate::features::lsp::{LspManager, LspUiEvent, extract_identifier_prefix};
use crate::features::media_viewer::{MediaKind, MediaViewerState, detect_media_kind};
use crate::features::quick_open::QuickOpenState;
use crate::features::quick_open::view::render_quick_open;
use crate::features::status_bar::view::{StatusBarGeometry, render_status_bar};
use crate::features::status_bar::{StatusBarState, ToastKind};
use crate::features::tasks::view::render_tasks_sidebar;
use crate::features::tasks::{TaskPriority, TaskPrompt, TasksState};
use crate::shared::context_menu::{
    ContextMenuAction, ContextMenuState, EditorWeb3Context, render_context_menu,
};
use crate::shared::icon_theme::VsCodeIconTheme;
use crate::shared::icons::IconMode;
use crate::shared::rect_ext::contains_point;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarView {
    Explorer,
    Tasks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Editor,
    Explorer,
    Tasks,
    Terminal,
    Problems,
}

impl Focus {
    fn label(self) -> &'static str {
        match self {
            Self::Editor => "EDITOR",
            Self::Explorer => "EXPLORER",
            Self::Tasks => "TASKS",
            Self::Terminal => "TERMINAL",
            Self::Problems => "PROBLEMS",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomPanelMode {
    Hidden,
    Terminal,
    Problems,
}

pub struct App {
    pub workspace_root: PathBuf,
    pub focus: Focus,
    pub config: UserConfig,
    pub theme_id: ThemeId,
    pub active_theme: Theme,
    pub icon_mode: IconMode,
    pub active_icon_theme: Option<VsCodeIconTheme>,
    pub zoom_level: i8,
    pub terminal_zoom_level: i8,
    applied_zoom_level: i8,
    pub editor: EditorState,
    pub explorer: ExplorerState,
    pub sidebar_view: SidebarView,
    pub tasks: TasksState,
    pub quick_open: QuickOpenState,
    pub palette: CommandPaletteState,
    pub extensions: ExtensionsState,
    pub blockchain: BlockchainState,
    pub diagnostics: DiagnosticsState,
    pub lsp: LspManager,
    pub media: MediaViewerState,
    pub terminal: IntegratedTerminal,
    pub bottom_panel: BottomPanelMode,
    pub bottom_area: Rect,
    pub git: GitState,
    pub status: StatusBarState,
    pub status_geom: StatusBarGeometry,
    pub clipboard: ClipboardService,
    pub context_menu: Option<ContextMenuState>,
    pub nav_history: NavigationHistory,
    pub enhanced_keys: bool,
    pub should_quit: bool,
    theme_backup: Option<(ThemeId, Theme)>,
    icon_theme_backup: Option<Option<VsCodeIconTheme>>,
    resizing_sidebar: bool,
    last_click: Option<(Instant, u16, u16, u8)>,
    dragging_editor: bool,
    dragging_h_scrollbar: bool,
    dragging_terminal: bool,
    last_ext_searched_query: String,
}

impl App {
    pub fn new(
        workspace_root: PathBuf,
        initial_file: Option<PathBuf>,
        theme_override: Option<ThemeId>,
        icon_override: Option<IconMode>,
        web3_override: Option<bool>,
    ) -> Self {
        let config = UserConfig::load();
        let theme_id = theme_override.unwrap_or_else(|| config.theme_id());
        let icon_mode = icon_override.unwrap_or_else(|| config.icon_mode());
        let web3_enabled = web3_override.unwrap_or(config.blockchain_mode);

        let mut editor = EditorState::new();
        let active_theme = if theme_override.is_none()
            && let Some(custom_path) = &config.custom_theme_path
            && let Some((custom, syntect_opt)) = load_vscode_theme_file(custom_path, &config.theme)
        {
            if let Some(st) = syntect_opt {
                editor
                    .highlighter
                    .register_theme(custom.syntect_theme.clone(), st);
            }
            custom
        } else {
            theme_id.palette()
        };

        let git = GitState::refresh(&workspace_root);
        let mut explorer = ExplorerState::new(workspace_root.clone());
        explorer.set_width(config.explorer_width);
        let extensions = ExtensionsState::new();
        let active_icon_theme = config.icon_theme_path.as_deref().and_then(|p| {
            let label = config.icon_theme_name.as_deref().unwrap_or("VS Code Icons");
            VsCodeIconTheme::load(p, label)
        });
        let zoom_level = clamp_zoom(config.zoom_level);
        let terminal_zoom_level = clamp_zoom(config.terminal_zoom_level);
        if zoom_level != 0 {
            apply_terminal_zoom(zoom_level);
        }
        let mut palette = CommandPaletteState::new();
        palette.sync_custom_themes(
            &extensions.installed_themes,
            &extensions.installed_icon_themes,
        );
        let mut blockchain = BlockchainState::new(if web3_enabled {
            WorkbenchMode::Blockchain
        } else {
            WorkbenchMode::Standard
        });
        if blockchain.is_web3() {
            blockchain.analyze_workspace(&workspace_root);
        }

        let tasks = if cfg!(test) {
            TasksState::open_in_memory(&workspace_root)
        } else {
            TasksState::open(&UserConfig::tasks_db_path(), &workspace_root)
        };

        let mut app = Self {
            workspace_root,
            focus: Focus::Editor,
            config,
            theme_id,
            active_theme,
            icon_mode,
            active_icon_theme,
            zoom_level,
            terminal_zoom_level,
            applied_zoom_level: zoom_level,
            editor,
            explorer,
            sidebar_view: SidebarView::Explorer,
            tasks,
            quick_open: QuickOpenState::new(),
            palette,
            extensions,
            blockchain,
            diagnostics: DiagnosticsState::new(),
            lsp: LspManager::new(),
            media: MediaViewerState::new(),
            terminal: IntegratedTerminal::new(),
            bottom_panel: BottomPanelMode::Hidden,
            bottom_area: Rect::default(),
            git,
            status: StatusBarState::default(),
            status_geom: StatusBarGeometry::default(),
            clipboard: ClipboardService::new(),
            context_menu: None,
            nav_history: NavigationHistory::new(),
            enhanced_keys: false,
            should_quit: false,
            theme_backup: None,
            icon_theme_backup: None,
            resizing_sidebar: false,
            last_click: None,
            dragging_editor: false,
            dragging_h_scrollbar: false,
            dragging_terminal: false,
            last_ext_searched_query: String::new(),
        };

        if let Some(file) = initial_file {
            app.open_file(&file, None);
        } else {
            app.status.notify(
                "Ctrl+P: Files · Ctrl+Shift+X: Open VSX · Ctrl+Shift+M: Problems · Ctrl+Q: Quit",
                ToastKind::Info,
            );
        }
        app
    }

    pub fn poll_background_dirty(&mut self) -> bool {
        let mut dirty = self.terminal.take_dirty();

        self.lsp
            .flush_debounced_changes(&mut self.editor.docs, false);

        if self.quick_open.take_dirty() && self.quick_open.poll_grep() {
            dirty = true;
        }

        if self.git.take_blame_dirty() {
            dirty = true;
        }

        if self.blockchain.take_gas_dirty() {
            dirty = true;
            self.status.notify(
                format!(
                    "Foundry Gas Report loaded ({} functions) ⛽",
                    self.blockchain.gas_reports.len()
                ),
                ToastKind::Success,
            );
        }

        if self.media.take_dirty() {
            dirty = true;
        }
        if let Some(doc) = self.editor.active_doc()
            && doc.media_preview
            && self.media.tick_active(doc.path.as_deref())
        {
            dirty = true;
        }
        if self.editor.split_open
            && let Some(sec_doc) = self.editor.docs.get(self.editor.secondary_active)
            && sec_doc.media_preview
            && self.media.tick_active(sec_doc.path.as_deref())
        {
            dirty = true;
        }

        if self.lsp.take_dirty() {
            dirty = true;
            let events = self.lsp.poll(self.editor.active_doc());
            for ev in events {
                match ev {
                    LspUiEvent::ServerReady(name) => {
                        self.status
                            .notify(format!("LSP connected: {name} ✓"), ToastKind::Success);
                    }
                    LspUiEvent::DiagnosticsUpdated(path, diags) => {
                        self.diagnostics.merge_lsp_diagnostics(path, diags);
                    }
                    LspUiEvent::GoToLocation(path, line, utf16_col) => {
                        self.open_file(&path, Some(line + 1));
                        if let Some(doc) = self.editor.active_doc_mut() {
                            let line_str = doc.line_string(doc.cursor.line);
                            let char_col = utf16_col_to_char(&line_str, utf16_col);
                            doc.cursor.col = char_col.min(doc.line_len(doc.cursor.line));
                        }
                    }
                    LspUiEvent::Notice(msg) => {
                        self.status.notify(msg, ToastKind::Info);
                    }
                }
            }
        }

        if self.diagnostics.take_dirty() {
            dirty = true;
            if let Some((runner, errs, warns)) = self.diagnostics.poll()
                && !runner.is_empty()
            {
                let (msg, kind) = if errs > 0 {
                    (
                        format!("{runner}: {errs} error(s), {warns} warning(s) (Ctrl+Shift+M)"),
                        ToastKind::Error,
                    )
                } else if warns > 0 {
                    (
                        format!("{runner}: {warns} warning(s) (Ctrl+Shift+M)"),
                        ToastKind::Warning,
                    )
                } else {
                    (format!("{runner}: 0 issues ✓"), ToastKind::Success)
                };
                self.status.notify(msg, kind);
            }
        }

        if self.extensions.take_dirty() {
            dirty = true;
            if let Some((msg, ok, maybe_linter, maybe_theme, maybe_icon_theme)) =
                self.extensions.poll()
            {
                self.palette.sync_custom_themes(
                    &self.extensions.installed_themes,
                    &self.extensions.installed_icon_themes,
                );
                if let Some(linter) = maybe_linter
                    && !self.config.installed_linters.contains(&linter)
                {
                    self.config.installed_linters.push(linter);
                    self.config.save();
                    self.trigger_linter_for_active();
                }
                if let Some(theme_entry) = maybe_theme {
                    self.apply_custom_theme(&theme_entry.path, &theme_entry.label);
                }
                if let Some(icon_entry) = maybe_icon_theme {
                    self.apply_icon_theme(Some((icon_entry.path, icon_entry.label)));
                }
                self.status.notify(
                    msg,
                    if ok {
                        ToastKind::Success
                    } else {
                        ToastKind::Error
                    },
                );
            }
        }

        dirty
    }

    pub fn render(&mut self, frame: &mut Frame) {
        self.media.begin_frame();
        let theme = self.active_theme.clone();
        let root_area = frame.area();

        // Vertical split: main workbench area + 1-row status bar.
        let vertical = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(3), Constraint::Length(1)])
            .split(root_area);

        let body_area = vertical[0];
        let status_area = vertical[1];

        // Horizontal split: Activity Bar | optional Sidebar | Editor (+ optional Bottom Dock).
        let horizontal = if self.explorer.visible && body_area.width > 42 {
            Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Length(ACTIVITY_BAR_WIDTH),
                    Constraint::Length(self.explorer.width),
                    Constraint::Min(10),
                ])
                .split(body_area)
        } else {
            Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Length(ACTIVITY_BAR_WIDTH), Constraint::Min(10)])
                .split(body_area)
        };

        let explorer_active = self.explorer.visible && self.sidebar_view == SidebarView::Explorer;
        let tasks_open = self.explorer.visible && self.sidebar_view == SidebarView::Tasks;
        let pending_tasks = self.tasks.pending_count();
        render_activity_bar(
            frame,
            horizontal[0],
            &mut self.explorer,
            explorer_active,
            tasks_open,
            pending_tasks,
            self.git.modal.open,
            self.git.changed_count(),
            self.bottom_panel == BottomPanelMode::Terminal,
            self.bottom_panel == BottomPanelMode::Problems,
            self.extensions.open,
            self.blockchain.is_web3() || self.blockchain.modal_open,
            self.palette.open == Some(OverlayKind::ThemePicker),
            &theme,
            self.icon_mode,
        );

        let mut cursor_target: Option<(u16, u16)> = None;
        let modal_open = self.is_modal_open();

        let main_col = if horizontal.len() == 3 {
            let sidebar_cursor = match self.sidebar_view {
                SidebarView::Explorer => render_explorer(
                    frame,
                    horizontal[1],
                    &mut self.explorer,
                    &self.git,
                    &theme,
                    self.focus == Focus::Explorer && !modal_open,
                    self.resizing_sidebar,
                    self.icon_mode,
                    self.active_icon_theme.as_ref(),
                ),
                SidebarView::Tasks => render_tasks_sidebar(
                    frame,
                    horizontal[1],
                    &mut self.tasks,
                    &theme,
                    self.focus == Focus::Tasks && !modal_open,
                    self.resizing_sidebar,
                    self.icon_mode,
                ),
            };
            if sidebar_cursor.is_some() {
                cursor_target = sidebar_cursor;
            }
            horizontal[2]
        } else {
            self.explorer.geometry.sidebar_area = Rect::default();
            self.explorer.geometry.resize_border_rect = Rect::default();
            self.explorer.geometry.list_area = Rect::default();
            self.tasks.geometry.sidebar_area = Rect::default();
            self.tasks.geometry.resize_border_rect = Rect::default();
            self.tasks.geometry.list_area = Rect::default();
            horizontal[1]
        };

        // Gather diagnostics, Web3 inline lenses, & GitLens cursor-line blame for active document.
        let active_path = self.editor.active_doc().and_then(|d| d.path.clone());
        let file_diags = active_path
            .as_deref()
            .map(|p| self.diagnostics.for_file(p))
            .unwrap_or_default();
        let web3_lenses = active_path
            .as_deref()
            .map(|p| self.blockchain.lenses_for_file(p))
            .unwrap_or_default();
        let cursor_blame = if self.config.git_blame {
            self.editor.active_doc().and_then(|d| {
                d.path
                    .as_deref()
                    .and_then(|p| self.git.blame_for(p, d.cursor.line))
                    .cloned()
            })
        } else {
            None
        };

        // Main column split: Editor pane + optional Bottom Dock (Terminal or Problems).
        if self.bottom_panel != BottomPanelMode::Hidden && main_col.height > 8 {
            let dock_h = self.terminal.height.min(main_col.height.saturating_sub(5));
            let split = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(4), Constraint::Length(dock_h)])
                .split(main_col);

            self.bottom_area = split[1];

            let editor_cursor = render_editor(
                frame,
                split[0],
                &mut self.editor,
                &mut self.media,
                &self.workspace_root,
                &file_diags,
                &web3_lenses,
                cursor_blame.as_ref(),
                self.config.error_lens,
                &theme,
                self.focus == Focus::Editor && !modal_open,
                !modal_open && self.context_menu.is_none(),
                self.icon_mode,
                self.active_icon_theme.as_ref(),
            );

            let dock_cursor = match self.bottom_panel {
                BottomPanelMode::Terminal => render_terminal(
                    frame,
                    split[1],
                    &mut self.terminal,
                    &theme,
                    self.focus == Focus::Terminal && !modal_open,
                    self.terminal_zoom_level,
                ),
                BottomPanelMode::Problems => {
                    render_problems_panel(
                        frame,
                        split[1],
                        &mut self.diagnostics,
                        &self.workspace_root,
                        &theme,
                        self.focus == Focus::Problems && !modal_open,
                        self.icon_mode,
                    );
                    None
                }
                BottomPanelMode::Hidden => None,
            };

            if cursor_target.is_none() {
                cursor_target = match self.focus {
                    Focus::Terminal => dock_cursor,
                    Focus::Problems => None,
                    _ => editor_cursor,
                };
            }
        } else {
            self.bottom_area = Rect::default();
            self.terminal.area = Rect::default();
            let editor_cursor = render_editor(
                frame,
                main_col,
                &mut self.editor,
                &mut self.media,
                &self.workspace_root,
                &file_diags,
                &web3_lenses,
                cursor_blame.as_ref(),
                self.config.error_lens,
                &theme,
                self.focus == Focus::Editor && !modal_open,
                !modal_open && self.context_menu.is_none(),
                self.icon_mode,
                self.active_icon_theme.as_ref(),
            );
            if cursor_target.is_none() {
                cursor_target = editor_cursor;
            }
        }

        // Status bar (with clickable mode, diagnostics, & active LSP pills).
        let active_lsp = self
            .lsp
            .active_server_label(self.editor.active_doc().and_then(|d| d.path.as_deref()));
        let (status_zoom, status_zoom_scope) = if self.focus == Focus::Terminal {
            (self.terminal_zoom_level, "TERM")
        } else {
            (self.zoom_level, "ED")
        };
        self.status_geom = render_status_bar(
            frame,
            status_area,
            &mut self.status,
            self.editor.active_doc(),
            &self.git,
            self.diagnostics.counts(),
            self.diagnostics.running,
            active_lsp,
            status_zoom,
            status_zoom_scope,
            self.blockchain.mode,
            self.focus.label(),
            &theme,
            self.icon_mode,
        );

        // LSP floating completion / hover popups anchored right next to editor cursor.
        if !modal_open
            && self.focus == Focus::Editor
            && let Some(editor_cur) = cursor_target
        {
            if let Some(popup) = &mut self.lsp.completion {
                render_completion_popup(frame, root_area, editor_cur, popup, &theme);
            } else if let Some(hover) = &self.lsp.hover {
                render_hover_popup(frame, root_area, editor_cur, hover, &theme);
            }
        }

        // Floating modals render on top and capture cursor.
        if self.git.modal.open {
            render_git_diff_modal(frame, root_area, &mut self.git, &theme, self.icon_mode);
            cursor_target = None;
        } else if self.blockchain.modal_open {
            render_blockchain_modal(
                frame,
                root_area,
                &mut self.blockchain,
                &self.workspace_root,
                &theme,
            );
            cursor_target = None;
        } else if self.extensions.open {
            cursor_target = render_extensions_modal(
                frame,
                root_area,
                &mut self.extensions,
                &theme,
                self.icon_mode,
            );
        } else if self.quick_open.open {
            cursor_target = render_quick_open(
                frame,
                root_area,
                &mut self.quick_open,
                &self.editor.highlighter,
                &theme,
                self.icon_mode,
            );
        } else if self.palette.open.is_some() {
            cursor_target = render_overlay(frame, root_area, &mut self.palette, &theme);
        } else if let Some(menu) = &mut self.context_menu {
            render_context_menu(frame, root_area, menu, &theme);
            cursor_target = None;
        }

        if let Some((cx, cy)) = cursor_target {
            frame.set_cursor_position((cx, cy));
        }
    }

    fn is_modal_open(&self) -> bool {
        self.git.modal.open
            || self.quick_open.open
            || self.extensions.open
            || self.blockchain.modal_open
            || self.palette.open.is_some()
    }

    fn close_active_modal(&mut self) -> bool {
        if self.palette.open.is_some() {
            if let Some((prev_id, prev_theme)) = self.theme_backup.take() {
                self.theme_id = prev_id;
                self.active_theme = prev_theme;
            }
            if let Some(prev_icons) = self.icon_theme_backup.take() {
                self.active_icon_theme = prev_icons;
            }
            self.palette.close();
            return true;
        }
        if self.git.modal.open {
            self.git.close_diff_modal();
            return true;
        }
        if self.quick_open.open {
            self.quick_open.close();
            return true;
        }
        if self.extensions.open {
            self.extensions.close();
            return true;
        }
        if self.blockchain.modal_open {
            self.blockchain.close_modal();
            return true;
        }
        false
    }

    fn current_nav_location(&self) -> Option<NavLocation> {
        let doc = self.editor.active_doc()?;
        let path = doc.path.clone()?;
        Some(NavLocation {
            path,
            line: doc.cursor.line,
            col: doc.cursor.col,
        })
    }

    fn record_nav_location(&mut self) {
        if let Some(loc) = self.current_nav_location() {
            self.nav_history.record(loc);
        }
    }

    fn navigate_back(&mut self, fallback_tab: bool) {
        let current = self.current_nav_location();
        let target = self.nav_history.go_back(current).or_else(|| {
            self.lsp
                .pop_jump_back()
                .map(|(path, line, col)| NavLocation { path, line, col })
        });
        if let Some(loc) = target {
            self.open_file_inner(&loc.path, Some(loc.line + 1), false);
            if let Some(doc) = self.editor.active_doc_mut() {
                doc.cursor.col = loc.col.min(doc.line_len(doc.cursor.line));
            }
        } else if fallback_tab && self.editor.docs.len() > 1 {
            self.editor.prev_tab();
        } else {
            self.status
                .notify("Navigation history is empty", ToastKind::Info);
        }
    }

    fn navigate_forward(&mut self, fallback_tab: bool) {
        let current = self.current_nav_location();
        if let Some(loc) = self.nav_history.go_forward(current) {
            self.open_file_inner(&loc.path, Some(loc.line + 1), false);
            if let Some(doc) = self.editor.active_doc_mut() {
                doc.cursor.col = loc.col.min(doc.line_len(doc.cursor.line));
            }
        } else if fallback_tab && self.editor.docs.len() > 1 {
            self.editor.next_tab();
        } else {
            self.status
                .notify("Forward history is empty", ToastKind::Info);
        }
    }

    pub fn handle_app_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::Crossterm(ev) => self.handle_event(ev),
            AppEvent::MouseBack => {
                self.context_menu = None;
                self.lsp.completion = None;
                self.lsp.hover = None;
                if !self.close_active_modal() {
                    self.navigate_back(true);
                }
                self.sync_focus_zoom();
            }
            AppEvent::MouseForward => {
                self.context_menu = None;
                self.lsp.completion = None;
                self.lsp.hover = None;
                if !self.is_modal_open() {
                    self.navigate_forward(true);
                }
                self.sync_focus_zoom();
            }
        }
    }

    pub fn handle_event(&mut self, event: Event) {
        match event {
            Event::Key(key) => self.handle_key(key),
            Event::Mouse(mouse) => self.handle_mouse(mouse),
            Event::Paste(text) => self.handle_paste(&text),
            Event::Resize(_, _) => {}
            _ => {}
        }
        self.sync_focus_zoom();
    }

    fn handle_paste(&mut self, text: &str) {
        let single = text.trim_end_matches(['\r', '\n']);
        if self.blockchain.modal_open && self.blockchain.tab == BlockchainTab::Converter {
            self.blockchain.converter_input.push_str(single);
            return;
        }
        if self.extensions.open {
            self.extensions.query.push_str(single);
            return;
        }
        if self.quick_open.open {
            self.quick_open.query.push_str(single);
            self.quick_open.refresh_results();
            return;
        }
        if self.palette.open == Some(OverlayKind::CommandPalette) {
            self.palette.query.push_str(single);
            self.palette.refresh();
            return;
        }
        if self.palette.open == Some(OverlayKind::ThemePicker) {
            self.palette.query.push_str(single);
            self.palette.refresh_themes();
            self.preview_selected_theme();
            return;
        }
        if self.palette.open == Some(OverlayKind::IconThemePicker) {
            self.palette.query.push_str(single);
            self.palette.refresh_icon_themes();
            self.preview_selected_icon_theme();
            return;
        }
        if matches!(
            self.palette.open,
            Some(OverlayKind::OpenFile | OverlayKind::OpenFolder)
        ) {
            self.palette.query.push_str(single);
            self.palette.refresh_browser();
            return;
        }
        if self.palette.open == Some(OverlayKind::GoToLine) {
            for ch in text.chars().filter(char::is_ascii_digit) {
                self.palette.query.push(ch);
            }
            return;
        }
        if self.focus == Focus::Tasks
            && let Some(prompt) = &mut self.tasks.prompt
        {
            match prompt {
                TaskPrompt::NewTask { .. } | TaskPrompt::EditTask { .. } => {
                    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
                    prompt.insert_str(normalized.trim_end_matches('\n'));
                }
                TaskPrompt::AttachCommit { .. } => {
                    prompt.insert_str(single);
                }
            }
            return;
        }
        if let Some(prompt) = &mut self.explorer.prompt {
            prompt.input.push_str(single);
            return;
        }
        if self.editor.find.open {
            if self.editor.find.focus_replace {
                self.editor.find.replacement.push_str(single);
            } else {
                self.editor.find.query.push_str(single);
                self.editor.refresh_find();
            }
            return;
        }
        if self.focus == Focus::Terminal {
            if let Some(buf) = &mut self.terminal.rename_input {
                buf.push_str(single);
            } else {
                self.terminal.paste_text(text);
            }
            return;
        }
        if self.editor.active_doc().is_some_and(|d| d.media_preview) {
            return;
        }
        if let Some(doc) = self.editor.active_doc_mut() {
            doc.insert_str(text);
        }
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }

        // Global emergency exits: Ctrl+Q and Alt+F4 ALWAYS work from anywhere!
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if (ctrl && matches!(key.code, KeyCode::Char('q') | KeyCode::Char('Q')))
            || (alt && key.code == KeyCode::F(4))
        {
            if self.palette.open == Some(OverlayKind::QuitConfirm) {
                self.should_quit = true;
            } else {
                self.dispatch(Action::Quit);
            }
            return;
        }

        // 1. Floating modals capture keys first.
        if self.git.modal.open {
            self.handle_git_modal_key(key);
            return;
        }
        if self.blockchain.modal_open {
            self.handle_blockchain_modal_key(key);
            return;
        }
        if self.extensions.open {
            self.handle_extensions_key(key);
            return;
        }
        if self.quick_open.open {
            self.handle_quick_open_key(key);
            return;
        }
        if self.palette.open.is_some() {
            self.handle_palette_key(key);
            return;
        }

        // 1b. Right-click floating context menu.
        if let Some(menu) = &mut self.context_menu {
            match key.code {
                KeyCode::Esc => {
                    self.context_menu = None;
                    return;
                }
                KeyCode::Up => {
                    menu.move_up();
                    return;
                }
                KeyCode::Down => {
                    menu.move_down();
                    return;
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let action = menu.selected_action();
                    self.context_menu = None;
                    if let Some(action) = action {
                        self.execute_context_menu_action(action);
                    }
                    return;
                }
                _ => {
                    self.context_menu = None;
                }
            }
        }

        // 2. Inline Explorer prompt.
        if self.explorer.prompt.is_some() {
            self.handle_explorer_prompt_key(key);
            return;
        }

        // 3. Inline Find / Replace bar.
        if self.editor.find.open && self.focus == Focus::Editor && self.handle_find_bar_key(key) {
            return;
        }

        // 3b. LSP Completion or Hover popups in Editor.
        if self.focus == Focus::Editor && self.lsp.hover.is_some() {
            if key.code == KeyCode::Esc {
                self.lsp.hover = None;
                return;
            }
            // Dismiss hover popup on any other key and fall through.
            self.lsp.hover = None;
        }
        if self.focus == Focus::Editor
            && self.lsp.completion.is_some()
            && self.handle_completion_popup_key(key)
        {
            return;
        }

        // 4. Integrated Terminal focus (inline alias rename, multi-session shortcuts, scrollback, PTY input).
        if self.focus == Focus::Terminal {
            if self.terminal.rename_input.is_some() {
                match key.code {
                    KeyCode::Esc => self.terminal.cancel_rename(),
                    KeyCode::Enter => {
                        if let Some(alias) = self.terminal.confirm_rename() {
                            self.status.notify(
                                format!("Terminal renamed to '{alias}' ✓"),
                                ToastKind::Success,
                            );
                        }
                    }
                    KeyCode::Backspace => {
                        if let Some(buf) = &mut self.terminal.rename_input {
                            buf.pop();
                        }
                    }
                    KeyCode::Char(c) if !ctrl && !alt => {
                        if let Some(buf) = &mut self.terminal.rename_input {
                            buf.push(c);
                        }
                    }
                    _ => {}
                }
                return;
            }

            let shift = key.modifiers.contains(KeyModifiers::SHIFT);
            if key.code == KeyCode::Esc {
                if self.terminal.has_selection() {
                    self.terminal.clear_selection();
                } else {
                    self.focus = Focus::Editor;
                }
                return;
            }
            if ctrl && shift && matches!(key.code, KeyCode::Char('c' | 'C')) {
                self.copy_terminal_selection();
                return;
            }
            if ctrl
                && !shift
                && !alt
                && matches!(key.code, KeyCode::Char('c' | 'C'))
                && self.terminal.has_selection()
            {
                self.copy_terminal_selection();
                return;
            }
            if ctrl && !alt && matches!(key.code, KeyCode::Char('v' | 'V')) {
                let text = self.clipboard.get_text();
                if !text.is_empty() {
                    self.terminal.paste_text(&text);
                }
                return;
            }
            if key.code == KeyCode::F(1) {
                self.dispatch(Action::OpenCommandPalette);
                return;
            }
            if key.code == KeyCode::F(2) {
                self.terminal.start_rename_active();
                return;
            }
            if is_toggle_terminal_key(key, self.enhanced_keys) {
                self.dispatch(Action::ToggleTerminal);
                return;
            }
            if ctrl && !alt && matches!(key.code, KeyCode::Char('=' | '+')) {
                self.set_terminal_zoom_level(self.terminal_zoom_level.saturating_add(1));
                return;
            }
            if ctrl && !alt && matches!(key.code, KeyCode::Char('-' | '_')) {
                self.set_terminal_zoom_level(self.terminal_zoom_level.saturating_sub(1));
                return;
            }
            if ctrl && !alt && matches!(key.code, KeyCode::Char('0')) {
                self.set_terminal_zoom_level(0);
                return;
            }
            if alt && matches!(key.code, KeyCode::Char('n' | 'N')) {
                self.dispatch(Action::NewTerminal);
                return;
            }
            if alt && key.code == KeyCode::Up {
                self.terminal.select_prev_session();
                return;
            }
            if alt && key.code == KeyCode::Down {
                self.terminal.select_next_session();
                return;
            }
            if ctrl && shift && matches!(key.code, KeyCode::Char('w' | 'W')) {
                let idx = self.terminal.active;
                if !self.terminal.close_session(idx) {
                    self.bottom_panel = BottomPanelMode::Hidden;
                    self.terminal.visible = false;
                    self.focus = Focus::Editor;
                }
                return;
            }
            if shift && key.code == KeyCode::PageUp {
                self.terminal.scroll_up(8);
                return;
            }
            if shift && key.code == KeyCode::PageDown {
                self.terminal.scroll_down(8);
                return;
            }
            if shift && key.code == KeyCode::End {
                self.terminal.scroll_to_bottom();
                return;
            }
            self.terminal.send_key(key);
            return;
        }

        // 5. Problems panel focus.
        if self.focus == Focus::Problems {
            if let Some(action) = map_global_shortcut(key, self.enhanced_keys) {
                self.dispatch(action);
                return;
            }
            match key.code {
                KeyCode::Up => self.diagnostics.move_up(),
                KeyCode::Down => self.diagnostics.move_down(),
                KeyCode::Enter => {
                    if let Some(diag) = self.diagnostics.selected_item().cloned() {
                        self.open_file(&diag.path, Some(diag.line + 1));
                        if let Some(doc) = self.editor.active_doc_mut() {
                            doc.cursor.col = diag.col.min(doc.line_len(doc.cursor.line));
                        }
                    }
                }
                KeyCode::Esc => self.focus = Focus::Editor,
                _ => {}
            }
            return;
        }

        // 6. Explorer focus.
        if self.focus == Focus::Explorer {
            if let Some(action) = map_global_shortcut(key, self.enhanced_keys) {
                self.dispatch(action);
                return;
            }
            self.handle_explorer_key(key);
            return;
        }

        // 6b. Focus Tasks sidebar (SQLite local).
        if self.focus == Focus::Tasks {
            if self.tasks.prompt.is_some() {
                self.handle_tasks_prompt_key(key);
                return;
            }
            if let Some(action) = map_global_shortcut(key, self.enhanced_keys) {
                self.dispatch(action);
                return;
            }
            self.handle_tasks_key(key);
            return;
        }

        // 7. Editor focus (Media Viewer controls or 100% modeless VS Code shortcuts).
        if let Some(active_path) = self
            .editor
            .active_doc()
            .filter(|d| d.media_preview)
            .and_then(|d| d.path.clone())
        {
            if let Some(action) = map_global_shortcut(key, self.enhanced_keys) {
                self.dispatch(action);
                return;
            }
            self.handle_media_viewer_key(key, &active_path);
            return;
        }

        // Toggle back to visual preview when editing an `.svg` file's XML source (`Alt+V`).
        if alt
            && !ctrl
            && matches!(key.code, KeyCode::Char('v' | 'V'))
            && let Some(path) = self
                .editor
                .active_doc()
                .and_then(|d| d.path.clone())
                .filter(|p| detect_media_kind(p) == Some(MediaKind::Svg))
        {
            if let Some(doc) = self.editor.active_doc_mut() {
                doc.media_preview = true;
            }
            self.media.ensure_loaded(&path);
            self.status
                .notify("SVG Visual Preview (press E to edit XML)", ToastKind::Info);
            return;
        }

        if let Some(action) = map_editor_key(key, self.enhanced_keys) {
            self.dispatch(action);
        }
    }

    fn handle_git_modal_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => self.git.close_diff_modal(),
            KeyCode::Up => self.git.modal_move_up(&self.workspace_root),
            KeyCode::Down => self.git.modal_move_down(&self.workspace_root),
            KeyCode::PageUp => self.git.modal_scroll_diff(-12),
            KeyCode::PageDown => self.git.modal_scroll_diff(12),
            KeyCode::Char('u') if ctrl => self.git.modal_scroll_diff(-12),
            KeyCode::Char('d') if ctrl => self.git.modal_scroll_diff(12),
            KeyCode::Char('k') | KeyCode::Char('K') => self.git.modal_scroll_diff(-4),
            KeyCode::Char('j') | KeyCode::Char('J') => self.git.modal_scroll_diff(4),
            KeyCode::Tab => self.git.modal_cycle_tab(&self.workspace_root),
            KeyCode::Char('s') | KeyCode::Char('S') => {
                match self.git.toggle_stage_selected(&self.workspace_root) {
                    Ok(msg) => {
                        self.refresh_active_doc_git_diffs();
                        self.status.notify(msg, ToastKind::Success);
                    }
                    Err(err) => {
                        self.status.notify(err, ToastKind::Warning);
                    }
                }
            }
            KeyCode::Char('r') | KeyCode::Char('R') => {
                self.git.refresh_workspace(&self.workspace_root);
                self.git.reload_modal_content(&self.workspace_root);
                self.refresh_active_doc_git_diffs();
                self.status
                    .notify("Git status & diffs refreshed", ToastKind::Info);
            }
            KeyCode::Enter => {
                if let Some(path) = self.git.modal_active_path() {
                    let jump_line = self.git.modal_first_changed_line();
                    self.git.close_diff_modal();
                    self.open_file(&path, jump_line);
                }
            }
            _ => {}
        }
    }

    fn handle_blockchain_modal_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        if key.code == KeyCode::Esc {
            self.blockchain.close_modal();
            return;
        }
        if key.code == KeyCode::Tab {
            self.blockchain.cycle_tab();
            return;
        }

        // Interactive typing in Tab 4 (`Web3 Calc`).
        if self.blockchain.tab == BlockchainTab::Converter {
            match key.code {
                KeyCode::Backspace => {
                    self.blockchain.converter_input.pop();
                }
                KeyCode::Char('u' | 'U') if ctrl => {
                    self.blockchain.converter_input.clear();
                }
                KeyCode::Enter => {
                    let res = evaluate_web3_converter(&self.blockchain.converter_input);
                    if let Some((_, val)) = res.get(1).or_else(|| res.first()) {
                        self.clipboard.set_text(val);
                        self.status
                            .notify(format!("Copied `{val}` ✓"), ToastKind::Success);
                    }
                }
                KeyCode::Char(c) if !ctrl && !alt => {
                    self.blockchain.converter_input.push(c);
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Char('1') => self.blockchain.tab = BlockchainTab::Findings,
            KeyCode::Char('2') => self.blockchain.tab = BlockchainTab::IxPdaMap,
            KeyCode::Char('3') => self.blockchain.tab = BlockchainTab::SelectorsLayouts,
            KeyCode::Char('4') => self.blockchain.tab = BlockchainTab::Converter,
            KeyCode::Up => self.blockchain.move_up(),
            KeyCode::Down => self.blockchain.move_down(),
            KeyCode::Char('m' | 'M') => {
                self.dispatch(Action::ToggleBlockchainMode);
            }
            KeyCode::Char('r' | 'R') => {
                self.blockchain.analyze_workspace(&self.workspace_root);
                self.status
                    .notify("Blockchain security scan refreshed", ToastKind::Info);
            }
            KeyCode::Char('e' | 'E') => {
                self.dispatch(Action::ExportAuditReport);
            }
            KeyCode::Char('f' | 'F') if self.blockchain.tab == BlockchainTab::Findings => {
                if let Some(f) = self.blockchain.selected_finding().cloned() {
                    self.blockchain.close_modal();
                    self.open_file(&f.path, Some(f.line + 1));
                    if let Some(doc) = self.editor.active_doc_mut()
                        && let Some(msg) = apply_web3_quick_fix(doc, f.line, &f.rule_id)
                    {
                        self.status.notify(msg, ToastKind::Success);
                    } else {
                        self.status.notify(
                            format!("No auto-fix for {} — jumped to line", f.rule_id),
                            ToastKind::Info,
                        );
                    }
                }
            }
            KeyCode::Char('p' | 'P') => {
                self.blockchain.close_modal();
                self.dispatch(Action::Web3AutoPackStorage);
            }
            KeyCode::Char('c' | 'C') => match self.blockchain.tab {
                BlockchainTab::IxPdaMap => {
                    if let Some(ix) = self.blockchain.selected_instruction() {
                        let text = format!("{} {}", ix.discriminator_hex, ix.discriminator_bytes);
                        self.clipboard.set_text(&text);
                        self.status.notify(
                            format!("Copied Anchor discriminator `{}` ✓", ix.discriminator_hex),
                            ToastKind::Success,
                        );
                    }
                }
                BlockchainTab::SelectorsLayouts => {
                    if let Some(sig) = self.blockchain.selected_signature() {
                        let text = sig.hex_id.clone();
                        self.clipboard.set_text(&text);
                        self.status
                            .notify(format!("Copied `{text}` ✓"), ToastKind::Success);
                    }
                }
                _ => {}
            },
            KeyCode::Enter => match self.blockchain.tab {
                BlockchainTab::Findings => {
                    if let Some(f) = self.blockchain.selected_finding().cloned() {
                        self.blockchain.close_modal();
                        self.open_file(&f.path, Some(f.line + 1));
                        if let Some(doc) = self.editor.active_doc_mut() {
                            doc.cursor.col = f.col.min(doc.line_len(doc.cursor.line));
                        }
                    }
                }
                BlockchainTab::IxPdaMap => {
                    if let Some(ix) = self.blockchain.selected_instruction().cloned() {
                        self.blockchain.close_modal();
                        self.open_file(&ix.path, Some(ix.line + 1));
                    }
                }
                BlockchainTab::SelectorsLayouts => {
                    if let Some(sig) = self.blockchain.selected_signature().cloned() {
                        self.blockchain.close_modal();
                        self.open_file(&sig.path, Some(sig.line + 1));
                    }
                }
                BlockchainTab::Converter => {}
            },
            _ => {}
        }
    }

    fn handle_extensions_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Esc => self.extensions.close(),
            KeyCode::Up => self.extensions.move_up(),
            KeyCode::Down => self.extensions.move_down(),
            KeyCode::Tab => self.extensions.install_selected(),
            KeyCode::Char('i') if ctrl => self.extensions.install_selected(),
            KeyCode::Delete => {
                if let Some(ext_id) = self.extensions.uninstall_selected() {
                    self.palette.sync_custom_themes(
                        &self.extensions.installed_themes,
                        &self.extensions.installed_icon_themes,
                    );
                    self.status
                        .notify(format!("Uninstalled {ext_id}"), ToastKind::Info);
                }
            }
            KeyCode::Enter => {
                let q = self.extensions.query.trim().to_string();
                if !q.is_empty() && q != self.last_ext_searched_query {
                    self.last_ext_searched_query = q;
                    self.extensions.trigger_search();
                } else {
                    self.extensions.install_selected();
                }
            }
            KeyCode::Backspace => {
                self.extensions.query.pop();
                if self.extensions.query.trim().is_empty() {
                    self.last_ext_searched_query.clear();
                    self.extensions.trigger_search();
                }
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                self.extensions.query.push(c);
            }
            _ => {}
        }
    }

    fn handle_quick_open_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Esc => self.quick_open.close(),
            KeyCode::Up => self.quick_open.move_up(),
            KeyCode::Down => self.quick_open.move_down(),
            KeyCode::Char('p') if ctrl => self.quick_open.move_up(),
            KeyCode::Char('n') if ctrl => self.quick_open.move_down(),
            KeyCode::Char('r' | 'R') if alt => self.quick_open.toggle_regex_mode(),
            KeyCode::Enter => {
                if let Some((path, line)) = self.quick_open.selected_target() {
                    self.quick_open.close();
                    self.open_file(&path, line);
                }
            }
            KeyCode::Backspace => {
                self.quick_open.query.pop();
                self.quick_open.refresh_results();
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                self.quick_open.query.push(c);
                self.quick_open.refresh_results();
            }
            _ => {}
        }
    }

    fn handle_palette_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match self.palette.open {
            Some(OverlayKind::QuitConfirm) => match key.code {
                KeyCode::Esc => self.palette.close(),
                KeyCode::Char('s') | KeyCode::Char('S') => {
                    self.editor.save_all();
                    self.should_quit = true;
                }
                KeyCode::Char('d') | KeyCode::Char('D') | KeyCode::Enter => {
                    self.should_quit = true;
                }
                _ => {}
            },
            Some(OverlayKind::ShortcutsHelp) => match key.code {
                KeyCode::Esc | KeyCode::F(2) | KeyCode::Enter | KeyCode::Char('q') => {
                    self.palette.close();
                }
                KeyCode::Up => self.palette.move_up(),
                KeyCode::Down => self.palette.move_down(),
                _ => {}
            },
            Some(OverlayKind::OpenFile | OverlayKind::OpenFolder) => match key.code {
                KeyCode::Esc => self.palette.close(),
                KeyCode::Up => self.palette.move_up(),
                KeyCode::Down => self.palette.move_down(),
                KeyCode::Enter if ctrl && self.palette.open == Some(OverlayKind::OpenFolder) => {
                    if let Some(sel) = self.palette.browser_confirm_current_folder() {
                        self.apply_browser_selection(sel);
                    }
                }
                KeyCode::Enter => {
                    if let Some(sel) = self.palette.browser_activate_selected() {
                        self.apply_browser_selection(sel);
                    }
                }
                KeyCode::Backspace => {
                    if self.palette.query.is_empty() {
                        self.palette.browser_go_parent();
                    } else {
                        self.palette.query.pop();
                        self.palette.refresh_browser();
                    }
                }
                KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                    self.palette.query.push(c);
                    self.palette.refresh_browser();
                }
                _ => {}
            },
            Some(OverlayKind::GoToLine) => match key.code {
                KeyCode::Esc => self.palette.close(),
                KeyCode::Enter => {
                    if let Ok(line_num) = self.palette.query.trim().parse::<usize>() {
                        self.record_nav_location();
                        if let Some(doc) = self.editor.active_doc_mut() {
                            doc.goto_line(line_num);
                            self.status
                                .notify(format!("Jumped to line {line_num}"), ToastKind::Info);
                        }
                    }
                    self.palette.close();
                }
                KeyCode::Backspace => {
                    self.palette.query.pop();
                }
                KeyCode::Char(c) if c.is_ascii_digit() => {
                    self.palette.query.push(c);
                }
                _ => {}
            },
            Some(OverlayKind::ExpoRoutes) => match key.code {
                KeyCode::Esc => self.palette.close(),
                KeyCode::Up => self.palette.move_up(),
                KeyCode::Down => self.palette.move_down(),
                KeyCode::Enter => {
                    if let Some(route) = self.palette.selected_expo_route().cloned() {
                        self.palette.close();
                        self.open_file(&route.file_path, None);
                    } else {
                        self.palette.close();
                    }
                }
                KeyCode::Backspace => {
                    self.palette.query.pop();
                    self.palette.refilter_expo_routes();
                }
                KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                    self.palette.query.push(c);
                    self.palette.refilter_expo_routes();
                }
                _ => {}
            },
            Some(OverlayKind::ThemePicker) => match key.code {
                KeyCode::Esc => self.cancel_theme_picker(),
                KeyCode::Up => {
                    self.palette.move_up();
                    self.preview_selected_theme();
                }
                KeyCode::Down => {
                    self.palette.move_down();
                    self.preview_selected_theme();
                }
                KeyCode::Enter => {
                    self.confirm_selected_theme();
                }
                KeyCode::Backspace => {
                    self.palette.query.pop();
                    self.palette.refresh_themes();
                    self.preview_selected_theme();
                }
                KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                    self.palette.query.push(c);
                    self.palette.refresh_themes();
                    self.preview_selected_theme();
                }
                _ => {}
            },
            Some(OverlayKind::IconThemePicker) => match key.code {
                KeyCode::Esc => self.cancel_icon_theme_picker(),
                KeyCode::Up => {
                    self.palette.move_up();
                    self.preview_selected_icon_theme();
                }
                KeyCode::Down => {
                    self.palette.move_down();
                    self.preview_selected_icon_theme();
                }
                KeyCode::Enter => {
                    self.confirm_selected_icon_theme();
                }
                KeyCode::Backspace => {
                    self.palette.query.pop();
                    self.palette.refresh_icon_themes();
                    self.preview_selected_icon_theme();
                }
                KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                    self.palette.query.push(c);
                    self.palette.refresh_icon_themes();
                    self.preview_selected_icon_theme();
                }
                _ => {}
            },
            Some(OverlayKind::CommandPalette) => match key.code {
                KeyCode::Esc => self.palette.close(),
                KeyCode::Up => self.palette.move_up(),
                KeyCode::Down => self.palette.move_down(),
                KeyCode::Enter => {
                    if let Some(action) = self.palette.take_selected_action() {
                        self.dispatch(action);
                    }
                }
                KeyCode::Backspace => {
                    self.palette.query.pop();
                    self.palette.refresh();
                }
                KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                    self.palette.query.push(c);
                    self.palette.refresh();
                }
                _ => {}
            },
            None => {}
        }
    }

    fn handle_explorer_prompt_key(&mut self, key: KeyEvent) {
        let is_delete_confirm = self
            .explorer
            .prompt
            .as_ref()
            .is_some_and(|p| matches!(p.kind, ExplorerPromptKind::ConfirmDelete(_)));

        match key.code {
            KeyCode::Esc => {
                self.explorer.prompt = None;
            }
            KeyCode::Enter => {
                let renamed_from = match self.explorer.prompt.as_ref().map(|p| (&p.kind, &p.input))
                {
                    Some((ExplorerPromptKind::Rename(old_path), input)) => {
                        let trimmed = input.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            let new_path = old_path
                                .parent()
                                .unwrap_or(&self.workspace_root)
                                .join(trimmed);
                            Some((old_path.clone(), old_path.canonicalize().ok(), new_path))
                        }
                    }
                    _ => None,
                };
                match self.explorer.confirm_prompt() {
                    Ok((msg, maybe_file)) => {
                        if let Some((old_path, old_canon, new_path)) = renamed_from {
                            self.sync_moved_open_tabs(&old_path, old_canon.as_deref(), &new_path);
                        }
                        if !msg.is_empty() {
                            self.status.notify(msg, ToastKind::Success);
                        }
                        self.git.refresh_workspace(&self.workspace_root);
                        if let Some(path) = maybe_file {
                            self.open_file(&path, None);
                        }
                    }
                    Err(e) => {
                        self.status.notify(e.to_string(), ToastKind::Error);
                    }
                }
            }
            KeyCode::Backspace if !is_delete_confirm => {
                if let Some(prompt) = &mut self.explorer.prompt {
                    prompt.input.pop();
                }
            }
            KeyCode::Char(c)
                if !is_delete_confirm
                    && !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT) =>
            {
                if let Some(prompt) = &mut self.explorer.prompt {
                    prompt.input.push(c);
                }
            }
            _ => {}
        }
    }

    fn handle_tasks_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.focus = Focus::Editor,
            KeyCode::Up | KeyCode::Char('k') => self.tasks.move_up(),
            KeyCode::Down | KeyCode::Char('j') => self.tasks.move_down(),
            KeyCode::Char(' ') | KeyCode::Enter => {
                if let Some(task) = self.tasks.selected_task().cloned() {
                    match self.tasks.toggle_done(task.id) {
                        Ok(done) => self.status.notify(
                            if done {
                                "Task completed ✓"
                            } else {
                                "Task reopened"
                            },
                            ToastKind::Success,
                        ),
                        Err(e) => self.status.notify(e, ToastKind::Error),
                    }
                }
            }
            KeyCode::Char('a') | KeyCode::Char('n') => self.tasks.start_new_task(),
            KeyCode::Char('e') | KeyCode::F(2) => self.tasks.start_edit_selected(),
            KeyCode::Char('c') => self.tasks.start_attach_commit(&self.workspace_root),
            KeyCode::Char('u') => {
                if let Some(task) = self.tasks.selected_task().cloned()
                    && task.commit_hash.is_some()
                {
                    match self.tasks.detach_commit(task.id) {
                        Ok(()) => self.status.notify("Commit detached", ToastKind::Info),
                        Err(e) => self.status.notify(e, ToastKind::Error),
                    }
                }
            }
            KeyCode::Char('d') | KeyCode::Delete => {
                if let Some(task) = self.tasks.selected_task().cloned() {
                    match self.tasks.delete_task(task.id) {
                        Ok(()) => self.status.notify("Task deleted", ToastKind::Info),
                        Err(e) => self.status.notify(e, ToastKind::Error),
                    }
                }
            }
            KeyCode::Char('f') => {
                self.tasks.cycle_filter();
            }
            KeyCode::Char('p') => {
                if let Some(task) = self.tasks.selected_task().cloned() {
                    match self.tasks.cycle_priority(task.id) {
                        Ok(prio) => self
                            .status
                            .notify(format!("Prioridad: {}", prio.label()), ToastKind::Info),
                        Err(e) => self.status.notify(e, ToastKind::Error),
                    }
                }
            }
            KeyCode::Char(c @ '1'..='4') => {
                if let Some(task) = self.tasks.selected_task().cloned() {
                    let prio = match c {
                        '1' => TaskPriority::Low,
                        '2' => TaskPriority::Medium,
                        '3' => TaskPriority::High,
                        _ => TaskPriority::Urgent,
                    };
                    match self.tasks.set_priority(task.id, prio) {
                        Ok(()) => self
                            .status
                            .notify(format!("Prioridad: {}", prio.label()), ToastKind::Info),
                        Err(e) => self.status.notify(e, ToastKind::Error),
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_tasks_prompt_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let wrap_w = self.tasks.geometry.prompt_inner_width.max(1);
        match key.code {
            KeyCode::Esc => {
                self.tasks.prompt = None;
            }
            KeyCode::Tab => {
                if let Some(
                    TaskPrompt::NewTask { priority, .. } | TaskPrompt::EditTask { priority, .. },
                ) = &mut self.tasks.prompt
                {
                    *priority = priority.next();
                }
            }
            KeyCode::BackTab => {
                if let Some(
                    TaskPrompt::NewTask { priority, .. } | TaskPrompt::EditTask { priority, .. },
                ) = &mut self.tasks.prompt
                {
                    *priority = priority.prev();
                }
            }
            KeyCode::Left => {
                if let Some(prompt) = &mut self.tasks.prompt {
                    if ctrl {
                        prompt.move_word_left();
                    } else {
                        prompt.move_left();
                    }
                }
            }
            KeyCode::Right => {
                if let Some(prompt) = &mut self.tasks.prompt {
                    if ctrl {
                        prompt.move_word_right();
                    } else {
                        prompt.move_right();
                    }
                }
            }
            KeyCode::Up => match &mut self.tasks.prompt {
                Some(TaskPrompt::AttachCommit { selected, .. }) => {
                    if *selected > 0 {
                        *selected -= 1;
                    }
                }
                Some(prompt) => prompt.move_up(wrap_w),
                None => {}
            },
            KeyCode::Down => match &mut self.tasks.prompt {
                Some(TaskPrompt::AttachCommit {
                    selected, commits, ..
                }) => {
                    if *selected + 1 < commits.len() {
                        *selected += 1;
                    }
                }
                Some(prompt) => prompt.move_down(wrap_w),
                None => {}
            },
            KeyCode::Home => {
                if let Some(prompt) = &mut self.tasks.prompt {
                    prompt.move_home(wrap_w, ctrl);
                }
            }
            KeyCode::End => {
                if let Some(prompt) = &mut self.tasks.prompt {
                    prompt.move_end(wrap_w, ctrl);
                }
            }
            KeyCode::Enter => {
                if (ctrl || shift || alt)
                    && let Some(prompt @ (TaskPrompt::NewTask { .. } | TaskPrompt::EditTask { .. })) =
                        &mut self.tasks.prompt
                {
                    prompt.insert_char('\n');
                    return;
                }
                let Some(prompt) = self.tasks.prompt.take() else {
                    return;
                };
                match prompt {
                    TaskPrompt::NewTask {
                        input, priority, ..
                    } => match self.tasks.add_task_with_priority(&input, priority) {
                        Ok(_) => self.status.notify("Task added ✓", ToastKind::Success),
                        Err(e) => self.status.notify(e, ToastKind::Warning),
                    },
                    TaskPrompt::EditTask {
                        id,
                        input,
                        priority,
                        ..
                    } => match self.tasks.update_task(id, &input, priority) {
                        Ok(()) => self.status.notify("Task updated ✓", ToastKind::Success),
                        Err(e) => self.status.notify(e, ToastKind::Warning),
                    },
                    TaskPrompt::AttachCommit {
                        task_id,
                        commits,
                        selected,
                        manual_input,
                    } => {
                        let manual = manual_input.trim();
                        let res = if !manual.is_empty() {
                            self.tasks.attach_commit(task_id, manual, "")
                        } else if let Some((hash, subj)) = commits.get(selected) {
                            self.tasks.attach_commit(task_id, hash, subj)
                        } else {
                            Ok(())
                        };
                        match res {
                            Ok(()) => self.status.notify("Commit updated ✓", ToastKind::Success),
                            Err(e) => self.status.notify(e, ToastKind::Error),
                        }
                    }
                }
            }
            KeyCode::Char('j' | 'J') if ctrl && !alt => {
                if let Some(prompt @ (TaskPrompt::NewTask { .. } | TaskPrompt::EditTask { .. })) =
                    &mut self.tasks.prompt
                {
                    prompt.insert_char('\n');
                }
            }
            KeyCode::Backspace => {
                if let Some(prompt) = &mut self.tasks.prompt {
                    prompt.backspace();
                }
            }
            KeyCode::Delete => {
                if let Some(prompt) = &mut self.tasks.prompt {
                    prompt.delete_forward();
                }
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                if let Some(prompt) = &mut self.tasks.prompt {
                    prompt.insert_char(c);
                }
            }
            _ => {}
        }
    }

    fn format_active_document(&mut self, notify_unchanged: bool) {
        let Some((path, original)) = self.editor.active_doc().and_then(|d| {
            if d.media_preview || d.is_binary_media {
                return None;
            }
            Some((d.path.clone()?, d.rope.to_string()))
        }) else {
            return;
        };
        let Some((formatter, formatted)) = format_document_content(
            &self.workspace_root,
            &path,
            &original,
            &self.config.installed_linters,
        ) else {
            if notify_unchanged {
                self.status.notify(
                    "No formatter available (install Prettier/Biome via Ctrl+Shift+X or rustfmt)",
                    ToastKind::Info,
                );
            }
            return;
        };
        if formatted == original {
            if notify_unchanged {
                self.status
                    .notify(format!("Already formatted ({formatter})"), ToastKind::Info);
            }
            return;
        }
        if let Some(doc) = self.editor.active_doc_mut() {
            let line = doc.cursor.line;
            let col = doc.cursor.col;
            doc.replace_all_text(&formatted);
            let max_line = doc.line_count().saturating_sub(1);
            doc.cursor.line = line.min(max_line);
            doc.cursor.col = col.min(doc.line_len(doc.cursor.line));
            self.lsp.notify_change(doc);
        }
        self.status
            .notify(format!("Formatted with {formatter} ✓"), ToastKind::Success);
    }

    fn run_command_in_terminal(&mut self, cmd: &str) {
        self.bottom_panel = BottomPanelMode::Terminal;
        self.terminal.visible = true;
        if !self.terminal.is_running()
            && let Err(e) =
                self.terminal
                    .ensure_started(&self.workspace_root, self.terminal.height, 80)
        {
            self.terminal.spawn_error = Some(e.to_string());
            self.status.notify(e.to_string(), ToastKind::Error);
            return;
        }
        self.focus = Focus::Terminal;
        self.terminal.paste_text(cmd);
        self.terminal
            .send_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        self.status
            .notify(format!("Running: {cmd}"), ToastKind::Info);
    }

    fn handle_explorer_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if ctrl && !alt {
            match key.code {
                KeyCode::Char('c' | 'C') => {
                    self.execute_context_menu_action(ContextMenuAction::ExplorerCopy);
                    return;
                }
                KeyCode::Char('x' | 'X') => {
                    self.execute_context_menu_action(ContextMenuAction::ExplorerCut);
                    return;
                }
                KeyCode::Char('v' | 'V') => {
                    self.execute_context_menu_action(ContextMenuAction::ExplorerPaste);
                    return;
                }
                _ => {}
            }
        }
        match key.code {
            KeyCode::Up => self.explorer.move_up(),
            KeyCode::Down => self.explorer.move_down(),
            KeyCode::Right => self.explorer.expand_selected(),
            KeyCode::Left | KeyCode::Backspace => self.explorer.collapse_or_parent(),
            KeyCode::Enter => {
                if let Some(path) = self.explorer.activate_selected() {
                    self.open_file(&path, None);
                }
            }
            KeyCode::Char('n') => self.explorer.start_new_file(),
            KeyCode::Char('N') => self.explorer.start_new_folder(),
            KeyCode::Char('r') | KeyCode::F(2) => self.explorer.start_rename(),
            KeyCode::Delete => self.explorer.start_delete(),
            KeyCode::Esc => self.focus = Focus::Editor,
            _ => {}
        }
    }

    fn handle_find_bar_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        match key.code {
            KeyCode::Esc => {
                self.editor.find.close();
                return true;
            }
            KeyCode::Tab if self.editor.find.replace_mode => {
                self.editor.find.focus_replace = !self.editor.find.focus_replace;
                return true;
            }
            KeyCode::Enter => {
                self.editor.find_jump(!shift);
                return true;
            }
            KeyCode::Char('c') if alt => {
                self.editor.find.case_sensitive = !self.editor.find.case_sensitive;
                self.editor.refresh_find();
                return true;
            }
            KeyCode::Char('r') if ctrl && self.editor.find.replace_mode => {
                if self.editor.find_replace_current() {
                    self.status
                        .notify("Replaced occurrence", ToastKind::Success);
                }
                return true;
            }
            KeyCode::Char('a') if ctrl && self.editor.find.replace_mode => {
                let count = self.editor.find_replace_all();
                self.status
                    .notify(format!("Replaced {count} occurrences"), ToastKind::Success);
                return true;
            }
            KeyCode::Backspace => {
                if self.editor.find.focus_replace {
                    self.editor.find.replacement.pop();
                } else {
                    self.editor.find.query.pop();
                    self.editor.refresh_find();
                }
                return true;
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                if self.editor.find.focus_replace {
                    self.editor.find.replacement.push(c);
                } else {
                    self.editor.find.query.push(c);
                    self.editor.refresh_find_and_jump();
                }
                return true;
            }
            _ => {}
        }
        false
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) {
        let col = mouse.column;
        let row = mouse.row;

        // Target-aware VS Code Ctrl + Mouse Wheel Zoom (independent for Editor vs Terminal!).
        if mouse.modifiers.contains(KeyModifiers::CONTROL) {
            let over_terminal = self.bottom_panel == BottomPanelMode::Terminal
                && contains_point(self.bottom_area, col, row);
            match mouse.kind {
                MouseEventKind::ScrollUp => {
                    if over_terminal {
                        self.focus = Focus::Terminal;
                        self.set_terminal_zoom_level(self.terminal_zoom_level.saturating_add(1));
                    } else {
                        if self.focus == Focus::Terminal {
                            self.focus = Focus::Editor;
                        }
                        self.set_editor_zoom_level(self.zoom_level.saturating_add(1));
                    }
                    return;
                }
                MouseEventKind::ScrollDown => {
                    if over_terminal {
                        self.focus = Focus::Terminal;
                        self.set_terminal_zoom_level(self.terminal_zoom_level.saturating_sub(1));
                    } else {
                        if self.focus == Focus::Terminal {
                            self.focus = Focus::Editor;
                        }
                        self.set_editor_zoom_level(self.zoom_level.saturating_sub(1));
                    }
                    return;
                }
                _ => {}
            }
        }

        if self.git.modal.open {
            match mouse.kind {
                MouseEventKind::ScrollUp => {
                    if contains_point(self.git.modal.geometry.files_area, col, row) {
                        self.git.modal_move_up(&self.workspace_root);
                    } else {
                        self.git.modal_scroll_diff(-4);
                    }
                }
                MouseEventKind::ScrollDown => {
                    if contains_point(self.git.modal.geometry.files_area, col, row) {
                        self.git.modal_move_down(&self.workspace_root);
                    } else {
                        self.git.modal_scroll_diff(4);
                    }
                }
                MouseEventKind::Down(MouseButton::Left) => {
                    if !contains_point(self.git.modal.geometry.modal_area, col, row) {
                        self.git.close_diff_modal();
                    } else if contains_point(self.git.modal.geometry.files_area, col, row) {
                        let inner_y = self.git.modal.geometry.files_area.y + 1;
                        if row >= inner_y {
                            let rel_row = (row - inner_y) as usize;
                            if self.git.modal.tab == GitDiffTab::History {
                                let idx = self.git.modal.commits_scroll + rel_row;
                                if idx < self.git.modal.commits.len() {
                                    self.git.modal.selected_commit = idx;
                                    self.git.modal.diff_scroll = 0;
                                    self.git.reload_modal_content(&self.workspace_root);
                                }
                            } else {
                                let idx = self.git.modal.files_scroll + rel_row;
                                if idx < self.git.changed_files.len() {
                                    self.git.modal_select_file(&self.workspace_root, idx);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        if self.blockchain.modal_open {
            match mouse.kind {
                MouseEventKind::ScrollUp => self.blockchain.move_up(),
                MouseEventKind::ScrollDown => self.blockchain.move_down(),
                _ => {}
            }
            return;
        }
        if self.extensions.open {
            match mouse.kind {
                MouseEventKind::ScrollUp => self.extensions.move_up(),
                MouseEventKind::ScrollDown => self.extensions.move_down(),
                _ => {}
            }
            return;
        }
        if self.quick_open.open {
            match mouse.kind {
                MouseEventKind::ScrollUp => self.quick_open.move_up(),
                MouseEventKind::ScrollDown => self.quick_open.move_down(),
                _ => {}
            }
            return;
        }
        if self.palette.open.is_some() {
            let is_theme_picker = self.palette.open == Some(OverlayKind::ThemePicker);
            let is_icon_picker = self.palette.open == Some(OverlayKind::IconThemePicker);
            let is_browser = matches!(
                self.palette.open,
                Some(OverlayKind::OpenFile | OverlayKind::OpenFolder)
            );
            match mouse.kind {
                MouseEventKind::ScrollUp => {
                    self.palette.move_up();
                    if is_theme_picker {
                        self.preview_selected_theme();
                    } else if is_icon_picker {
                        self.preview_selected_icon_theme();
                    }
                }
                MouseEventKind::ScrollDown => {
                    self.palette.move_down();
                    if is_theme_picker {
                        self.preview_selected_theme();
                    } else if is_icon_picker {
                        self.preview_selected_icon_theme();
                    }
                }
                MouseEventKind::Down(MouseButton::Left) if is_theme_picker => {
                    if contains_point(self.palette.list_area, col, row) {
                        let rel = (row - self.palette.list_area.y) as usize;
                        let idx = self.palette.scroll + rel;
                        if idx < self.palette.filtered_themes.len() {
                            self.palette.selected = idx;
                            self.confirm_selected_theme();
                        }
                    } else if !contains_point(self.palette.modal_area, col, row) {
                        self.cancel_theme_picker();
                    }
                }
                MouseEventKind::Down(MouseButton::Left) if is_icon_picker => {
                    if contains_point(self.palette.list_area, col, row) {
                        let rel = (row - self.palette.list_area.y) as usize;
                        let idx = self.palette.scroll + rel;
                        if idx < self.palette.filtered_icon_themes.len() {
                            self.palette.selected = idx;
                            self.confirm_selected_icon_theme();
                        }
                    } else if !contains_point(self.palette.modal_area, col, row) {
                        self.cancel_icon_theme_picker();
                    }
                }
                MouseEventKind::Down(MouseButton::Left) if is_browser => {
                    if contains_point(self.palette.browser_confirm_btn_rect, col, row) {
                        if let Some(sel) = self.palette.browser_confirm_current_folder() {
                            self.apply_browser_selection(sel);
                        }
                    } else if contains_point(self.palette.list_area, col, row) {
                        let rel = (row - self.palette.list_area.y) as usize;
                        let idx = self.palette.scroll + rel;
                        if idx < self.palette.browser_entries.len() {
                            self.palette.selected = idx;
                            if let Some(sel) = self.palette.browser_activate_selected() {
                                self.apply_browser_selection(sel);
                            }
                        }
                    } else if !contains_point(self.palette.modal_area, col, row) {
                        self.palette.close();
                    }
                }
                _ => {}
            }
            return;
        }

        // Active right-click context menu intercepts clicks, hover, and scroll.
        if self.context_menu.is_some() {
            match mouse.kind {
                MouseEventKind::Moved => {
                    if let Some(menu) = &mut self.context_menu {
                        menu.hover_at(col, row);
                    }
                    return;
                }
                MouseEventKind::ScrollUp => {
                    if let Some(menu) = &mut self.context_menu {
                        menu.move_up();
                    }
                    return;
                }
                MouseEventKind::ScrollDown => {
                    if let Some(menu) = &mut self.context_menu {
                        menu.move_down();
                    }
                    return;
                }
                MouseEventKind::Down(MouseButton::Left) => {
                    let hit_action = self.context_menu.as_ref().and_then(|menu| {
                        menu.item_index_at(col, row).and_then(|idx| {
                            let mut clone = menu.clone();
                            clone.selected = idx;
                            clone.selected_action()
                        })
                    });
                    let inside_menu = self
                        .context_menu
                        .as_ref()
                        .is_some_and(|menu| contains_point(menu.menu_rect, col, row));
                    if let Some(action) = hit_action {
                        self.context_menu = None;
                        self.execute_context_menu_action(action);
                    } else if !inside_menu {
                        self.context_menu = None;
                    }
                    return;
                }
                MouseEventKind::Down(MouseButton::Right) => {
                    // Close current menu and fall through so right-clicking elsewhere reopens it cleanly.
                    self.context_menu = None;
                }
                _ => return,
            }
        }

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.dragging_editor = false;
                self.dragging_h_scrollbar = false;

                // 0. Always-clickable `[× Quit]` button on Tab Bar / Welcome Screen.
                if contains_point(self.editor.geometry.quit_button_rect, col, row) {
                    self.dispatch(Action::Quit);
                    return;
                }

                // 0b. Clickable Mode pill on Status Bar -> toggles Standard / Blockchain Mode.
                if contains_point(self.status_geom.mode_rect, col, row) {
                    self.dispatch(Action::ToggleBlockchainMode);
                    return;
                }

                // 0b2. Clickable Git branch pill on Status Bar -> opens GitLens & Diff Viewer.
                if contains_point(self.status_geom.git_rect, col, row) {
                    self.dispatch(Action::OpenGitDiff);
                    return;
                }

                // 0c. Clickable Diagnostics badge on Status Bar -> opens Problems panel.
                if contains_point(self.status_geom.problems_rect, col, row) {
                    self.dispatch(Action::ToggleProblems);
                    return;
                }

                // 0d. Clickable Zoom pill on Status Bar -> resets Zoom to 100%.
                if contains_point(self.status_geom.zoom_rect, col, row) {
                    self.dispatch(Action::ZoomReset);
                    return;
                }

                // 0e. Clickable Theme pill on Status Bar -> opens Theme Selector menu.
                if contains_point(self.status_geom.theme_rect, col, row) {
                    self.dispatch(Action::OpenThemePicker);
                    return;
                }

                // 0f. Dragging right border of Explorer / Tasks sidebar resizes its width smoothly!
                if self.explorer.visible
                    && (contains_point(self.explorer.geometry.resize_border_rect, col, row)
                        || contains_point(self.tasks.geometry.resize_border_rect, col, row))
                {
                    self.resizing_sidebar = true;
                    return;
                }

                // 1. Activity Bar icons.
                for &(rect, icon) in &self.explorer.geometry.activity_hits.clone() {
                    if contains_point(rect, col, row) {
                        match icon {
                            ActivityIcon::Explorer => {
                                if self.explorer.visible && self.sidebar_view == SidebarView::Tasks
                                {
                                    self.sidebar_view = SidebarView::Explorer;
                                    self.focus = Focus::Explorer;
                                } else {
                                    self.sidebar_view = SidebarView::Explorer;
                                    self.dispatch(Action::ToggleSidebar);
                                }
                            }
                            ActivityIcon::Tasks => self.dispatch(Action::ToggleTasks),
                            ActivityIcon::Search => self.dispatch(Action::OpenGlobalSearch),
                            ActivityIcon::Git => self.dispatch(Action::OpenGitDiff),
                            ActivityIcon::Extensions => self.dispatch(Action::OpenExtensions),
                            ActivityIcon::Problems => self.dispatch(Action::ToggleProblems),
                            ActivityIcon::Blockchain => self.dispatch(Action::OpenBlockchainPanel),
                            ActivityIcon::CommandPalette => {
                                self.dispatch(Action::OpenCommandPalette)
                            }
                            ActivityIcon::Terminal => self.dispatch(Action::ToggleTerminal),
                            ActivityIcon::Theme => self.dispatch(Action::OpenThemePicker),
                            ActivityIcon::Help => self.dispatch(Action::OpenShortcutsHelp),
                            ActivityIcon::Quit => self.dispatch(Action::Quit),
                        }
                        return;
                    }
                }

                // 2. Sidebar Explorer / Tasks toolbar buttons & list.
                if self.explorer.visible && self.sidebar_view == SidebarView::Tasks {
                    if contains_point(self.tasks.geometry.new_btn_rect, col, row) {
                        self.focus = Focus::Tasks;
                        self.tasks.start_new_task();
                        return;
                    }
                    if contains_point(self.tasks.geometry.filter_btn_rect, col, row) {
                        self.focus = Focus::Tasks;
                        self.tasks.cycle_filter();
                        return;
                    }
                    if contains_point(self.tasks.geometry.commit_btn_rect, col, row) {
                        self.focus = Focus::Tasks;
                        self.tasks.start_attach_commit(&self.workspace_root);
                        return;
                    }
                    if contains_point(self.tasks.geometry.delete_btn_rect, col, row) {
                        self.focus = Focus::Tasks;
                        if let Some(task) = self.tasks.selected_task().cloned() {
                            match self.tasks.delete_task(task.id) {
                                Ok(()) => self.status.notify("Task deleted", ToastKind::Info),
                                Err(e) => self.status.notify(e, ToastKind::Error),
                            }
                        }
                        return;
                    }
                    for &(hit_rect, prio) in &self.tasks.geometry.prompt_priority_hits.clone() {
                        if contains_point(hit_rect, col, row) {
                            self.focus = Focus::Tasks;
                            if let Some(
                                TaskPrompt::NewTask { priority, .. }
                                | TaskPrompt::EditTask { priority, .. },
                            ) = &mut self.tasks.prompt
                            {
                                *priority = prio;
                            }
                            return;
                        }
                    }
                    let prompt_rect = self.tasks.geometry.prompt_text_area;
                    if contains_point(prompt_rect, col, row)
                        && let Some(
                            prompt @ (TaskPrompt::NewTask { .. } | TaskPrompt::EditTask { .. }),
                        ) = &mut self.tasks.prompt
                    {
                        self.focus = Focus::Tasks;
                        let rel_row =
                            self.tasks.geometry.prompt_scroll + (row - prompt_rect.y) as usize;
                        let rel_col = (col - prompt_rect.x) as usize;
                        let wrap_w = self.tasks.geometry.prompt_inner_width.max(1);
                        prompt.set_cursor_at_visual(wrap_w, rel_row, rel_col);
                        return;
                    }
                    for &(hit_rect, idx) in &self.tasks.geometry.commit_picker_hits.clone() {
                        if contains_point(hit_rect, col, row) {
                            if let Some(TaskPrompt::AttachCommit {
                                task_id, commits, ..
                            }) = self.tasks.prompt.take()
                                && let Some((hash, subj)) = commits.get(idx)
                            {
                                match self.tasks.attach_commit(task_id, hash, subj) {
                                    Ok(()) => self.status.notify(
                                        if hash.is_empty() {
                                            "Commit detached".to_string()
                                        } else {
                                            format!("Attached commit {hash} ✓")
                                        },
                                        ToastKind::Success,
                                    ),
                                    Err(e) => self.status.notify(e, ToastKind::Error),
                                }
                            }
                            return;
                        }
                    }
                    for hit in self.tasks.geometry.row_hits.clone() {
                        if contains_point(hit.check_rect, col, row) {
                            self.focus = Focus::Tasks;
                            self.tasks.select_by_id(hit.task_id);
                            if let Ok(done) = self.tasks.toggle_done(hit.task_id) {
                                self.status.notify(
                                    if done {
                                        "Task completed ✓"
                                    } else {
                                        "Task reopened"
                                    },
                                    ToastKind::Success,
                                );
                            }
                            return;
                        }
                        if contains_point(hit.delete_rect, col, row) {
                            self.focus = Focus::Tasks;
                            if let Ok(()) = self.tasks.delete_task(hit.task_id) {
                                self.status.notify("Task deleted", ToastKind::Info);
                            }
                            return;
                        }
                        if contains_point(hit.priority_rect, col, row) {
                            self.focus = Focus::Tasks;
                            self.tasks.select_by_id(hit.task_id);
                            match self.tasks.cycle_priority(hit.task_id) {
                                Ok(prio) => self.status.notify(
                                    format!("Prioridad: {}", prio.label()),
                                    ToastKind::Info,
                                ),
                                Err(e) => self.status.notify(e, ToastKind::Error),
                            }
                            return;
                        }
                        if contains_point(hit.commit_rect, col, row) {
                            self.focus = Focus::Tasks;
                            self.tasks.select_by_id(hit.task_id);
                            self.tasks.start_attach_commit(&self.workspace_root);
                            return;
                        }
                        if contains_point(hit.row_rect, col, row) {
                            self.focus = Focus::Tasks;
                            let clicks = self.record_click(col, row);
                            self.tasks.select_by_id(hit.task_id);
                            if clicks >= 2
                                && let Ok(done) = self.tasks.toggle_done(hit.task_id)
                            {
                                self.status.notify(
                                    if done {
                                        "Task completed ✓"
                                    } else {
                                        "Task reopened"
                                    },
                                    ToastKind::Success,
                                );
                            }
                            return;
                        }
                    }
                    if contains_point(self.tasks.geometry.sidebar_area, col, row) {
                        self.focus = Focus::Tasks;
                        return;
                    }
                } else if self.explorer.visible {
                    if contains_point(self.explorer.geometry.open_folder_btn_rect, col, row) {
                        self.dispatch(Action::OpenFolderDialog);
                        return;
                    }
                    if contains_point(self.explorer.geometry.open_file_btn_rect, col, row) {
                        self.dispatch(Action::OpenFileDialog);
                        return;
                    }
                    if contains_point(self.explorer.geometry.new_file_btn_rect, col, row) {
                        self.focus = Focus::Explorer;
                        self.explorer.start_new_file();
                        return;
                    }
                    if contains_point(self.explorer.geometry.new_folder_btn_rect, col, row) {
                        self.focus = Focus::Explorer;
                        self.explorer.start_new_folder();
                        return;
                    }
                    if contains_point(self.explorer.geometry.list_area, col, row) {
                        self.focus = Focus::Explorer;
                        let rel_row = (row - self.explorer.geometry.list_area.y) as usize;
                        let idx = self.explorer.scroll + rel_row;
                        if idx < self.explorer.entries.len() {
                            self.explorer.selected = idx;
                            if let Some(path) = self.explorer.activate_selected() {
                                self.open_file(&path, None);
                            }
                        }
                        return;
                    }
                }

                // 3. Bottom Dock (Terminal with +New / Alias / Kill / Session list, or Problems).
                if self.bottom_panel != BottomPanelMode::Hidden
                    && contains_point(self.bottom_area, col, row)
                {
                    match self.bottom_panel {
                        BottomPanelMode::Terminal => {
                            self.focus = Focus::Terminal;
                            if contains_point(self.terminal.geometry.copy_btn_rect, col, row) {
                                self.copy_terminal_selection();
                                return;
                            }
                            if contains_point(self.terminal.geometry.zoom_btn_rect, col, row) {
                                self.set_terminal_zoom_level(0);
                                return;
                            }
                            if contains_point(self.terminal.geometry.new_btn_rect, col, row) {
                                self.dispatch(Action::NewTerminal);
                                return;
                            }
                            if contains_point(self.terminal.geometry.rename_btn_rect, col, row) {
                                self.dispatch(Action::RenameTerminal);
                                return;
                            }
                            if contains_point(self.terminal.geometry.kill_btn_rect, col, row) {
                                let idx = self.terminal.active;
                                if !self.terminal.close_session(idx) {
                                    self.bottom_panel = BottomPanelMode::Hidden;
                                    self.terminal.visible = false;
                                    self.focus = Focus::Editor;
                                }
                                return;
                            }
                            for &(row_rect, close_rect, idx) in
                                &self.terminal.geometry.session_hits.clone()
                            {
                                if contains_point(close_rect, col, row) {
                                    if !self.terminal.close_session(idx) {
                                        self.bottom_panel = BottomPanelMode::Hidden;
                                        self.terminal.visible = false;
                                        self.focus = Focus::Editor;
                                    }
                                    return;
                                }
                                if contains_point(row_rect, col, row) {
                                    self.terminal.select_session(idx);
                                    return;
                                }
                            }
                            let pty = self.terminal.geometry.pty_area;
                            if contains_point(pty, col, row) {
                                let rel_row = row - pty.y;
                                let rel_col = col - pty.x;
                                let click_count = self.record_click(col, row);
                                match click_count {
                                    2 => {
                                        self.terminal.select_word_at(rel_row, rel_col);
                                        self.dragging_terminal = false;
                                    }
                                    3 => {
                                        self.terminal.select_line_at(rel_row);
                                        self.dragging_terminal = false;
                                    }
                                    _ => {
                                        self.terminal.begin_mouse_selection(rel_row, rel_col);
                                        self.dragging_terminal = true;
                                    }
                                }
                                return;
                            }
                        }
                        BottomPanelMode::Problems => {
                            self.focus = Focus::Problems;
                            if contains_point(self.diagnostics.list_area, col, row) {
                                let rel = (row - self.diagnostics.list_area.y) as usize;
                                let idx = self.diagnostics.scroll + rel;
                                if let Some(diag) = self.diagnostics.items.get(idx).cloned() {
                                    self.diagnostics.selected = idx;
                                    self.open_file(&diag.path, Some(diag.line + 1));
                                    if let Some(doc) = self.editor.active_doc_mut() {
                                        doc.cursor.col =
                                            diag.col.min(doc.line_len(doc.cursor.line));
                                    }
                                }
                            }
                        }
                        BottomPanelMode::Hidden => {}
                    }
                    return;
                }

                // 4. Editor Tab Bar.
                if contains_point(self.editor.geometry.tab_bar_area, col, row) {
                    self.focus = Focus::Editor;
                    for hit in self.editor.geometry.tab_hits.clone() {
                        if contains_point(hit.close_rect, col, row) {
                            self.close_tab_at(hit.tab_index);
                            return;
                        }
                        if contains_point(hit.full_rect, col, row) {
                            if self.editor.active != hit.tab_index {
                                self.record_nav_location();
                                self.editor.active = hit.tab_index;
                            }
                            return;
                        }
                    }
                    return;
                }

                // 5. Welcome Screen clickable actions.
                if self.editor.docs.is_empty() {
                    for &(rect, action) in &self.editor.geometry.welcome_actions.clone() {
                        if contains_point(rect, col, row) {
                            match action {
                                WelcomeAction::OpenFolder => {
                                    self.dispatch(Action::OpenFolderDialog)
                                }
                                WelcomeAction::OpenFile => self.dispatch(Action::OpenFileDialog),
                                WelcomeAction::QuickOpen => self.dispatch(Action::OpenQuickOpen),
                                WelcomeAction::CommandPalette => {
                                    self.dispatch(Action::OpenCommandPalette)
                                }
                                WelcomeAction::GlobalSearch => {
                                    self.dispatch(Action::OpenGlobalSearch)
                                }
                                WelcomeAction::NewFile => self.dispatch(Action::NewFile),
                                WelcomeAction::ToggleTerminal => {
                                    self.dispatch(Action::ToggleTerminal)
                                }
                            }
                            return;
                        }
                    }
                }

                // 5b. Clicking secondary split pane focuses it immediately.
                if self.editor.split_open
                    && contains_point(self.editor.geometry.secondary_area, col, row)
                {
                    self.focus = Focus::Editor;
                    self.editor.focus_other_split();
                    return;
                }

                // 5c. Core Media Viewer clickable toolbar & canvas controls.
                if let Some(active_path) = self
                    .editor
                    .active_doc()
                    .filter(|d| d.media_preview)
                    .and_then(|d| d.path.clone())
                    && contains_point(self.editor.geometry.text_area, col, row)
                {
                    self.focus = Focus::Editor;
                    if self.handle_media_viewer_click(&active_path, col, row) {
                        return;
                    }
                    return;
                }

                // 5d. Horizontal scrollbar click/drag.
                if contains_point(self.editor.geometry.h_scrollbar_rect, col, row) {
                    self.focus = Focus::Editor;
                    self.dragging_h_scrollbar = true;
                    self.scrub_h_scrollbar(col);
                    return;
                }

                // 6. Editor code canvas click (Ctrl+Click = LSP Go to Definition, Alt+Click = Multi-Cursor, Gutter = Git Diff).
                if contains_point(self.editor.geometry.text_area, col, row) {
                    if self.editor.geometry.h_scrollbar_rect.width > 0
                        && row == self.editor.geometry.h_scrollbar_rect.y
                    {
                        return;
                    }
                    self.focus = Focus::Editor;
                    self.lsp.close_popups();
                    let click_count = self.record_click(col, row);
                    let shift = mouse.modifiers.contains(KeyModifiers::SHIFT);
                    let ctrl = mouse.modifiers.contains(KeyModifiers::CONTROL);
                    let alt = mouse.modifiers.contains(KeyModifiers::ALT);
                    let (target_line, target_col) = self.screen_to_doc_pos(col, row);

                    if col < self.editor.geometry.text_area.x + 2
                        && self
                            .editor
                            .active_doc()
                            .is_some_and(|d| d.git_diffs.contains_key(&target_line))
                    {
                        self.dispatch(Action::OpenFileGitDiff);
                        return;
                    }

                    let prev_nav = if !alt && !ctrl {
                        self.editor.active_doc().and_then(|d| {
                            if d.cursor.line.abs_diff(target_line) > 15 {
                                Some(NavLocation {
                                    path: d.path.clone()?,
                                    line: d.cursor.line,
                                    col: d.cursor.col,
                                })
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    };
                    if let Some(loc) = prev_nav {
                        self.nav_history.record(loc);
                    }

                    if let Some(doc) = self.editor.active_doc_mut() {
                        if alt {
                            doc.add_cursor_at(target_line, target_col);
                            return;
                        }
                        if ctrl {
                            doc.set_cursor_from_click(target_line, target_col, false);
                            self.dispatch(Action::GoToDefinition);
                            return;
                        }
                        match click_count {
                            2 => {
                                doc.set_cursor_from_click(target_line, target_col, false);
                                doc.select_word_at_cursor();
                            }
                            3 => {
                                doc.select_line(target_line);
                            }
                            _ => {
                                doc.set_cursor_from_click(target_line, target_col, shift);
                                self.dragging_editor = true;
                            }
                        }
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                if self.explorer.visible
                    && contains_point(self.explorer.geometry.sidebar_area, col, row)
                {
                    self.focus = Focus::Explorer;
                    let target_is_dir =
                        if contains_point(self.explorer.geometry.list_area, col, row) {
                            let rel_row = (row - self.explorer.geometry.list_area.y) as usize;
                            let idx = self.explorer.scroll + rel_row;
                            if idx < self.explorer.entries.len() {
                                self.explorer.selected = idx;
                                Some(self.explorer.entries[idx].is_dir)
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                    let has_clip = self.explorer.has_clipboard();
                    self.context_menu = Some(ContextMenuState::for_explorer(
                        col,
                        row,
                        target_is_dir,
                        has_clip,
                    ));
                    return;
                }

                if self.bottom_panel == BottomPanelMode::Terminal
                    && contains_point(self.terminal.geometry.pty_area, col, row)
                {
                    self.focus = Focus::Terminal;
                    let has_sel = self.terminal.has_selection();
                    self.context_menu = Some(ContextMenuState::for_terminal(col, row, has_sel));
                    return;
                }

                if contains_point(self.editor.geometry.text_area, col, row)
                    && self.editor.active_doc().is_some_and(|d| !d.media_preview)
                {
                    self.focus = Focus::Editor;
                    self.lsp.close_popups();
                    let has_selection = self
                        .editor
                        .active_doc()
                        .is_some_and(|d| d.selection_range().is_some());
                    if !has_selection {
                        let (target_line, target_col) = self.screen_to_doc_pos(col, row);
                        if let Some(doc) = self.editor.active_doc_mut() {
                            doc.set_cursor_from_click(target_line, target_col, false);
                        }
                    }
                    let web3_ctx = self.editor_web3_context_at_cursor();
                    self.context_menu = Some(ContextMenuState::for_editor(
                        col,
                        row,
                        has_selection,
                        web3_ctx,
                    ));
                }
            }
            MouseEventKind::Down(MouseButton::Middle) => {
                if contains_point(self.editor.geometry.tab_bar_area, col, row) {
                    for hit in self.editor.geometry.tab_hits.clone() {
                        if contains_point(hit.full_rect, col, row) {
                            self.close_tab_at(hit.tab_index);
                            return;
                        }
                    }
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if self.resizing_sidebar {
                    let new_w = col.saturating_sub(ACTIVITY_BAR_WIDTH).clamp(16, 64);
                    self.explorer.set_width(new_w);
                    return;
                }
                if self.dragging_terminal {
                    let pty = self.terminal.geometry.pty_area;
                    if pty.width > 0 && pty.height > 0 {
                        let clamped_col = col.clamp(pty.x, pty.x + pty.width - 1);
                        let clamped_row = row.clamp(pty.y, pty.y + pty.height - 1);
                        self.terminal
                            .update_mouse_selection(clamped_row - pty.y, clamped_col - pty.x);
                    }
                    return;
                }
                if self.dragging_h_scrollbar {
                    self.scrub_h_scrollbar(col);
                    return;
                }
                if self.dragging_editor && contains_point(self.editor.geometry.text_area, col, row)
                {
                    let (target_line, target_col) = self.screen_to_doc_pos(col, row);
                    if let Some(doc) = self.editor.active_doc_mut() {
                        doc.set_cursor_from_click(target_line, target_col, true);
                    }
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if self.resizing_sidebar {
                    self.resizing_sidebar = false;
                    self.config.explorer_width = self.explorer.width;
                    self.config.save();
                }
                if self.dragging_terminal {
                    self.dragging_terminal = false;
                    self.terminal.end_mouse_selection();
                }
                self.dragging_editor = false;
                self.dragging_h_scrollbar = false;
            }
            MouseEventKind::ScrollUp => {
                if self.explorer.visible
                    && self.sidebar_view == SidebarView::Tasks
                    && contains_point(self.tasks.geometry.sidebar_area, col, row)
                {
                    self.tasks.move_up();
                } else if self.explorer.visible
                    && contains_point(self.explorer.geometry.sidebar_area, col, row)
                {
                    for _ in 0..3 {
                        self.explorer.move_up();
                    }
                } else if self.bottom_panel == BottomPanelMode::Terminal
                    && contains_point(self.bottom_area, col, row)
                {
                    self.terminal.scroll_up(3);
                } else if self.bottom_panel == BottomPanelMode::Problems
                    && contains_point(self.bottom_area, col, row)
                {
                    self.diagnostics.move_up();
                } else if let Some(active_path) = self
                    .editor
                    .active_doc()
                    .filter(|d| d.media_preview)
                    .and_then(|d| d.path.clone())
                {
                    if let Some(entry) = self.media.get_mut(&active_path) {
                        if entry.zoom_percent.is_some() {
                            entry.pan(0, 6);
                        } else {
                            entry.zoom_in();
                        }
                    }
                } else {
                    let word_wrap = self.editor.word_wrap;
                    let max_scroll_x = self.editor.geometry.max_scroll_x;
                    let h_sb = self.editor.geometry.h_scrollbar_rect;
                    let text_area = self.editor.geometry.text_area;
                    let over_h_sb = h_sb.width > 0
                        && row == h_sb.y
                        && col >= text_area.x
                        && col < text_area.x.saturating_add(text_area.width);
                    let horizontal_wheel = mouse.modifiers.contains(KeyModifiers::SHIFT)
                        || mouse.modifiers.contains(KeyModifiers::ALT)
                        || over_h_sb;
                    if let Some(doc) = self.editor.active_doc_mut() {
                        if horizontal_wheel && !word_wrap && max_scroll_x > 0 {
                            doc.scroll_horizontal_by(-6, max_scroll_x);
                        } else {
                            doc.scroll_viewport_by(-4);
                        }
                    }
                }
            }
            MouseEventKind::ScrollDown => {
                if self.explorer.visible
                    && self.sidebar_view == SidebarView::Tasks
                    && contains_point(self.tasks.geometry.sidebar_area, col, row)
                {
                    self.tasks.move_down();
                } else if self.explorer.visible
                    && contains_point(self.explorer.geometry.sidebar_area, col, row)
                {
                    for _ in 0..3 {
                        self.explorer.move_down();
                    }
                } else if self.bottom_panel == BottomPanelMode::Terminal
                    && contains_point(self.bottom_area, col, row)
                {
                    self.terminal.scroll_down(3);
                } else if self.bottom_panel == BottomPanelMode::Problems
                    && contains_point(self.bottom_area, col, row)
                {
                    self.diagnostics.move_down();
                } else if let Some(active_path) = self
                    .editor
                    .active_doc()
                    .filter(|d| d.media_preview)
                    .and_then(|d| d.path.clone())
                {
                    if let Some(entry) = self.media.get_mut(&active_path) {
                        if entry.zoom_percent.is_some() {
                            entry.pan(0, -6);
                        } else {
                            entry.zoom_out();
                        }
                    }
                } else {
                    let word_wrap = self.editor.word_wrap;
                    let max_scroll_x = self.editor.geometry.max_scroll_x;
                    let h_sb = self.editor.geometry.h_scrollbar_rect;
                    let text_area = self.editor.geometry.text_area;
                    let over_h_sb = h_sb.width > 0
                        && row == h_sb.y
                        && col >= text_area.x
                        && col < text_area.x.saturating_add(text_area.width);
                    let horizontal_wheel = mouse.modifiers.contains(KeyModifiers::SHIFT)
                        || mouse.modifiers.contains(KeyModifiers::ALT)
                        || over_h_sb;
                    if let Some(doc) = self.editor.active_doc_mut() {
                        if horizontal_wheel && !word_wrap && max_scroll_x > 0 {
                            doc.scroll_horizontal_by(6, max_scroll_x);
                        } else {
                            doc.scroll_viewport_by(4);
                        }
                    }
                }
            }
            MouseEventKind::ScrollLeft => {
                let is_media = self.editor.active_doc().is_some_and(|d| d.media_preview);
                let word_wrap = self.editor.word_wrap;
                let max_scroll_x = self.editor.geometry.max_scroll_x;
                if !is_media
                    && !word_wrap
                    && max_scroll_x > 0
                    && let Some(doc) = self.editor.active_doc_mut()
                {
                    doc.scroll_horizontal_by(-6, max_scroll_x);
                }
            }
            MouseEventKind::ScrollRight => {
                let is_media = self.editor.active_doc().is_some_and(|d| d.media_preview);
                let word_wrap = self.editor.word_wrap;
                let max_scroll_x = self.editor.geometry.max_scroll_x;
                if !is_media
                    && !word_wrap
                    && max_scroll_x > 0
                    && let Some(doc) = self.editor.active_doc_mut()
                {
                    doc.scroll_horizontal_by(6, max_scroll_x);
                }
            }
            _ => {}
        }
    }

    fn execute_context_menu_action(&mut self, action: ContextMenuAction) {
        match action {
            ContextMenuAction::Workbench(act) => self.dispatch(act),
            ContextMenuAction::TerminalCopy => {
                self.copy_terminal_selection();
            }
            ContextMenuAction::TerminalPaste => {
                let text = self.clipboard.get_text();
                if !text.is_empty() {
                    self.terminal.paste_text(&text);
                }
            }
            ContextMenuAction::TerminalClearSelection => {
                self.terminal.clear_selection();
            }
            ContextMenuAction::TerminalNew => self.dispatch(Action::NewTerminal),
            ContextMenuAction::TerminalRename => self.dispatch(Action::RenameTerminal),
            ContextMenuAction::ExplorerOpenOrToggle => {
                if let Some(path) = self.explorer.activate_selected() {
                    self.open_file(&path, None);
                }
            }
            ContextMenuAction::ExplorerNewFile => {
                self.focus = Focus::Explorer;
                self.explorer.start_new_file();
            }
            ContextMenuAction::ExplorerNewFolder => {
                self.focus = Focus::Explorer;
                self.explorer.start_new_folder();
            }
            ContextMenuAction::ExplorerCut => {
                if let Some(name) = self.explorer.cut_selected() {
                    self.status.notify(
                        format!("Cut '{name}' — Paste in target folder"),
                        ToastKind::Info,
                    );
                }
            }
            ContextMenuAction::ExplorerCopy => {
                if let Some(name) = self.explorer.copy_selected() {
                    self.status.notify(
                        format!("Copied '{name}' — Paste in target folder"),
                        ToastKind::Info,
                    );
                }
            }
            ContextMenuAction::ExplorerPaste | ContextMenuAction::ExplorerPasteRoot => {
                let into_root = matches!(action, ContextMenuAction::ExplorerPasteRoot);
                let old_canon = self
                    .explorer
                    .clipboard
                    .as_ref()
                    .and_then(|c| c.path.canonicalize().ok());
                match self.explorer.paste_clipboard(into_root) {
                    Ok((msg, moved)) => {
                        if let Some((old_path, new_path)) = moved {
                            self.sync_moved_open_tabs(&old_path, old_canon.as_deref(), &new_path);
                        }
                        if !msg.is_empty() {
                            self.status.notify(msg, ToastKind::Success);
                        }
                        self.git.refresh_workspace(&self.workspace_root);
                    }
                    Err(e) => self.status.notify(e.to_string(), ToastKind::Error),
                }
            }
            ContextMenuAction::ExplorerDuplicate => match self.explorer.duplicate_selected() {
                Ok(Some(msg)) => {
                    self.status.notify(msg, ToastKind::Success);
                    self.git.refresh_workspace(&self.workspace_root);
                }
                Ok(None) => {}
                Err(e) => self.status.notify(e.to_string(), ToastKind::Error),
            },
            ContextMenuAction::ExplorerRename => {
                self.focus = Focus::Explorer;
                self.explorer.start_rename();
            }
            ContextMenuAction::ExplorerDelete => {
                self.focus = Focus::Explorer;
                self.explorer.start_delete();
            }
            ContextMenuAction::ExplorerCopyPath => {
                if let Some(entry) = self.explorer.selected_entry() {
                    let text = entry.path.to_string_lossy().into_owned();
                    self.clipboard.set_text(&text);
                    self.status.notify("Copied path ✓", ToastKind::Success);
                }
            }
            ContextMenuAction::ExplorerCopyRelativePath => {
                if let Some(entry) = self.explorer.selected_entry() {
                    let rel = entry
                        .path
                        .strip_prefix(&self.workspace_root)
                        .unwrap_or(&entry.path);
                    let text = rel.to_string_lossy().into_owned();
                    self.clipboard.set_text(&text);
                    self.status
                        .notify("Copied relative path ✓", ToastKind::Success);
                }
            }
            ContextMenuAction::ExplorerRefresh => self.dispatch(Action::RefreshExplorer),
        }
    }

    fn sync_moved_open_tabs(&mut self, old_path: &Path, old_canon: Option<&Path>, new_path: &Path) {
        let new_title = new_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled")
            .to_string();
        for doc in &mut self.editor.docs {
            let matches = doc
                .path
                .as_ref()
                .is_some_and(|p| *p == old_path || old_canon.is_some_and(|oc| oc == p));
            if matches {
                doc.path = Some(new_path.to_path_buf());
                doc.title = new_title.clone();
            }
        }
    }

    fn editor_web3_context_at_cursor(&self) -> EditorWeb3Context {
        let Some(doc) = self.editor.active_doc() else {
            return EditorWeb3Context::default();
        };
        let Some(path) = doc.path.as_deref() else {
            return EditorWeb3Context::default();
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if !matches!(ext.as_str(), "sol" | "rs" | "ts" | "js") {
            return EditorWeb3Context::default();
        }
        let line = doc.cursor.line;
        let has_quick_fix = self.blockchain.finding_at(path, line).is_some();
        let has_selector = self.blockchain.signature_at(path, line).is_some();
        let can_auto_pack =
            ext == "sol"
                && self.blockchain.layouts.iter().any(|l| {
                    l.optimization_hint.is_some() && l.path.file_name() == path.file_name()
                });
        let has_test = ext == "sol"
            || (ext == "rs" && self.blockchain.is_web3())
            || (matches!(ext.as_str(), "ts" | "js") && path.to_string_lossy().contains("test"));
        EditorWeb3Context {
            has_quick_fix,
            can_auto_pack,
            has_selector,
            has_test,
        }
    }

    fn apply_web3_quick_fix_at_cursor(&mut self) {
        let Some((path, line)) = self
            .editor
            .active_doc()
            .and_then(|d| d.path.clone().map(|p| (p, d.cursor.line)))
        else {
            self.status.notify(
                "Open a .rs or .sol file to run Web3 Quick-Fix",
                ToastKind::Info,
            );
            return;
        };

        // Ensure fresh findings even if user is in Standard Mode.
        if let Some(doc) = self.editor.active_doc() {
            let content = doc.rope.to_string();
            let (file_findings, _, _) =
                crate::features::blockchain::analyzer::analyze_source_full(&path, &content);
            if let Some(finding) = file_findings.into_iter().find(|f| f.line == line)
                && let Some(doc_mut) = self.editor.active_doc_mut()
                && let Some(msg) = apply_web3_quick_fix(doc_mut, line, &finding.rule_id)
            {
                self.status.notify(msg, ToastKind::Success);
                return;
            }
        }

        // Fallback on Solidity files: try Auto-Pack Storage if cursor is inside an unoptimized contract.
        if path.extension().and_then(|e| e.to_str()) == Some("sol")
            && let Some(doc_mut) = self.editor.active_doc_mut()
            && let Some(msg) = auto_pack_solidity_storage(doc_mut, line)
        {
            self.status.notify(msg, ToastKind::Success);
            return;
        }

        self.status.notify(
            "No automatic Web3 Quick-Fix available on this line",
            ToastKind::Info,
        );
    }

    fn apply_solidity_auto_pack(&mut self) {
        let Some(doc) = self.editor.active_doc_mut() else {
            return;
        };
        let line = doc.cursor.line;
        if let Some(msg) = auto_pack_solidity_storage(doc, line) {
            self.status.notify(msg, ToastKind::Success);
        } else {
            self.status.notify(
                "Solidity storage slots are already optimally packed ✓",
                ToastKind::Info,
            );
        }
    }

    fn copy_web3_selector_at_cursor(&mut self) {
        let Some((path, line, content)) = self.editor.active_doc().and_then(|d| {
            d.path
                .clone()
                .map(|p| (p, d.cursor.line, d.rope.to_string()))
        }) else {
            return;
        };
        let (_, _, sigs) =
            crate::features::blockchain::analyzer::analyze_source_full(&path, &content);
        if let Some(sig) = sigs.into_iter().find(|s| s.line == line) {
            let to_copy = if sig.chain == "Solana/Anchor" {
                format!("{} {}", sig.hex_id, sig.bytes_preview)
            } else {
                sig.hex_id.clone()
            };
            self.clipboard.set_text(&to_copy);
            self.status.notify(
                format!("Copied `{}` ({}) ✓", sig.hex_id, sig.canonical_signature),
                ToastKind::Success,
            );
        } else {
            self.status.notify(
                "Place cursor on a Solidity function/error/event or Anchor ix/account",
                ToastKind::Info,
            );
        }
    }

    fn run_web3_test_at_cursor(&mut self) {
        let Some((path, line, lines)) = self.editor.active_doc().and_then(|d| {
            let p = d.path.clone()?;
            let all: Vec<String> = (0..d.line_count())
                .map(|i| d.rope.line(i).to_string())
                .collect();
            Some((p, d.cursor.line, all))
        }) else {
            self.status.notify(
                "Open a test file (.t.sol / .rs / .ts) to run Web3 test",
                ToastKind::Info,
            );
            return;
        };

        let Some(target) = detect_test_at_cursor(&path, &lines, line) else {
            self.status
                .notify("No Web3 test detected in this file", ToastKind::Info);
            return;
        };

        self.bottom_panel = BottomPanelMode::Terminal;
        self.terminal.visible = true;
        self.focus = Focus::Terminal;
        match self.terminal.run_command_in_alias(
            &self.workspace_root,
            self.terminal.height.saturating_sub(2).max(6),
            100,
            target.runner_alias,
            &target.command,
        ) {
            Ok(()) => {
                if target.is_forge {
                    let filter = target
                        .command
                        .split("--match-test ")
                        .nth(1)
                        .and_then(|rest| rest.split_whitespace().next())
                        .map(ToString::to_string);
                    self.blockchain
                        .trigger_forge_gas_refresh(&self.workspace_root, filter);
                }
                self.status
                    .notify(format!("Running {} ▶", target.label), ToastKind::Success);
            }
            Err(e) => {
                self.status.notify(
                    format!("Could not start test terminal: {e}"),
                    ToastKind::Error,
                );
            }
        }
    }

    fn apply_browser_selection(&mut self, selection: BrowserSelection) {
        match selection {
            BrowserSelection::OpenFile(path) => {
                self.open_file(&path, None);
                self.focus = Focus::Editor;
            }
            BrowserSelection::OpenFolder(dir) => {
                self.switch_workspace(dir);
            }
        }
    }

    fn switch_workspace(&mut self, dir: PathBuf) {
        let canonical = dir.canonicalize().unwrap_or(dir);
        if !canonical.is_dir() {
            self.status
                .notify("Selected path is not a directory", ToastKind::Error);
            return;
        }
        let width = self.explorer.width;
        self.workspace_root = canonical.clone();
        self.explorer = ExplorerState::new(canonical.clone());
        self.explorer.set_width(width);
        self.explorer.visible = true;
        self.git = GitState::refresh(&canonical);
        self.tasks.set_workspace(&canonical);
        self.lsp = LspManager::new();
        self.diagnostics = DiagnosticsState::new();
        if self.blockchain.is_web3() {
            self.blockchain.analyze_workspace(&canonical);
        }
        let name = canonical
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("/");
        self.status
            .notify(format!("Opened folder: {name} ✓"), ToastKind::Success);
    }

    fn copy_terminal_selection(&mut self) -> bool {
        if let Some(text) = self.terminal.selected_text() {
            let count = text.chars().count();
            self.clipboard.set_text(&text);
            self.terminal.clear_selection();
            self.status.notify(
                format!("Copied {count} chars from terminal ✓"),
                ToastKind::Success,
            );
            return true;
        }
        false
    }

    fn record_click(&mut self, col: u16, row: u16) -> u8 {
        let now = Instant::now();
        let count = if let Some((prev_t, pc, pr, prev_n)) = self.last_click
            && now.duration_since(prev_t) <= Duration::from_millis(400)
            && pc == col
            && pr == row
        {
            if prev_n >= 3 { 1 } else { prev_n + 1 }
        } else {
            1
        };
        self.last_click = Some((now, col, row, count));
        count
    }

    fn screen_to_doc_pos(&self, col: u16, row: u16) -> (usize, usize) {
        let area = self.editor.geometry.text_area;
        let gutter = self.editor.geometry.gutter_width;
        let Some(doc) = self.editor.active_doc() else {
            return (0, 0);
        };
        let rel_row = row.saturating_sub(area.y) as usize;
        let rel_col = col.saturating_sub(area.x + gutter) as usize;
        if let Some(&(doc_line, start_col)) = self.editor.geometry.row_map.get(rel_row) {
            return (doc_line, start_col + rel_col);
        }
        (doc.scroll_y + rel_row, doc.scroll_x + rel_col)
    }

    fn scrub_h_scrollbar(&mut self, col: u16) {
        let rect = self.editor.geometry.h_scrollbar_rect;
        let max_scroll_x = self.editor.geometry.max_scroll_x;
        if rect.width == 0 || max_scroll_x == 0 {
            return;
        }
        let rel = col.saturating_sub(rect.x) as usize;
        let denom = (rect.width as usize).saturating_sub(1);
        let target = (rel * max_scroll_x)
            .checked_div(denom)
            .unwrap_or(0)
            .min(max_scroll_x);
        if let Some(doc) = self.editor.active_doc_mut() {
            doc.set_scroll_x(target, max_scroll_x);
        }
    }

    pub fn dispatch(&mut self, action: Action) {
        match action {
            // Workbench & overlays
            Action::OpenExtensions => {
                self.palette.close();
                self.quick_open.close();
                self.blockchain.close_modal();
                self.git.close_diff_modal();
                self.extensions.open_modal();
            }
            Action::OpenGitDiff => {
                self.palette.close();
                self.quick_open.close();
                self.extensions.close();
                self.blockchain.close_modal();
                self.git.open_diff_modal(&self.workspace_root, None);
            }
            Action::OpenFileGitDiff => {
                self.palette.close();
                self.quick_open.close();
                self.extensions.close();
                self.blockchain.close_modal();
                let active_file = self.editor.active_doc().and_then(|d| d.path.clone());
                self.git
                    .open_diff_modal(&self.workspace_root, active_file.as_deref());
            }
            Action::NextGitHunk => self.jump_git_hunk(true),
            Action::PrevGitHunk => self.jump_git_hunk(false),
            Action::ToggleGitBlame => {
                self.config.git_blame = !self.config.git_blame;
                self.config.save();
                if self.config.git_blame
                    && let Some(path) = self.editor.active_doc().and_then(|d| d.path.clone())
                {
                    self.git.request_blame(&path, false);
                }
                let state = if self.config.git_blame { "ON" } else { "OFF" };
                self.status
                    .notify(format!("GitLens Inline Blame: {state}"), ToastKind::Info);
            }
            Action::ToggleBlockchainMode => {
                self.blockchain.mode = self.blockchain.mode.toggle();
                self.config.blockchain_mode = self.blockchain.is_web3();
                self.config.save();
                if self.blockchain.is_web3() {
                    self.blockchain.analyze_workspace(&self.workspace_root);
                }
                self.trigger_linter_for_active();
                self.status.notify(
                    format!("Switched to {}", self.blockchain.mode.name()),
                    ToastKind::Success,
                );
            }
            Action::OpenBlockchainPanel => {
                self.palette.close();
                self.quick_open.close();
                self.extensions.close();
                self.git.close_diff_modal();
                self.blockchain.open_modal(&self.workspace_root);
            }
            Action::ExportAuditReport => {
                self.blockchain.analyze_workspace(&self.workspace_root);
                let md = self.blockchain.export_markdown(&self.workspace_root);
                let target = self.workspace_root.join("audit-report.md");
                match std::fs::write(&target, md) {
                    Ok(()) => {
                        self.explorer.refresh();
                        self.status.notify(
                            "Exported audit-report.md in workspace root ✓",
                            ToastKind::Success,
                        );
                    }
                    Err(e) => {
                        self.status
                            .notify(format!("Export failed: {e}"), ToastKind::Error);
                    }
                }
            }
            Action::Web3QuickFix => self.apply_web3_quick_fix_at_cursor(),
            Action::Web3AutoPackStorage => self.apply_solidity_auto_pack(),
            Action::Web3CopySelector => self.copy_web3_selector_at_cursor(),
            Action::RunWeb3Test => self.run_web3_test_at_cursor(),
            Action::OpenFileDialog => {
                self.quick_open.close();
                self.extensions.close();
                self.blockchain.close_modal();
                self.git.close_diff_modal();
                self.palette.open_file_dialog(&self.workspace_root);
            }
            Action::OpenFolderDialog => {
                self.quick_open.close();
                self.extensions.close();
                self.blockchain.close_modal();
                self.git.close_diff_modal();
                self.palette.open_folder_dialog(&self.workspace_root);
            }
            Action::OpenQuickOpen => {
                self.palette.close();
                self.extensions.close();
                self.git.close_diff_modal();
                self.quick_open.open_quick_open(&self.workspace_root);
            }
            Action::OpenGlobalSearch => {
                self.palette.close();
                self.extensions.close();
                self.git.close_diff_modal();
                let seed = self
                    .editor
                    .active_doc()
                    .and_then(|d| d.selected_text())
                    .filter(|s| !s.contains('\n') && !s.is_empty());
                self.quick_open
                    .open_global_search(&self.workspace_root, seed);
            }
            Action::OpenCommandPalette => {
                self.quick_open.close();
                self.extensions.close();
                self.git.close_diff_modal();
                self.palette.open_palette();
            }
            Action::OpenThemePicker => {
                self.quick_open.close();
                self.extensions.close();
                self.blockchain.close_modal();
                self.git.close_diff_modal();
                self.theme_backup = Some((self.theme_id, self.active_theme.clone()));
                self.palette
                    .open_theme_picker(&self.active_theme.display_name);
            }
            Action::OpenIconThemePicker => {
                self.quick_open.close();
                self.extensions.close();
                self.blockchain.close_modal();
                self.git.close_diff_modal();
                self.icon_theme_backup = Some(self.active_icon_theme.clone());
                let cur_name = self
                    .active_icon_theme
                    .as_ref()
                    .map_or("Built-in nimodo Icons", |it| it.name.as_str())
                    .to_string();
                self.palette.open_icon_theme_picker(&cur_name);
            }
            Action::OpenGoToLine => {
                if self.editor.active_doc().is_some() {
                    self.quick_open.close();
                    self.extensions.close();
                    self.git.close_diff_modal();
                    self.palette.open_goto_line();
                }
            }
            Action::OpenShortcutsHelp => {
                self.quick_open.close();
                self.extensions.close();
                self.git.close_diff_modal();
                self.palette.open_shortcuts_help();
            }
            Action::OpenFind => {
                if self.editor.open_find() {
                    self.focus = Focus::Editor;
                }
            }
            Action::OpenReplace => {
                if self.editor.open_replace() {
                    self.focus = Focus::Editor;
                }
            }
            Action::ToggleSidebar => {
                if self.explorer.visible && self.sidebar_view == SidebarView::Tasks {
                    self.sidebar_view = SidebarView::Explorer;
                    self.focus = Focus::Explorer;
                } else {
                    self.sidebar_view = SidebarView::Explorer;
                    self.explorer.visible = !self.explorer.visible;
                    if !self.explorer.visible && self.focus == Focus::Explorer {
                        self.focus = Focus::Editor;
                    }
                }
            }
            Action::ToggleTasks => {
                if self.explorer.visible && self.sidebar_view == SidebarView::Tasks {
                    self.explorer.visible = false;
                    if self.focus == Focus::Tasks {
                        self.focus = Focus::Editor;
                    }
                } else {
                    self.sidebar_view = SidebarView::Tasks;
                    self.explorer.visible = true;
                    self.focus = Focus::Tasks;
                }
            }
            Action::FormatDocument => {
                self.format_active_document(true);
            }
            Action::ToggleFormatOnSave => {
                self.config.format_on_save = !self.config.format_on_save;
                self.config.save();
                self.status.notify(
                    if self.config.format_on_save {
                        "Format on Save: ON ✓"
                    } else {
                        "Format on Save: OFF"
                    },
                    ToastKind::Info,
                );
            }
            Action::ExpoStart => {
                let runner = detect_expo_runner(&self.workspace_root);
                self.run_command_in_terminal(&format!("{runner} expo start"));
            }
            Action::ExpoStartClear => {
                let runner = detect_expo_runner(&self.workspace_root);
                self.run_command_in_terminal(&format!("{runner} expo start -c"));
            }
            Action::ExpoRunAndroid => {
                let runner = detect_expo_runner(&self.workspace_root);
                self.run_command_in_terminal(&format!("{runner} expo start --android"));
            }
            Action::ExpoRunIos => {
                let runner = detect_expo_runner(&self.workspace_root);
                self.run_command_in_terminal(&format!("{runner} expo start --ios"));
            }
            Action::ExpoStartWeb => {
                let runner = detect_expo_runner(&self.workspace_root);
                self.run_command_in_terminal(&format!("{runner} expo start --web"));
            }
            Action::ExpoDoctor => {
                let diags = run_expo_doctor(&self.workspace_root);
                if diags.is_empty() {
                    self.status
                        .notify("expo-doctor: All checks passed ✓", ToastKind::Success);
                } else {
                    let count = diags.len();
                    self.diagnostics.items.retain(|d| d.source != "expo-doctor");
                    self.diagnostics.items.extend(diags);
                    self.bottom_panel = BottomPanelMode::Problems;
                    self.terminal.visible = false;
                    self.focus = Focus::Problems;
                    self.status.notify(
                        format!("expo-doctor found {count} issue(s)"),
                        ToastKind::Warning,
                    );
                }
            }
            Action::ExpoRouteMap => {
                let routes = scan_expo_routes(&self.workspace_root);
                if routes.is_empty() && !is_expo_project(&self.workspace_root) {
                    self.status.notify(
                        "No Expo Router project detected (expected package.json with expo + src/app/ or app/)",
                        ToastKind::Info,
                    );
                } else {
                    self.palette.open_expo_routes(routes);
                }
            }
            Action::WidenSidebar => {
                self.explorer.visible = true;
                let w = self.explorer.widen();
                self.config.explorer_width = w;
                self.config.save();
                self.status
                    .notify(format!("Explorer width: {w} cols"), ToastKind::Info);
            }
            Action::NarrowSidebar => {
                self.explorer.visible = true;
                let w = self.explorer.narrow();
                self.config.explorer_width = w;
                self.config.save();
                self.status
                    .notify(format!("Explorer width: {w} cols"), ToastKind::Info);
            }
            Action::FocusExplorer => {
                self.explorer.visible = true;
                self.focus = Focus::Explorer;
            }
            Action::FocusEditor => {
                self.focus = Focus::Editor;
            }
            Action::ToggleTerminal => {
                if self.bottom_panel == BottomPanelMode::Terminal {
                    self.bottom_panel = BottomPanelMode::Hidden;
                    self.terminal.visible = false;
                    if self.focus == Focus::Terminal {
                        self.focus = Focus::Editor;
                    }
                } else {
                    self.bottom_panel = BottomPanelMode::Terminal;
                    self.terminal.visible = true;
                    if !self.terminal.is_running()
                        && let Err(e) = self.terminal.ensure_started(
                            &self.workspace_root,
                            self.terminal.height,
                            80,
                        )
                    {
                        self.terminal.spawn_error = Some(e.to_string());
                        self.status.notify(e.to_string(), ToastKind::Error);
                    }
                    self.focus = Focus::Terminal;
                }
            }
            Action::NewTerminal => {
                self.bottom_panel = BottomPanelMode::Terminal;
                self.terminal.visible = true;
                self.focus = Focus::Terminal;
                match self.terminal.spawn_new_session(
                    &self.workspace_root,
                    self.terminal.height,
                    80,
                    None,
                ) {
                    Ok(idx) => {
                        self.status.notify(
                            format!("Opened terminal #{} (F2 to set alias)", idx + 1),
                            ToastKind::Success,
                        );
                    }
                    Err(e) => {
                        self.terminal.spawn_error = Some(e.to_string());
                        self.status.notify(e.to_string(), ToastKind::Error);
                    }
                }
            }
            Action::RenameTerminal => {
                if self.bottom_panel != BottomPanelMode::Terminal {
                    self.dispatch(Action::ToggleTerminal);
                }
                self.focus = Focus::Terminal;
                self.terminal.start_rename_active();
            }
            Action::ToggleProblems => {
                if self.bottom_panel == BottomPanelMode::Problems {
                    self.bottom_panel = BottomPanelMode::Hidden;
                    if self.focus == Focus::Problems {
                        self.focus = Focus::Editor;
                    }
                } else {
                    self.bottom_panel = BottomPanelMode::Problems;
                    self.terminal.visible = false;
                    self.focus = Focus::Problems;
                    if self.diagnostics.items.is_empty() && !self.diagnostics.running {
                        self.trigger_linter_for_active();
                    }
                }
            }
            Action::RunLinter => {
                self.trigger_linter_for_active();
                self.status
                    .notify("Running linters in background...", ToastKind::Info);
            }
            Action::TriggerCompletion => {
                if let Some(doc) = self.editor.active_doc_mut() {
                    self.lsp.request_completion(&self.workspace_root, doc);
                }
            }
            Action::ShowHover => {
                if let Some(doc) = self.editor.active_doc_mut()
                    && !self.lsp.request_hover(&self.workspace_root, doc)
                {
                    self.status.notify(
                        "No LSP server running for this language (install via Ctrl+Shift+X)",
                        ToastKind::Info,
                    );
                }
            }
            Action::GoToDefinition => {
                self.record_nav_location();
                if let Some(doc) = self.editor.active_doc_mut()
                    && !self.lsp.request_definition(&self.workspace_root, doc)
                {
                    self.status.notify(
                        "No LSP server running for this language (install via Ctrl+Shift+X)",
                        ToastKind::Info,
                    );
                }
            }
            Action::JumpBack => self.navigate_back(false),
            Action::JumpForward => self.navigate_forward(false),
            Action::NewExplorerFile => {
                self.explorer.visible = true;
                self.focus = Focus::Explorer;
                self.explorer.start_new_file();
            }
            Action::NewExplorerFolder => {
                self.explorer.visible = true;
                self.focus = Focus::Explorer;
                self.explorer.start_new_folder();
            }
            Action::RefreshExplorer => {
                self.explorer.refresh();
                self.git.refresh_workspace(&self.workspace_root);
                self.refresh_active_doc_git_diffs();
                if self.config.git_blame
                    && let Some(path) = self.editor.active_doc().and_then(|d| d.path.clone())
                {
                    self.git.request_blame(&path, true);
                }
                self.status
                    .notify("Workspace & Git status refreshed", ToastKind::Info);
            }

            // Preferences (persisted in ~/.config/nimodo/config.json)
            Action::ToggleWordWrap => {
                self.editor.word_wrap = !self.editor.word_wrap;
                let state = if self.editor.word_wrap { "ON" } else { "OFF" };
                self.status
                    .notify(format!("Word Wrap: {state}"), ToastKind::Info);
            }
            Action::ToggleErrorLens => {
                self.config.error_lens = !self.config.error_lens;
                self.config.save();
                let state = if self.config.error_lens { "ON" } else { "OFF" };
                self.status
                    .notify(format!("Inline Error Lens: {state}"), ToastKind::Info);
            }
            Action::CycleIconMode => {
                self.icon_mode = self.icon_mode.next();
                self.config.set_icon_mode(self.icon_mode);
                self.status.notify(
                    format!("Icon style: {}", self.icon_mode.label()),
                    ToastKind::Info,
                );
            }
            Action::ZoomIn => {
                if self.focus == Focus::Terminal {
                    self.set_terminal_zoom_level(self.terminal_zoom_level.saturating_add(1));
                } else {
                    self.set_editor_zoom_level(self.zoom_level.saturating_add(1));
                }
            }
            Action::ZoomOut => {
                if self.focus == Focus::Terminal {
                    self.set_terminal_zoom_level(self.terminal_zoom_level.saturating_sub(1));
                } else {
                    self.set_editor_zoom_level(self.zoom_level.saturating_sub(1));
                }
            }
            Action::ZoomReset => {
                if self.focus == Focus::Terminal {
                    self.set_terminal_zoom_level(0);
                } else {
                    self.set_editor_zoom_level(0);
                }
            }
            Action::ApplyIconTheme(opt) => self.apply_icon_theme(opt),
            Action::NextTheme => {
                self.theme_id = self.theme_id.next();
                self.active_theme = self.theme_id.palette();
                self.config.set_builtin_theme(self.theme_id);
                self.status.notify(
                    format!("Theme: {}", self.active_theme.display_name),
                    ToastKind::Info,
                );
            }
            Action::SetTheme(id) => {
                self.theme_id = id;
                self.active_theme = id.palette();
                self.config.set_builtin_theme(id);
                self.status.notify(
                    format!("Theme: {}", self.active_theme.display_name),
                    ToastKind::Success,
                );
            }
            Action::ApplyCustomTheme(path, label) => {
                self.apply_custom_theme(&path, &label);
            }

            // Files & Tabs
            Action::NewFile => {
                self.editor.new_untitled();
                self.focus = Focus::Editor;
                self.status.notify("New untitled file", ToastKind::Info);
            }
            Action::Save => {
                if self.config.format_on_save {
                    self.format_active_document(false);
                }
                match self.editor.save_active(&self.workspace_root) {
                    Ok(saved_path) => {
                        let display = saved_path
                            .strip_prefix(&self.workspace_root)
                            .unwrap_or(&saved_path)
                            .to_string_lossy()
                            .into_owned();
                        self.git.refresh_workspace(&self.workspace_root);
                        self.refresh_active_doc_git_diffs();
                        if self.config.git_blame {
                            self.git.request_blame(&saved_path, true);
                        }
                        self.explorer.refresh();
                        if detect_media_kind(&saved_path) == Some(MediaKind::Svg) {
                            self.media.reload(&saved_path);
                        }
                        if let Some(doc) = self.editor.active_doc_mut() {
                            self.lsp.notify_save(doc);
                        }
                        if self.config.lint_on_save {
                            if self.blockchain.is_web3() {
                                self.blockchain.analyze_workspace(&self.workspace_root);
                            }
                            self.diagnostics.trigger_lint(
                                &self.workspace_root,
                                &saved_path,
                                &self.config.installed_linters,
                                self.blockchain.is_web3(),
                            );
                        }
                        self.status
                            .notify(format!("Saved {display}"), ToastKind::Success);
                    }
                    Err(e) => {
                        self.status.notify(e.to_string(), ToastKind::Error);
                    }
                }
            }
            Action::SaveAll => {
                let results = self.editor.save_all();
                let saved = results.iter().filter(|r| r.is_ok()).count();
                for path in results.iter().flatten() {
                    if detect_media_kind(path) == Some(MediaKind::Svg) {
                        self.media.reload(path);
                    }
                }
                self.git.refresh_workspace(&self.workspace_root);
                self.refresh_active_doc_git_diffs();
                if self.config.git_blame
                    && let Some(path) = self.editor.active_doc().and_then(|d| d.path.clone())
                {
                    self.git.request_blame(&path, true);
                }
                self.trigger_linter_for_active();
                self.status
                    .notify(format!("Saved {saved} file(s)"), ToastKind::Success);
            }
            Action::CloseTab => {
                let idx = self.editor.active;
                self.close_tab_at(idx);
            }
            Action::NextTab => {
                if self.editor.docs.len() > 1 {
                    self.record_nav_location();
                }
                self.editor.next_tab();
            }
            Action::PrevTab => {
                if self.editor.docs.len() > 1 {
                    self.record_nav_location();
                }
                self.editor.prev_tab();
            }
            Action::ToggleSplitEditor => {
                let opened = self.editor.toggle_split();
                let msg = if opened {
                    "Split Editor ON (Alt+\\ or Click to switch pane)"
                } else {
                    "Split Editor OFF"
                };
                self.status.notify(msg, ToastKind::Info);
            }
            Action::FocusOtherSplit => {
                if self.editor.focus_other_split() {
                    let title = self
                        .editor
                        .active_doc()
                        .map_or("pane", |d| d.title.as_str());
                    self.status
                        .notify(format!("Focused split pane: {title}"), ToastKind::Info);
                }
            }
            Action::ClearExtraCursors => {
                if let Some(doc) = self.editor.active_doc_mut()
                    && doc.clear_extra_cursors()
                {
                    self.status.notify("Cleared extra cursors", ToastKind::Info);
                }
            }

            // App lifecycle
            Action::Quit => {
                if self.editor.has_unsaved_changes() {
                    let unsaved: Vec<String> = self
                        .editor
                        .docs
                        .iter()
                        .filter(|d| d.is_dirty())
                        .map(|d| d.title.clone())
                        .collect();
                    self.quick_open.close();
                    self.extensions.close();
                    self.git.close_diff_modal();
                    self.palette.open_quit_confirm(unsaved);
                } else {
                    self.should_quit = true;
                }
            }
            Action::ForceQuit => {
                self.should_quit = true;
            }

            // Clipboard operations
            Action::Copy => {
                if let Some(doc) = self.editor.active_doc() {
                    let text = doc.copy_text();
                    self.clipboard.set_text(&text);
                    self.status.notify("Copied to clipboard", ToastKind::Info);
                }
            }
            Action::Cut => {
                if let Some(doc) = self.editor.active_doc_mut() {
                    let text = doc.cut_text();
                    self.clipboard.set_text(&text);
                    self.status.notify("Cut to clipboard", ToastKind::Info);
                }
            }
            Action::Paste => {
                let text = self.clipboard.get_text();
                if !text.is_empty()
                    && let Some(doc) = self.editor.active_doc_mut()
                {
                    doc.insert_str(&text);
                }
            }

            other => self.apply_editor_action(other),
        }
    }

    fn preview_selected_theme(&mut self) {
        let Some(choice) = self.palette.selected_theme_choice().cloned() else {
            return;
        };
        match choice {
            ThemePickerChoice::Builtin(id) => {
                self.theme_id = id;
                self.active_theme = id.palette();
            }
            ThemePickerChoice::Custom { path, label, .. } => {
                if let Some((custom, syntect_opt)) = load_vscode_theme_file(&path, &label) {
                    if let Some(st) = syntect_opt {
                        self.editor
                            .highlighter
                            .register_theme(custom.syntect_theme.clone(), st);
                    }
                    self.active_theme = custom;
                }
            }
        }
    }

    fn confirm_selected_theme(&mut self) {
        let Some(choice) = self.palette.selected_theme_choice().cloned() else {
            self.palette.close();
            self.theme_backup = None;
            return;
        };
        self.theme_backup = None;
        self.palette.close();
        match choice {
            ThemePickerChoice::Builtin(id) => {
                self.dispatch(Action::SetTheme(id));
            }
            ThemePickerChoice::Custom { path, label, .. } => {
                self.apply_custom_theme(&path, &label);
            }
        }
    }

    fn cancel_theme_picker(&mut self) {
        if let Some((prev_id, prev_theme)) = self.theme_backup.take() {
            self.theme_id = prev_id;
            self.active_theme = prev_theme;
        }
        self.palette.close();
    }

    fn preview_selected_icon_theme(&mut self) {
        let Some(choice) = self.palette.selected_icon_theme_choice().cloned() else {
            return;
        };
        match choice {
            IconThemeChoice::Builtin => {
                self.active_icon_theme = None;
            }
            IconThemeChoice::VsCode { path, label, .. } => {
                if let Some(loaded) = VsCodeIconTheme::load(&path, &label) {
                    self.active_icon_theme = Some(loaded);
                }
            }
        }
    }

    fn confirm_selected_icon_theme(&mut self) {
        let Some(choice) = self.palette.selected_icon_theme_choice().cloned() else {
            self.palette.close();
            self.icon_theme_backup = None;
            return;
        };
        self.icon_theme_backup = None;
        self.palette.close();
        match choice {
            IconThemeChoice::Builtin => self.apply_icon_theme(None),
            IconThemeChoice::VsCode { path, label, .. } => {
                self.apply_icon_theme(Some((path, label)));
            }
        }
    }

    fn cancel_icon_theme_picker(&mut self) {
        if let Some(prev) = self.icon_theme_backup.take() {
            self.active_icon_theme = prev;
        }
        self.palette.close();
    }

    fn apply_icon_theme(&mut self, opt: Option<(PathBuf, String)>) {
        match opt {
            None => {
                self.active_icon_theme = None;
                self.config.icon_theme_name = None;
                self.config.icon_theme_path = None;
                self.config.save();
                self.status
                    .notify("File Icon Theme: Built-in nimodo Icons", ToastKind::Success);
            }
            Some((path, label)) => {
                if let Some(loaded) = VsCodeIconTheme::load(&path, &label) {
                    self.active_icon_theme = Some(loaded);
                    self.config.icon_theme_name = Some(label.clone());
                    self.config.icon_theme_path = Some(path);
                    self.config.save();
                    self.status
                        .notify(format!("File Icon Theme: {label} ✓"), ToastKind::Success);
                } else {
                    self.status.notify(
                        format!("Could not load VS Code icon theme '{label}'"),
                        ToastKind::Error,
                    );
                }
            }
        }
    }

    pub fn effective_zoom_level(&self) -> i8 {
        if self.focus == Focus::Terminal {
            self.terminal_zoom_level
        } else {
            self.zoom_level
        }
    }

    fn sync_focus_zoom(&mut self) {
        let target = self.effective_zoom_level();
        if target != self.applied_zoom_level {
            self.applied_zoom_level = target;
            apply_terminal_zoom(target);
        }
    }

    fn set_editor_zoom_level(&mut self, target: i8) {
        let clamped = clamp_zoom(target);
        self.zoom_level = clamped;
        self.config.zoom_level = clamped;
        self.config.save();
        self.applied_zoom_level = clamped;
        let backend = apply_terminal_zoom(clamped);
        let pct = zoom_percent(clamped);
        self.status
            .notify(format!("Editor zoom: {pct}% ({backend})"), ToastKind::Info);
    }

    fn set_terminal_zoom_level(&mut self, target: i8) {
        let clamped = clamp_zoom(target);
        self.terminal_zoom_level = clamped;
        self.config.terminal_zoom_level = clamped;
        self.config.save();
        self.applied_zoom_level = clamped;
        let backend = apply_terminal_zoom(clamped);
        let pct = zoom_percent(clamped);
        self.status.notify(
            format!("Terminal zoom: {pct}% ({backend})"),
            ToastKind::Info,
        );
    }

    fn jump_git_hunk(&mut self, forward: bool) {
        let Some((path, cur_line)) = self
            .editor
            .active_doc()
            .and_then(|d| d.path.clone().map(|p| (p, d.cursor.line)))
        else {
            self.status.notify(
                "Save or open a tracked file to jump Git hunks",
                ToastKind::Info,
            );
            return;
        };

        let hunks = compute_hunks(&path);
        if hunks.is_empty() {
            self.status
                .notify("No Git changes in current file", ToastKind::Info);
            return;
        }

        let target_idx = if forward {
            hunks
                .iter()
                .position(|h| h.new_start > cur_line)
                .unwrap_or(0)
        } else {
            hunks
                .iter()
                .rposition(|h| h.new_start < cur_line)
                .unwrap_or(hunks.len() - 1)
        };

        let hunk = &hunks[target_idx];
        if let Some(doc) = self.editor.active_doc_mut() {
            doc.goto_line(hunk.new_start + 1);
        }
        self.status.notify(
            format!(
                "Git hunk {}/{} (+{} -{})",
                target_idx + 1,
                hunks.len(),
                hunk.added,
                hunk.removed
            ),
            ToastKind::Info,
        );
    }

    fn apply_custom_theme(&mut self, path: &Path, label: &str) {
        if let Some((custom, syntect_opt)) = load_vscode_theme_file(path, label) {
            if let Some(st) = syntect_opt {
                self.editor
                    .highlighter
                    .register_theme(custom.syntect_theme.clone(), st);
            }
            self.active_theme = custom;
            self.config.theme = label.to_string();
            self.config.custom_theme_path = Some(path.to_path_buf());
            self.config.save();
            self.status.notify(
                format!("Applied VS Code theme: {label} (UI + tokenColors)"),
                ToastKind::Success,
            );
        } else {
            self.status.notify(
                format!("Could not parse color theme '{label}'"),
                ToastKind::Error,
            );
        }
    }

    fn trigger_linter_for_active(&mut self) {
        if let Some(path) = self.editor.active_doc().and_then(|d| d.path.clone()) {
            self.diagnostics.trigger_lint(
                &self.workspace_root,
                &path,
                &self.config.installed_linters,
                self.blockchain.is_web3(),
            );
        }
    }

    fn handle_completion_popup_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        match key.code {
            KeyCode::Esc => {
                self.lsp.completion = None;
                true
            }
            KeyCode::Up => {
                if let Some(p) = &mut self.lsp.completion {
                    p.move_up();
                }
                true
            }
            KeyCode::Down => {
                if let Some(p) = &mut self.lsp.completion {
                    p.move_down();
                }
                true
            }
            KeyCode::Enter | KeyCode::Tab => {
                let accepted = self.lsp.completion.take().and_then(|p| {
                    p.selected_candidate()
                        .map(|c| (p.anchor_line, p.prefix_start_col, c.insert_text.clone()))
                });
                if let Some((line, start_col, insert_text)) = accepted
                    && let Some(doc) = self.editor.active_doc_mut()
                {
                    let end_col = doc.cursor.col.max(start_col);
                    doc.replace_span(line, start_col, end_col, &insert_text);
                    if let Some(doc_ref) = self.editor.active_doc() {
                        self.lsp.notify_change(doc_ref);
                    }
                    true
                } else {
                    false
                }
            }
            KeyCode::Backspace => {
                if let Some(doc) = self.editor.active_doc_mut() {
                    doc.backspace();
                }
                if let Some(doc) = self.editor.active_doc() {
                    let (start_col, prefix) = extract_identifier_prefix(doc);
                    if let Some(p) = &mut self.lsp.completion {
                        if doc.cursor.line != p.anchor_line || doc.cursor.col < p.prefix_start_col {
                            self.lsp.completion = None;
                        } else {
                            p.prefix_start_col = start_col;
                            p.filter_query = prefix;
                            p.refilter();
                            if p.filtered.is_empty() {
                                self.lsp.completion = None;
                            }
                        }
                    }
                    self.lsp.notify_change(doc);
                }
                true
            }
            KeyCode::Char(c) if !ctrl && !alt && (c.is_alphanumeric() || c == '_') => {
                if let Some(doc) = self.editor.active_doc_mut() {
                    doc.insert_char(c);
                }
                if let Some(doc) = self.editor.active_doc() {
                    let (_, prefix) = extract_identifier_prefix(doc);
                    if let Some(p) = &mut self.lsp.completion {
                        p.filter_query = prefix;
                        p.refilter();
                        if p.filtered.is_empty() {
                            self.lsp.completion = None;
                        }
                    }
                    self.lsp.notify_change(doc);
                }
                true
            }
            _ => {
                self.lsp.completion = None;
                false
            }
        }
    }

    fn apply_editor_action(&mut self, action: Action) {
        let page_lines = self
            .editor
            .geometry
            .text_area
            .height
            .saturating_sub(2)
            .max(10) as usize;
        let is_edit = matches!(
            action,
            Action::InsertChar(_)
                | Action::InsertNewline
                | Action::Backspace
                | Action::Delete
                | Action::DeleteWordBack
                | Action::DeleteWordForward
                | Action::Indent
                | Action::Outdent
                | Action::ToggleComment
                | Action::MoveLineUp
                | Action::MoveLineDown
                | Action::DuplicateLineDown
                | Action::DeleteLine
                | Action::Undo
                | Action::Redo
        );
        let typed_char = match action {
            Action::InsertChar(ch) => Some(ch),
            _ => None,
        };

        let Some(doc) = self.editor.active_doc_mut() else {
            return;
        };
        doc.follow_cursor = true;

        match action {
            Action::InsertChar(ch) => doc.insert_char(ch),
            Action::InsertNewline => doc.insert_newline(),
            Action::Backspace => doc.backspace(),
            Action::Delete => doc.delete(),
            Action::DeleteWordBack => doc.delete_word_back(),
            Action::DeleteWordForward => doc.delete_word_forward(),
            Action::Indent => doc.indent(),
            Action::Outdent => doc.outdent(),
            Action::ToggleComment => doc.toggle_comment(),
            Action::MoveLineUp => doc.move_line_up(),
            Action::MoveLineDown => doc.move_line_down(),
            Action::DuplicateLineDown => doc.duplicate_line_down(),
            Action::DeleteLine => doc.delete_line(),
            Action::MoveLeft { select } => doc.move_left(select),
            Action::MoveRight { select } => doc.move_right(select),
            Action::MoveUp { select } => doc.move_up(select),
            Action::MoveDown { select } => doc.move_down(select),
            Action::MoveWordLeft { select } => doc.move_word_left(select),
            Action::MoveWordRight { select } => doc.move_word_right(select),
            Action::MoveLineStart { select } => doc.move_line_start(select),
            Action::MoveLineEnd { select } => doc.move_line_end(select),
            Action::MoveDocStart { select } => doc.move_doc_start(select),
            Action::MoveDocEnd { select } => doc.move_doc_end(select),
            Action::PageUp { select } => doc.page_up(page_lines, select),
            Action::PageDown { select } => doc.page_down(page_lines, select),
            Action::SelectAll => doc.select_all(),
            Action::SelectWord => {
                doc.select_next_occurrence();
            }
            Action::Undo => {
                if !doc.undo() {
                    self.status.notify("Nothing to undo", ToastKind::Info);
                }
            }
            Action::Redo if !doc.redo() => {
                self.status.notify("Nothing to redo", ToastKind::Info);
            }
            _ => {}
        }

        if is_edit && let Some(doc_mut) = self.editor.active_doc_mut() {
            self.lsp.notify_change(doc_mut);

            // Auto-trigger LSP completions on member/path operators (`.` or `::`) when LSP is active.
            if self
                .lsp
                .active_server_label(doc_mut.path.as_deref())
                .is_some()
                && let Some(ch) = typed_char
            {
                let line = doc_mut.line_string(doc_mut.cursor.line);
                let before: String = line.chars().take(doc_mut.cursor.col).collect();
                if ch == '.' || (ch == ':' && before.ends_with("::")) {
                    self.lsp.request_completion(&self.workspace_root, doc_mut);
                }
            }
        }
    }

    fn handle_media_viewer_key(&mut self, key: KeyEvent, path: &Path) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if ctrl || alt {
            return;
        }
        match key.code {
            KeyCode::Char(' ') => {
                if let Some(entry) = self.media.get_mut(path)
                    && (entry.kind.is_animated_capable() || entry.frame_count() > 1)
                {
                    entry.toggle_play();
                }
            }
            KeyCode::Left => {
                if let Some(entry) = self.media.get_mut(path) {
                    if entry.frame_count() > 1 {
                        entry.step_frame(-1);
                    } else {
                        entry.pan(6, 0);
                    }
                }
            }
            KeyCode::Right => {
                if let Some(entry) = self.media.get_mut(path) {
                    if entry.frame_count() > 1 {
                        entry.step_frame(1);
                    } else {
                        entry.pan(-6, 0);
                    }
                }
            }
            KeyCode::Up => {
                if let Some(entry) = self.media.get_mut(path) {
                    entry.pan(0, 6);
                }
            }
            KeyCode::Down => {
                if let Some(entry) = self.media.get_mut(path) {
                    entry.pan(0, -6);
                }
            }
            KeyCode::Char('+' | '=') => {
                if let Some(entry) = self.media.get_mut(path) {
                    entry.zoom_in();
                }
            }
            KeyCode::Char('-') => {
                if let Some(entry) = self.media.get_mut(path) {
                    entry.zoom_out();
                }
            }
            KeyCode::Char('0') => {
                if let Some(entry) = self.media.get_mut(path) {
                    entry.reset_zoom();
                }
            }
            KeyCode::Char('g' | 'G') => {
                if let Some(entry) = self.media.get_mut(path) {
                    entry.checkerboard = !entry.checkerboard;
                }
            }
            KeyCode::Char('i' | 'I') => {
                if let Some(entry) = self.media.get_mut(path) {
                    entry.show_info = !entry.show_info;
                }
            }
            KeyCode::Char('e' | 'E') if detect_media_kind(path) == Some(MediaKind::Svg) => {
                if let Some(doc) = self.editor.active_doc_mut() {
                    doc.media_preview = false;
                }
                self.status.notify(
                    "Editing SVG XML source (Alt+V to return to visual preview)",
                    ToastKind::Info,
                );
            }
            _ => {}
        }
    }

    fn handle_media_viewer_click(&mut self, path: &Path, col: u16, row: u16) -> bool {
        let geom = self.media.geometry.clone();
        if contains_point(geom.play_btn_rect, col, row) {
            if let Some(entry) = self.media.get_mut(path) {
                entry.toggle_play();
            }
            return true;
        }
        if contains_point(geom.prev_btn_rect, col, row) {
            if let Some(entry) = self.media.get_mut(path) {
                entry.step_frame(-1);
            }
            return true;
        }
        if contains_point(geom.next_btn_rect, col, row) {
            if let Some(entry) = self.media.get_mut(path) {
                entry.step_frame(1);
            }
            return true;
        }
        if contains_point(geom.zoom_out_rect, col, row) {
            if let Some(entry) = self.media.get_mut(path) {
                entry.zoom_out();
            }
            return true;
        }
        if contains_point(geom.zoom_reset_rect, col, row) {
            if let Some(entry) = self.media.get_mut(path) {
                entry.reset_zoom();
            }
            return true;
        }
        if contains_point(geom.zoom_in_rect, col, row) {
            if let Some(entry) = self.media.get_mut(path) {
                entry.zoom_in();
            }
            return true;
        }
        if contains_point(geom.grid_btn_rect, col, row) {
            if let Some(entry) = self.media.get_mut(path) {
                entry.checkerboard = !entry.checkerboard;
            }
            return true;
        }
        if contains_point(geom.code_btn_rect, col, row)
            && detect_media_kind(path) == Some(MediaKind::Svg)
        {
            if let Some(doc) = self.editor.active_doc_mut() {
                doc.media_preview = false;
            }
            self.status.notify(
                "Editing SVG XML source (Alt+V to return to visual preview)",
                ToastKind::Info,
            );
            return true;
        }
        false
    }

    fn open_file(&mut self, path: &Path, jump_line: Option<usize>) {
        self.open_file_inner(path, jump_line, true);
    }

    fn open_file_inner(&mut self, path: &Path, jump_line: Option<usize>, record_history: bool) {
        if record_history && let Some(cur) = self.current_nav_location() {
            let target_canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
            let cur_canon = cur.path.canonicalize().unwrap_or_else(|_| cur.path.clone());
            let line_jump = jump_line.is_some_and(|ln| {
                let target_line = ln.saturating_sub(1);
                cur.line.abs_diff(target_line) > 5
            });
            if cur_canon != target_canon || line_jump {
                self.nav_history.record(cur);
            }
        }
        match self.editor.open_file(path) {
            Ok(_) => {
                self.focus = Focus::Editor;
                let media_kind = detect_media_kind(path);
                if let Some(kind) = media_kind {
                    self.media.ensure_loaded(path);
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("media");
                    let hint = match kind {
                        MediaKind::Svg => " (E: edit XML · +/-: zoom · G: grid)",
                        MediaKind::Gif | MediaKind::Video => {
                            " (Space: play/pause · ◀/▶: step · +/-: zoom)"
                        }
                        MediaKind::Image => " (+/-: zoom · 0: fit · G: grid · I: info)",
                    };
                    self.status
                        .notify(format!("Media Viewer: {name}{hint}"), ToastKind::Info);
                }

                let is_binary_media = self.editor.active_doc().is_some_and(|d| d.is_binary_media);

                if !is_binary_media {
                    if let Some(doc) = self.editor.active_doc_mut() {
                        if let Some(ln) = jump_line {
                            doc.goto_line(ln);
                        }
                        doc.git_diffs = compute_line_diffs(path);
                    }
                    if self.config.git_blame && path.exists() {
                        self.git.request_blame(path, false);
                    }
                    if let Some(doc_ref) = self.editor.active_doc() {
                        self.lsp
                            .ensure_document_opened(&self.workspace_root, doc_ref);
                    }
                    if self.config.lint_on_save && path.exists() {
                        if self.blockchain.is_web3() {
                            self.blockchain.analyze_workspace(&self.workspace_root);
                        }
                        self.diagnostics.trigger_lint(
                            &self.workspace_root,
                            path,
                            &self.config.installed_linters,
                            self.blockchain.is_web3(),
                        );
                    }
                }

                if media_kind.is_none() {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                    self.status
                        .notify(format!("Opened {name}"), ToastKind::Info);
                }
            }
            Err(e) => {
                self.status.notify(e.to_string(), ToastKind::Error);
            }
        }
    }

    fn close_tab_at(&mut self, idx: usize) {
        let removed_path = self.editor.docs.get(idx).and_then(|d| d.path.clone());
        if let Some(title) = self.editor.close_tab(idx) {
            if let Some(path) = removed_path {
                let still_open = self
                    .editor
                    .docs
                    .iter()
                    .any(|d| d.path.as_deref() == Some(path.as_path()));
                if !still_open {
                    self.media.remove(&path);
                }
            }
            self.status
                .notify(format!("Closed {title}"), ToastKind::Info);
        }
    }

    fn refresh_active_doc_git_diffs(&mut self) {
        if let Some(doc) = self.editor.active_doc_mut()
            && let Some(path) = doc.path.clone()
        {
            doc.git_diffs = compute_line_diffs(&path);
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if self.applied_zoom_level != 0 {
            apply_terminal_zoom(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn renders_workbench_editor_modals_and_themes_without_panic() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::TokyoNight),
            Some(IconMode::Nerd),
            Some(true),
        );

        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).expect("test backend init");

        // 1. Render Welcome Screen with Quit button.
        terminal.draw(|f| app.render(f)).expect("welcome render");

        // 2. Create new file, type text, toggle comment.
        app.dispatch(Action::NewFile);
        app.handle_event(Event::Paste(
            "fn main() {\n    println!(\"hi\");\n}".to_string(),
        ));
        app.dispatch(Action::ToggleComment);
        terminal.draw(|f| app.render(f)).expect("editor render");

        // 3. Open Find bar, Problems panel, Extensions modal, Command Palette, Quit Confirm, Quick Open.
        app.dispatch(Action::OpenFind);
        terminal.draw(|f| app.render(f)).expect("find render");

        app.dispatch(Action::ToggleProblems);
        terminal.draw(|f| app.render(f)).expect("problems render");

        app.dispatch(Action::OpenExtensions);
        terminal.draw(|f| app.render(f)).expect("extensions render");
        app.extensions.close();

        app.dispatch(Action::OpenCommandPalette);
        terminal.draw(|f| app.render(f)).expect("palette render");

        app.dispatch(Action::Quit); // Opens QuitConfirm since untitled file is dirty!
        assert_eq!(app.palette.open, Some(OverlayKind::QuitConfirm));
        terminal
            .draw(|f| app.render(f))
            .expect("quit confirm render");
        app.palette.close();

        app.dispatch(Action::OpenBlockchainPanel);
        terminal.draw(|f| app.render(f)).expect("blockchain render");
        app.blockchain.close_modal();

        app.dispatch(Action::OpenQuickOpen);
        terminal.draw(|f| app.render(f)).expect("quick open render");
        app.quick_open.close();

        for theme in ThemeId::ALL {
            app.dispatch(Action::SetTheme(theme));
            terminal.draw(|f| app.render(f)).expect("theme render");
        }
    }

    #[test]
    fn renders_cleanly_on_tiny_terminal_size() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::VsCodeDarkPlus),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.dispatch(Action::NewFile);
        let backend = TestBackend::new(30, 10);
        let mut terminal = Terminal::new(backend).expect("tiny backend init");
        terminal.draw(|f| app.render(f)).expect("tiny render");
    }

    #[test]
    fn mouse_wheel_scrolls_freely_past_hundreds_of_lines_without_snapping_back() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::TokyoNight),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.dispatch(Action::NewFile);

        let big_file: String = (1..=450)
            .map(|i| format!("let line_{i} = {i};\n"))
            .collect();
        app.handle_event(Event::Paste(big_file));
        app.dispatch(Action::MoveDocStart { select: false });

        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("initial draw");

        // Scroll down 60 ticks (240 lines) via mouse wheel while cursor stays on line 0.
        for _ in 0..60 {
            app.handle_event(Event::Mouse(MouseEvent {
                kind: MouseEventKind::ScrollDown,
                column: 60,
                row: 12,
                modifiers: KeyModifiers::NONE,
            }));
            terminal.draw(|f| app.render(f)).expect("scroll down draw");
        }

        let scrolled_y = app.editor.active_doc().map(|d| d.scroll_y).unwrap_or(0);
        assert_eq!(
            scrolled_y, 240,
            "viewport must stay at line 240 without snapping back"
        );

        // Now scroll back up 35 ticks (140 lines -> line 100).
        for _ in 0..35 {
            app.handle_event(Event::Mouse(MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column: 60,
                row: 12,
                modifiers: KeyModifiers::NONE,
            }));
            terminal.draw(|f| app.render(f)).expect("scroll up draw");
        }
        let scrolled_back = app.editor.active_doc().map(|d| d.scroll_y).unwrap_or(0);
        assert_eq!(
            scrolled_back, 100,
            "viewport must scroll smoothly back up to line 100"
        );

        // Pressing a keyboard navigation key re-enables follow_cursor cleanly.
        app.dispatch(Action::MoveDown { select: false });
        terminal
            .draw(|f| app.render(f))
            .expect("follow cursor draw");
        let after_key = app.editor.active_doc().map(|d| d.scroll_y).unwrap_or(999);
        assert!(
            after_key <= 5,
            "typing/navigating should bring viewport back to cursor"
        );
    }

    #[test]
    fn lsp_completion_popup_filters_accepts_and_renders() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::TokyoNight),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.dispatch(Action::NewFile);
        app.handle_event(Event::Paste(
            "fn calculate_rent() {}\nfn main() {\n    calc".to_string(),
        ));

        app.dispatch(Action::TriggerCompletion);
        assert!(app.lsp.completion.is_some());

        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal
            .draw(|f| app.render(f))
            .expect("completion popup draw");

        // Accept first suggestion (`calculate_rent`) via Enter.
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert!(app.lsp.completion.is_none());
        let line = app
            .editor
            .active_doc()
            .map(|d| d.line_string(2))
            .unwrap_or_default();
        assert_eq!(line, "    calculate_rent");
    }

    #[test]
    fn ctrl_backtick_legacy_nul_toggles_terminal_open_and_closed() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::TokyoNight),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.enhanced_keys = false;
        app.focus = Focus::Editor;
        assert_eq!(app.bottom_panel, BottomPanelMode::Hidden);

        let legacy_ctrl_backtick =
            Event::Key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::CONTROL));
        app.handle_event(legacy_ctrl_backtick.clone());
        assert_eq!(app.bottom_panel, BottomPanelMode::Terminal);
        assert_eq!(app.focus, Focus::Terminal);
        assert!(app.lsp.completion.is_none());

        app.handle_event(legacy_ctrl_backtick);
        assert_eq!(app.bottom_panel, BottomPanelMode::Hidden);
        assert_eq!(app.focus, Focus::Editor);
        assert!(app.lsp.completion.is_none());
    }

    #[test]
    fn mouse_side_buttons_navigate_back_and_forward_and_close_modals() {
        let dir = std::env::temp_dir().join(format!("nimodo_nav_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let file_a = dir.join("a.rs");
        let file_b = dir.join("b.rs");
        std::fs::write(&file_a, "line 1\nline 2\nline 3\n").expect("write a.rs");
        std::fs::write(&file_b, "alpha\nbeta\n").expect("write b.rs");

        let mut app = App::new(
            dir.clone(),
            None,
            Some(ThemeId::TokyoNight),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.open_file(&file_a, None);
        if let Some(doc) = app.editor.active_doc_mut() {
            doc.cursor.line = 1;
        }
        app.open_file(&file_b, None);
        assert_eq!(
            app.editor.active_doc().and_then(|d| d.path.as_deref()),
            Some(
                file_b
                    .canonicalize()
                    .unwrap_or_else(|_| file_b.clone())
                    .as_path()
            )
        );

        app.handle_app_event(AppEvent::MouseBack);
        assert_eq!(
            app.editor.active_doc().and_then(|d| d.path.as_deref()),
            Some(
                file_a
                    .canonicalize()
                    .unwrap_or_else(|_| file_a.clone())
                    .as_path()
            )
        );

        app.handle_app_event(AppEvent::MouseForward);
        assert_eq!(
            app.editor.active_doc().and_then(|d| d.path.as_deref()),
            Some(
                file_b
                    .canonicalize()
                    .unwrap_or_else(|_| file_b.clone())
                    .as_path()
            )
        );

        app.dispatch(Action::OpenCommandPalette);
        assert!(app.is_modal_open());
        app.handle_app_event(AppEvent::MouseBack);
        assert!(!app.is_modal_open());
        assert_eq!(
            app.editor.active_doc().and_then(|d| d.path.as_deref()),
            Some(
                file_b
                    .canonicalize()
                    .unwrap_or_else(|_| file_b.clone())
                    .as_path()
            )
        );

        // When navigation history is exhausted and multiple tabs are open, side buttons switch tabs.
        app.nav_history = NavigationHistory::new();
        app.handle_app_event(AppEvent::MouseBack);
        assert_eq!(
            app.editor.active_doc().and_then(|d| d.path.as_deref()),
            Some(
                file_a
                    .canonicalize()
                    .unwrap_or_else(|_| file_a.clone())
                    .as_path()
            )
        );
        app.handle_app_event(AppEvent::MouseForward);
        assert_eq!(
            app.editor.active_doc().and_then(|d| d.path.as_deref()),
            Some(
                file_b
                    .canonicalize()
                    .unwrap_or_else(|_| file_b.clone())
                    .as_path()
            )
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clicking_tab_close_x_closes_exact_clean_and_dirty_tabs() {
        let dir =
            std::env::temp_dir().join(format!("nimodo_tab_close_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let settings = dir.join("settings.json");
        let extensions = dir.join("extensions.json");
        let app_tsx = dir.join("app.tsx");
        std::fs::write(&settings, "{}\n").expect("write settings.json");
        std::fs::write(&extensions, "{}\n").expect("write extensions.json");
        std::fs::write(&app_tsx, "export default function App() { return null; }\n")
            .expect("write app.tsx");

        let mut app = App::new(
            dir.clone(),
            None,
            Some(ThemeId::TokyoNight),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.config.lint_on_save = false;
        app.config.git_blame = false;
        app.open_file(&settings, None);
        if let Some(doc) = app.editor.active_doc_mut() {
            doc.insert_char(' ');
        }
        app.open_file(&extensions, None);
        app.open_file(&app_tsx, None);

        let backend = TestBackend::new(120, 30);
        let mut terminal = Terminal::new(backend).expect("backend");
        let find_close_xs = |term: &Terminal<TestBackend>, app: &App| -> Vec<u16> {
            let tab_bar = app.editor.geometry.tab_bar_area;
            let max_x = app.editor.geometry.quit_button_rect.x;
            let buf = term.backend().buffer();
            (tab_bar.x..max_x)
                .filter(|&x| buf[(x, tab_bar.y)].symbol() == "×")
                .collect()
        };

        terminal.draw(|f| app.render(f)).expect("draw 3 tabs");
        let xs = find_close_xs(&terminal, &app);
        assert_eq!(xs.len(), 3, "expected 3 tab close glyphs, got {xs:?}");

        // Click exact `×` of 2nd tab (`extensions.json`).
        let tab_y = app.editor.geometry.tab_bar_area.y;
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: xs[1],
            row: tab_y,
            modifiers: KeyModifiers::NONE,
        }));
        let titles: Vec<_> = app.editor.docs.iter().map(|d| d.title.as_str()).collect();
        assert_eq!(titles, vec!["settings.json", "app.tsx"]);

        // Re-render and click exact `×` of 1st dirty tab (`settings.json`).
        terminal.draw(|f| app.render(f)).expect("draw 2 tabs");
        let xs = find_close_xs(&terminal, &app);
        assert_eq!(xs.len(), 2, "expected 2 tab close glyphs, got {xs:?}");
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: xs[0],
            row: tab_y,
            modifiers: KeyModifiers::NONE,
        }));
        let titles: Vec<_> = app.editor.docs.iter().map(|d| d.title.as_str()).collect();
        assert_eq!(titles, vec!["app.tsx"]);

        // Re-render and click exact `×` of last tab (`app.tsx`).
        terminal.draw(|f| app.render(f)).expect("draw 1 tab");
        let xs = find_close_xs(&terminal, &app);
        assert_eq!(xs.len(), 1, "expected 1 tab close glyph, got {xs:?}");
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: xs[0],
            row: tab_y,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.editor.docs.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tasks_sidebar_adds_checks_strikes_attaches_commit_and_renders() {
        let root =
            std::env::temp_dir().join(format!("nimodo_tasks_ui_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("mkdir");

        let mut app = App::new(
            root,
            None,
            Some(ThemeId::TokyoNight),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.dispatch(Action::ToggleTasks);
        assert_eq!(app.sidebar_view, SidebarView::Tasks);
        assert_eq!(app.focus, Focus::Tasks);

        // Add task via keyboard (`a` -> type -> Enter).
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Char('a'),
            KeyModifiers::NONE,
        )));
        for ch in "Build Expo tabs".chars() {
            app.handle_event(Event::Key(KeyEvent::new(
                KeyCode::Char(ch),
                KeyModifiers::NONE,
            )));
        }
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert_eq!(app.tasks.total_count, 1);
        assert_eq!(app.tasks.pending_count(), 1);

        // Mark done via Space -> done == true & strikethrough rendered.
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Char(' '),
            KeyModifiers::NONE,
        )));
        assert_eq!(app.tasks.done_count, 1);
        let id = app.tasks.items[0].id;
        app.tasks
            .attach_commit(id, "c389b62", "fix(editor): align tab close hitboxes")
            .expect("attach commit");

        let backend = TestBackend::new(110, 30);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("render tasks");
        let buf = terminal.backend().buffer();
        let has_crossed_out = (0..30).any(|y| {
            (0..40).any(|x| {
                buf[(x, y)]
                    .modifier
                    .contains(ratatui::style::Modifier::CROSSED_OUT)
            })
        });
        assert!(has_crossed_out, "completed task should render crossed out");

        let _ = std::fs::remove_dir_all(
            std::env::temp_dir().join(format!("nimodo_tasks_ui_test_{}", std::process::id())),
        );
    }

    #[test]
    fn expo_route_map_opens_and_jumps_to_route_file() {
        let dir = std::env::temp_dir().join(format!("nimodo_expo_ui_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src/app")).expect("mkdir src/app");
        let index_file = dir.join("src/app/index.tsx");
        std::fs::write(
            dir.join("package.json"),
            r#"{"dependencies":{"expo":"~53.0.0","expo-router":"~5.0.0"}}"#,
        )
        .expect("write pkg");
        std::fs::write(
            &index_file,
            "export default function Home() { return null; }",
        )
        .expect("write index");

        let mut app = App::new(
            dir.clone(),
            None,
            Some(ThemeId::TokyoNight),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.config.lint_on_save = false;
        app.config.git_blame = false;
        app.dispatch(Action::ExpoRouteMap);
        assert_eq!(app.palette.open, Some(OverlayKind::ExpoRoutes));
        assert_eq!(app.palette.filtered_expo_routes.len(), 1);

        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal
            .draw(|f| app.render(f))
            .expect("render expo routes");

        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert_eq!(app.palette.open, None);
        assert_eq!(
            app.editor.active_doc().and_then(|d| d.path.as_deref()),
            Some(index_file.canonicalize().unwrap_or(index_file).as_path())
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_picker_previews_live_cancels_on_esc_and_applies_on_enter() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Unicode),
            Some(false),
        );
        let backend = TestBackend::new(110, 32);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("initial draw");

        // Clicking the Status Bar theme pill opens the Theme Picker menu (no tap-to-cycle).
        let theme_rect = app.status_geom.theme_rect;
        assert!(theme_rect.width > 0);
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: theme_rect.x + 1,
            row: theme_rect.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.palette.open, Some(OverlayKind::ThemePicker));
        assert_eq!(app.theme_id, ThemeId::OneDarkPro);
        terminal.draw(|f| app.render(f)).expect("theme picker draw");

        // Moving down previews Tokyo Night live without closing.
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
        assert_eq!(app.theme_id, ThemeId::TokyoNight);
        assert_eq!(app.palette.open, Some(OverlayKind::ThemePicker));

        // Pressing Esc cancels and restores One Dark Pro.
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert_eq!(app.palette.open, None);
        assert_eq!(app.theme_id, ThemeId::OneDarkPro);

        // Re-opening, moving down, and pressing Enter confirms Tokyo Night.
        app.dispatch(Action::OpenThemePicker);
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert_eq!(app.palette.open, None);
        assert_eq!(app.theme_id, ThemeId::TokyoNight);
    }

    #[test]
    fn git_diff_modal_opens_switches_tabs_and_renders_cleanly() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Unicode),
            Some(false),
        );
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).expect("backend");

        app.dispatch(Action::OpenGitDiff);
        assert!(app.git.modal.open);
        assert_eq!(app.git.modal.tab, GitDiffTab::Working);
        terminal
            .draw(|f| app.render(f))
            .expect("git working diff draw");

        // Tab -> Staged Diff
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
        assert_eq!(app.git.modal.tab, GitDiffTab::Staged);
        terminal
            .draw(|f| app.render(f))
            .expect("git staged diff draw");

        // Tab -> File History
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
        assert_eq!(app.git.modal.tab, GitDiffTab::History);
        terminal.draw(|f| app.render(f)).expect("git history draw");

        // Esc closes cleanly
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert!(!app.git.modal.open);
    }

    #[test]
    fn replace_all_undoes_and_redoes_atomically_in_one_step() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.dispatch(Action::NewFile);
        let original: String = (0..25).map(|i| format!("let foo_{i} = foo;\n")).collect();
        app.handle_event(Event::Paste(original.clone()));

        app.editor.open_replace();
        app.editor.find.query = "foo".to_string();
        app.editor.find.replacement = "bar".to_string();
        app.editor.refresh_find();
        let replaced = app.editor.find_replace_all();
        assert_eq!(replaced, 50);

        let after_replace = app
            .editor
            .active_doc()
            .map(|d| d.rope.to_string())
            .unwrap_or_default();
        assert!(!after_replace.contains("foo"));
        assert!(after_replace.contains("let bar_24 = bar;"));

        // ONE single Undo must revert ALL 50 replacements atomically!
        app.dispatch(Action::Undo);
        let after_undo = app
            .editor
            .active_doc()
            .map(|d| d.rope.to_string())
            .unwrap_or_default();
        assert_eq!(after_undo, original);

        // ONE single Redo must re-apply ALL 50 replacements atomically!
        app.dispatch(Action::Redo);
        let after_redo = app
            .editor
            .active_doc()
            .map(|d| d.rope.to_string())
            .unwrap_or_default();
        assert_eq!(after_redo, after_replace);
    }

    #[test]
    fn multi_cursor_ctrl_d_edits_all_occurrences_and_undoes_atomically() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.dispatch(Action::NewFile);
        app.handle_event(Event::Paste(
            "let count = 1;\nlet x = count + count;".to_string(),
        ));
        app.dispatch(Action::MoveDocStart { select: false });
        // Put cursor on `count` (col 4).
        if let Some(doc) = app.editor.active_doc_mut() {
            doc.cursor = crate::features::editor::buffer::Position::new(0, 5);
        }

        // 1st Ctrl+D selects `count`, 2nd & 3rd add multi-cursors on the next two `count`s.
        app.dispatch(Action::SelectWord);
        app.dispatch(Action::SelectWord);
        app.dispatch(Action::SelectWord);
        assert_eq!(
            app.editor
                .active_doc()
                .map(|d| d.extra_cursors.len())
                .unwrap_or(0),
            2
        );

        // Render with multiple cursors visible (no panic).
        let backend = TestBackend::new(100, 28);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal
            .draw(|f| app.render(f))
            .expect("multi-cursor render");

        // Replace all 3 occurrences simultaneously by typing `total`.
        app.handle_event(Event::Paste("total".to_string()));
        let edited = app
            .editor
            .active_doc()
            .map(|d| d.rope.to_string())
            .unwrap_or_default();
        assert_eq!(edited, "let total = 1;\nlet x = total + total;");

        // Single Undo reverts all 3 cursors at once.
        app.dispatch(Action::Undo);
        let reverted = app
            .editor
            .active_doc()
            .map(|d| d.rope.to_string())
            .unwrap_or_default();
        assert_eq!(reverted, "let count = 1;\nlet x = count + count;");

        // Esc clears extra cursors.
        app.dispatch(Action::ClearExtraCursors);
        assert!(
            app.editor
                .active_doc()
                .is_some_and(|d| !d.has_extra_cursors())
        );
    }

    #[test]
    fn word_wrap_wraps_long_lines_and_maps_clicks_accurately() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.explorer.visible = false;
        app.dispatch(Action::NewFile);
        app.handle_event(Event::Paste("a".repeat(160)));
        app.dispatch(Action::MoveDocStart { select: false });
        app.dispatch(Action::ToggleWordWrap);
        assert!(app.editor.word_wrap);

        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("word wrap draw");

        // Line 0 should wrap into at least 2 visual rows in `row_map`.
        assert!(app.editor.geometry.row_map.len() >= 2);
        assert_eq!(app.editor.geometry.row_map[0], (0, 0));
        assert_eq!(app.editor.geometry.row_map[1].0, 0);
        assert!(app.editor.geometry.row_map[1].1 > 40);

        // Clicking on visual row 1 (wrapped continuation of line 0) maps to line 0 at col >= wrap offset.
        let click_x = app.editor.geometry.text_area.x + app.editor.geometry.gutter_width + 5;
        let click_y = app.editor.geometry.text_area.y + 1;
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: click_x,
            row: click_y,
            modifiers: KeyModifiers::NONE,
        }));
        let cur = app.editor.active_doc().map(|d| d.cursor).unwrap();
        assert_eq!(cur.line, 0);
        assert_eq!(cur.col, app.editor.geometry.row_map[1].1 + 5);
    }

    #[test]
    fn split_editor_renders_two_panes_and_switches_focus() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.dispatch(Action::NewFile);
        app.handle_event(Event::Paste("// pane A".to_string()));
        app.dispatch(Action::NewFile);
        app.handle_event(Event::Paste("// pane B".to_string()));
        assert_eq!(app.editor.active, 1);

        app.dispatch(Action::ToggleSplitEditor);
        assert!(app.editor.split_open);

        let backend = TestBackend::new(120, 34);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("split draw");
        assert!(app.editor.geometry.secondary_area.width > 20);

        // Clicking inside secondary pane switches active doc to tab 0.
        let sec = app.editor.geometry.secondary_area;
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: sec.x + 4,
            row: sec.y + 2,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.editor.active, 0);

        // Switching back via shortcut Action::FocusOtherSplit returns to tab 1.
        app.dispatch(Action::FocusOtherSplit);
        assert_eq!(app.editor.active, 1);

        // Toggling split off closes it cleanly.
        app.dispatch(Action::ToggleSplitEditor);
        assert!(!app.editor.split_open);
    }

    #[test]
    fn sidebar_resizes_by_mouse_drag_and_keyboard_shortcuts() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.explorer.set_width(30);
        let backend = TestBackend::new(120, 34);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("initial draw");

        // Grab right border of Explorer and drag right to column 48 -> width = 44.
        let border = app.explorer.geometry.resize_border_rect;
        assert!(border.width > 0);
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: border.x,
            row: border.y + 4,
            modifiers: KeyModifiers::NONE,
        }));
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: 48,
            row: border.y + 4,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.explorer.width, 44);
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: 48,
            row: border.y + 4,
            modifiers: KeyModifiers::NONE,
        }));

        // Keyboard widen & narrow clamp cleanly.
        app.dispatch(Action::WidenSidebar);
        assert_eq!(app.explorer.width, 47);
        app.dispatch(Action::NarrowSidebar);
        assert_eq!(app.explorer.width, 44);
    }

    #[test]
    fn ctrl_scroll_and_keys_zoom_in_out_and_reset_via_status_pill() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.zoom_level = 0;

        // Ctrl + ScrollUp zooms in twice.
        for _ in 0..2 {
            app.handle_event(Event::Mouse(MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column: 60,
                row: 15,
                modifiers: KeyModifiers::CONTROL,
            }));
        }
        assert_eq!(app.zoom_level, 2);

        let backend = TestBackend::new(120, 34);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("zoomed draw");

        // Status Bar shows clickable zoom pill; clicking it resets zoom to 0 (100%).
        let zr = app.status_geom.zoom_rect;
        assert!(zr.width > 0);
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: zr.x + 1,
            row: zr.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.zoom_level, 0);

        // Ctrl + ScrollDown zooms out Editor.
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 60,
            row: 15,
            modifiers: KeyModifiers::CONTROL,
        }));
        assert_eq!(app.zoom_level, -1);
        assert_eq!(app.terminal_zoom_level, 0);

        // Open Terminal dock and Ctrl + ScrollDown over it -> adjusts ONLY terminal_zoom_level!
        app.bottom_panel = BottomPanelMode::Terminal;
        app.terminal.visible = true;
        terminal.draw(|f| app.render(f)).expect("term open draw");
        let term_mid_x = app.bottom_area.x + app.bottom_area.width / 2;
        let term_mid_y = app.bottom_area.y + app.bottom_area.height / 2;

        for _ in 0..2 {
            app.handle_event(Event::Mouse(MouseEvent {
                kind: MouseEventKind::ScrollDown,
                column: term_mid_x,
                row: term_mid_y,
                modifiers: KeyModifiers::CONTROL,
            }));
        }
        assert_eq!(app.focus, Focus::Terminal);
        assert_eq!(app.terminal_zoom_level, -2);
        assert_eq!(app.zoom_level, -1);
        assert_eq!(app.effective_zoom_level(), -2);
        assert_eq!(app.applied_zoom_level, -2);

        // Pressing Esc returns focus to Editor and automatically syncs applied zoom back to Editor (-1)!
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert_eq!(app.focus, Focus::Editor);
        assert_eq!(app.effective_zoom_level(), -1);
        assert_eq!(app.applied_zoom_level, -1);

        // Terminal header shows clickable zoom pill; clicking it resets ONLY terminal_zoom_level to 0!
        terminal
            .draw(|f| app.render(f))
            .expect("term zoom pill draw");
        let tzr = app.terminal.geometry.zoom_btn_rect;
        assert!(tzr.width > 0);
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: tzr.x + 1,
            row: tzr.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.terminal_zoom_level, 0);
        assert_eq!(app.zoom_level, -1);
    }

    #[test]
    fn icon_theme_picker_renders_and_closes_cleanly() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Unicode),
            Some(false),
        );
        let backend = TestBackend::new(120, 34);
        let mut terminal = Terminal::new(backend).expect("backend");

        app.dispatch(Action::OpenIconThemePicker);
        assert_eq!(app.palette.open, Some(OverlayKind::IconThemePicker));
        terminal
            .draw(|f| app.render(f))
            .expect("icon theme picker draw");

        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert_eq!(app.palette.open, None);
    }

    #[test]
    fn multi_terminal_panel_creates_sessions_renames_alias_and_switches() {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = App::new(
            root,
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Unicode),
            Some(false),
        );
        let backend = TestBackend::new(120, 34);
        let mut terminal = Terminal::new(backend).expect("backend");

        // Create two independent PTY terminal sessions.
        app.dispatch(Action::NewTerminal);
        assert_eq!(app.terminal.sessions.len(), 1);
        terminal.draw(|f| app.render(f)).expect("term 1 draw");

        // Click `[ + New ]` button on header to spawn terminal #2!
        let new_btn = app.terminal.geometry.new_btn_rect;
        assert!(new_btn.width > 0);
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: new_btn.x + 1,
            row: new_btn.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.terminal.sessions.len(), 2);
        assert_eq!(app.terminal.active, 1);
        terminal.draw(|f| app.render(f)).expect("term 2 draw");

        // Click `[ ✎ Alias ]`, type "anvil", press Enter.
        let alias_btn = app.terminal.geometry.rename_btn_rect;
        assert!(alias_btn.width > 0);
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: alias_btn.x + 1,
            row: alias_btn.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.terminal.rename_input.is_some());
        app.terminal.rename_input = Some("anvil".to_string());
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert_eq!(
            app.terminal.active_session().map(|s| s.alias.as_str()),
            Some("anvil")
        );
        terminal.draw(|f| app.render(f)).expect("term renamed draw");

        // Click session 0 in the right-side sessions sidebar to switch back.
        let (row0, _, idx0) = app.terminal.geometry.session_hits[0];
        assert_eq!(idx0, 0);
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: row0.x + 2,
            row: row0.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.terminal.active, 0);
    }

    #[test]
    #[ignore = "stress benchmark: run with `cargo test --release bench_nimodo_stress -- --ignored --nocapture`"]
    fn bench_nimodo_stress() {
        use crate::shared::fuzzy::fuzzy_match;
        use std::fs;

        fn read_proc_kb(key: &str) -> f64 {
            let Ok(status) = fs::read_to_string("/proc/self/status") else {
                return 0.0;
            };
            for line in status.lines() {
                if let Some(rest) = line.strip_prefix(key) {
                    let kb: f64 = rest
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0.0);
                    return kb / 1024.0;
                }
            }
            0.0
        }

        let tmp_root = std::env::temp_dir().join(format!("nimodo_bench_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_root);
        fs::create_dir_all(tmp_root.join("contracts")).expect("mkdir contracts");
        fs::create_dir_all(tmp_root.join("programs")).expect("mkdir programs");
        fs::create_dir_all(tmp_root.join("src")).expect("mkdir src");

        // Build realistic ~500-line Solidity, Rust/Anchor, and TypeScript templates.
        let mut sol_tpl = String::from(
            "// SPDX-License-Identifier: MIT\npragma solidity ^0.8.28;\n\ncontract VaultBench {\n    uint256 public totalDeposits;\n    mapping(address => uint256) public balances;\n",
        );
        for i in 0..82 {
            sol_tpl.push_str(&format!(
                "    /// @notice Deposit tranche {i}\n    function deposit_{i}(uint256 amount) external payable {{\n        require(msg.sender != address(0), \"zero\");\n        balances[msg.sender] += amount;\n        totalDeposits += amount;\n    }}\n"
            ));
        }
        sol_tpl.push_str("}\n");

        let mut rs_tpl = String::from(
            "use anchor_lang::prelude::*;\n\n#[account]\npub struct VaultState {\n    pub authority: Pubkey,\n    pub total: u64,\n    pub bump: u8,\n}\n\n",
        );
        for i in 0..80 {
            rs_tpl.push_str(&format!(
                "pub fn process_batch_{i}(amount: u64, fee: u64) -> Result<u64> {{\n    let next = amount.checked_add(fee).unwrap_or(0);\n    msg!(\"batch {i}: {{}}\", next);\n    Ok(next)\n}}\n"
            ));
        }

        let mut ts_tpl = String::from("export interface Order { id: string; amount: bigint; }\n");
        for i in 0..100 {
            ts_tpl.push_str(&format!(
                "export function computeOrder_{i}(order: Order): bigint {{\n  const fee = order.amount / 100n;\n  return order.amount + fee;\n}}\n"
            ));
        }

        // Write 250 files (total ~110k+ lines, ~4.5 MB on disk).
        let mut file_paths = Vec::with_capacity(250);
        for i in 0..250 {
            let (path, content) = match i % 3 {
                0 => (
                    tmp_root.join(format!("contracts/Vault_{i:03}.sol")),
                    &sol_tpl,
                ),
                1 => (tmp_root.join(format!("programs/vault_{i:03}.rs")), &rs_tpl),
                _ => (tmp_root.join(format!("src/service_{i:03}.ts")), &ts_tpl),
            };
            fs::write(&path, content).expect("write bench file");
            file_paths.push(path);
        }

        println!("\n================ NIMODO REAL BENCHMARK (RELEASE) ================");
        let rss_before_app = read_proc_kb("VmRSS:");

        // 1. Cold Workbench boot (App::new + initial frame).
        let t_boot = Instant::now();
        let mut app = App::new(
            tmp_root.clone(),
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Nerd),
            Some(false),
        );
        app.config.lint_on_save = false;
        app.config.git_blame = false;
        let backend = TestBackend::new(140, 42);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("boot frame");
        let boot_ms = t_boot.elapsed().as_secs_f64() * 1000.0;
        let rss_idle = read_proc_kb("VmRSS:");
        println!(
            "[1] Workbench Boot (App + Syntect + Explorer + 1st frame): {:.2} ms | RSS: {:.2} MB (delta +{:.2} MB)",
            boot_ms,
            rss_idle,
            (rss_idle - rss_before_app).max(0.0)
        );

        // 2. Multi-file open scaling (10 -> 50 -> 100 -> 250 open tabs simultaneously).
        let checkpoints = [10usize, 50, 100, 250];
        let mut opened = 0usize;
        let mut total_lines = 0usize;
        let t_multi_all = Instant::now();
        for &target in &checkpoints {
            let t_step = Instant::now();
            while opened < target {
                app.open_file(&file_paths[opened], None);
                if let Some(d) = app.editor.active_doc() {
                    total_lines += d.line_count();
                }
                opened += 1;
            }
            terminal.draw(|f| app.render(f)).expect("multi frame");
            let step_ms = t_step.elapsed().as_secs_f64() * 1000.0;
            let rss_now = read_proc_kb("VmRSS:");
            println!(
                "[2] Multi-file ({target:>3} tabs open, {total_lines:>6} lines): +{step_ms:.2} ms (cum {:.2} ms) | RSS: {rss_now:.2} MB",
                t_multi_all.elapsed().as_secs_f64() * 1000.0
            );
        }

        // 3. Batch Find & Replace across 50 open tabs + Save All!
        let mut total_replaced_multi = 0usize;
        let t_batch_multi = Instant::now();
        for idx in 0..50 {
            app.editor.active = idx;
            app.editor.open_replace();
            app.editor.find.query = "amount".to_string();
            app.editor.find.replacement = "valueWei".to_string();
            app.editor.refresh_find();
            total_replaced_multi += app.editor.find_replace_all();
        }
        let batch_replace_ms = t_batch_multi.elapsed().as_secs_f64() * 1000.0;
        let t_save_all = Instant::now();
        let save_res = app.editor.save_all();
        let save_all_ms = t_save_all.elapsed().as_secs_f64() * 1000.0;
        let rss_after_multi_batch = read_proc_kb("VmRSS:");
        println!(
            "[3] Batch Edit 50 files: replaced {total_replaced_multi} occurrences in {batch_replace_ms:.2} ms | save_all ({} files): {save_all_ms:.2} ms | RSS: {rss_after_multi_batch:.2} MB",
            save_res.len()
        );

        // 4. Giant single Solidity file (10,000 lines) — Batch Replace + Undo + Redo + 10k sequential edits!
        let giant_path = tmp_root.join("contracts/MegaVault.sol");
        let mut giant_sol = String::with_capacity(500_000);
        giant_sol.push_str(
            "// SPDX-License-Identifier: MIT\npragma solidity ^0.8.28;\ncontract MegaVault {\n",
        );
        for i in 0..2000 {
            giant_sol.push_str(&format!(
                "    /// @notice Tranche {i}\n    function action_{i}(uint256 amount) external {{\n        require(msg.sender != address(0));\n        uint256 nextVal = amount + {i};\n    }}\n"
            ));
        }
        giant_sol.push_str("}\n");
        fs::write(&giant_path, &giant_sol).expect("write giant sol");

        let t_open_giant = Instant::now();
        app.open_file(&giant_path, None);
        let open_giant_ms = t_open_giant.elapsed().as_secs_f64() * 1000.0;
        let giant_lines = app.editor.active_doc().map_or(0, |d| d.line_count());

        // Find & Replace All on 10,000-line file (4,000 matches of `amount`)
        let t_find_giant = Instant::now();
        app.editor.open_replace();
        app.editor.find.query = "amount".to_string();
        app.editor.find.replacement = "depositAmount".to_string();
        app.editor.refresh_find();
        let found_giant = app.editor.find.matches.len();
        let find_giant_ms = t_find_giant.elapsed().as_secs_f64() * 1000.0;

        let t_rep_giant = Instant::now();
        let rep_giant = app.editor.find_replace_all();
        let rep_giant_ms = t_rep_giant.elapsed().as_secs_f64() * 1000.0;

        let t_undo = Instant::now();
        let undone = app.editor.active_doc_mut().is_some_and(|d| d.undo());
        let undo_ms = t_undo.elapsed().as_secs_f64() * 1000.0;

        let t_redo = Instant::now();
        let redone = app.editor.active_doc_mut().is_some_and(|d| d.redo());
        let redo_ms = t_redo.elapsed().as_secs_f64() * 1000.0;
        app.editor.find.close();

        println!(
            "[4] Giant .sol ({giant_lines} lines): open={open_giant_ms:.2} ms | find({found_giant})={find_giant_ms:.2} ms | replace_all({rep_giant})={rep_giant_ms:.2} ms | undo({undone})={undo_ms:.2} ms | redo({redone})={redo_ms:.2} ms"
        );

        // 5. 10,000 sequential buffer edits on the 10,000-line file.
        let t_10k = Instant::now();
        if let Some(doc) = app.editor.active_doc_mut() {
            doc.goto_line(500);
            for i in 0..10_000usize {
                match i % 5 {
                    0 => doc.insert_char('x'),
                    1 => doc.insert_char('_'),
                    2 => doc.backspace(),
                    3 => doc.insert_char('1'),
                    _ => doc.move_right(false),
                }
            }
        }
        let edits_10k_ms = t_10k.elapsed().as_secs_f64() * 1000.0;
        println!(
            "[5] 10,000 sequential edits (10k-line rope): {edits_10k_ms:.2} ms ({:.2} µs/op · {:.0} ops/s)",
            (edits_10k_ms * 1000.0) / 10_000.0,
            10_000.0 / (edits_10k_ms / 1000.0).max(0.000_001)
        );

        // 6. Full TUI Render + Solidity Syntax Highlighting + 200 Scroll Frames (140x42).
        app.dispatch(Action::MoveDocStart { select: false });
        let t_first_sol = Instant::now();
        terminal.draw(|f| app.render(f)).expect("first sol frame");
        let first_sol_ms = t_first_sol.elapsed().as_secs_f64() * 1000.0;

        let mut frame_times_ms = Vec::with_capacity(200);
        for step in 0..200 {
            let kind = if step < 120 {
                MouseEventKind::ScrollDown
            } else {
                MouseEventKind::ScrollUp
            };
            let t_f = Instant::now();
            app.handle_event(Event::Mouse(MouseEvent {
                kind,
                column: 70,
                row: 20,
                modifiers: KeyModifiers::NONE,
            }));
            terminal.draw(|f| app.render(f)).expect("scroll frame");
            frame_times_ms.push(t_f.elapsed().as_secs_f64() * 1000.0);
        }
        frame_times_ms.sort_by(|a, b| a.total_cmp(b));
        let avg_ms: f64 = frame_times_ms.iter().sum::<f64>() / frame_times_ms.len() as f64;
        let p95_ms = frame_times_ms[(frame_times_ms.len() * 95) / 100];
        let max_ms = *frame_times_ms.last().unwrap_or(&0.0);
        println!(
            "[6] Solidity Highlight + 200 Scroll Frames (140x42): 1st={first_sol_ms:.2} ms | avg={avg_ms:.2} ms ({:.0} FPS) | p95={p95_ms:.2} ms | max={max_ms:.2} ms",
            1000.0 / avg_ms.max(0.001)
        );

        // 7. Fuzzy Quick Open scoring across 10,000 workspace paths.
        let paths_10k: Vec<String> = (0..10_000)
            .map(|i| {
                format!(
                    "packages/module_{}/src/contracts/VaultManager_{i}.sol",
                    i % 50
                )
            })
            .collect();
        let t_fuzzy = Instant::now();
        let mut hits = 0usize;
        for p in &paths_10k {
            if fuzzy_match("vmgr99", p).is_some() {
                hits += 1;
            }
        }
        let fuzzy_ms = t_fuzzy.elapsed().as_secs_f64() * 1000.0;
        println!(
            "[7] Fuzzy Quick Open (10,000 paths, query='vmgr99'): {fuzzy_ms:.2} ms ({hits} matches)"
        );

        // 8. Blockchain Web3 Static Audit across all 250 files (84 .sol + 83 .rs + 83 .ts).
        let t_audit = Instant::now();
        app.blockchain.analyze_workspace(&tmp_root);
        let audit_ms = t_audit.elapsed().as_secs_f64() * 1000.0;
        let findings = app.blockchain.findings.len();
        println!(
            "[8] Web3 Static Security + Storage/Rent Audit (251 files): {audit_ms:.2} ms ({findings} findings)"
        );

        let rss_end = read_proc_kb("VmRSS:");
        let hwm_peak = read_proc_kb("VmHWM:");
        println!(
            "[9] Final Memory after 251 open tabs (~120k lines) + batch edits + audit: RSS={rss_end:.2} MB | Peak HWM={hwm_peak:.2} MB"
        );
        println!("================================================================\n");

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn media_viewer_opens_png_gif_svg_renders_and_toggles_svg_code() {
        use std::fs;
        use std::thread;

        let tmp_dir =
            std::env::temp_dir().join(format!("nimodo_media_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("mkdir");

        // 1. Create a real PNG image (16x16 gradient).
        let png_path = tmp_dir.join("sample.png");
        let mut img = image::RgbaImage::new(16, 16);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgba([(x * 15) as u8, (y * 15) as u8, 220, 255]);
        }
        img.save(&png_path).expect("save png");

        // 2. Create a real 2-frame animated GIF.
        let gif_path = tmp_dir.join("anim.gif");
        {
            let file = fs::File::create(&gif_path).expect("create gif");
            let mut enc = image::codecs::gif::GifEncoder::new(file);
            let f1 = image::Frame::from_parts(
                image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 60, 60, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(40, 1),
            );
            let f2 = image::Frame::from_parts(
                image::RgbaImage::from_pixel(8, 8, image::Rgba([60, 180, 255, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(40, 1),
            );
            enc.encode_frames([f1, f2]).expect("encode gif");
        }

        // 3. Create a real SVG file.
        let svg_path = tmp_dir.join("logo.svg");
        fs::write(
            &svg_path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" fill="#18181B"/><rect x="12" y="12" width="18" height="18" fill="#FFFFFF"/><rect x="34" y="34" width="18" height="18" fill="#FFFFFF"/></svg>"##,
        )
        .expect("write svg");

        let mut app = App::new(
            tmp_dir.clone(),
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.config.lint_on_save = false;
        app.config.git_blame = false;
        let backend = TestBackend::new(110, 34);
        let mut terminal = Terminal::new(backend).expect("backend");

        // Open PNG -> media_preview active, background decode completes, renders without panic.
        app.open_file(&png_path, None);
        assert!(app.editor.active_doc().is_some_and(|d| d.media_preview));
        assert!(app.editor.active_doc().is_some_and(|d| d.is_binary_media));
        for _ in 0..40 {
            if app.poll_background_dirty() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        terminal.draw(|f| app.render(f)).expect("png render");

        // Zoom in / reset / grid toggle via keyboard.
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Char('+'),
            KeyModifiers::NONE,
        )));
        assert_eq!(
            app.media.get(&png_path).and_then(|e| e.zoom_percent),
            Some(125)
        );
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Char('0'),
            KeyModifiers::NONE,
        )));
        assert_eq!(app.media.get(&png_path).and_then(|e| e.zoom_percent), None);

        // Open animated GIF -> plays & steps frames.
        app.open_file(&gif_path, None);
        for _ in 0..40 {
            if app.poll_background_dirty() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(app.media.get(&gif_path).map(|e| e.frame_count()), Some(2));
        terminal.draw(|f| app.render(f)).expect("gif render");
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Right,
            KeyModifiers::NONE,
        )));
        assert_eq!(app.media.get(&gif_path).map(|e| e.current_frame), Some(1));

        // Open SVG -> starts in visual preview, `E` switches to XML code, `Alt+V` switches back!
        app.open_file(&svg_path, None);
        assert!(app.editor.active_doc().is_some_and(|d| d.media_preview));
        assert!(app.editor.active_doc().is_some_and(|d| !d.is_binary_media));
        for _ in 0..80 {
            if app.poll_background_dirty() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        terminal
            .draw(|f| app.render(f))
            .expect("svg preview render");

        // Press E -> XML source editor.
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Char('e'),
            KeyModifiers::NONE,
        )));
        assert!(app.editor.active_doc().is_some_and(|d| !d.media_preview));
        terminal.draw(|f| app.render(f)).expect("svg xml render");

        // Press Alt+V -> back to visual preview.
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Char('v'),
            KeyModifiers::ALT,
        )));
        assert!(app.editor.active_doc().is_some_and(|d| d.media_preview));
        terminal
            .draw(|f| app.render(f))
            .expect("svg back to preview render");

        // Press Ctrl+W -> closes each active media viewer tab cleanly.
        assert_eq!(app.editor.docs.len(), 3);
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Char('w'),
            KeyModifiers::CONTROL,
        )));
        assert_eq!(app.editor.docs.len(), 2);
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Char('w'),
            KeyModifiers::CONTROL,
        )));
        assert_eq!(app.editor.docs.len(), 1);
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Char('w'),
            KeyModifiers::CONTROL,
        )));
        assert!(app.editor.docs.is_empty());

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn right_click_context_menu_preserves_selection_copies_pastes_and_works_in_terminal() {
        let mut app = App::new(
            PathBuf::from("."),
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Ascii),
            Some(false),
        );
        app.explorer.visible = false;
        app.editor.new_untitled();
        if let Some(doc) = app.editor.active_doc_mut() {
            doc.insert_str("hello world\nsecond line");
            doc.cursor = crate::features::editor::buffer::Position::new(0, 0);
            doc.anchor = None;
        }

        let backend = TestBackend::new(110, 34);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("initial render");

        // 1. Select "hello" using mouse drag (columns 0..5 on line 0).
        let text_area = app.editor.geometry.text_area;
        let code_x = text_area.x + app.editor.geometry.gutter_width;
        let line0_y = text_area.y;

        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: code_x,
            row: line0_y,
            modifiers: KeyModifiers::NONE,
        }));
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: code_x + 5,
            row: line0_y,
            modifiers: KeyModifiers::NONE,
        }));
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: code_x + 5,
            row: line0_y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(
            app.editor.active_doc().and_then(|d| d.selected_text()),
            Some("hello".to_string())
        );

        // 2. Right-click inside the editor -> opens context menu without clearing selection!
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: code_x + 2,
            row: line0_y,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.context_menu.is_some());
        assert_eq!(
            app.editor.active_doc().and_then(|d| d.selected_text()),
            Some("hello".to_string())
        );
        terminal
            .draw(|f| app.render(f))
            .expect("context menu render");

        // 3. Left-click "Copy" (row 1 inside menu inner_rect) -> copies "hello" and closes menu.
        let inner = app.context_menu.as_ref().expect("menu open").inner_rect;
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: inner.x + 2,
            row: inner.y + 1,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.context_menu.is_none());
        assert_eq!(app.clipboard.get_text(), "hello");

        // 4. Right-click without selection on line 1, move down to Paste (index 2) and press Enter.
        if let Some(doc) = app.editor.active_doc_mut() {
            doc.anchor = None;
        }
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: code_x,
            row: line0_y + 1,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.context_menu.is_some());
        terminal.draw(|f| app.render(f)).expect("menu paste render");
        // Without selection, index 0 is Cut Line -> Down -> Copy Line (1) -> Down -> Paste (2).
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert!(app.context_menu.is_none());
        assert_eq!(
            app.editor.active_doc().map(|d| d.rope.line(1).to_string()),
            Some("hellosecond line".to_string())
        );

        // 5. Esc dismisses context menu cleanly.
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: code_x,
            row: line0_y,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.context_menu.is_some());
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert!(app.context_menu.is_none());
    }

    #[test]
    fn explorer_right_click_context_menu_renames_file_and_updates_open_tab() {
        use std::fs;

        let tmp_dir =
            std::env::temp_dir().join(format!("nimodo_explorer_ctx_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("mkdir");
        let old_file = tmp_dir.join("alpha.rs");
        fs::write(&old_file, "fn main() {}\n").expect("write");

        let mut app = App::new(
            tmp_dir.clone(),
            Some(old_file.clone()),
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Ascii),
            Some(false),
        );
        app.config.lint_on_save = false;
        app.config.git_blame = false;
        app.explorer.visible = true;

        let backend = TestBackend::new(110, 34);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("initial render");

        let list_area = app.explorer.geometry.list_area;
        assert!(!app.explorer.entries.is_empty());

        // Right-click on the first Explorer row (`alpha.rs`).
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: list_area.x + 2,
            row: list_area.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.context_menu.is_some());
        assert_eq!(app.focus, Focus::Explorer);
        terminal.draw(|f| app.render(f)).expect("menu render");

        // Click "Copy" (row index 5 in `for_explorer`) then right-click & click "Paste" (row index 6).
        let inner = app.context_menu.as_ref().expect("menu").inner_rect;
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: inner.x + 2,
            row: inner.y + 5,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.explorer.has_clipboard());

        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: list_area.x + 2,
            row: list_area.y,
            modifiers: KeyModifiers::NONE,
        }));
        terminal.draw(|f| app.render(f)).expect("menu paste render");
        let inner = app.context_menu.as_ref().expect("menu").inner_rect;
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: inner.x + 2,
            row: inner.y + 6,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(tmp_dir.join("alpha copy.rs").exists());

        // Right-click on `alpha.rs` (sorted row 1 after `alpha copy.rs`) and click "Rename" (row index 9).
        let alpha_row = app
            .explorer
            .entries
            .iter()
            .position(|e| e.name == "alpha.rs")
            .expect("alpha row") as u16;
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: list_area.x + 2,
            row: list_area.y + alpha_row,
            modifiers: KeyModifiers::NONE,
        }));
        terminal
            .draw(|f| app.render(f))
            .expect("menu rename render");
        let inner = app.context_menu.as_ref().expect("menu").inner_rect;
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: inner.x + 2,
            row: inner.y + 9,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.context_menu.is_none());
        assert!(matches!(
            app.explorer.prompt.as_ref().map(|p| &p.kind),
            Some(ExplorerPromptKind::Rename(_))
        ));

        // Edit prompt input to `beta.rs` and press Enter.
        if let Some(prompt) = &mut app.explorer.prompt {
            prompt.input = "beta.rs".to_string();
        }
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));

        let new_file = tmp_dir.join("beta.rs");
        assert!(!old_file.exists());
        assert!(new_file.exists());
        assert_eq!(
            app.editor.active_doc().map(|d| d.title.as_str()),
            Some("beta.rs")
        );

        // Cut `beta.rs` and paste it into a new `nested` subfolder -> moves file & updates open tab!
        let nested = tmp_dir.join("nested");
        fs::create_dir_all(&nested).expect("nested");
        app.explorer.refresh();
        let beta_idx = app
            .explorer
            .entries
            .iter()
            .position(|e| e.name == "beta.rs")
            .expect("beta idx");
        app.explorer.selected = beta_idx;
        app.execute_context_menu_action(ContextMenuAction::ExplorerCut);

        let nested_idx = app
            .explorer
            .entries
            .iter()
            .position(|e| e.name == "nested")
            .expect("nested idx");
        app.explorer.selected = nested_idx;
        app.execute_context_menu_action(ContextMenuAction::ExplorerPaste);

        assert!(!new_file.exists());
        assert!(nested.join("beta.rs").exists());
        assert_eq!(
            app.editor.active_doc().and_then(|d| d.path.clone()),
            Some(nested.join("beta.rs"))
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn web3_inspector_4_tabs_ix_pda_map_quick_fix_and_selector_copy_work() {
        use std::fs;

        let tmp_dir =
            std::env::temp_dir().join(format!("nimodo_web3_supercharge_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(tmp_dir.join("programs/demo/src")).expect("mkdir");

        let sol_path = tmp_dir.join("Vault.sol");
        fs::write(
            &sol_path,
            "pragma solidity ^0.8.20;\ncontract Vault {\n    bool public paused;\n    uint256 public total;\n    address public owner;\n    function transfer(address to, uint256 amt) external { require(tx.origin == owner); }\n}\n",
        )
        .expect("write sol");

        let rs_path = tmp_dir.join("programs/demo/src/lib.rs");
        fs::write(
            &rs_path,
            "use anchor_lang::prelude::*;\n#[derive(Accounts)]\npub struct Init<'info> {\n    #[account(init, payer = authority, space = 8 + 8, seeds = [b\"v\"], bump)]\n    pub vault: Account<'info, VaultState>,\n    pub authority: Signer<'info>,\n}\n#[account]\npub struct VaultState { pub total: u64 }\n#[program]\npub mod demo {\n    use super::*;\n    pub fn initialize(ctx: Context<Init>) -> Result<()> { Ok(()) }\n}\n",
        )
        .expect("write rs");

        let mut app = App::new(
            tmp_dir.clone(),
            Some(sol_path.clone()),
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Ascii),
            Some(true),
        );
        app.config.lint_on_save = false;
        app.config.git_blame = false;
        app.blockchain.open_modal(&tmp_dir);

        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).expect("backend");

        // Render all 4 Blockchain Inspector tabs cleanly without panic.
        for tab in [
            BlockchainTab::Findings,
            BlockchainTab::IxPdaMap,
            BlockchainTab::SelectorsLayouts,
            BlockchainTab::Converter,
        ] {
            app.blockchain.tab = tab;
            if tab == BlockchainTab::Converter {
                app.blockchain.converter_input = "1.5 sol".to_string();
            }
            terminal.draw(|f| app.render(f)).expect("render web3 tab");
        }
        assert_eq!(app.blockchain.instructions.len(), 1);
        assert_eq!(app.blockchain.instructions[0].name, "initialize");
        assert_eq!(app.blockchain.instructions[0].status, "PASS");
        assert_eq!(app.blockchain.instructions[0].pda_count, 1);

        // Close modal, copy ERC-20 `transfer(address,uint256)` selector `0xa9059cbb` on line 5.
        app.blockchain.close_modal();
        if let Some(doc) = app.editor.active_doc_mut() {
            doc.cursor.line = 5;
        }
        app.dispatch(Action::Web3CopySelector);
        assert_eq!(app.clipboard.get_text(), "0xa9059cbb");

        // Run `Alt+Enter` Web3 Quick-Fix on line 5 (`tx.origin` -> `msg.sender`).
        app.dispatch(Action::Web3QuickFix);
        assert!(
            app.editor
                .active_doc()
                .map(|d| d.rope.line(5).to_string())
                .unwrap_or_default()
                .contains("msg.sender")
        );

        // Auto-Pack Solidity Storage slots on line 2 (`uint256`, `address`, `bool` -> 2 slots).
        if let Some(doc) = app.editor.active_doc_mut() {
            doc.cursor.line = 2;
        }
        app.dispatch(Action::Web3AutoPackStorage);
        assert!(
            app.editor
                .active_doc()
                .map(|d| d.rope.line(2).to_string())
                .unwrap_or_default()
                .contains("uint256")
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn open_folder_and_open_file_dialogs_switch_workspace_and_open_file() {
        use std::fs;

        let base =
            std::env::temp_dir().join(format!("nimodo_open_folder_test_{}", std::process::id()));
        let ws_a = base.join("ws_a");
        let ws_b = base.join("ws_b");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&ws_a).expect("ws_a");
        fs::create_dir_all(&ws_b).expect("ws_b");
        let file_b = ws_b.join("hello.txt");
        fs::write(&file_b, "from workspace b\n").expect("write");

        let mut app = App::new(
            ws_a.clone(),
            None,
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Ascii),
            Some(false),
        );
        app.config.lint_on_save = false;
        app.config.git_blame = false;
        let backend = TestBackend::new(110, 34);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("welcome render");

        // Click `[ Open Dir ]` button in Explorer toolbar -> opens OpenFolder modal.
        let btn = app.explorer.geometry.open_folder_btn_rect;
        assert!(btn.width > 0);
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: btn.x + 1,
            row: btn.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.palette.open, Some(OverlayKind::OpenFolder));
        terminal
            .draw(|f| app.render(f))
            .expect("open folder render");

        // Go up to parent (`base`), enter `ws_b`, and confirm opening `ws_b`.
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Backspace,
            KeyModifiers::NONE,
        )));
        let ws_b_idx = app
            .palette
            .browser_entries
            .iter()
            .position(|e| e.label == "ws_b/")
            .expect("ws_b listed");
        app.palette.selected = ws_b_idx;
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::CONTROL,
        )));
        assert_eq!(app.palette.open, None);
        assert_eq!(
            app.workspace_root.canonicalize().ok(),
            ws_b.canonicalize().ok()
        );

        // Open File dialog (`Ctrl+O`) and open `hello.txt`.
        app.dispatch(Action::OpenFileDialog);
        assert_eq!(app.palette.open, Some(OverlayKind::OpenFile));
        terminal.draw(|f| app.render(f)).expect("open file render");
        let file_idx = app
            .palette
            .browser_entries
            .iter()
            .position(|e| e.label == "hello.txt")
            .expect("hello.txt listed");
        app.palette.selected = file_idx;
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert_eq!(app.palette.open, None);
        assert_eq!(
            app.editor.active_doc().map(|d| d.title.as_str()),
            Some("hello.txt")
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn horizontal_scrollbar_appears_on_long_lines_and_scrolls_via_wheel_and_drag() {
        use std::fs;

        let base = std::env::temp_dir().join(format!("nimodo_hscroll_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("base");
        let file = base.join("long.txt");
        let long_line = "x".repeat(200);
        fs::write(&file, format!("{long_line}\nshort\n")).expect("write");

        let mut app = App::new(
            base.clone(),
            Some(file),
            Some(ThemeId::OneDarkPro),
            Some(IconMode::Ascii),
            Some(false),
        );
        app.config.lint_on_save = false;
        app.config.git_blame = false;
        app.explorer.visible = false;

        let backend = TestBackend::new(60, 20);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("render");

        let h_sb = app.editor.geometry.h_scrollbar_rect;
        let max_sx = app.editor.geometry.max_scroll_x;
        assert!(h_sb.width > 0, "expected horizontal scrollbar to appear");
        assert!(max_sx > 100, "expected large max_scroll_x, got {max_sx}");

        // Native horizontal scroll right persists after re-render.
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollRight,
            column: h_sb.x + 2,
            row: h_sb.y.saturating_sub(2),
            modifiers: KeyModifiers::NONE,
        }));
        terminal.draw(|f| app.render(f)).expect("render");
        let after_right = app.editor.active_doc().expect("doc").scroll_x;
        assert_eq!(after_right, 6);

        // Shift + ScrollDown also scrolls horizontally.
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: h_sb.x + 2,
            row: h_sb.y.saturating_sub(2),
            modifiers: KeyModifiers::SHIFT,
        }));
        terminal.draw(|f| app.render(f)).expect("render");
        let after_shift_down = app.editor.active_doc().expect("doc").scroll_x;
        assert_eq!(after_shift_down, 12);

        // Alt + ScrollDown / ScrollUp also scrolls horizontally (Konsole-friendly).
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: h_sb.x + 2,
            row: h_sb.y.saturating_sub(2),
            modifiers: KeyModifiers::ALT,
        }));
        terminal.draw(|f| app.render(f)).expect("render");
        assert_eq!(app.editor.active_doc().expect("doc").scroll_x, 18);

        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: h_sb.x + 2,
            row: h_sb.y.saturating_sub(2),
            modifiers: KeyModifiers::ALT,
        }));
        terminal.draw(|f| app.render(f)).expect("render");
        assert_eq!(app.editor.active_doc().expect("doc").scroll_x, 12);

        // Plain ScrollDown / ScrollUp over the horizontal scrollbar row scrolls horizontally.
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: h_sb.x + 2,
            row: h_sb.y,
            modifiers: KeyModifiers::NONE,
        }));
        terminal.draw(|f| app.render(f)).expect("render");
        assert_eq!(app.editor.active_doc().expect("doc").scroll_x, 18);

        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: h_sb.x + 2,
            row: h_sb.y,
            modifiers: KeyModifiers::NONE,
        }));
        terminal.draw(|f| app.render(f)).expect("render");
        assert_eq!(app.editor.active_doc().expect("doc").scroll_x, 12);

        // Clicking near right end jumps near max_scroll_x.
        let click_col = h_sb.x + h_sb.width.saturating_sub(1);
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: click_col,
            row: h_sb.y,
            modifiers: KeyModifiers::NONE,
        }));
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: click_col,
            row: h_sb.y,
            modifiers: KeyModifiers::NONE,
        }));
        terminal.draw(|f| app.render(f)).expect("render");
        let after_click = app.editor.active_doc().expect("doc").scroll_x;
        assert_eq!(after_click, max_sx);

        // ScrollLeft decreases scroll_x.
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollLeft,
            column: h_sb.x + 2,
            row: h_sb.y.saturating_sub(2),
            modifiers: KeyModifiers::NONE,
        }));
        terminal.draw(|f| app.render(f)).expect("render");
        let after_left = app.editor.active_doc().expect("doc").scroll_x;
        assert_eq!(after_left, max_sx - 6);

        // Enabling word wrap hides the horizontal scrollbar and resets scroll_x to 0.
        app.dispatch(Action::ToggleWordWrap);
        terminal.draw(|f| app.render(f)).expect("render");
        assert_eq!(app.editor.geometry.h_scrollbar_rect.width, 0);
        assert_eq!(app.editor.active_doc().expect("doc").scroll_x, 0);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn tasks_markdown_multiline_ctrl_enter_and_priorities_work() {
        let dir =
            std::env::temp_dir().join(format!("nimodo_tasks_md_ui_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        let mut app = App::new(
            dir.clone(),
            None,
            Some(ThemeId::TokyoNight),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.config.lint_on_save = false;
        app.config.git_blame = false;
        app.dispatch(Action::ToggleTasks);
        assert_eq!(app.focus, Focus::Tasks);

        // Open new task prompt (`a`), enter heading, Ctrl+Enter newline, checklist + link, Tab x2 -> Urgent, Enter to save.
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Char('a'),
            KeyModifiers::NONE,
        )));
        for ch in "# Release".chars() {
            app.handle_event(Event::Key(KeyEvent::new(
                KeyCode::Char(ch),
                KeyModifiers::NONE,
            )));
        }
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::CONTROL,
        )));
        for ch in "- [x] **Done** [docs](https://example.com)".chars() {
            app.handle_event(Event::Key(KeyEvent::new(
                KeyCode::Char(ch),
                KeyModifiers::NONE,
            )));
        }
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));

        assert_eq!(app.tasks.items.len(), 1);
        assert_eq!(app.tasks.items[0].priority, TaskPriority::Urgent);
        assert!(app.tasks.items[0].title.contains('\n'));

        app.explorer.set_width(38);
        let backend = TestBackend::new(110, 30);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| app.render(f)).expect("render md tasks");

        let buf = terminal.backend().buffer();
        let sidebar_text: String = (0..30)
            .map(|y| (0..44).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            sidebar_text.contains("Urgente"),
            "expected Urgente badge:\n{sidebar_text}"
        );
        assert!(
            sidebar_text.contains("Release"),
            "expected heading:\n{sidebar_text}"
        );
        assert!(
            sidebar_text.contains("docs"),
            "expected link label:\n{sidebar_text}"
        );

        let has_bold = (0..30).any(|y| {
            (0..44).any(|x| {
                buf[(x, y)]
                    .modifier
                    .contains(ratatui::style::Modifier::BOLD)
            })
        });
        let has_underlined = (0..30).any(|y| {
            (0..44).any(|x| {
                buf[(x, y)]
                    .modifier
                    .contains(ratatui::style::Modifier::UNDERLINED)
            })
        });
        assert!(has_bold, "expected bold Markdown text");
        assert!(has_underlined, "expected underlined Markdown link");

        // Clicking priority badge cycles Urgent -> Low ("Baja").
        let prio_rect = app.tasks.geometry.row_hits[0].priority_rect;
        assert!(prio_rect.width > 0);
        app.handle_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: prio_rect.x + 1,
            row: prio_rect.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.tasks.items[0].priority, TaskPriority::Low);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tasks_prompt_arrow_keys_edit_middle_and_multiline() {
        let dir =
            std::env::temp_dir().join(format!("nimodo_tasks_arrows_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        let mut app = App::new(
            dir.clone(),
            None,
            Some(ThemeId::TokyoNight),
            Some(IconMode::Unicode),
            Some(false),
        );
        app.config.lint_on_save = false;
        app.config.git_blame = false;
        app.explorer.set_width(36);
        app.dispatch(Action::ToggleTasks);
        assert_eq!(app.focus, Focus::Tasks);

        let backend = TestBackend::new(100, 28);
        let mut terminal = Terminal::new(backend).expect("backend");

        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Char('a'),
            KeyModifiers::NONE,
        )));
        for ch in "Hola mundo".chars() {
            app.handle_event(Event::Key(KeyEvent::new(
                KeyCode::Char(ch),
                KeyModifiers::NONE,
            )));
        }
        terminal.draw(|f| app.render(f)).expect("render end");
        let end_pos = terminal.get_cursor_position().expect("cursor pos end");

        for _ in 0..5 {
            app.handle_event(Event::Key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE)));
        }
        terminal.draw(|f| app.render(f)).expect("render mid");
        let mid_pos = terminal.get_cursor_position().expect("cursor pos mid");
        assert!(
            mid_pos.x < end_pos.x,
            "expected cursor to move left ({mid_pos:?} vs {end_pos:?})"
        );
        assert_eq!(mid_pos.y, end_pos.y);

        for ch in "gran ".chars() {
            app.handle_event(Event::Key(KeyEvent::new(
                KeyCode::Char(ch),
                KeyModifiers::NONE,
            )));
        }
        if let Some(TaskPrompt::NewTask { input, .. }) = &app.tasks.prompt {
            assert_eq!(input, "Hola gran mundo");
        } else {
            panic!("expected NewTask prompt");
        }

        // Delete removes 'm' right under the cursor.
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Delete,
            KeyModifiers::NONE,
        )));
        if let Some(TaskPrompt::NewTask { input, .. }) = &app.tasks.prompt {
            assert_eq!(input, "Hola gran undo");
        } else {
            panic!("expected NewTask prompt");
        }

        // Jump to end, insert newline, type line 2, move Up + Home, prepend "- ".
        app.handle_event(Event::Key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)));
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::CONTROL,
        )));
        for ch in "linea 2".chars() {
            app.handle_event(Event::Key(KeyEvent::new(
                KeyCode::Char(ch),
                KeyModifiers::NONE,
            )));
        }
        terminal.draw(|f| app.render(f)).expect("render line 2");
        let line2_pos = terminal.get_cursor_position().expect("cursor line 2");

        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
        terminal.draw(|f| app.render(f)).expect("render line 1");
        let line1_pos = terminal.get_cursor_position().expect("cursor line 1");
        assert_eq!(line1_pos.y + 1, line2_pos.y);

        app.handle_event(Event::Key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE)));
        for ch in "- ".chars() {
            app.handle_event(Event::Key(KeyEvent::new(
                KeyCode::Char(ch),
                KeyModifiers::NONE,
            )));
        }
        if let Some(TaskPrompt::NewTask { input, .. }) = &app.tasks.prompt {
            assert_eq!(input, "- Hola gran undo\nlinea 2");
        } else {
            panic!("expected NewTask prompt");
        }

        // Save with Enter and verify final stored text.
        app.handle_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert_eq!(app.tasks.items[0].title, "- Hola gran undo\nlinea 2");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
