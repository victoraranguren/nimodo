pub mod view;

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use ratatui::layout::Rect;

use crate::core::error::NimodoError;

/// Individual PTY terminal session with its own shell, alias, scrollback, and vt100 screen.
pub struct TerminalSession {
    pub alias: String,
    pub scrollback_offset: usize,
    parser: Option<Arc<Mutex<vt100::Parser>>>,
    writer: Option<Box<dyn Write + Send>>,
    master: Option<Box<dyn MasterPty + Send>>,
    last_size: (u16, u16),
}

impl TerminalSession {
    fn spawn(
        cwd: &Path,
        rows: u16,
        cols: u16,
        alias_override: Option<String>,
        dirty: Arc<AtomicBool>,
    ) -> Result<Self, NimodoError> {
        let rows = rows.max(4);
        let cols = cols.max(20);
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| NimodoError::TerminalSpawn(e.to_string()))?;

        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string());
        let shell_label = Path::new(&shell)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("shell")
            .to_string();

        let mut cmd = CommandBuilder::new(&shell);
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");

        let _child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| NimodoError::TerminalSpawn(e.to_string()))?;

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| NimodoError::TerminalSpawn(e.to_string()))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| NimodoError::TerminalSpawn(e.to_string()))?;

        let parser = Arc::new(Mutex::new(vt100::Parser::new(rows, cols, 500)));
        let parser_bg = Arc::clone(&parser);

        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if let Ok(mut guard) = parser_bg.lock() {
                    guard.process(&buf[..n]);
                }
                dirty.store(true, Ordering::Release);
            }
            dirty.store(true, Ordering::Release);
        });

        let alias = alias_override.unwrap_or(shell_label);
        Ok(Self {
            alias,
            scrollback_offset: 0,
            parser: Some(parser),
            writer: Some(writer),
            master: Some(pair.master),
            last_size: (rows, cols),
        })
    }

    pub fn resize_if_needed(&mut self, rows: u16, cols: u16) {
        let rows = rows.max(2);
        let cols = cols.max(10);
        if self.last_size == (rows, cols) {
            return;
        }
        self.last_size = (rows, cols);

        if let Some(master) = &self.master {
            let _ = master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
        if let Some(parser) = &self.parser
            && let Ok(mut guard) = parser.lock()
        {
            guard.set_size(rows, cols);
        }
    }

    pub fn scroll_up(&mut self, lines: usize) {
        if let Some(parser) = &self.parser
            && let Ok(mut guard) = parser.lock()
        {
            let target = self.scrollback_offset.saturating_add(lines).min(500);
            guard.set_scrollback(target);
            self.scrollback_offset = guard.screen().scrollback();
        }
    }

    pub fn scroll_down(&mut self, lines: usize) {
        if let Some(parser) = &self.parser
            && let Ok(mut guard) = parser.lock()
        {
            let target = self.scrollback_offset.saturating_sub(lines);
            guard.set_scrollback(target);
            self.scrollback_offset = guard.screen().scrollback();
        }
    }

    pub fn scroll_to_bottom(&mut self) {
        if self.scrollback_offset == 0 {
            return;
        }
        self.scrollback_offset = 0;
        if let Some(parser) = &self.parser
            && let Ok(mut guard) = parser.lock()
        {
            guard.set_scrollback(0);
        }
    }

    fn write_raw(&mut self, bytes: &[u8]) {
        if let Some(writer) = &mut self.writer {
            let _ = writer.write_all(bytes);
            let _ = writer.flush();
        }
    }

    pub fn parser(&self) -> Option<&Arc<Mutex<vt100::Parser>>> {
        self.parser.as_ref()
    }
}

/// Cell coordinate inside the visible PTY grid (`0`-indexed row and col).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TerminalPos {
    pub row: u16,
    pub col: u16,
}

/// Inclusive cell selection range inside the active terminal viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSelection {
    pub anchor: TerminalPos,
    pub head: TerminalPos,
}

impl TerminalSelection {
    pub fn ordered(&self) -> (TerminalPos, TerminalPos) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    pub fn contains(&self, row: u16, col: u16) -> bool {
        let (start, end) = self.ordered();
        let pos = TerminalPos { row, col };
        pos >= start && pos <= end
    }
}

