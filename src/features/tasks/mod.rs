pub mod markdown;
pub mod view;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use ratatui::layout::Rect;
use rusqlite::{Connection, params};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum TaskPriority {
    Low = 1,
    #[default]
    Medium = 2,
    High = 3,
    Urgent = 4,
}

impl TaskPriority {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Urgent];

    pub fn from_i64(value: i64) -> Self {
        match value {
            1 => Self::Low,
            3 => Self::High,
            4 => Self::Urgent,
            _ => Self::Medium,
        }
    }

    pub fn as_i64(self) -> i64 {
        self as i64
    }

    pub fn next(self) -> Self {
        match self {
            Self::Low => Self::Medium,
            Self::Medium => Self::High,
            Self::High => Self::Urgent,
            Self::Urgent => Self::Low,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Low => Self::Urgent,
            Self::Medium => Self::Low,
            Self::High => Self::Medium,
            Self::Urgent => Self::High,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Baja",
            Self::Medium => "Media",
            Self::High => "Alta",
            Self::Urgent => "Urgente",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskItem {
    pub id: i64,
    pub title: String,
    pub done: bool,
    pub priority: TaskPriority,
    pub commit_hash: Option<String>,
    pub commit_subject: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskFilter {
    #[default]
    All,
    Pending,
    Done,
}

impl TaskFilter {
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Pending,
            Self::Pending => Self::Done,
            Self::Done => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Pending => "Todo",
            Self::Done => "Done",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptLine {
    pub text: String,
    pub start_byte: usize,
    pub end_byte: usize,
}

#[derive(Debug, Clone)]
pub enum TaskPrompt {
    NewTask {
        input: String,
        cursor: usize,
        priority: TaskPriority,
    },
    EditTask {
        id: i64,
        input: String,
        cursor: usize,
        priority: TaskPriority,
    },
    AttachCommit {
        task_id: i64,
        commits: Vec<(String, String)>,
        selected: usize,
        manual_input: String,
    },
}

impl TaskPrompt {
    pub fn insert_char(&mut self, ch: char) {
        match self {
            Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } => {
                let pos = clamp_char_boundary(input, *cursor);
                input.insert(pos, ch);
                *cursor = pos + ch.len_utf8();
            }
            Self::AttachCommit { manual_input, .. } => {
                manual_input.push(ch);
            }
        }
    }

    pub fn insert_str(&mut self, s: &str) {
        match self {
            Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } => {
                let pos = clamp_char_boundary(input, *cursor);
                input.insert_str(pos, s);
                *cursor = pos + s.len();
            }
            Self::AttachCommit { manual_input, .. } => {
                manual_input.push_str(s);
            }
        }
    }

    pub fn backspace(&mut self) {
        match self {
            Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } => {
                let pos = clamp_char_boundary(input, *cursor);
                if pos == 0 {
                    *cursor = 0;
                    return;
                }
                if let Some((prev, _)) = input[..pos].char_indices().next_back() {
                    input.drain(prev..pos);
                    *cursor = prev;
                }
            }
            Self::AttachCommit { manual_input, .. } => {
                manual_input.pop();
            }
        }
    }

    pub fn delete_forward(&mut self) {
        if let Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } = self {
            let pos = clamp_char_boundary(input, *cursor);
            *cursor = pos;
            if let Some(ch) = input[pos..].chars().next() {
                input.drain(pos..pos + ch.len_utf8());
            }
        }
    }

    pub fn move_left(&mut self) {
        if let Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } = self {
            let pos = clamp_char_boundary(input, *cursor);
            if pos == 0 {
                *cursor = 0;
                return;
            }
            if let Some((prev, _)) = input[..pos].char_indices().next_back() {
                *cursor = prev;
            }
        }
    }

    pub fn move_right(&mut self) {
        if let Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } = self {
            let pos = clamp_char_boundary(input, *cursor);
            if let Some(ch) = input[pos..].chars().next() {
                *cursor = pos + ch.len_utf8();
            } else {
                *cursor = input.len();
            }
        }
    }

    pub fn move_word_left(&mut self) {
        if let Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } = self {
            let mut pos = clamp_char_boundary(input, *cursor);
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            while pos > 0 {
                let Some((prev, ch)) = input[..pos].char_indices().next_back() else {
                    break;
                };
                if !ch.is_whitespace() {
                    break;
                }
                pos = prev;
            }
            if pos > 0
                && let Some((prev, ch)) = input[..pos].char_indices().next_back()
            {
                let target_word = is_word(ch);
                pos = prev;
                while pos > 0 {
                    let Some((p, c)) = input[..pos].char_indices().next_back() else {
                        break;
                    };
                    if c.is_whitespace() || is_word(c) != target_word {
                        break;
                    }
                    pos = p;
                }
            }
            *cursor = pos;
        }
    }

    pub fn move_word_right(&mut self) {
        if let Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } = self {
            let mut pos = clamp_char_boundary(input, *cursor);
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            while let Some(ch) = input[pos..].chars().next() {
                if !ch.is_whitespace() {
                    break;
                }
                pos += ch.len_utf8();
            }
            if let Some(ch) = input[pos..].chars().next() {
                let target_word = is_word(ch);
                pos += ch.len_utf8();
                while let Some(c) = input[pos..].chars().next() {
                    if c.is_whitespace() || is_word(c) != target_word {
                        break;
                    }
                    pos += c.len_utf8();
                }
            }
            *cursor = pos;
        }
    }

    pub fn move_home(&mut self, wrap_width: usize, doc_edge: bool) {
        if let Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } = self {
            if doc_edge {
                *cursor = 0;
                return;
            }
            let lines = layout_prompt_lines(input, wrap_width);
            let (row, _) = cursor_visual_pos(&lines, input, *cursor);
            if let Some(line) = lines.get(row) {
                *cursor = line.start_byte;
            }
        }
    }

    pub fn move_end(&mut self, wrap_width: usize, doc_edge: bool) {
        if let Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } = self {
            if doc_edge {
                *cursor = input.len();
                return;
            }
            let lines = layout_prompt_lines(input, wrap_width);
            let (row, _) = cursor_visual_pos(&lines, input, *cursor);
            if let Some(line) = lines.get(row) {
                *cursor = line.end_byte;
            }
        }
    }

    pub fn move_up(&mut self, wrap_width: usize) {
        if let Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } = self {
            let lines = layout_prompt_lines(input, wrap_width);
            let (row, col_w) = cursor_visual_pos(&lines, input, *cursor);
            if row == 0 {
                *cursor = 0;
            } else if let Some(prev) = lines.get(row - 1) {
                *cursor = byte_offset_for_col(prev, input, col_w);
            }
        }
    }

    pub fn move_down(&mut self, wrap_width: usize) {
        if let Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } = self {
            let lines = layout_prompt_lines(input, wrap_width);
            let (row, col_w) = cursor_visual_pos(&lines, input, *cursor);
            if row + 1 >= lines.len() {
                *cursor = input.len();
            } else if let Some(next) = lines.get(row + 1) {
                *cursor = byte_offset_for_col(next, input, col_w);
            }
        }
    }

    pub fn set_cursor_at_visual(&mut self, wrap_width: usize, row: usize, col_w: usize) {
        if let Self::NewTask { input, cursor, .. } | Self::EditTask { input, cursor, .. } = self {
            let lines = layout_prompt_lines(input, wrap_width);
            if let Some(line) = lines.get(row.min(lines.len().saturating_sub(1))) {
                *cursor = byte_offset_for_col(line, input, col_w);
            }
        }
    }
}

