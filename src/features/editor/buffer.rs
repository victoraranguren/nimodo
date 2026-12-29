use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use ropey::Rope;

use crate::core::error::NimodoError;
use crate::features::editor::history::EditHistory;
use crate::features::git::GitLineDiff;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Position {
    pub line: usize,
    pub col: usize,
}

impl Position {
    pub const fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

/// Incremental UTF-16 LSP text change event recorded automatically on every buffer mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspTextChange {
    pub start_line: usize,
    pub start_utf16_col: usize,
    pub end_line: usize,
    pub end_utf16_col: usize,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Document {
    pub id: usize,
    pub path: Option<PathBuf>,
    pub title: String,
    pub rope: Rope,
    pub cursor: Position,
    pub anchor: Option<Position>,
    pub extra_cursors: Vec<(Position, Option<Position>)>,
    pub preferred_col: Option<usize>,
    pub scroll_y: usize,
    pub scroll_x: usize,
    pub follow_cursor: bool,
    pub tab_size: usize,
    pub history: EditHistory,
    pub version: u64,
    pub git_diffs: HashMap<usize, GitLineDiff>,
    pub pending_lsp_changes: Vec<LspTextChange>,
    pub media_preview: bool,
    pub is_binary_media: bool,
}

impl Document {
    pub fn new_untitled(id: usize, untitled_num: usize) -> Self {
        Self {
            id,
            path: None,
            title: format!("Untitled-{untitled_num}"),
            rope: Rope::new(),
            cursor: Position::default(),
            anchor: None,
            extra_cursors: Vec::new(),
            preferred_col: None,
            scroll_y: 0,
            scroll_x: 0,
            follow_cursor: true,
            tab_size: 4,
            history: EditHistory::new(),
            version: 0,
            git_diffs: HashMap::new(),
            pending_lsp_changes: Vec::new(),
            media_preview: false,
            is_binary_media: false,
        }
    }

    pub fn new_with_path(id: usize, path: PathBuf) -> Self {
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled")
            .to_string();
        let tab_size = detect_tab_size(&path);
        Self {
            id,
            path: Some(path),
            title,
            rope: Rope::new(),
            cursor: Position::default(),
            anchor: None,
            extra_cursors: Vec::new(),
            preferred_col: None,
            scroll_y: 0,
            scroll_x: 0,
            follow_cursor: true,
            tab_size,
            history: EditHistory::new(),
            version: 0,
            git_diffs: HashMap::new(),
            pending_lsp_changes: Vec::new(),
            media_preview: false,
            is_binary_media: false,
        }
    }

    /// Creates a lightweight read-only tab for binary media assets (PNG, JPEG, WebP, GIF, Video)
    /// without reading raw binary bytes into a UTF-8 Rope buffer.
    pub fn open_media_placeholder(id: usize, path: PathBuf) -> Self {
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Media")
            .to_string();
        Self {
            id,
            path: Some(path),
            title,
            rope: Rope::new(),
            cursor: Position::default(),
            anchor: None,
            extra_cursors: Vec::new(),
            preferred_col: None,
            scroll_y: 0,
            scroll_x: 0,
            follow_cursor: true,
            tab_size: 4,
            history: EditHistory::new(),
            version: 0,
            git_diffs: HashMap::new(),
            pending_lsp_changes: Vec::new(),
            media_preview: true,
            is_binary_media: true,
        }
    }

    pub fn open(id: usize, path: PathBuf) -> Result<Self, NimodoError> {
        let content = fs::read_to_string(&path).map_err(|source| NimodoError::FileIo {
            path: path.clone(),
            source,
        })?;
        // Normalize CRLF -> LF on load for consistent editing inside terminal.
        let normalized = content.replace("\r\n", "\n");
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled")
            .to_string();
        let tab_size = detect_tab_size(&path);

        Ok(Self {
            id,
            path: Some(path),
            title,
            rope: Rope::from_str(&normalized),
            cursor: Position::default(),
            anchor: None,
            extra_cursors: Vec::new(),
            preferred_col: None,
            scroll_y: 0,
            scroll_x: 0,
            follow_cursor: true,
            tab_size,
            history: EditHistory::new(),
            version: 0,
            git_diffs: HashMap::new(),
            pending_lsp_changes: Vec::new(),
            media_preview: false,
            is_binary_media: false,
        })
    }

    pub fn save(&mut self) -> Result<PathBuf, NimodoError> {
        let Some(path) = self.path.clone() else {
            return Err(NimodoError::FileIo {
                path: PathBuf::from(&self.title),
                source: std::io::Error::other("untitled file has no path"),
            });
        };
        if self.is_binary_media {
            return Ok(path);
        }
        self.save_as(path)
    }

