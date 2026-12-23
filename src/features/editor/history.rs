use std::time::{Duration, Instant};

use crate::features::editor::buffer::Position;

const MAX_HISTORY: usize = 1000;
const COALESCE_WINDOW: Duration = Duration::from_millis(450);

#[derive(Debug, Clone)]
pub struct EditDelta {
    pub start_char: usize,
    pub removed: String,
    pub inserted: String,
    pub cursor_before: Position,
    pub anchor_before: Option<Position>,
    pub cursor_after: Position,
    pub anchor_after: Option<Position>,
    pub revision_before: usize,
    pub revision_after: usize,
    timestamp: Instant,
    coalesceable: bool,
}

#[derive(Debug, Clone)]
pub struct EditHistory {
    undo_stack: Vec<EditDelta>,
    redo_stack: Vec<EditDelta>,
    revision: usize,
    saved_revision: usize,
}

impl Default for EditHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl EditHistory {
    pub fn new() -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            revision: 0,
            saved_revision: 0,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        start_char: usize,
        removed: String,
        inserted: String,
        cursor_before: Position,
        anchor_before: Option<Position>,
        cursor_after: Position,
        anchor_after: Option<Position>,
        coalesceable: bool,
    ) {
        let now = Instant::now();
        self.redo_stack.clear();

        // Coalesce rapid single-char typing into one undo step (VS Code feel).
        if coalesceable
            && removed.is_empty()
            && inserted.chars().count() == 1
            && !inserted.chars().any(char::is_whitespace)
            && let Some(last) = self.undo_stack.last_mut()
            && last.coalesceable
            && last.removed.is_empty()
            && now.duration_since(last.timestamp) <= COALESCE_WINDOW
            && last.start_char + last.inserted.chars().count() == start_char
        {
            last.inserted.push_str(&inserted);
            last.cursor_after = cursor_after;
            last.anchor_after = anchor_after;
            last.timestamp = now;
            return;
        }

        let revision_before = self.revision;
        self.revision = self.revision.wrapping_add(1);
        let revision_after = self.revision;

        self.undo_stack.push(EditDelta {
            start_char,
            removed,
            inserted,
            cursor_before,
            anchor_before,
            cursor_after,
            anchor_after,
            revision_before,
            revision_after,
            timestamp: now,
            coalesceable,
        });

        if self.undo_stack.len() > MAX_HISTORY {
            self.undo_stack.remove(0);
        }
    }

    pub fn pop_undo(&mut self) -> Option<EditDelta> {
        let delta = self.undo_stack.pop()?;
        self.revision = delta.revision_before;
        self.redo_stack.push(delta.clone());
        Some(delta)
    }

    pub fn pop_redo(&mut self) -> Option<EditDelta> {
        let delta = self.redo_stack.pop()?;
        self.revision = delta.revision_after;
        self.undo_stack.push(delta.clone());
        Some(delta)
    }
}
