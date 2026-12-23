use std::time::{Duration, Instant};

use crate::features::editor::buffer::Position;

const MAX_HISTORY: usize = 1000;
const COALESCE_WINDOW: Duration = Duration::from_millis(450);

#[derive(Debug, Clone)]
pub struct EditDelta {
    pub start_char: usize,
    pub removed: String,
    pub inserted: String,
}

/// An atomic undo/redo transaction containing one edit (or many, e.g. `replace_all` or multi-cursor).
#[derive(Debug, Clone)]
pub struct EditTransaction {
    pub deltas: Vec<EditDelta>,
    pub cursor_before: Position,
    pub anchor_before: Option<Position>,
    pub extra_cursors_before: Vec<(Position, Option<Position>)>,
    pub cursor_after: Position,
    pub anchor_after: Option<Position>,
    pub extra_cursors_after: Vec<(Position, Option<Position>)>,
    pub revision_before: usize,
    pub revision_after: usize,
    timestamp: Instant,
    coalesceable: bool,
}

#[derive(Debug, Clone)]
struct PendingGroup {
    deltas: Vec<EditDelta>,
    cursor_before: Position,
    anchor_before: Option<Position>,
    extra_cursors_before: Vec<(Position, Option<Position>)>,
}

#[derive(Debug, Clone)]
pub struct EditHistory {
    undo_stack: Vec<EditTransaction>,
    redo_stack: Vec<EditTransaction>,
    revision: usize,
    saved_revision: usize,
    active_group: Option<PendingGroup>,
    group_depth: usize,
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
            active_group: None,
            group_depth: 0,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
    }

    pub fn begin_group(
        &mut self,
        cursor: Position,
        anchor: Option<Position>,
        extra_cursors: Vec<(Position, Option<Position>)>,
    ) {
        if self.group_depth == 0 {
            self.active_group = Some(PendingGroup {
                deltas: Vec::new(),
                cursor_before: cursor,
                anchor_before: anchor,
                extra_cursors_before: extra_cursors,
            });
        }
        self.group_depth += 1;
    }

    pub fn end_group(
        &mut self,
        cursor_after: Position,
        anchor_after: Option<Position>,
        extra_cursors_after: Vec<(Position, Option<Position>)>,
    ) {
        if self.group_depth == 0 {
            return;
        }
        self.group_depth -= 1;
        if self.group_depth > 0 {
            return;
        }
        let Some(group) = self.active_group.take() else {
            return;
        };
        if group.deltas.is_empty() {
            return;
        }
        self.redo_stack.clear();
        let revision_before = self.revision;
        self.revision = self.revision.wrapping_add(1);
        let revision_after = self.revision;

        self.undo_stack.push(EditTransaction {
            deltas: group.deltas,
            cursor_before: group.cursor_before,
            anchor_before: group.anchor_before,
            extra_cursors_before: group.extra_cursors_before,
            cursor_after,
            anchor_after,
            extra_cursors_after,
            revision_before,
            revision_after,
            timestamp: Instant::now(),
            coalesceable: false,
        });
        if self.undo_stack.len() > MAX_HISTORY {
            self.undo_stack.remove(0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        start_char: usize,
        removed: String,
        inserted: String,
        cursor_before: Position,
        anchor_before: Option<Position>,
        extra_cursors_before: Vec<(Position, Option<Position>)>,
        cursor_after: Position,
        anchor_after: Option<Position>,
        extra_cursors_after: Vec<(Position, Option<Position>)>,
        coalesceable: bool,
    ) {
        if let Some(group) = &mut self.active_group {
            group.deltas.push(EditDelta {
                start_char,
                removed,
                inserted,
            });
            return;
        }

        let now = Instant::now();
        self.redo_stack.clear();

        // Coalesce rapid single-char typing into one undo step (VS Code feel).
        if coalesceable
            && removed.is_empty()
            && extra_cursors_before.is_empty()
            && extra_cursors_after.is_empty()
            && inserted.chars().count() == 1
            && !inserted.chars().any(char::is_whitespace)
            && let Some(last) = self.undo_stack.last_mut()
            && last.coalesceable
            && last.deltas.len() == 1
            && last.deltas[0].removed.is_empty()
            && now.duration_since(last.timestamp) <= COALESCE_WINDOW
            && last.deltas[0].start_char + last.deltas[0].inserted.chars().count() == start_char
        {
            last.deltas[0].inserted.push_str(&inserted);
            last.cursor_after = cursor_after;
            last.anchor_after = anchor_after;
            last.timestamp = now;
            return;
        }

        let revision_before = self.revision;
        self.revision = self.revision.wrapping_add(1);
        let revision_after = self.revision;

        self.undo_stack.push(EditTransaction {
            deltas: vec![EditDelta {
                start_char,
                removed,
                inserted,
            }],
            cursor_before,
            anchor_before,
            extra_cursors_before,
            cursor_after,
            anchor_after,
            extra_cursors_after,
            revision_before,
            revision_after,
            timestamp: now,
            coalesceable,
        });

        if self.undo_stack.len() > MAX_HISTORY {
            self.undo_stack.remove(0);
        }
    }

    pub fn pop_undo(&mut self) -> Option<EditTransaction> {
        let tx = self.undo_stack.pop()?;
        self.revision = tx.revision_before;
        self.redo_stack.push(tx.clone());
        Some(tx)
    }

    pub fn pop_redo(&mut self) -> Option<EditTransaction> {
        let tx = self.redo_stack.pop()?;
        self.revision = tx.revision_after;
        self.undo_stack.push(tx.clone());
        Some(tx)
    }
}