    pub fn save_as(&mut self, path: PathBuf) -> Result<PathBuf, NimodoError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|source| NimodoError::FileIo {
                path: path.clone(),
                source,
            })?;
        }
        let text = self.rope.to_string();
        fs::write(&path, text).map_err(|source| NimodoError::FileIo {
            path: path.clone(),
            source,
        })?;
        self.title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled")
            .to_string();
        self.tab_size = detect_tab_size(&path);
        self.path = Some(path.clone());
        self.history.mark_saved();
        Ok(path)
    }

    pub fn is_dirty(&self) -> bool {
        self.history.is_dirty()
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines().max(1)
    }

    /// Number of editable characters on `line` (excluding trailing `\n` / `\r`).
    pub fn line_len(&self, line: usize) -> usize {
        if line >= self.rope.len_lines() {
            return 0;
        }
        let slice = self.rope.line(line);
        let mut len = slice.len_chars();
        if len > 0 && slice.char(len - 1) == '\n' {
            len -= 1;
        }
        if len > 0 && slice.char(len - 1) == '\r' {
            len -= 1;
        }
        len
    }

    pub fn line_string(&self, line: usize) -> String {
        if line >= self.rope.len_lines() {
            return String::new();
        }
        let len = self.line_len(line);
        self.rope.line(line).slice(..len).to_string()
    }

    pub fn clamp_pos(&self, pos: Position) -> Position {
        let max_line = self.line_count().saturating_sub(1);
        let line = pos.line.min(max_line);
        let col = pos.col.min(self.line_len(line));
        Position::new(line, col)
    }

    pub fn pos_to_char_idx(&self, pos: Position) -> usize {
        let clamped = self.clamp_pos(pos);
        if clamped.line >= self.rope.len_lines() {
            return self.rope.len_chars();
        }
        self.rope.line_to_char(clamped.line) + clamped.col
    }

    pub fn char_idx_to_pos(&self, idx: usize) -> Position {
        let clamped = idx.min(self.rope.len_chars());
        let line = self.rope.char_to_line(clamped);
        let line_start = self.rope.line_to_char(line);
        let col = clamped.saturating_sub(line_start).min(self.line_len(line));
        Position::new(line, col)
    }

    pub fn selection_range(&self) -> Option<(Position, Position)> {
        let anchor = self.anchor?;
        if anchor == self.cursor {
            None
        } else if anchor < self.cursor {
            Some((anchor, self.cursor))
        } else {
            Some((self.cursor, anchor))
        }
    }

    pub fn has_selection(&self) -> bool {
        self.selection_range().is_some()
    }

    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection_range()?;
        let s = self.pos_to_char_idx(start);
        let e = self.pos_to_char_idx(end);
        Some(self.rope.slice(s..e).to_string())
    }

    /// VS Code copy behavior: returns selected text, or the entire current line (with `\n`).
    pub fn copy_text(&self) -> String {
        if let Some(sel) = self.selected_text() {
            return sel;
        }
        let mut line = self.line_string(self.cursor.line);
        line.push('\n');
        line
    }

    /// VS Code cut behavior: cuts selection, or cuts the entire current line when nothing is selected.
    pub fn cut_text(&mut self) -> String {
        if let Some(sel) = self.selected_text() {
            self.delete_selection();
            return sel;
        }
        let mut line = self.line_string(self.cursor.line);
        line.push('\n');
        self.delete_line();
        line
    }

    pub fn begin_undo_group(&mut self) {
        self.history
            .begin_group(self.cursor, self.anchor, self.extra_cursors.clone());
    }

    pub fn end_undo_group(&mut self) {
        self.history
            .end_group(self.cursor, self.anchor, self.extra_cursors.clone());
    }

    pub fn has_extra_cursors(&self) -> bool {
        !self.extra_cursors.is_empty()
    }

    pub fn clear_extra_cursors(&mut self) -> bool {
        if self.extra_cursors.is_empty() {
            return false;
        }
        self.extra_cursors.clear();
        true
    }

    pub fn add_cursor_at(&mut self, line: usize, col: usize) {
        let pos = self.clamp_pos(Position::new(line, col));
        if pos == self.cursor || self.extra_cursors.iter().any(|(c, _)| *c == pos) {
            return;
        }
        self.extra_cursors.push((pos, None));
    }

    pub fn all_selection_ranges(&self) -> Vec<(Position, Position)> {
        let mut ranges = Vec::with_capacity(1 + self.extra_cursors.len());
        if let Some(r) = self.selection_range() {
            ranges.push(r);
        }
        for &(cur, anc) in &self.extra_cursors {
            if let Some(a) = anc
                && a != cur
            {
                if a < cur {
                    ranges.push((a, cur));
                } else {
                    ranges.push((cur, a));
                }
            }
        }
        ranges
    }

    pub fn extra_cursor_positions(&self) -> Vec<Position> {
        self.extra_cursors.iter().map(|(c, _)| *c).collect()
    }

    pub fn take_pending_lsp_changes(&mut self) -> Vec<LspTextChange> {
        std::mem::take(&mut self.pending_lsp_changes)
    }

    fn utf16_col_on_line(&self, pos: Position) -> usize {
        if pos.line >= self.rope.len_lines() {
            return 0;
        }
        let line_slice = self.rope.line(pos.line);
        let max_c = pos.col.min(line_slice.len_chars());
        line_slice.chars().take(max_c).map(char::len_utf16).sum()
    }

    fn record_lsp_change(&mut self, start_char: usize, end_char: usize, inserted: &str) {
        let start_pos = self.char_idx_to_pos(start_char);
        let end_pos = self.char_idx_to_pos(end_char);
        let start_utf16_col = self.utf16_col_on_line(start_pos);
        let end_utf16_col = self.utf16_col_on_line(end_pos);
        self.pending_lsp_changes.push(LspTextChange {
            start_line: start_pos.line,
            start_utf16_col,
            end_line: end_pos.line,
            end_utf16_col,
            text: inserted.to_string(),
        });
    }

    fn apply_edit(
        &mut self,
        start_char: usize,
        end_char: usize,
        inserted: &str,
        coalesceable: bool,
    ) {
        let start = start_char.min(self.rope.len_chars());
        let end = end_char.min(self.rope.len_chars()).max(start);
        let cursor_before = self.cursor;
        let anchor_before = self.anchor;
        let extra_before = self.extra_cursors.clone();

        self.record_lsp_change(start, end, inserted);

        let removed = self.rope.slice(start..end).to_string();
        if start < end {
            self.rope.remove(start..end);
        }
        if !inserted.is_empty() {
            self.rope.insert(start, inserted);
        }

        let new_idx = start + inserted.chars().count();
        self.cursor = self.char_idx_to_pos(new_idx);
        self.anchor = None;
        self.preferred_col = None;
        self.follow_cursor = true;
        self.version = self.version.wrapping_add(1);

        self.history.push(
            start,
            removed,
            inserted.to_string(),
            cursor_before,
            anchor_before,
            extra_before,
            self.cursor,
            self.anchor,
            self.extra_cursors.clone(),
            coalesceable,
        );
    }

    /// Executes an edit callback across primary + all extra cursors bottom-to-top in one atomic Undo group.
    fn apply_multi_cursor_edit<F>(&mut self, mut make_edit: F)
    where
        F: FnMut(&Self, usize, usize) -> (usize, usize, String),
    {
        // Collect (original_idx, cursor_char, anchor_char)
        let mut all: Vec<(usize, usize, Option<usize>)> =
            Vec::with_capacity(1 + self.extra_cursors.len());
        all.push((
            0,
            self.pos_to_char_idx(self.cursor),
            self.anchor.map(|a| self.pos_to_char_idx(a)),
        ));
        for (i, &(c, a)) in self.extra_cursors.iter().enumerate() {
            all.push((
                i + 1,
                self.pos_to_char_idx(c),
                a.map(|p| self.pos_to_char_idx(p)),
            ));
        }

        // Sort descending by start position so edits at bottom never invalidate offsets above.
        all.sort_by(|a, b| {
            let a_start = a.2.map_or(a.1, |anc| anc.min(a.1));
            let b_start = b.2.map_or(b.1, |anc| anc.min(b.1));
            b_start.cmp(&a_start).then_with(|| b.1.cmp(&a.1))
        });

        self.begin_undo_group();
        // Store (original_idx, final_char_idx) for already-processed cursors (below current).
        let mut processed: Vec<(usize, usize)> = Vec::with_capacity(all.len());

        for (orig_idx, cur_idx, anc_idx) in all {
            let (sel_start, sel_end) = match anc_idx {
                Some(a) if a != cur_idx => (a.min(cur_idx), a.max(cur_idx)),
                _ => (cur_idx, cur_idx),
            };
            let (edit_start, edit_end, inserted) = make_edit(self, sel_start, sel_end);
            let removed_len = edit_end.saturating_sub(edit_start);
            let inserted_len = inserted.chars().count();
            if edit_start != edit_end || !inserted.is_empty() {
                self.apply_edit(edit_start, edit_end, &inserted, false);
            }
            let delta = inserted_len as isize - removed_len as isize;
            for (_, p_idx) in &mut processed {
                *p_idx = (*p_idx as isize + delta).max(0) as usize;
            }
            processed.push((orig_idx, edit_start + inserted_len));
        }

        processed.sort_by_key(|(orig, _)| *orig);
        let mut primary_pos = self.cursor;
        let mut new_extras = Vec::new();
        for (orig, idx) in processed {
            let pos = self.char_idx_to_pos(idx);
            if orig == 0 {
                primary_pos = pos;
            } else if pos != primary_pos && !new_extras.iter().any(|(p, _)| *p == pos) {
                new_extras.push((pos, None));
            }
        }
        self.cursor = primary_pos;
        self.anchor = None;
        self.extra_cursors = new_extras;
        self.end_undo_group();
    }

    pub fn delete_selection(&mut self) -> bool {
        let Some((start, end)) = self.selection_range() else {
            return false;
        };
        let s = self.pos_to_char_idx(start);
        let e = self.pos_to_char_idx(end);
        self.apply_edit(s, e, "", false);
        true
    }

    pub fn insert_char(&mut self, ch: char) {
        if self.has_extra_cursors() {
            let s = ch.to_string();
            self.apply_multi_cursor_edit(|_, start, end| (start, end, s.clone()));
            return;
        }
        // VS Code surround-selection: typing `(`, `[`, `{`, `"`, `'` wraps selected text!
        if let Some((start, end)) = self.selection_range()
            && let Some(close) = closing_pair(ch)
        {
            let s = self.pos_to_char_idx(start);
            let e = self.pos_to_char_idx(end);
            let selected = self.rope.slice(s..e).to_string();
            let wrapped = format!("{ch}{selected}{close}");
            self.apply_edit(s, e, &wrapped, false);
            // Keep wrapped interior selected like VS Code.
            self.anchor = Some(self.char_idx_to_pos(s + 1));
            self.cursor = self.char_idx_to_pos(s + 1 + selected.chars().count());
            return;
        }

        // Skip over existing auto-closed delimiter when typing the closing character.
        if !self.has_selection() && is_closing_delim(ch) {
            let idx = self.pos_to_char_idx(self.cursor);
            if idx < self.rope.len_chars() && self.rope.char(idx) == ch {
                self.cursor = self.char_idx_to_pos(idx + 1);
                self.preferred_col = None;
                return;
            }
        }

        // Auto-close pairs when next character is whitespace, EOL, or a closing bracket.
        if !self.has_selection()
            && let Some(close) = closing_pair(ch)
        {
            let idx = self.pos_to_char_idx(self.cursor);
            let next_ch = (idx < self.rope.len_chars()).then(|| self.rope.char(idx));
            let prev_ch = (idx > 0).then(|| self.rope.char(idx - 1));
            let should_auto_close = match next_ch {
                None => true,
                Some(nc) => nc.is_whitespace() || matches!(nc, ')' | ']' | '}' | ',' | ';' | ':'),
            };
            let quote_after_ident = matches!(ch, '"' | '\'')
                && prev_ch.is_some_and(|p| p.is_alphanumeric() || p == '_');

            if should_auto_close && !quote_after_ident {
                let pair = format!("{ch}{close}");
                self.apply_edit(idx, idx, &pair, false);
                self.cursor = self.char_idx_to_pos(idx + 1);
                return;
            }
        }

        let (s, e) = if let Some((start, end)) = self.selection_range() {
            (self.pos_to_char_idx(start), self.pos_to_char_idx(end))
        } else {
            let idx = self.pos_to_char_idx(self.cursor);
            (idx, idx)
        };
        let mut buf = [0u8; 4];
        let s_ch = ch.encode_utf8(&mut buf);
        self.apply_edit(s, e, s_ch, s == e);
    }

    pub fn insert_str(&mut self, raw: &str) {
        let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
        if self.has_extra_cursors() {
            self.apply_multi_cursor_edit(|_, start, end| (start, end, normalized.clone()));
            return;
        }
        let (s, e) = if let Some((start, end)) = self.selection_range() {
            (self.pos_to_char_idx(start), self.pos_to_char_idx(end))
        } else {
            let idx = self.pos_to_char_idx(self.cursor);
            (idx, idx)
        };
        self.apply_edit(s, e, &normalized, false);
    }

    pub fn insert_newline(&mut self) {
        if self.has_extra_cursors() {
            self.apply_multi_cursor_edit(|_, start, end| (start, end, "\n".to_string()));
            return;
        }
        if self.has_selection() {
            self.delete_selection();
        }
        let line_text = self.line_string(self.cursor.line);
        let indent: String = line_text
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();

        let idx = self.pos_to_char_idx(self.cursor);
        let prev_char = (self.cursor.col > 0)
            .then(|| line_text.chars().nth(self.cursor.col - 1))
            .flatten();
        let next_char = line_text.chars().nth(self.cursor.col);

        let opens_block = matches!(prev_char, Some('{' | '(' | '[' | ':'));
        let between_pair = matches!(
            (prev_char, next_char),
            (Some('{'), Some('}')) | (Some('('), Some(')')) | (Some('['), Some(']'))
        );

        let extra_indent = " ".repeat(self.tab_size);
        if between_pair {
            let inserted = format!("\n{indent}{extra_indent}\n{indent}");
            let target_idx = idx + 1 + indent.chars().count() + self.tab_size;
            self.apply_edit(idx, idx, &inserted, false);
            self.cursor = self.char_idx_to_pos(target_idx);
        } else if opens_block {
            let inserted = format!("\n{indent}{extra_indent}");
            self.apply_edit(idx, idx, &inserted, false);
        } else {
            let inserted = format!("\n{indent}");
            self.apply_edit(idx, idx, &inserted, false);
        }
    }

    pub fn backspace(&mut self) {
        if self.has_extra_cursors() {
            self.apply_multi_cursor_edit(|_, start, end| {
                if start < end {
                    (start, end, String::new())
                } else if start > 0 {
                    (start - 1, start, String::new())
                } else {
                    (start, start, String::new())
                }
            });
            return;
        }
        if self.delete_selection() {
            return;
        }
        let idx = self.pos_to_char_idx(self.cursor);
        if idx == 0 {
            return;
        }
        // Delete matching empty pair together (e.g. `(|)` -> `|`).
        if idx < self.rope.len_chars() {
            let prev = self.rope.char(idx - 1);
            let next = self.rope.char(idx);
            if closing_pair(prev) == Some(next) {
                self.apply_edit(idx - 1, idx + 1, "", false);
                return;
            }
        }
        self.apply_edit(idx - 1, idx, "", false);
    }

    pub fn delete(&mut self) {
        if self.has_extra_cursors() {
            self.apply_multi_cursor_edit(|doc, start, end| {
                if start < end {
                    (start, end, String::new())
                } else if start < doc.rope.len_chars() {
                    (start, start + 1, String::new())
                } else {
                    (start, start, String::new())
                }
            });
            return;
        }
        if self.delete_selection() {
            return;
        }
        let idx = self.pos_to_char_idx(self.cursor);
        if idx >= self.rope.len_chars() {
            return;
        }
        self.apply_edit(idx, idx + 1, "", false);
    }

    pub fn delete_word_back(&mut self) {
        if self.delete_selection() {
            return;
        }
        let end = self.pos_to_char_idx(self.cursor);
        self.move_word_left(false);
        let start = self.pos_to_char_idx(self.cursor);
        if start < end {
            self.apply_edit(start, end, "", false);
        }
    }

    pub fn delete_word_forward(&mut self) {
        if self.delete_selection() {
            return;
        }
        let start = self.pos_to_char_idx(self.cursor);
        let saved = self.cursor;
        self.move_word_right(false);
        let end = self.pos_to_char_idx(self.cursor);
        self.cursor = saved;
        if start < end {
            self.apply_edit(start, end, "", false);
        }
    }

    pub fn indent(&mut self) {
        let spaces = " ".repeat(self.tab_size);
        if let Some((start, end)) = self.selection_range() {
            let end_line = if end.col == 0 && end.line > start.line {
                end.line - 1
            } else {
                end.line
            };
            if start.line != end_line {
                self.indent_line_range(start.line, end_line);
                return;
            }
        }
        let (s, e) = if let Some((start, end)) = self.selection_range() {
            (self.pos_to_char_idx(start), self.pos_to_char_idx(end))
        } else {
            let idx = self.pos_to_char_idx(self.cursor);
            (idx, idx)
        };
        // Snap to tab stop when no selection.
        let count = if s == e {
            let rem = self.cursor.col % self.tab_size;
            if rem == 0 {
                self.tab_size
            } else {
                self.tab_size - rem
            }
        } else {
            spaces.len()
        };
        self.apply_edit(s, e, &" ".repeat(count), false);
    }

    fn indent_line_range(&mut self, first_line: usize, last_line: usize) {
        let prefix = " ".repeat(self.tab_size);
        let start_char = self.rope.line_to_char(first_line);
        let end_char = self.line_end_char_exclusive(last_line);
        let mut rebuilt = String::new();
        for line in first_line..=last_line {
            let text = self.line_string(line);
            if !text.is_empty() {
                rebuilt.push_str(&prefix);
                rebuilt.push_str(&text);
            }
            if line < last_line {
                rebuilt.push('\n');
            }
        }
        self.apply_edit(start_char, end_char, &rebuilt, false);
        self.anchor = Some(Position::new(first_line, 0));
        self.cursor = Position::new(last_line, self.line_len(last_line));
    }

    pub fn outdent(&mut self) {
        let (first_line, last_line, had_selection) =
            if let Some((start, end)) = self.selection_range() {
                let el = if end.col == 0 && end.line > start.line {
                    end.line - 1
                } else {
                    end.line
                };
                (start.line, el, true)
            } else {
                (self.cursor.line, self.cursor.line, false)
            };

        let start_char = self.rope.line_to_char(first_line);
        let end_char = self.line_end_char_exclusive(last_line);
        let mut rebuilt = String::new();
        let mut changed = false;
        let mut first_removed = 0usize;

        for line in first_line..=last_line {
            let text = self.line_string(line);
            let removed = if text.starts_with('\t') {
                1
            } else {
                text.chars()
                    .take(self.tab_size)
                    .take_while(|&c| c == ' ')
                    .count()
            };
            if removed > 0 {
                changed = true;
            }
            if line == first_line {
                first_removed = removed;
            }
            let rest: String = text.chars().skip(removed).collect();
            rebuilt.push_str(&rest);
            if line < last_line {
                rebuilt.push('\n');
            }
        }

        if !changed {
            return;
        }
        let prev_col = self.cursor.col;
        let prev_line = self.cursor.line;
        self.apply_edit(start_char, end_char, &rebuilt, false);
        if had_selection {
            self.anchor = Some(Position::new(first_line, 0));
            self.cursor = Position::new(last_line, self.line_len(last_line));
        } else {
            self.cursor = self.clamp_pos(Position::new(
                prev_line,
                prev_col.saturating_sub(first_removed),
            ));
        }
    }

    pub fn toggle_comment(&mut self) {
        let token = self.comment_prefix();
        let (first_line, last_line, had_selection) =
            if let Some((start, end)) = self.selection_range() {
                let el = if end.col == 0 && end.line > start.line {
                    end.line - 1
                } else {
                    end.line
                };
                (start.line, el, true)
            } else {
                (self.cursor.line, self.cursor.line, false)
            };

        let lines: Vec<String> = (first_line..=last_line)
            .map(|l| self.line_string(l))
            .collect();

        let all_commented = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .all(|l| l.trim_start().starts_with(token));

        let min_indent = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.chars().take_while(|c| *c == ' ' || *c == '\t').count())
            .min()
            .unwrap_or(0);

        let mut rebuilt = String::new();
        for (i, line) in lines.iter().enumerate() {
            if all_commented {
                let trimmed = line.trim_start();
                let lead_len = line.len() - trimmed.len();
                let lead = &line[..lead_len];
                if let Some(after) = trimmed.strip_prefix(token) {
                    let stripped = after.strip_prefix(' ').unwrap_or(after);
                    rebuilt.push_str(lead);
                    rebuilt.push_str(stripped);
                } else {
                    rebuilt.push_str(line);
                }
            } else if line.trim().is_empty() {
                rebuilt.push_str(line);
            } else {
                let split_byte = line
                    .char_indices()
                    .nth(min_indent)
                    .map_or(line.len(), |(b, _)| b);
                rebuilt.push_str(&line[..split_byte]);
                rebuilt.push_str(token);
                rebuilt.push(' ');
                rebuilt.push_str(&line[split_byte..]);
            }
            if i + 1 < lines.len() {
                rebuilt.push('\n');
            }
        }

        let start_char = self.rope.line_to_char(first_line);
        let end_char = self.line_end_char_exclusive(last_line);
        let prev_line = self.cursor.line;
        let prev_col = self.cursor.col;
        self.apply_edit(start_char, end_char, &rebuilt, false);
        if had_selection {
            self.anchor = Some(Position::new(first_line, 0));
            self.cursor = Position::new(last_line, self.line_len(last_line));
        } else {
            self.cursor = self.clamp_pos(Position::new(prev_line, prev_col));
        }
    }

    pub fn move_line_up(&mut self) {
        let line = self.cursor.line;
        if line == 0 {
            return;
        }
        let upper = self.line_string(line - 1);
        let current = self.line_string(line);
        let start = self.rope.line_to_char(line - 1);
        let end = self.line_end_char_exclusive(line);
        let col = self.cursor.col;
        self.apply_edit(start, end, &format!("{current}\n{upper}"), false);
        self.cursor = self.clamp_pos(Position::new(line - 1, col));
    }

    pub fn move_line_down(&mut self) {
        let line = self.cursor.line;
        if line + 1 >= self.line_count() {
            return;
        }
        let current = self.line_string(line);
        let lower = self.line_string(line + 1);
        let start = self.rope.line_to_char(line);
        let end = self.line_end_char_exclusive(line + 1);
        let col = self.cursor.col;
        self.apply_edit(start, end, &format!("{lower}\n{current}"), false);
        self.cursor = self.clamp_pos(Position::new(line + 1, col));
    }

    pub fn duplicate_line_down(&mut self) {
        let line = self.cursor.line;
        let text = self.line_string(line);
        let end = self.line_end_char_exclusive(line);
        let col = self.cursor.col;
        self.apply_edit(end, end, &format!("\n{text}"), false);
        self.cursor = self.clamp_pos(Position::new(line + 1, col));
    }

    pub fn delete_line(&mut self) {
        let line = self.cursor.line;
        let start = self.rope.line_to_char(line);
        let end = if line + 1 < self.rope.len_lines() {
            self.rope.line_to_char(line + 1)
        } else if line > 0 {
            // Remove preceding newline too when deleting the last line.
            let prev_end = start.saturating_sub(1);
            let cur_end = self.rope.len_chars();
            self.apply_edit(prev_end, cur_end, "", false);
            self.cursor = self.clamp_pos(Position::new(line.saturating_sub(1), 0));
            return;
        } else {
            self.rope.len_chars()
        };
        self.apply_edit(start, end, "", false);
        self.cursor = self.clamp_pos(Position::new(line, 0));
    }

    pub fn undo(&mut self) -> bool {
        let Some(tx) = self.history.pop_undo() else {
            return false;
        };
        for delta in tx.deltas.iter().rev() {
            let end =
                (delta.start_char + delta.inserted.chars().count()).min(self.rope.len_chars());
            self.record_lsp_change(delta.start_char, end, &delta.removed);
            if delta.start_char < end {
                self.rope.remove(delta.start_char..end);
            }
            if !delta.removed.is_empty() {
                self.rope.insert(delta.start_char, &delta.removed);
            }
        }
        self.cursor = self.clamp_pos(tx.cursor_before);
        self.anchor = tx.anchor_before.map(|p| self.clamp_pos(p));
        self.extra_cursors = tx
            .extra_cursors_before
            .into_iter()
            .map(|(c, a)| (self.clamp_pos(c), a.map(|p| self.clamp_pos(p))))
            .collect();
        self.preferred_col = None;
        self.follow_cursor = true;
        self.version = self.version.wrapping_add(1);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(tx) = self.history.pop_redo() else {
            return false;
        };
        for delta in &tx.deltas {
            let end = (delta.start_char + delta.removed.chars().count()).min(self.rope.len_chars());
            self.record_lsp_change(delta.start_char, end, &delta.inserted);
            if delta.start_char < end {
                self.rope.remove(delta.start_char..end);
            }
            if !delta.inserted.is_empty() {
                self.rope.insert(delta.start_char, &delta.inserted);
            }
        }
        self.cursor = self.clamp_pos(tx.cursor_after);
        self.anchor = tx.anchor_after.map(|p| self.clamp_pos(p));
        self.extra_cursors = tx
            .extra_cursors_after
            .into_iter()
            .map(|(c, a)| (self.clamp_pos(c), a.map(|p| self.clamp_pos(p))))
            .collect();
        self.preferred_col = None;
        self.follow_cursor = true;
        self.version = self.version.wrapping_add(1);
        true
    }

    /// VS Code `Ctrl+D`: selects the word under cursor on first press, then adds a multi-cursor
    /// on the next occurrence of the selected text on each subsequent press (wrapping around).
    pub fn select_next_occurrence(&mut self) -> bool {
        let Some(needle) = self.selected_text() else {
            self.select_word_at_cursor();
            return self.has_selection();
        };
        if needle.is_empty() || needle.contains('\n') {
            return false;
        }

        let needle_chars = needle.chars().count();
        let existing = self.all_selection_ranges();
        let search_after = existing
            .iter()
            .map(|(_, e)| *e)
            .max()
            .unwrap_or(self.cursor);

        let full_text = self.rope.to_string();
        let mut all_matches: Vec<(Position, Position)> = Vec::new();
        let mut byte_off = 0usize;
        while byte_off <= full_text.len() {
            let Some(rel) = full_text[byte_off..].find(&needle) else {
                break;
            };
            let abs_byte = byte_off + rel;
            let start_char = full_text[..abs_byte].chars().count();
            let start_pos = self.char_idx_to_pos(start_char);
            let end_pos = self.char_idx_to_pos(start_char + needle_chars);
            all_matches.push((start_pos, end_pos));
            byte_off = abs_byte + needle.len().max(1);
        }

        let next_match = all_matches
            .iter()
            .find(|&&(s, e)| s >= search_after && !existing.contains(&(s, e)))
            .or_else(|| {
                all_matches
                    .iter()
                    .find(|&&(s, e)| !existing.contains(&(s, e)))
            })
            .copied();

        if let Some((start_pos, end_pos)) = next_match {
            self.extra_cursors.push((end_pos, Some(start_pos)));
            true
        } else {
            false
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(Position::new(0, 0));
        let last = self.line_count().saturating_sub(1);
        self.cursor = Position::new(last, self.line_len(last));
        self.preferred_col = None;
    }

    pub fn select_word_at_cursor(&mut self) {
        let text = self.line_string(self.cursor.line);
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() {
            return;
        }
        let idx = self.cursor.col.min(chars.len().saturating_sub(1));
        let target_is_word = is_word_char(chars[idx]);
        let mut start = idx;
        while start > 0 && is_word_char(chars[start - 1]) == target_is_word {
            start -= 1;
        }
        let mut end = idx + 1;
        while end < chars.len() && is_word_char(chars[end]) == target_is_word {
            end += 1;
        }
        self.anchor = Some(Position::new(self.cursor.line, start));
        self.cursor = Position::new(self.cursor.line, end);
        self.preferred_col = None;
    }

    pub fn select_line(&mut self, line: usize) {
        let clamped = line.min(self.line_count().saturating_sub(1));
        self.anchor = Some(Position::new(clamped, 0));
        self.cursor = Position::new(clamped, self.line_len(clamped));
        self.preferred_col = None;
    }

    fn update_selection(&mut self, select: bool) {
        if select {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else {
            self.anchor = None;
        }
    }

    pub fn move_left(&mut self, select: bool) {
        if !select && let Some((start, _)) = self.selection_range() {
            self.cursor = start;
            self.anchor = None;
            self.preferred_col = None;
            return;
        }
        self.update_selection(select);
        if self.cursor.col > 0 {
            self.cursor.col -= 1;
        } else if self.cursor.line > 0 {
            self.cursor.line -= 1;
            self.cursor.col = self.line_len(self.cursor.line);
        }
        self.preferred_col = None;
    }

    pub fn move_right(&mut self, select: bool) {
        if !select && let Some((_, end)) = self.selection_range() {
            self.cursor = end;
            self.anchor = None;
            self.preferred_col = None;
            return;
        }
        self.update_selection(select);
        let len = self.line_len(self.cursor.line);
        if self.cursor.col < len {
            self.cursor.col += 1;
        } else if self.cursor.line + 1 < self.line_count() {
            self.cursor.line += 1;
            self.cursor.col = 0;
        }
        self.preferred_col = None;
    }

    pub fn move_up(&mut self, select: bool) {
        self.update_selection(select);
        let target_col = self.preferred_col.unwrap_or(self.cursor.col);
        self.preferred_col = Some(target_col);
        if self.cursor.line > 0 {
            self.cursor.line -= 1;
            self.cursor.col = target_col.min(self.line_len(self.cursor.line));
        } else {
            self.cursor.col = 0;
        }
    }

    pub fn move_down(&mut self, select: bool) {
        self.update_selection(select);
        let target_col = self.preferred_col.unwrap_or(self.cursor.col);
        self.preferred_col = Some(target_col);
        if self.cursor.line + 1 < self.line_count() {
            self.cursor.line += 1;
            self.cursor.col = target_col.min(self.line_len(self.cursor.line));
        } else {
            self.cursor.col = self.line_len(self.cursor.line);
        }
    }

    pub fn move_word_left(&mut self, select: bool) {
        self.update_selection(select);
        let mut idx = self.pos_to_char_idx(self.cursor);
        if idx == 0 {
            return;
        }
        idx -= 1;
        while idx > 0 && self.rope.char(idx).is_whitespace() && self.rope.char(idx) != '\n' {
            idx -= 1;
        }
        if is_word_char(self.rope.char(idx)) {
            while idx > 0 && is_word_char(self.rope.char(idx - 1)) {
                idx -= 1;
            }
        }
        self.cursor = self.char_idx_to_pos(idx);
        self.preferred_col = None;
    }

    pub fn move_word_right(&mut self, select: bool) {
        self.update_selection(select);
        let len = self.rope.len_chars();
        let mut idx = self.pos_to_char_idx(self.cursor);
        if idx >= len {
            return;
        }
        if is_word_char(self.rope.char(idx)) {
            while idx < len && is_word_char(self.rope.char(idx)) {
                idx += 1;
            }
        } else {
            idx += 1;
        }
        while idx < len && self.rope.char(idx).is_whitespace() && self.rope.char(idx) != '\n' {
            idx += 1;
        }
        self.cursor = self.char_idx_to_pos(idx);
        self.preferred_col = None;
    }

    /// VS Code smart Home: alternates between first non-whitespace column and column 0.
    pub fn move_line_start(&mut self, select: bool) {
        self.update_selection(select);
        let line_text = self.line_string(self.cursor.line);
        let first_non_ws = line_text.chars().take_while(|c| c.is_whitespace()).count();
        if self.cursor.col == first_non_ws || first_non_ws == line_text.chars().count() {
            self.cursor.col = 0;
        } else {
            self.cursor.col = first_non_ws;
        }
        self.preferred_col = None;
    }

    pub fn move_line_end(&mut self, select: bool) {
        self.update_selection(select);
        self.cursor.col = self.line_len(self.cursor.line);
        self.preferred_col = None;
    }

    pub fn move_doc_start(&mut self, select: bool) {
        self.update_selection(select);
        self.cursor = Position::new(0, 0);
        self.preferred_col = None;
    }

    pub fn move_doc_end(&mut self, select: bool) {
        self.update_selection(select);
        let last = self.line_count().saturating_sub(1);
        self.cursor = Position::new(last, self.line_len(last));
        self.preferred_col = None;
    }

    pub fn page_up(&mut self, page_lines: usize, select: bool) {
        self.update_selection(select);
        let target_col = self.preferred_col.unwrap_or(self.cursor.col);
        self.preferred_col = Some(target_col);
        self.cursor.line = self.cursor.line.saturating_sub(page_lines.max(1));
        self.cursor.col = target_col.min(self.line_len(self.cursor.line));
        self.scroll_y = self.scroll_y.saturating_sub(page_lines.max(1));
    }

    pub fn page_down(&mut self, page_lines: usize, select: bool) {
        self.update_selection(select);
        let target_col = self.preferred_col.unwrap_or(self.cursor.col);
        self.preferred_col = Some(target_col);
        let max_line = self.line_count().saturating_sub(1);
        self.cursor.line = (self.cursor.line + page_lines.max(1)).min(max_line);
        self.cursor.col = target_col.min(self.line_len(self.cursor.line));
        self.scroll_y = (self.scroll_y + page_lines.max(1)).min(max_line);
    }

    pub fn goto_line(&mut self, one_based_line: usize) {
        let line = one_based_line
            .saturating_sub(1)
            .min(self.line_count().saturating_sub(1));
        self.anchor = None;
        self.cursor = Position::new(line, 0);
        self.preferred_col = None;
        self.follow_cursor = true;
    }

    pub fn set_cursor_from_click(&mut self, line: usize, col: usize, extend_selection: bool) {
        self.extra_cursors.clear();
        if extend_selection {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else {
            self.anchor = None;
        }
        self.cursor = self.clamp_pos(Position::new(line, col));
        self.preferred_col = None;
        self.follow_cursor = true;
    }

    pub fn scroll_viewport_by(&mut self, delta: isize) {
        self.follow_cursor = false;
        let max_scroll = self.line_count().saturating_sub(1);
        if delta < 0 {
            self.scroll_y = self.scroll_y.saturating_sub(delta.unsigned_abs());
        } else {
            self.scroll_y = self.scroll_y.saturating_add(delta as usize).min(max_scroll);
        }
    }

    /// Computes the maximum visual column width across up to 5,000 lines centered on `scroll_y`.
    pub fn max_visual_line_width(&self) -> usize {
        let total = self.line_count();
        if total == 0 {
            return 0;
        }
        let tab_w = self.tab_size.max(1);
        let (start, end) = if total <= 5_000 {
            (0, total)
        } else {
            let s = self.scroll_y.saturating_sub(2_500);
            let e = (s + 5_000).min(total);
            let s = e.saturating_sub(5_000);
            (s, e)
        };
        let mut max_w = 0usize;
        for line_idx in start..end {
            let mut w = 0usize;
            for ch in self.rope.line(line_idx).chars() {
                if ch == '\n' || ch == '\r' {
                    continue;
                }
                w += if ch == '\t' { tab_w } else { 1 };
            }
            if w > max_w {
                max_w = w;
            }
        }
        max_w
    }

    pub fn scroll_horizontal_by(&mut self, delta: isize, max_scroll_x: usize) {
        self.follow_cursor = false;
        if delta < 0 {
            self.scroll_x = self.scroll_x.saturating_sub(delta.unsigned_abs());
        } else {
            self.scroll_x = self
                .scroll_x
                .saturating_add(delta as usize)
                .min(max_scroll_x);
        }
    }

    pub fn set_scroll_x(&mut self, target: usize, max_scroll_x: usize) {
        self.follow_cursor = false;
        self.scroll_x = target.min(max_scroll_x);
    }

    pub fn ensure_cursor_visible(&mut self, viewport_height: usize, viewport_width: usize) {
        if !self.follow_cursor {
            let max_scroll = self.line_count().saturating_sub(1);
            if self.scroll_y > max_scroll {
                self.scroll_y = max_scroll;
            }
            return;
        }
        if viewport_height > 0 {
            let margin = 3.min(viewport_height / 3);
            if self.cursor.line < self.scroll_y.saturating_add(margin) {
                self.scroll_y = self.cursor.line.saturating_sub(margin);
            } else if self.cursor.line + margin >= self.scroll_y + viewport_height {
                self.scroll_y = (self.cursor.line + margin + 1).saturating_sub(viewport_height);
            }
        }
        if viewport_width > 0 {
            let h_margin = 4.min(viewport_width / 4);
            if self.cursor.col < self.scroll_x.saturating_add(h_margin) {
                self.scroll_x = self.cursor.col.saturating_sub(h_margin);
            } else if self.cursor.col + h_margin >= self.scroll_x + viewport_width {
                self.scroll_x = (self.cursor.col + h_margin + 1).saturating_sub(viewport_width);
            }
        }
    }

    /// Finds a matching bracket pair (`()`, `[]`, `{}`) at or immediately left of the cursor.
    pub fn matching_bracket(&self) -> Option<(Position, Position)> {
        let len = self.rope.len_chars();
        if len == 0 {
            return None;
        }
        let cursor_idx = self.pos_to_char_idx(self.cursor);
        let probe_idx = if cursor_idx < len && is_bracket(self.rope.char(cursor_idx)) {
            cursor_idx
        } else if cursor_idx > 0 && is_bracket(self.rope.char(cursor_idx - 1)) {
            cursor_idx - 1
        } else {
            return None;
        };

        let ch = self.rope.char(probe_idx);
        let (target, forward) = match ch {
            '(' => (')', true),
            '[' => (']', true),
            '{' => ('}', true),
            ')' => ('(', false),
            ']' => ('[', false),
            '}' => ('{', false),
            _ => return None,
        };

        let mut depth = 0usize;
        let max_scan = 4096usize;
        if forward {
            let limit = (probe_idx + max_scan).min(len);
            for i in probe_idx..limit {
                let c = self.rope.char(i);
                if c == ch {
                    depth += 1;
                } else if c == target {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some((self.char_idx_to_pos(probe_idx), self.char_idx_to_pos(i)));
                    }
                }
            }
        } else {
            let start = probe_idx.saturating_sub(max_scan);
            for i in (start..=probe_idx).rev() {
                let c = self.rope.char(i);
                if c == ch {
                    depth += 1;
                } else if c == target {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some((self.char_idx_to_pos(probe_idx), self.char_idx_to_pos(i)));
                    }
                }
            }
        }
        None
    }

    pub fn language_name(&self) -> &'static str {
        let ext = self
            .path
            .as_deref()
            .and_then(Path::extension)
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        match ext.as_str() {
            "rs" => "Rust",
            "ts" | "mts" | "cts" => "TypeScript",
            "tsx" => "TypeScript React",
            "js" | "mjs" | "cjs" => "JavaScript",
            "jsx" => "JavaScript React",
            "sol" => "Solidity",
            "py" => "Python",
            "go" => "Go",
            "json" | "jsonc" => "JSON",
            "toml" => "TOML",
            "yaml" | "yml" => "YAML",
            "md" | "mdx" => "Markdown",
            "html" | "htm" => "HTML",
            "css" => "CSS",
            "scss" => "SCSS",
            "sh" | "bash" | "zsh" => "Shell",
            "sql" => "SQL",
            "png" => "PNG Image",
            "jpg" | "jpeg" => "JPEG Image",
            "webp" => "WebP Image",
            "bmp" | "ico" => "Bitmap Image",
            "svg" => "SVG Vector",
            "gif" => "Animated GIF",
            "mp4" | "webm" | "mkv" | "mov" | "avi" | "m4v" | "ogv" => "Video",
            "prisma" => "Prisma",
            "lua" => "Lua",
            "c" | "h" => "C",
            "cpp" | "hpp" => "C++",
            _ => "Plain Text",
        }
    }

    pub fn comment_prefix(&self) -> &'static str {
        let ext = self
            .path
            .as_deref()
            .and_then(Path::extension)
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        match ext.as_str() {
            "py" | "toml" | "yaml" | "yml" | "sh" | "bash" | "zsh" | "env" => "#",
            "sql" | "lua" => "--",
            _ => "//",
        }
    }

    pub fn replace_span(
        &mut self,
        start_line: usize,
        start_col: usize,
        end_col: usize,
        replacement: &str,
    ) {
        let s = self.pos_to_char_idx(Position::new(start_line, start_col));
        let e = self.pos_to_char_idx(Position::new(start_line, end_col));
        self.apply_edit(s, e, replacement, false);
    }

    pub fn replace_all_text(&mut self, replacement: &str) {
        let end = self.rope.len_chars();
        self.apply_edit(0, end, replacement, false);
    }

    fn line_end_char_exclusive(&self, line: usize) -> usize {
        self.rope.line_to_char(line) + self.line_len(line)
    }
}

