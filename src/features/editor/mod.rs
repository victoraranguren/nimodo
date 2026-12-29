pub mod buffer;
pub mod highlight;
pub mod history;
pub mod search;
pub mod view;

use std::path::{Path, PathBuf};

use ratatui::layout::Rect;

use crate::core::error::NimodoError;
use crate::features::editor::buffer::Document;
use crate::features::editor::highlight::SyntaxHighlighter;
use crate::features::editor::search::FindReplaceState;
use crate::features::media_viewer::{MediaKind, detect_media_kind};

/// Hit-test geometry recorded during render so mouse clicks map accurately.
#[derive(Debug, Default, Clone)]
pub struct EditorGeometry {
    pub tab_bar_area: Rect,
    pub tab_hits: Vec<TabHit>,
    pub quit_button_rect: Rect,
    pub text_area: Rect,
    pub secondary_area: Rect,
    pub gutter_width: u16,
    pub h_scrollbar_rect: Rect,
    pub max_scroll_x: usize,
    /// Maps visible screen row -> `(doc_line, start_char_col)` for wrapped/unwrapped click accuracy.
    pub row_map: Vec<(usize, usize)>,
    pub welcome_actions: Vec<(Rect, WelcomeAction)>,
}

#[derive(Debug, Clone, Copy)]
pub struct TabHit {
    pub tab_index: usize,
    pub full_rect: Rect,
    pub close_rect: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WelcomeAction {
    OpenFolder,
    OpenFile,
    NewFile,
    QuickOpen,
    GlobalSearch,
    CommandPalette,
    ToggleTerminal,
}

/// Manages open document tabs, active editor state, split panes, syntax highlighter, and in-file search.
pub struct EditorState {
    pub docs: Vec<Document>,
    pub active: usize,
    pub split_open: bool,
    pub secondary_active: usize,
    pub active_on_right: bool,
    pub word_wrap: bool,
    pub find: FindReplaceState,
    pub highlighter: SyntaxHighlighter,
    pub geometry: EditorGeometry,
    next_id: usize,
    untitled_counter: usize,
}

impl Default for EditorState {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorState {
    pub fn new() -> Self {
        Self {
            docs: Vec::new(),
            active: 0,
            split_open: false,
            secondary_active: 0,
            active_on_right: false,
            word_wrap: false,
            find: FindReplaceState::default(),
            highlighter: SyntaxHighlighter::new(),
            geometry: EditorGeometry::default(),
            next_id: 1,
            untitled_counter: 1,
        }
    }

    pub fn toggle_split(&mut self) -> bool {
        if self.split_open {
            self.split_open = false;
            self.active_on_right = false;
            return false;
        }
        if self.docs.is_empty() {
            return false;
        }
        self.split_open = true;
        self.secondary_active = if self.docs.len() > 1 {
            (self.active + 1) % self.docs.len()
        } else {
            self.active
        };
        true
    }

    pub fn focus_other_split(&mut self) -> bool {
        if !self.split_open || self.docs.is_empty() {
            return false;
        }
        let sec = self.secondary_active.min(self.docs.len().saturating_sub(1));
        self.secondary_active = self.active;
        self.active = sec;
        self.active_on_right = !self.active_on_right;
        true
    }

    pub fn active_doc(&self) -> Option<&Document> {
        self.docs.get(self.active)
    }

    pub fn active_doc_mut(&mut self) -> Option<&mut Document> {
        self.docs.get_mut(self.active)
    }

    pub fn has_unsaved_changes(&self) -> bool {
        self.docs.iter().any(Document::is_dirty)
    }

    pub fn new_untitled(&mut self) {
        let id = self.next_id;
        self.next_id += 1;
        let num = self.untitled_counter;
        self.untitled_counter += 1;
        self.docs.push(Document::new_untitled(id, num));
        self.active = self.docs.len() - 1;
    }