/// Hit-test geometry for VS Code multi-terminal controls (`[+ New]`, `[Alias]`, `[×]`, `[Copy]`,
/// PTY text area, and sessions sidebar).
#[derive(Debug, Default, Clone)]
pub struct TerminalGeometry {
    pub panel_area: Rect,
    pub pty_area: Rect,
    pub copy_btn_rect: Rect,
    pub zoom_btn_rect: Rect,
    pub new_btn_rect: Rect,
    pub rename_btn_rect: Rect,
    pub kill_btn_rect: Rect,
    pub list_area: Rect,
    /// `(row_rect, close_btn_rect, session_index)`
    pub session_hits: Vec<(Rect, Rect, usize)>,
}

/// VS Code-style multi-terminal manager with `+ New`, custom session aliases, per-session scrollback,
/// mouse text selection & copy/paste, and clickable right-hand session switcher.
pub struct IntegratedTerminal {
    pub visible: bool,
    pub height: u16,
    pub area: Rect,
    pub sessions: Vec<TerminalSession>,
    pub active: usize,
    pub rename_input: Option<String>,
    pub spawn_error: Option<String>,
    pub selection: Option<TerminalSelection>,
    selection_anchor: Option<TerminalPos>,
    pub geometry: TerminalGeometry,
    dirty: Arc<AtomicBool>,
}

impl Default for IntegratedTerminal {
    fn default() -> Self {
        Self::new()
    }
}