fn detect_tab_size(path: &Path) -> usize {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "json" | "yaml" | "yml" | "html" | "css"
        | "scss" | "prisma" | "md" => 2,
        _ => 4,
    }
}

fn closing_pair(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        _ => None,
    }
}

fn is_closing_delim(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}' | '"' | '\'')
}

fn is_bracket(ch: char) -> bool {
    matches!(ch, '(' | ')' | '[' | ']' | '{' | '}')
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_undo_redo_and_dirty_state() {
        let mut doc = Document::new_untitled(1, 1);
        assert!(!doc.is_dirty());
        doc.insert_str("hello world");
        assert!(doc.is_dirty());
        assert_eq!(doc.line_string(0), "hello world");

        assert!(doc.undo());
        assert_eq!(doc.line_string(0), "");
        assert!(!doc.is_dirty());

        assert!(doc.redo());
        assert_eq!(doc.line_string(0), "hello world");
        assert!(doc.is_dirty());
    }

    #[test]
    fn toggle_comment_and_move_lines() {
        let mut doc = Document::new_untitled(1, 1);
        doc.insert_str("let a = 1;\nlet b = 2;");
        doc.cursor = Position::new(1, 2);
        doc.toggle_comment();
        assert_eq!(doc.line_string(1), "// let b = 2;");

        doc.move_line_up();
        assert_eq!(doc.line_string(0), "// let b = 2;");
        assert_eq!(doc.line_string(1), "let a = 1;");
    }

    #[test]
    fn surround_selection_with_brackets() {
        let mut doc = Document::new_untitled(1, 1);
        doc.insert_str("value");
        doc.select_all();
        doc.insert_char('(');
        assert_eq!(doc.line_string(0), "(value)");
        assert_eq!(doc.selected_text().as_deref(), Some("value"));
    }
}
