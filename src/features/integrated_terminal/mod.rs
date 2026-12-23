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

/// Interactive bottom-panel terminal powered by `portable-pty` and `vt100`.
pub struct IntegratedTerminal {
    pub visible: bool,
    pub height: u16,
    pub area: Rect,
    pub scrollback_offset: usize,
    parser: Option<Arc<Mutex<vt100::Parser>>>,
    writer: Option<Box<dyn Write + Send>>,
    master: Option<Box<dyn MasterPty + Send>>,
    dirty: Arc<AtomicBool>,
    last_size: (u16, u16),
    pub shell_label: String,
    pub spawn_error: Option<String>,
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
            height: 12,
            area: Rect::default(),
            scrollback_offset: 0,
            parser: None,
            writer: None,
            master: None,
            dirty: Arc::new(AtomicBool::new(false)),
            last_size: (0, 0),
            shell_label: std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string()),
            spawn_error: None,
        }
    }

    pub fn is_running(&self) -> bool {
        self.parser.is_some()
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn ensure_started(&mut self, cwd: &Path, rows: u16, cols: u16) -> Result<(), VCodeError> {
        if self.parser.is_some() {
            return Ok(());
        }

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
        self.shell_label = Path::new(&shell)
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
        let dirty_bg = Arc::clone(&self.dirty);

        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if let Ok(mut guard) = parser_bg.lock() {
                    guard.process(&buf[..n]);
                }
                dirty_bg.store(true, Ordering::Release);
            }
            dirty_bg.store(true, Ordering::Release);
        });

        self.parser = Some(parser);
        self.writer = Some(writer);
        self.master = Some(pair.master);
        self.last_size = (rows, cols);
        self.spawn_error = None;
        Ok(())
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

    pub fn send_key(&mut self, event: KeyEvent) {
        if event.kind == KeyEventKind::Release {
            return;
        }
        self.scroll_to_bottom();
        let bytes = encode_key_event(event);
        if bytes.is_empty() {
            return;
        }
        self.write_raw(&bytes);
    }

    pub fn write_str(&mut self, text: &str) {
        self.write_raw(text.as_bytes());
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

    #[test]
    fn scrollback_navigates_history_and_snaps_back_to_live() {
        let mut term = IntegratedTerminal::new();
        let parser = Arc::new(Mutex::new(vt100::Parser::new(10, 40, 500)));
        {
            let mut guard = parser.lock().expect("lock");
            for i in 1..=60 {
                guard.process(format!("line {i}\r\n").as_bytes());
            }
        }
        term.parser = Some(parser);

        assert_eq!(term.scrollback_offset, 0);
        term.scroll_up(15);
        assert_eq!(term.scrollback_offset, 15);
        term.scroll_down(5);
        assert_eq!(term.scrollback_offset, 10);
        term.scroll_to_bottom();
        assert_eq!(term.scrollback_offset, 0);
    }
}