    pub fn open_file(&mut self, path: &Path) -> Result<bool, NimodoError> {
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        if let Some(existing_idx) = self.docs.iter().position(|d| {
            d.path
                .as_deref()
                .is_some_and(|p| p.canonicalize().unwrap_or_else(|_| p.to_path_buf()) == canonical)
        }) {
            self.active = existing_idx;
            return Ok(false);
        }

        let id = self.next_id;
        self.next_id += 1;
        let doc = if canonical.exists() {
            match detect_media_kind(&canonical) {
                Some(MediaKind::Image | MediaKind::Gif | MediaKind::Video) => {
                    Document::open_media_placeholder(id, canonical)
                }
                Some(MediaKind::Svg) => {
                    let mut d = Document::open(id, canonical)?;
                    d.media_preview = true;
                    d
                }
                None => Document::open(id, canonical)?,
            }
        } else {
            Document::new_with_path(id, canonical)
        };
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        Ok(true)
    }

    pub fn close_tab(&mut self, index: usize) -> Option<String> {
        if index >= self.docs.len() {
            return None;
        }
        let removed = self.docs.remove(index);
        if self.docs.is_empty() {
            self.active = 0;
            self.secondary_active = 0;
            self.split_open = false;
            self.active_on_right = false;
            self.find.close();
        } else {
            if self.active >= self.docs.len() {
                self.active = self.docs.len() - 1;
            }
            if self.secondary_active >= self.docs.len() {
                self.secondary_active = self.docs.len() - 1;
            }
        }
        Some(removed.title)
    }

    pub fn next_tab(&mut self) {
        if !self.docs.is_empty() {
            self.active = (self.active + 1) % self.docs.len();
        }
    }

    pub fn prev_tab(&mut self) {
        if !self.docs.is_empty() {
            self.active = if self.active == 0 {
                self.docs.len() - 1
            } else {
                self.active - 1
            };
        }
    }

    pub fn save_active(&mut self, fallback_dir: &Path) -> Result<PathBuf, NimodoError> {
        let Some(doc) = self.active_doc_mut() else {
            return Err(NimodoError::FileIo {
                path: PathBuf::new(),
                source: std::io::Error::other("no open file to save"),
            });
        };
        if doc.path.is_some() {
            doc.save()
        } else {
            let target = fallback_dir.join(format!("{}.txt", doc.title.to_lowercase()));
            doc.save_as(target)
        }
    }

    pub fn save_all(&mut self) -> Vec<Result<PathBuf, NimodoError>> {
        let mut results = Vec::new();
        for doc in &mut self.docs {
            if doc.is_dirty() && doc.path.is_some() {
                results.push(doc.save());
            }
        }
        results
    }

    pub fn open_find(&mut self) -> bool {
        if let Some(doc) = self.docs.get(self.active) {
            self.find.open_find(doc);
            true
        } else {
            false
        }
    }

    pub fn open_replace(&mut self) -> bool {
        if let Some(doc) = self.docs.get(self.active) {
            self.find.open_replace(doc);
            true
        } else {
            false
        }
    }

    pub fn refresh_find(&mut self) {
        if let Some(doc) = self.docs.get(self.active) {
            self.find.refresh(doc);
        }
    }

    pub fn refresh_find_and_jump(&mut self) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            self.find.refresh(doc);
            if let Some(idx) = self.find.current
                && let Some(m) = self.find.matches.get(idx)
            {
                doc.goto_line(m.line + 1);
                doc.cursor.col = m.start_col;
            }
        }
    }

    pub fn find_jump(&mut self, forward: bool) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            if forward {
                self.find.jump_next(doc);
            } else {
                self.find.jump_prev(doc);
            }
        }
    }

    pub fn find_replace_current(&mut self) -> bool {
        if let Some(doc) = self.docs.get_mut(self.active) {
            self.find.replace_current(doc)
        } else {
            false
        }
    }

    pub fn find_replace_all(&mut self) -> usize {
        if let Some(doc) = self.docs.get_mut(self.active) {
            self.find.replace_all(doc)
        } else {
            0
        }
    }
}