impl IntegratedTerminal {
    pub fn new() -> Self {
        Self {
            visible: false,
            height: 13,
            area: Rect::default(),
            sessions: Vec::new(),
            active: 0,
            rename_input: None,
            spawn_error: None,
            selection: None,
            selection_anchor: None,
            geometry: TerminalGeometry::default(),
            dirty: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn is_running(&self) -> bool {
        !self.sessions.is_empty()
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn active_session(&self) -> Option<&TerminalSession> {
        self.sessions.get(self.active)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut TerminalSession> {
        self.sessions.get_mut(self.active)
    }

    pub fn ensure_started(&mut self, cwd: &Path, rows: u16, cols: u16) -> Result<(), NimodoError> {
        if !self.sessions.is_empty() {
            return Ok(());
        }
        self.spawn_new_session(cwd, rows, cols, None)?;
        Ok(())
    }

    pub fn spawn_new_session(
        &mut self,
        cwd: &Path,
        rows: u16,
        cols: u16,
        alias: Option<String>,
    ) -> Result<usize, NimodoError> {
        let session = TerminalSession::spawn(cwd, rows, cols, alias, Arc::clone(&self.dirty))?;
        self.sessions.push(session);
        self.active = self.sessions.len() - 1;
        self.spawn_error = None;
        self.rename_input = None;
        self.clear_selection();
        Ok(self.active)
    }

    /// Reuses an existing session with `alias` (or spawns a new one) and executes `command` inside its PTY.
    pub fn run_command_in_alias(
        &mut self,
        cwd: &Path,
        rows: u16,
        cols: u16,
        alias: &str,
        command: &str,
    ) -> Result<(), NimodoError> {
        if let Some(idx) = self.sessions.iter().position(|s| s.alias == alias) {
            self.select_session(idx);
        } else {
            self.spawn_new_session(cwd, rows, cols, Some(alias.to_string()))?;
        }
        if let Some(session) = self.active_session_mut() {
            session.scroll_to_bottom();
            let payload = format!("{command}\n");
            if let Some(writer) = &mut session.writer {
                let _ = writer.write_all(payload.as_bytes());
                let _ = writer.flush();
            }
        }
        Ok(())
    }

    /// Closes session at `idx`. Returns `true` if at least one session remains open.
    pub fn close_session(&mut self, idx: usize) -> bool {
        if idx >= self.sessions.len() {
            return !self.sessions.is_empty();
        }
        self.sessions.remove(idx);
        self.rename_input = None;
        self.clear_selection();
        if self.sessions.is_empty() {
            self.active = 0;
            false
        } else {
            if self.active >= self.sessions.len() {
                self.active = self.sessions.len() - 1;
            }
            true
        }
    }

    pub fn select_session(&mut self, idx: usize) {
        if idx < self.sessions.len() {
            self.active = idx;
            self.rename_input = None;
            self.clear_selection();
        }
    }

    pub fn select_next_session(&mut self) {
        if !self.sessions.is_empty() {
            self.active = (self.active + 1) % self.sessions.len();
            self.rename_input = None;
            self.clear_selection();
        }
    }

    pub fn select_prev_session(&mut self) {
        if !self.sessions.is_empty() {
            self.active = if self.active == 0 {
                self.sessions.len() - 1
            } else {
                self.active - 1
            };
            self.rename_input = None;
            self.clear_selection();
        }
    }

    pub fn start_rename_active(&mut self) {
        if let Some(sess) = self.active_session() {
            self.rename_input = Some(sess.alias.clone());
        }
    }

    pub fn cancel_rename(&mut self) {
        self.rename_input = None;
    }

    pub fn confirm_rename(&mut self) -> Option<String> {
        let raw = self.rename_input.take()?;
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(sess) = self.active_session_mut() {
            sess.alias = trimmed.clone();
            return Some(trimmed);
        }
        None
    }

    pub fn scroll_up(&mut self, lines: usize) {
        self.clear_selection();
        if let Some(s) = self.active_session_mut() {
            s.scroll_up(lines);
        }
    }

    pub fn scroll_down(&mut self, lines: usize) {
        self.clear_selection();
        if let Some(s) = self.active_session_mut() {
            s.scroll_down(lines);
        }
    }

    pub fn scroll_to_bottom(&mut self) {
        self.clear_selection();
        if let Some(s) = self.active_session_mut() {
            s.scroll_to_bottom();
        }
    }

    pub fn has_selection(&self) -> bool {
        self.selection.is_some()
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.selection_anchor = None;
    }

    pub fn begin_mouse_selection(&mut self, row: u16, col: u16) {
        self.selection = None;
        self.selection_anchor = Some(TerminalPos { row, col });
    }

    pub fn update_mouse_selection(&mut self, row: u16, col: u16) {
        if let Some(anchor) = self.selection_anchor {
            self.selection = Some(TerminalSelection {
                anchor,
                head: TerminalPos { row, col },
            });
        }
    }

    pub fn end_mouse_selection(&mut self) {
        self.selection_anchor = None;
    }

    /// Selects a complete word or hash (e.g., `0x...`, Solana base58 signature, commit hash)
    /// under `(row, col)`, following soft-wrapped lines automatically.
    pub fn select_word_at(&mut self, row: u16, col: u16) {
        let Some(parser_arc) = self.active_session().and_then(|s| s.parser().cloned()) else {
            return;
        };
        let Ok(parser) = parser_arc.lock() else {
            return;
        };
        let screen = parser.screen();
        let (rows, cols) = screen.size();
        if rows == 0 || cols == 0 || row >= rows || col >= cols {
            return;
        }

        let cell_char = |r: u16, c: u16| -> Option<char> {
            let cell = screen.cell(r, c)?;
            if !cell.has_contents() {
                return Some(' ');
            }
            cell.contents().chars().next()
        };

        let Some(pivot) = cell_char(row, col) else {
            return;
        };
        if pivot.is_whitespace() {
            self.selection = None;
            return;
        }

        let token_word = is_terminal_word_char(pivot);
        let matches_class = |ch: char| -> bool {
            if token_word {
                is_terminal_word_char(ch)
            } else {
                !ch.is_whitespace()
            }
        };

        let mut start_row = row;
        let mut start_col = col;
        loop {
            if start_col > 0 {
                if cell_char(start_row, start_col - 1).is_some_and(matches_class) {
                    start_col -= 1;
                    continue;
                }
                break;
            }
            if start_row > 0
                && screen.row_wrapped(start_row - 1)
                && cell_char(start_row - 1, cols - 1).is_some_and(matches_class)
            {
                start_row -= 1;
                start_col = cols - 1;
                continue;
            }
            break;
        }

        let mut end_row = row;
        let mut end_col = col;
        loop {
            if end_col + 1 < cols {
                if cell_char(end_row, end_col + 1).is_some_and(matches_class) {
                    end_col += 1;
                    continue;
                }
                break;
            }
            if end_row + 1 < rows
                && screen.row_wrapped(end_row)
                && cell_char(end_row + 1, 0).is_some_and(matches_class)
            {
                end_row += 1;
                end_col = 0;
                continue;
            }
            break;
        }

        self.selection_anchor = None;
        self.selection = Some(TerminalSelection {
            anchor: TerminalPos {
                row: start_row,
                col: start_col,
            },
            head: TerminalPos {
                row: end_row,
                col: end_col,
            },
        });
    }

    /// Selects the entire logical line at `row` (including wrapped continuation rows).
    pub fn select_line_at(&mut self, row: u16) {
        let Some(parser_arc) = self.active_session().and_then(|s| s.parser().cloned()) else {
            return;
        };
        let Ok(parser) = parser_arc.lock() else {
            return;
        };
        let screen = parser.screen();
        let (rows, cols) = screen.size();
        if rows == 0 || cols == 0 || row >= rows {
            return;
        }

        let mut start_row = row;
        while start_row > 0 && screen.row_wrapped(start_row - 1) {
            start_row -= 1;
        }
        let mut end_row = row;
        while end_row + 1 < rows && screen.row_wrapped(end_row) {
            end_row += 1;
        }

        // Trim trailing empty cells on the final row so triple-click copies clean text.
        let mut end_col = cols.saturating_sub(1);
        while end_col > 0 {
            let empty = screen
                .cell(end_row, end_col)
                .is_none_or(|c| !c.has_contents() || c.contents().trim().is_empty());
            if empty {
                end_col -= 1;
            } else {
                break;
            }
        }

        self.selection_anchor = None;
        self.selection = Some(TerminalSelection {
            anchor: TerminalPos {
                row: start_row,
                col: 0,
            },
            head: TerminalPos {
                row: end_row,
                col: end_col,
            },
        });
    }

    /// Extracts the selected text from the active PTY screen (joining soft-wrapped rows cleanly).
    pub fn selected_text(&self) -> Option<String> {
        let sel = self.selection?;
        let parser_arc = self.active_session()?.parser()?;
        let parser = parser_arc.lock().ok()?;
        let screen = parser.screen();
        let (rows, cols) = screen.size();
        if rows == 0 || cols == 0 {
            return None;
        }

        let (start, end) = sel.ordered();
        let s_row = start.row.min(rows - 1);
        let e_row = end.row.min(rows - 1);
        let s_col = start.col.min(cols - 1);
        let e_col_excl = end.col.saturating_add(1).min(cols);

        let text = screen.contents_between(s_row, s_col, e_row, e_col_excl);
        if text.is_empty() { None } else { Some(text) }
    }

    pub fn send_key(&mut self, event: KeyEvent) {
        if event.kind == KeyEventKind::Release {
            return;
        }
        let bytes = encode_key_event(event);
        if bytes.is_empty() {
            return;
        }
        self.clear_selection();
        if let Some(s) = self.active_session_mut() {
            s.scroll_to_bottom();
            s.write_raw(&bytes);
        }
    }

    /// Pastes text into the active PTY, honoring bracketed paste mode when active.
    pub fn paste_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.clear_selection();
        let bracketed = self
            .active_session()
            .and_then(|s| s.parser())
            .and_then(|p| p.lock().ok().map(|g| g.screen().bracketed_paste()))
            .unwrap_or(false);
        if let Some(s) = self.active_session_mut() {
            s.scroll_to_bottom();
            if bracketed {
                s.write_raw(b"\x1b[200~");
                s.write_raw(text.as_bytes());
                s.write_raw(b"\x1b[201~");
            } else {
                s.write_raw(text.as_bytes());
            }
        }
    }
}

fn is_terminal_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-')
}

fn encode_key_event(event: KeyEvent) -> Vec<u8> {
    let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    let alt = event.modifiers.contains(KeyModifiers::ALT);

    if ctrl
        && !alt
        && let KeyCode::Char(c) = event.code
    {
        let lower = c.to_ascii_lowercase();
        if lower.is_ascii_lowercase() {
            return vec![(lower as u8) - b'a' + 1];
        }
        if lower == '[' {
            return vec![0x1b];
        }
        if lower == '\\' {
            return vec![0x1c];
        }
        if lower == ']' {
            return vec![0x1d];
        }
    }

    match event.code {
        KeyCode::Enter => vec![b'\r'],
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Tab => vec![b'\t'],
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Esc => vec![0x1b],
        KeyCode::Up => b"\x1b[A".to_vec(),
        KeyCode::Down => b"\x1b[B".to_vec(),
        KeyCode::Right => b"\x1b[C".to_vec(),
        KeyCode::Left => b"\x1b[D".to_vec(),
        KeyCode::Home => b"\x1b[H".to_vec(),
        KeyCode::End => b"\x1b[F".to_vec(),
        KeyCode::Delete => b"\x1b[3~".to_vec(),
        KeyCode::PageUp => b"\x1b[5~".to_vec(),
        KeyCode::PageDown => b"\x1b[6~".to_vec(),
        KeyCode::Char(c) => {
            let mut out = Vec::new();
            if alt {
                out.push(0x1b);
            }
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            out
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_session(alias: &str) -> TerminalSession {
        let parser = Arc::new(Mutex::new(vt100::Parser::new(10, 40, 500)));
        {
            let mut guard = parser.lock().expect("lock");
            for i in 1..=60 {
                guard.process(format!("line {i}\r\n").as_bytes());
            }
        }
        TerminalSession {
            alias: alias.to_string(),
            scrollback_offset: 0,
            parser: Some(parser),
            writer: None,
            master: None,
            last_size: (10, 40),
        }
    }

    #[test]
    fn scrollback_navigates_history_and_snaps_back_to_live() {
        let mut term = IntegratedTerminal::new();
        term.sessions.push(mock_session("zsh"));

        assert_eq!(term.active_session().unwrap().scrollback_offset, 0);
        term.scroll_up(15);
        assert_eq!(term.active_session().unwrap().scrollback_offset, 15);
        term.scroll_down(5);
        assert_eq!(term.active_session().unwrap().scrollback_offset, 10);
        term.scroll_to_bottom();
        assert_eq!(term.active_session().unwrap().scrollback_offset, 0);
    }

    #[test]
    fn multi_terminal_switches_renames_aliases_and_closes_cleanly() {
        let mut term = IntegratedTerminal::new();
        term.sessions.push(mock_session("zsh"));
        term.sessions.push(mock_session("zsh"));
        term.active = 1;

        term.start_rename_active();
        term.rename_input = Some("anvil-node".to_string());
        assert_eq!(term.confirm_rename().as_deref(), Some("anvil-node"));
        assert_eq!(term.active_session().unwrap().alias, "anvil-node");

        term.select_prev_session();
        assert_eq!(term.active, 0);
        assert_eq!(term.active_session().unwrap().alias, "zsh");

        // Closing session 0 leaves session 1 ("anvil-node") active at index 0.
        assert!(term.close_session(0));
        assert_eq!(term.sessions.len(), 1);
        assert_eq!(term.active_session().unwrap().alias, "anvil-node");

        // Closing last session returns false.
        assert!(!term.close_session(0));
        assert!(term.sessions.is_empty());
    }

    #[test]
    fn mouse_drag_and_double_click_extract_wrapped_hashes_cleanly() {
        let mut term = IntegratedTerminal::new();
        let parser = Arc::new(Mutex::new(vt100::Parser::new(8, 30, 500)));
        let hash = "0x9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
        {
            let mut guard = parser.lock().expect("lock");
            guard.process(format!("tx: {hash}\r\ndone\r\n").as_bytes());
        }
        term.sessions.push(TerminalSession {
            alias: "anvil".to_string(),
            scrollback_offset: 0,
            parser: Some(parser),
            writer: None,
            master: None,
            last_size: (8, 30),
        });

        // Double-click anywhere inside the wrapped hash (row 0 col 6 -> "0x9f86...")
        term.select_word_at(0, 6);
        assert_eq!(term.selected_text().as_deref(), Some(hash));

        // Triple-click selects the entire logical line (`tx: 0x...`) without trailing spaces
        term.select_line_at(0);
        assert_eq!(
            term.selected_text().as_deref(),
            Some(format!("tx: {hash}").as_str())
        );

        // Reverse drag selection (dragging right-to-left on row 0 cols 8..=4 -> "0x9f8")
        term.begin_mouse_selection(0, 8);
        term.update_mouse_selection(0, 4);
        term.end_mouse_selection();
        assert_eq!(term.selected_text().as_deref(), Some("0x9f8"));
    }
}