pub fn clamp_char_boundary(text: &str, idx: usize) -> usize {
    let mut i = idx.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Wraps prompt text at `\n` and word boundaries while recording exact UTF-8 byte ranges.
pub fn layout_prompt_lines(text: &str, max_width: usize) -> Vec<PromptLine> {
    let w = max_width.max(1);
    if text.is_empty() {
        return vec![PromptLine {
            text: String::new(),
            start_byte: 0,
            end_byte: 0,
        }];
    }

    let mut lines: Vec<PromptLine> = Vec::new();
    let mut cur_start = 0usize;
    let mut cur_w = 0usize;
    let mut last_space_byte: Option<usize> = None;

    for (byte_idx, ch) in text.char_indices() {
        if ch == '\n' {
            lines.push(PromptLine {
                text: text[cur_start..byte_idx].to_string(),
                start_byte: cur_start,
                end_byte: byte_idx,
            });
            cur_start = byte_idx + ch.len_utf8();
            cur_w = 0;
            last_space_byte = None;
            continue;
        }
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        if cur_w + cw > w && byte_idx > cur_start {
            if let Some(sp) = last_space_byte {
                let mut head_end = sp;
                while head_end > cur_start && text.as_bytes()[head_end - 1] == b' ' {
                    head_end -= 1;
                }
                lines.push(PromptLine {
                    text: text[cur_start..head_end].to_string(),
                    start_byte: cur_start,
                    end_byte: head_end,
                });
                let mut next_start = sp;
                while next_start < byte_idx && text.as_bytes()[next_start] == b' ' {
                    next_start += 1;
                }
                if ch == ' ' && next_start == byte_idx {
                    cur_start = byte_idx + ch.len_utf8();
                    cur_w = 0;
                    last_space_byte = None;
                    continue;
                }
                cur_start = next_start;
                cur_w = text[cur_start..byte_idx].width();
                last_space_byte = None;
            } else {
                lines.push(PromptLine {
                    text: text[cur_start..byte_idx].to_string(),
                    start_byte: cur_start,
                    end_byte: byte_idx,
                });
                if ch == ' ' {
                    cur_start = byte_idx + ch.len_utf8();
                    cur_w = 0;
                    last_space_byte = None;
                    continue;
                }
                cur_start = byte_idx;
                cur_w = 0;
                last_space_byte = None;
            }
        }
        if ch == ' ' {
            last_space_byte = Some(byte_idx);
        }
        cur_w += cw;
    }

    lines.push(PromptLine {
        text: text[cur_start..].to_string(),
        start_byte: cur_start,
        end_byte: text.len(),
    });
    if let Some(last) = lines.last()
        && last.text.width() >= w
    {
        lines.push(PromptLine {
            text: String::new(),
            start_byte: text.len(),
            end_byte: text.len(),
        });
    }
    lines
}

pub fn cursor_visual_pos(lines: &[PromptLine], text: &str, cursor: usize) -> (usize, usize) {
    let cur = clamp_char_boundary(text, cursor);
    if lines.is_empty() {
        return (0, 0);
    }
    for (idx, line) in lines.iter().enumerate().rev() {
        if cur >= line.start_byte && cur <= line.end_byte {
            return (idx, text[line.start_byte..cur].width());
        }
    }
    for (idx, line) in lines.iter().enumerate() {
        if cur < line.start_byte {
            if idx > 0 {
                return (idx - 1, lines[idx - 1].text.width());
            }
            return (0, 0);
        }
    }
    let last_idx = lines.len() - 1;
    (last_idx, lines[last_idx].text.width())
}

pub fn byte_offset_for_col(line: &PromptLine, text: &str, target_col_w: usize) -> usize {
    let start = clamp_char_boundary(text, line.start_byte);
    let end = clamp_char_boundary(text, line.end_byte);
    let mut acc = 0usize;
    for (rel, ch) in text[start..end].char_indices() {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        if acc + cw > target_col_w {
            return start + rel;
        }
        acc += cw;
    }
    end
}

#[derive(Debug, Clone)]
pub struct TaskRowHit {
    pub task_id: i64,
    pub row_rect: Rect,
    pub check_rect: Rect,
    pub priority_rect: Rect,
    pub commit_rect: Rect,
    pub delete_rect: Rect,
}

#[derive(Debug, Default, Clone)]
pub struct TasksGeometry {
    pub sidebar_area: Rect,
    pub resize_border_rect: Rect,
    pub new_btn_rect: Rect,
    pub filter_btn_rect: Rect,
    pub commit_btn_rect: Rect,
    pub delete_btn_rect: Rect,
    pub list_area: Rect,
    pub row_hits: Vec<TaskRowHit>,
    pub commit_picker_hits: Vec<(Rect, usize)>,
    pub prompt_priority_hits: Vec<(Rect, TaskPriority)>,
    pub prompt_text_area: Rect,
    pub prompt_inner_width: usize,
    pub prompt_scroll: usize,
}

pub struct TasksState {
    conn: Option<Connection>,
    workspace: String,
    pub items: Vec<TaskItem>,
    pub selected: usize,
    pub scroll: usize,
    pub filter: TaskFilter,
    pub prompt: Option<TaskPrompt>,
    pub done_count: usize,
    pub total_count: usize,
    pub geometry: TasksGeometry,
    pub last_error: Option<String>,
}

impl TasksState {
    pub fn open(db_path: &Path, workspace_root: &Path) -> Self {
        let workspace = workspace_key(workspace_root);
        let conn = db_path
            .parent()
            .map(fs::create_dir_all)
            .transpose()
            .ok()
            .and_then(|_| Connection::open(db_path).ok());

        let mut last_error = None;
        let conn = match conn {
            Some(c) => match init_schema(&c) {
                Ok(()) => Some(c),
                Err(err) => {
                    last_error = Some(err.to_string());
                    None
                }
            },
            None => {
                last_error = Some(format!(
                    "failed to open local tasks database {}",
                    db_path.display()
                ));
                None
            }
        };

        let mut state = Self {
            conn,
            workspace,
            items: Vec::new(),
            selected: 0,
            scroll: 0,
            filter: TaskFilter::All,
            prompt: None,
            done_count: 0,
            total_count: 0,
            geometry: TasksGeometry::default(),
            last_error,
        };
        state.reload();
        state
    }

    pub fn open_in_memory(workspace_root: &Path) -> Self {
        let conn = Connection::open_in_memory().ok();
        let mut last_error = None;
        let conn = match conn {
            Some(c) => match init_schema(&c) {
                Ok(()) => Some(c),
                Err(err) => {
                    last_error = Some(err.to_string());
                    None
                }
            },
            None => {
                last_error = Some("failed to open in-memory tasks database".to_string());
                None
            }
        };
        let mut state = Self {
            conn,
            workspace: workspace_key(workspace_root),
            items: Vec::new(),
            selected: 0,
            scroll: 0,
            filter: TaskFilter::All,
            prompt: None,
            done_count: 0,
            total_count: 0,
            geometry: TasksGeometry::default(),
            last_error,
        };
        state.reload();
        state
    }

    pub fn set_workspace(&mut self, workspace_root: &Path) {
        self.workspace = workspace_key(workspace_root);
        self.selected = 0;
        self.scroll = 0;
        self.prompt = None;
        self.reload();
    }

    pub fn reload(&mut self) {
        let Some(conn) = &self.conn else {
            self.items.clear();
            self.done_count = 0;
            self.total_count = 0;
            return;
        };

        let counts: Result<(i64, i64), _> = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(done), 0) FROM tasks WHERE workspace = ?1",
            params![&self.workspace],
            |row| Ok((row.get(0)?, row.get(1)?)),
        );
        if let Ok((total, done)) = counts {
            self.total_count = total.max(0) as usize;
            self.done_count = done.max(0) as usize;
        }

        let sql = match self.filter {
            TaskFilter::All => {
                "SELECT id, title, done, priority, commit_hash, commit_subject, created_at, completed_at
                 FROM tasks WHERE workspace = ?1
                 ORDER BY done ASC, priority DESC, id DESC"
            }
            TaskFilter::Pending => {
                "SELECT id, title, done, priority, commit_hash, commit_subject, created_at, completed_at
                 FROM tasks WHERE workspace = ?1 AND done = 0
                 ORDER BY priority DESC, id DESC"
            }
            TaskFilter::Done => {
                "SELECT id, title, done, priority, commit_hash, commit_subject, created_at, completed_at
                 FROM tasks WHERE workspace = ?1 AND done = 1
                 ORDER BY completed_at DESC, id DESC"
            }
        };

        let mut loaded = Vec::new();
        if let Ok(mut stmt) = conn.prepare(sql)
            && let Ok(rows) = stmt.query_map(params![&self.workspace], |row| {
                let done_int: i64 = row.get(2)?;
                let prio_int: i64 = row.get(3)?;
                Ok(TaskItem {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    done: done_int != 0,
                    priority: TaskPriority::from_i64(prio_int),
                    commit_hash: row.get(4)?,
                    commit_subject: row.get(5)?,
                    created_at: row.get(6)?,
                    completed_at: row.get(7)?,
                })
            })
        {
            for item in rows.flatten() {
                loaded.push(item);
            }
        }

        self.items = loaded;
        if self.selected >= self.items.len() {
            self.selected = self.items.len().saturating_sub(1);
        }
    }

    #[cfg(test)]
    pub fn add_task(&mut self, title: &str) -> Result<i64, String> {
        self.add_task_with_priority(title, TaskPriority::Medium)
    }

    pub fn add_task_with_priority(
        &mut self,
        title: &str,
        priority: TaskPriority,
    ) -> Result<i64, String> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return Err("Task title cannot be empty".to_string());
        }
        let conn = self
            .conn
            .as_ref()
            .ok_or_else(|| "Task storage unavailable".to_string())?;
        let now = now_unix();
        conn.execute(
            "INSERT INTO tasks (workspace, title, done, priority, created_at) VALUES (?1, ?2, 0, ?3, ?4)",
            params![&self.workspace, trimmed, priority.as_i64(), now],
        )
        .map_err(|e| format!("failed to insert task: {e}"))?;
        let id = conn.last_insert_rowid();
        self.reload();
        if let Some(pos) = self.items.iter().position(|t| t.id == id) {
            self.selected = pos;
        }
        Ok(id)
    }

    pub fn update_task(
        &mut self,
        id: i64,
        title: &str,
        priority: TaskPriority,
    ) -> Result<(), String> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return Err("Task title cannot be empty".to_string());
        }
        let conn = self
            .conn
            .as_ref()
            .ok_or_else(|| "Task storage unavailable".to_string())?;
        conn.execute(
            "UPDATE tasks SET title = ?1, priority = ?2 WHERE id = ?3 AND workspace = ?4",
            params![trimmed, priority.as_i64(), id, &self.workspace],
        )
        .map_err(|e| format!("failed to update task: {e}"))?;
        self.reload();
        Ok(())
    }

    pub fn set_priority(&mut self, id: i64, priority: TaskPriority) -> Result<(), String> {
        let conn = self
            .conn
            .as_ref()
            .ok_or_else(|| "Task storage unavailable".to_string())?;
        conn.execute(
            "UPDATE tasks SET priority = ?1 WHERE id = ?2 AND workspace = ?3",
            params![priority.as_i64(), id, &self.workspace],
        )
        .map_err(|e| format!("failed to update priority: {e}"))?;
        self.reload();
        if let Some(pos) = self.items.iter().position(|t| t.id == id) {
            self.selected = pos;
        }
        Ok(())
    }

    pub fn cycle_priority(&mut self, id: i64) -> Result<TaskPriority, String> {
        let current = {
            let conn = self
                .conn
                .as_ref()
                .ok_or_else(|| "Task storage unavailable".to_string())?;
            let prio_int: i64 = conn
                .query_row(
                    "SELECT priority FROM tasks WHERE id = ?1 AND workspace = ?2",
                    params![id, &self.workspace],
                    |row| row.get(0),
                )
                .map_err(|e| format!("task not found: {e}"))?;
            TaskPriority::from_i64(prio_int)
        };
        let next = current.next();
        self.set_priority(id, next)?;
        Ok(next)
    }

    #[cfg(test)]
    pub fn rename_task(&mut self, id: i64, title: &str) -> Result<(), String> {
        let priority = self
            .items
            .iter()
            .find(|t| t.id == id)
            .map_or(TaskPriority::Medium, |t| t.priority);
        self.update_task(id, title, priority)
    }

    pub fn toggle_done(&mut self, id: i64) -> Result<bool, String> {
        let conn = self
            .conn
            .as_ref()
            .ok_or_else(|| "Task storage unavailable".to_string())?;
        let current: i64 = conn
            .query_row(
                "SELECT done FROM tasks WHERE id = ?1 AND workspace = ?2",
                params![id, &self.workspace],
                |row| row.get(0),
            )
            .map_err(|e| format!("task not found: {e}"))?;
        let next_done = current == 0;
        let completed_at = if next_done { Some(now_unix()) } else { None };
        conn.execute(
            "UPDATE tasks SET done = ?1, completed_at = ?2 WHERE id = ?3 AND workspace = ?4",
            params![i64::from(next_done), completed_at, id, &self.workspace],
        )
        .map_err(|e| format!("failed to toggle task: {e}"))?;
        self.reload();
        Ok(next_done)
    }

    pub fn attach_commit(&mut self, id: i64, hash: &str, subject: &str) -> Result<(), String> {
        let clean_hash = hash.trim();
        if clean_hash.is_empty() {
            return self.detach_commit(id);
        }
        let clean_subject = subject.trim();
        let subj_opt = if clean_subject.is_empty() {
            None
        } else {
            Some(clean_subject)
        };
        let conn = self
            .conn
            .as_ref()
            .ok_or_else(|| "Task storage unavailable".to_string())?;
        conn.execute(
            "UPDATE tasks SET commit_hash = ?1, commit_subject = ?2 WHERE id = ?3 AND workspace = ?4",
            params![clean_hash, subj_opt, id, &self.workspace],
        )
        .map_err(|e| format!("failed to attach commit: {e}"))?;
        self.reload();
        Ok(())
    }

    pub fn detach_commit(&mut self, id: i64) -> Result<(), String> {
        let conn = self
            .conn
            .as_ref()
            .ok_or_else(|| "Task storage unavailable".to_string())?;
        conn.execute(
            "UPDATE tasks SET commit_hash = NULL, commit_subject = NULL WHERE id = ?1 AND workspace = ?2",
            params![id, &self.workspace],
        )
        .map_err(|e| format!("failed to detach commit: {e}"))?;
        self.reload();
        Ok(())
    }

    pub fn delete_task(&mut self, id: i64) -> Result<(), String> {
        let conn = self
            .conn
            .as_ref()
            .ok_or_else(|| "Task storage unavailable".to_string())?;
        conn.execute(
            "DELETE FROM tasks WHERE id = ?1 AND workspace = ?2",
            params![id, &self.workspace],
        )
        .map_err(|e| format!("failed to delete task: {e}"))?;
        self.reload();
        Ok(())
    }

    pub fn selected_task(&self) -> Option<&TaskItem> {
        self.items.get(self.selected)
    }

    pub fn select_by_id(&mut self, id: i64) {
        if let Some(pos) = self.items.iter().position(|t| t.id == id) {
            self.selected = pos;
        }
    }

    pub fn pending_count(&self) -> usize {
        self.total_count.saturating_sub(self.done_count)
    }

    pub fn move_up(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if self.selected + 1 < self.items.len() {
            self.selected += 1;
        }
    }

    pub fn cycle_filter(&mut self) {
        self.filter = self.filter.next();
        self.selected = 0;
        self.scroll = 0;
        self.reload();
    }

    pub fn start_new_task(&mut self) {
        self.prompt = Some(TaskPrompt::NewTask {
            input: String::new(),
            cursor: 0,
            priority: TaskPriority::Medium,
        });
    }

    pub fn start_edit_selected(&mut self) {
        if let Some(task) = self.selected_task() {
            let len = task.title.len();
            self.prompt = Some(TaskPrompt::EditTask {
                id: task.id,
                input: task.title.clone(),
                cursor: len,
                priority: task.priority,
            });
        }
    }

    pub fn start_attach_commit(&mut self, workspace_root: &Path) {
        let Some(task) = self.selected_task().cloned() else {
            return;
        };
        let mut commits = load_recent_commits(workspace_root, 25);
        if task.commit_hash.is_some() {
            commits.insert(0, (String::new(), "(Detach attached commit)".to_string()));
        }
        self.prompt = Some(TaskPrompt::AttachCommit {
            task_id: task.id,
            commits,
            selected: 0,
            manual_input: String::new(),
        });
    }

    pub fn ensure_selected_visible(&mut self, visible_rows: usize) {
        if self.items.is_empty() || visible_rows == 0 {
            self.scroll = 0;
            return;
        }
        if self.selected < self.scroll {
            self.scroll = self.selected;
        }
        let max_items = (visible_rows / 2).max(1);
        if self.selected >= self.scroll + max_items {
            self.scroll = self.selected + 1 - max_items;
        }
    }
}

fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS tasks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace TEXT NOT NULL,
            title TEXT NOT NULL,
            done INTEGER NOT NULL DEFAULT 0,
            priority INTEGER NOT NULL DEFAULT 2,
            commit_hash TEXT,
            commit_subject TEXT,
            created_at INTEGER NOT NULL,
            completed_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_tasks_workspace ON tasks(workspace, done, id);",
    )?;
    let has_priority = {
        let mut stmt = conn.prepare("PRAGMA table_info(tasks)")?;
        let mut rows = stmt.query([])?;
        let mut found = false;
        while let Some(row) = rows.next()? {
            let name: String = row.get(1)?;
            if name == "priority" {
                found = true;
                break;
            }
        }
        found
    };
    if !has_priority {
        conn.execute(
            "ALTER TABLE tasks ADD COLUMN priority INTEGER NOT NULL DEFAULT 2",
            [],
        )?;
    }
    Ok(())
}

fn workspace_key(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn load_recent_commits(workspace_root: &Path, limit: usize) -> Vec<(String, String)> {
    let limit_arg = format!("-n{limit}");
    let Ok(output) = Command::new("git")
        .args(["log", &limit_arg, "--format=%h%x1f%s"])
        .current_dir(workspace_root)
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .filter_map(|line| {
            let (hash, subject) = line.split_once('\x1f')?;
            let h = hash.trim();
            if h.is_empty() {
                None
            } else {
                Some((h.to_string(), subject.trim().to_string()))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_tasks_persist_across_reopen_and_isolate_workspaces() {
        let dir = std::env::temp_dir().join(format!("nimodo_tasks_db_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        let db_path = dir.join("tasks.db");
        let ws_a = dir.join("repo_a");
        let ws_b = dir.join("repo_b");
        fs::create_dir_all(&ws_a).expect("ws_a");
        fs::create_dir_all(&ws_b).expect("ws_b");

        let id1;
        {
            let mut store = TasksState::open(&db_path, &ws_a);
            id1 = store.add_task("Implement login screen").expect("add 1");
            let id2 = store.add_task("Fix header spacing").expect("add 2");
            assert_eq!(store.total_count, 2);
            assert_eq!(store.pending_count(), 2);

            store.rename_task(id2, "Fix Expo header").expect("rename");
            assert!(store.toggle_done(id1).expect("toggle done"));
            store
                .attach_commit(id1, "a1b2c3d", "feat(auth): login screen")
                .expect("attach");
            assert_eq!(store.done_count, 1);
            assert_eq!(store.pending_count(), 1);
        }

        // Reopen from disk and verify persistence + workspace isolation.
        let mut reopened = TasksState::open(&db_path, &ws_a);
        assert_eq!(reopened.total_count, 2);
        assert_eq!(reopened.done_count, 1);

        reopened.filter = TaskFilter::Done;
        reopened.reload();
        assert_eq!(reopened.items.len(), 1);
        assert_eq!(reopened.items[0].title, "Implement login screen");
        assert!(reopened.items[0].done);
        assert_eq!(reopened.items[0].commit_hash.as_deref(), Some("a1b2c3d"));
        assert_eq!(
            reopened.items[0].commit_subject.as_deref(),
            Some("feat(auth): login screen")
        );

        reopened.detach_commit(id1).expect("detach");
        assert_eq!(reopened.items[0].commit_hash, None);

        reopened.filter = TaskFilter::Pending;
        reopened.reload();
        assert_eq!(reopened.items.len(), 1);
        assert_eq!(reopened.items[0].title, "Fix Expo header");

        reopened.set_workspace(&ws_b);
        assert_eq!(reopened.total_count, 0);
        assert!(reopened.items.is_empty());

        reopened.set_workspace(&ws_a);
        reopened.filter = TaskFilter::All;
        reopened.reload();
        reopened.delete_task(id1).expect("delete");
        assert_eq!(reopened.total_count, 1);

        // Verify priority persistence and ordering (Urgent -> High -> Medium -> Low).
        reopened
            .add_task_with_priority("Low task", TaskPriority::Low)
            .expect("add low");
        reopened
            .add_task_with_priority("Urgent task", TaskPriority::Urgent)
            .expect("add urgent");
        reopened
            .add_task_with_priority("High task", TaskPriority::High)
            .expect("add high");
        drop(reopened);

        let mut sorted = TasksState::open(&db_path, &ws_a);
        sorted.filter = TaskFilter::Pending;
        sorted.reload();
        let prios: Vec<TaskPriority> = sorted.items.iter().map(|t| t.priority).collect();
        assert_eq!(
            prios,
            vec![
                TaskPriority::Urgent,
                TaskPriority::High,
                TaskPriority::Medium,
                TaskPriority::Low,
            ]
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_legacy_tasks_table_without_priority_column() {
        let dir = std::env::temp_dir().join(format!(
            "nimodo_tasks_migration_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        let db_path = dir.join("legacy.db");
        let ws = dir.join("repo");
        fs::create_dir_all(&ws).expect("ws");

        {
            let conn = Connection::open(&db_path).expect("open legacy");
            conn.execute_batch(
                "CREATE TABLE tasks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    workspace TEXT NOT NULL,
                    title TEXT NOT NULL,
                    done INTEGER NOT NULL DEFAULT 0,
                    commit_hash TEXT,
                    commit_subject TEXT,
                    created_at INTEGER NOT NULL,
                    completed_at INTEGER
                );",
            )
            .expect("create legacy table");
            conn.execute(
                "INSERT INTO tasks (workspace, title, done, created_at) VALUES (?1, ?2, 0, 123)",
                params![workspace_key(&ws), "Legacy task"],
            )
            .expect("insert legacy row");
        }

        let store = TasksState::open(&db_path, &ws);
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].title, "Legacy task");
        assert_eq!(store.items[0].priority, TaskPriority::Medium);
        assert!(store.last_error.is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
