pub mod view;

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use ratatui::layout::Rect;

use crate::core::error::VCodeError;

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
    ) -> Result<Self, VCodeError> {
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
            .map_err(|e| VCodeError::TerminalSpawn(e.to_string()))?;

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
            .map_err(|e| VCodeError::TerminalSpawn(e.to_string()))?;

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| VCodeError::TerminalSpawn(e.to_string()))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| VCodeError::TerminalSpawn(e.to_string()))?;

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

/// Hit-test geometry for VS Code multi-terminal controls (`[+ New]`, `[Alias]`, `[×]`, and sessions sidebar).
#[derive(Debug, Default, Clone)]
pub struct TerminalGeometry {
    pub panel_area: Rect,
    pub new_btn_rect: Rect,
    pub rename_btn_rect: Rect,
    pub kill_btn_rect: Rect,
    pub list_area: Rect,
    /// `(row_rect, close_btn_rect, session_index)`
    pub session_hits: Vec<(Rect, Rect, usize)>,
}

/// VS Code-style multi-terminal manager with `+ New`, custom session aliases, per-session scrollback,
/// and clickable right-hand session switcher.
pub struct IntegratedTerminal {
    pub visible: bool,
    pub height: u16,
    pub area: Rect,
    pub sessions: Vec<TerminalSession>,
    pub active: usize,
    pub rename_input: Option<String>,
    pub spawn_error: Option<String>,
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

    pub fn ensure_started(&mut self, cwd: &Path, rows: u16, cols: u16) -> Result<(), VCodeError> {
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
    ) -> Result<usize, VCodeError> {
        let session = TerminalSession::spawn(cwd, rows, cols, alias, Arc::clone(&self.dirty))?;
        self.sessions.push(session);
        self.active = self.sessions.len() - 1;
        self.spawn_error = None;
        self.rename_input = None;
        Ok(self.active)
    }

    /// Closes session at `idx`. Returns `true` if at least one session remains open.
    pub fn close_session(&mut self, idx: usize) -> bool {
        if idx >= self.sessions.len() {
            return !self.sessions.is_empty();
        }
        self.sessions.remove(idx);
        self.rename_input = None;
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
        }
    }

    pub fn select_next_session(&mut self) {
        if !self.sessions.is_empty() {
            self.active = (self.active + 1) % self.sessions.len();
            self.rename_input = None;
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
        if let Some(s) = self.active_session_mut() {
            s.scroll_up(lines);
        }
    }

    pub fn scroll_down(&mut self, lines: usize) {
        if let Some(s) = self.active_session_mut() {
            s.scroll_down(lines);
        }
    }

    pub fn scroll_to_bottom(&mut self) {
        if let Some(s) = self.active_session_mut() {
            s.scroll_to_bottom();
        }
    }

    pub fn send_key(&mut self, event: KeyEvent) {
        if event.kind == KeyEventKind::Release {
            return;
        }
        let bytes = encode_key_event(event);
        if bytes.is_empty() {
            return;
        }
        if let Some(s) = self.active_session_mut() {
            s.scroll_to_bottom();
            s.write_raw(&bytes);
        }
    }

    pub fn write_str(&mut self, text: &str) {
        if let Some(s) = self.active_session_mut() {
            s.scroll_to_bottom();
            s.write_raw(text.as_bytes());
        }
    }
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
}
