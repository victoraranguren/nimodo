use crate::features::editor::buffer::{Document, Position};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchMatch {
    pub line: usize,
    pub start_col: usize,
    pub end_col: usize,
}

#[derive(Debug, Default)]
pub struct FindReplaceState {
    pub open: bool,
    pub replace_mode: bool,
    pub focus_replace: bool,
    pub case_sensitive: bool,
    pub query: String,
    pub replacement: String,
    pub matches: Vec<SearchMatch>,
    pub current: Option<usize>,
}

impl FindReplaceState {
    pub fn open_find(&mut self, doc: &Document) {
        self.open = true;
        self.replace_mode = false;
        self.focus_replace = false;
        if let Some(sel) = doc.selected_text()
            && !sel.contains('\n')
            && !sel.is_empty()
        {
            self.query = sel;
        }
        self.refresh(doc);
    }

    pub fn open_replace(&mut self, doc: &Document) {
        self.open_find(doc);
        self.replace_mode = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.focus_replace = false;
    }

    pub fn refresh(&mut self, doc: &Document) {
        self.matches.clear();
        self.current = None;

        if self.query.is_empty() {
            return;
        }

        let needle = if self.case_sensitive {
            self.query.clone()
        } else {
            self.query.to_lowercase()
        };
        let needle_char_len = self.query.chars().count();

        for line_idx in 0..doc.line_count() {
            let line = doc.line_string(line_idx);
            let haystack = if self.case_sensitive {
                line.clone()
            } else {
                line.to_lowercase()
            };

            let mut byte_offset = 0usize;
            while byte_offset <= haystack.len() {
                let Some(rel_byte) = haystack[byte_offset..].find(&needle) else {
                    break;
                };
                let abs_byte = byte_offset + rel_byte;
                let start_col = haystack[..abs_byte].chars().count();
                let end_col = start_col + needle_char_len;
                self.matches.push(SearchMatch {
                    line: line_idx,
                    start_col,
                    end_col,
                });
                byte_offset = abs_byte + needle.len().max(1);
            }
        }

        if !self.matches.is_empty() {
            // Select the first match at or after the cursor.
            let pos = doc.cursor;
            let idx = self
                .matches
                .iter()
                .position(|m| (m.line, m.start_col) >= (pos.line, pos.col))
                .unwrap_or(0);
            self.current = Some(idx);
        }
    }

    pub fn jump_next(&mut self, doc: &mut Document) {
        if self.matches.is_empty() {
            return;
        }
        let next_idx = match self.current {
            Some(i) => (i + 1) % self.matches.len(),
            None => 0,
        };
        self.current = Some(next_idx);
        self.select_match(doc, self.matches[next_idx]);
    }

    pub fn jump_prev(&mut self, doc: &mut Document) {
        if self.matches.is_empty() {
            return;
        }
        let prev_idx = match self.current {
            Some(0) | None => self.matches.len() - 1,
            Some(i) => i - 1,
        };
        self.current = Some(prev_idx);
        self.select_match(doc, self.matches[prev_idx]);
    }

    pub fn replace_current(&mut self, doc: &mut Document) -> bool {
        let Some(idx) = self.current else {
            return false;
        };
        let Some(m) = self.matches.get(idx).copied() else {
            return false;
        };
        doc.replace_span(m.line, m.start_col, m.end_col, &self.replacement);
        self.refresh(doc);
        if let Some(new_idx) = self.current {
            self.select_match(doc, self.matches[new_idx]);
        }
        true
    }

    pub fn replace_all(&mut self, doc: &mut Document) -> usize {
        if self.matches.is_empty() {
            return 0;
        }
        let count = self.matches.len();
        // Group all replacements into ONE atomic Undo transaction, bottom-to-top so offsets stay valid.
        let snapshot = self.matches.clone();
        doc.begin_undo_group();
        for m in snapshot.into_iter().rev() {
            doc.replace_span(m.line, m.start_col, m.end_col, &self.replacement);
        }
        doc.end_undo_group();
        self.refresh(doc);
        count
    }

    fn select_match(&self, doc: &mut Document, m: SearchMatch) {
        doc.anchor = Some(Position::new(m.line, m.start_col));
        doc.cursor = Position::new(m.line, m.end_col);
        doc.preferred_col = None;
    }
}
