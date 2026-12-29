pub mod protocol;
pub mod server;
pub mod view;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use crate::features::diagnostics::Diagnostic;
use crate::features::editor::buffer::Document;
use crate::features::lsp::protocol::{
    CompletionCandidate, CompletionKind, build_did_change, build_did_change_incremental,
    build_did_open, build_did_save, build_initialize_request, build_initialized_notification,
    build_position_request, char_col_to_utf16, language_id_for_path, parse_completion_response,
    parse_definition_response, parse_hover_response, parse_publish_diagnostics,
    server_group_for_language, server_supports_incremental_sync,
};

const LSP_CHANGE_DEBOUNCE: Duration = Duration::from_millis(80);
use crate::features::lsp::server::{
    IncomingServerMessage, LspServerProcess, resolve_server_command,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingKind {
    Completion,
    Hover,
    Definition,
}

#[derive(Debug, Clone)]
pub struct CompletionPopup {
    pub items: Vec<CompletionCandidate>,
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub scroll: usize,
    pub prefix_start_col: usize,
    pub anchor_line: usize,
    pub filter_query: String,
}

impl CompletionPopup {
    pub fn new(
        items: Vec<CompletionCandidate>,
        anchor_line: usize,
        prefix_start_col: usize,
        initial_prefix: String,
    ) -> Self {
        let mut popup = Self {
            items,
            filtered: Vec::new(),
            selected: 0,
            scroll: 0,
            prefix_start_col,
            anchor_line,
            filter_query: initial_prefix,
        };
        popup.refilter();
        popup
    }

    pub fn refilter(&mut self) {
        let q = self.filter_query.to_lowercase();
        self.filtered = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| q.is_empty() || item.label.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect();
        self.filtered.sort_by_key(|&i| {
            let label = self.items[i].label.to_lowercase();
            if !q.is_empty() && label.starts_with(&q) {
                (0usize, label.len())
            } else {
                (1usize, label.len())
            }
        });
        if self.selected >= self.filtered.len() {
            self.selected = self.filtered.len().saturating_sub(1);
        }
    }

    pub fn move_up(&mut self) {
        if self.filtered.is_empty() {
            return;
        }
        self.selected = if self.selected == 0 {
            self.filtered.len() - 1
        } else {
            self.selected - 1
        };
    }

    pub fn move_down(&mut self) {
        if self.filtered.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.filtered.len();
    }

    pub fn selected_candidate(&self) -> Option<&CompletionCandidate> {
        let idx = *self.filtered.get(self.selected)?;
        self.items.get(idx)
    }
}

#[derive(Debug, Clone)]
pub struct HoverPopup {
    pub title: String,
    pub content: String,
}

/// Events bubbled up from `LspManager::poll()` to `App`.
#[derive(Debug)]
pub enum LspUiEvent {
    ServerReady(String),
    DiagnosticsUpdated(PathBuf, Vec<Diagnostic>),
    GoToLocation(PathBuf, usize, usize),
    Notice(String),
}

/// Manages native JSON-RPC Language Server sessions across languages (Rust, TS/JS, Go, Solidity, Python).
pub struct LspManager {
    servers: HashMap<String, LspServerProcess>,
    unavailable_groups: HashSet<String>,
    opened_docs: HashMap<PathBuf, i64>,
    pending_docs: HashMap<String, Vec<(PathBuf, String, i64, String)>>,
    pending_requests: HashMap<u64, PendingKind>,
    debounced_changes: HashMap<PathBuf, Instant>,
    next_req_id: u64,
    incoming_tx: mpsc::Sender<IncomingServerMessage>,
    incoming_rx: mpsc::Receiver<IncomingServerMessage>,
    dirty: Arc<AtomicBool>,
    pub completion: Option<CompletionPopup>,
    pub hover: Option<HoverPopup>,
    pub jump_history: Vec<(PathBuf, usize, usize)>,
}

impl Default for LspManager {
    fn default() -> Self {
        Self::new()
    }
}

impl LspManager {
    pub fn new() -> Self {
        let (incoming_tx, incoming_rx) = mpsc::channel();
        Self {
            servers: HashMap::new(),
            unavailable_groups: HashSet::new(),
            opened_docs: HashMap::new(),
            pending_docs: HashMap::new(),
            pending_requests: HashMap::new(),
            debounced_changes: HashMap::new(),
            next_req_id: 1,
            incoming_tx,
            incoming_rx,
            dirty: Arc::new(AtomicBool::new(false)),
            completion: None,
            hover: None,
            jump_history: Vec::new(),
        }
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn close_popups(&mut self) {
        self.completion = None;
        self.hover = None;
    }

    /// Returns the active LSP server name (e.g. `rust-analyzer`) for `path` if running & initialized.
    pub fn active_server_label(&self, path: Option<&Path>) -> Option<&str> {
        let lang = language_id_for_path(path?)?;
        let group = server_group_for_language(lang);
        let srv = self.servers.get(group)?;
        Some(srv.name.as_str())
    }

    pub fn ensure_document_opened(&mut self, workspace_root: &Path, doc: &Document) {
        let Some(path) = doc.path.as_deref() else {
            return;
        };
        let Some(lang_id) = language_id_for_path(path) else {
            return;
        };
        let group = server_group_for_language(lang_id).to_string();
        let text = doc.rope.to_string();
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.open_in_group(workspace_root, &group, &canonical, lang_id, &text);

        // Also attach Tailwind/NativeWind LSP to TSX/JSX/TS/JS files in Tailwind/NativeWind projects.
        if group == "typescript" && has_tailwind_or_nativewind(workspace_root) {
            self.open_in_group(workspace_root, "tailwind", &canonical, lang_id, &text);
        }
    }

    fn open_in_group(
        &mut self,
        workspace_root: &Path,
        group: &str,
        canonical: &Path,
        lang_id: &str,
        text: &str,
    ) {
        if self.unavailable_groups.contains(group) {
            return;
        }
        if !self.servers.contains_key(group) {
            let Some((bin, args)) = resolve_server_command(group) else {
                self.unavailable_groups.insert(group.to_string());
                return;
            };
            let init_id = self.alloc_id();
            match LspServerProcess::spawn(
                group,
                bin,
                args,
                workspace_root,
                init_id,
                self.incoming_tx.clone(),
                Arc::clone(&self.dirty),
            ) {
                Ok(server) => {
                    server.send(build_initialize_request(init_id, workspace_root));
                    self.servers.insert(group.to_string(), server);
                }
                Err(_) => {
                    self.unavailable_groups.insert(group.to_string());
                    return;
                }
            }
        }

        let open_key = if group == "tailwind" {
            PathBuf::from(format!("tailwind::{}", canonical.display()))
        } else {
            canonical.to_path_buf()
        };
        if self.opened_docs.contains_key(&open_key) {
            return;
        }
        let version = 1i64;
        self.opened_docs.insert(open_key, version);

        if let Some(srv) = self.servers.get(group) {
            if srv.initialized {
                srv.send(build_did_open(canonical, lang_id, version, text));
            } else {
                self.pending_docs
                    .entry(group.to_string())
                    .or_default()
                    .push((
                        canonical.to_path_buf(),
                        lang_id.to_string(),
                        version,
                        text.to_string(),
                    ));
            }
        }
    }

    /// Marks `doc` as having unsent edits; flushed incrementally after 80 ms debounce (or immediately before LSP queries).
    pub fn notify_change(&mut self, doc: &Document) {
        let Some(path) = doc.path.as_deref() else {
            return;
        };
        let Some(lang_id) = language_id_for_path(path) else {
            return;
        };
        let group = server_group_for_language(lang_id);
        if !self.servers.get(group).is_some_and(|s| s.initialized) {
            return;
        }
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.debounced_changes.insert(canonical, Instant::now());
    }

    /// Flushes debounced `didChange` batches (incremental when supported by server, otherwise full text).
    pub fn flush_debounced_changes(&mut self, docs: &mut [Document], force: bool) {
        if self.debounced_changes.is_empty() {
            return;
        }
        let now = Instant::now();
        let ready: Vec<PathBuf> = self
            .debounced_changes
            .iter()
            .filter(|(_, ts)| force || now.duration_since(**ts) >= LSP_CHANGE_DEBOUNCE)
            .map(|(p, _)| p.clone())
            .collect();

        for canonical in ready {
            self.debounced_changes.remove(&canonical);
            let Some(doc) = docs.iter_mut().find(|d| {
                d.path.as_deref().is_some_and(|p| {
                    p.canonicalize().unwrap_or_else(|_| p.to_path_buf()) == canonical
                })
            }) else {
                continue;
            };
            self.send_doc_changes(&canonical, doc);
        }
    }

    fn send_doc_changes(&mut self, canonical: &Path, doc: &mut Document) {
        let Some(lang_id) = language_id_for_path(canonical) else {
            return;
        };
        let group = server_group_for_language(lang_id);
        let Some(srv) = self.servers.get(group) else {
            return;
        };
        if !srv.initialized {
            return;
        }
        let changes = doc.take_pending_lsp_changes();
        let ver = self.opened_docs.entry(canonical.to_path_buf()).or_insert(1);
        *ver += 1;
        let ver_val = *ver;

        if srv.incremental_sync && !changes.is_empty() && changes.len() <= 64 {
            srv.send(build_did_change_incremental(canonical, ver_val, &changes));
        } else {
            srv.send(build_did_change(canonical, ver_val, &doc.rope.to_string()));
        }

        if group == "typescript"
            && let Some(tw) = self.servers.get("tailwind")
            && tw.initialized
        {
            let tw_key = PathBuf::from(format!("tailwind::{}", canonical.display()));
            let tw_ver = self.opened_docs.entry(tw_key).or_insert(1);
            *tw_ver += 1;
            tw.send(build_did_change(canonical, *tw_ver, &doc.rope.to_string()));
        }
    }

    pub fn notify_save(&mut self, doc: &mut Document) {
        let Some(path) = doc.path.clone() else {
            return;
        };
        let Some(lang_id) = language_id_for_path(&path) else {
            return;
        };
        let group = server_group_for_language(lang_id);
        let canonical = path.canonicalize().unwrap_or(path);
        if self.debounced_changes.remove(&canonical).is_some() {
            self.send_doc_changes(&canonical, doc);
        }
        let text = doc.rope.to_string();
        if let Some(srv) = self.servers.get(group)
            && srv.initialized
        {
            srv.send(build_did_save(&canonical, &text));
        }
        if group == "typescript"
            && let Some(tw) = self.servers.get("tailwind")
            && tw.initialized
        {
            tw.send(build_did_save(&canonical, &text));
        }
    }

    pub fn request_completion(&mut self, workspace_root: &Path, doc: &mut Document) {
        self.hover = None;
        let (prefix_start, prefix) = extract_identifier_prefix(doc);

        if let Some(path) = doc.path.clone()
            && let Some(lang_id) = language_id_for_path(&path)
        {
            self.ensure_document_opened(workspace_root, doc);
            let group = server_group_for_language(lang_id);
            let is_ready = self.servers.get(group).is_some_and(|s| s.initialized);
            let tw_ready = group == "typescript"
                && self.servers.get("tailwind").is_some_and(|s| s.initialized)
                && cursor_in_classname_attr(doc);
            if is_ready || tw_ready {
                let canonical = path.canonicalize().unwrap_or(path);
                self.debounced_changes.remove(&canonical);
                self.send_doc_changes(&canonical, doc);
                let line_str = doc.line_string(doc.cursor.line);
                let utf16_col = char_col_to_utf16(&line_str, doc.cursor.col);
                if is_ready {
                    let id = self.alloc_id();
                    self.pending_requests.insert(id, PendingKind::Completion);
                    if let Some(srv) = self.servers.get(group) {
                        srv.send(build_position_request(
                            id,
                            "textDocument/completion",
                            &canonical,
                            doc.cursor.line,
                            utf16_col,
                        ));
                    }
                }
                if tw_ready {
                    let id = self.alloc_id();
                    self.pending_requests.insert(id, PendingKind::Completion);
                    if let Some(tw) = self.servers.get("tailwind") {
                        tw.send(build_position_request(
                            id,
                            "textDocument/completion",
                            &canonical,
                            doc.cursor.line,
                            utf16_col,
                        ));
                    }
                }
                // Seed popup anchor so incoming LSP items slot into the exact prefix position.
                self.completion = Some(CompletionPopup::new(
                    Vec::new(),
                    doc.cursor.line,
                    prefix_start,
                    prefix,
                ));
                return;
            }
        }

        // Graceful fallback: fast local buffer identifier completion when no LSP server is running!
        let locals = local_buffer_completions(doc, &prefix);
        if !locals.is_empty() {
            self.completion = Some(CompletionPopup::new(
                locals,
                doc.cursor.line,
                prefix_start,
                prefix,
            ));
        }
    }

    pub fn request_hover(&mut self, workspace_root: &Path, doc: &mut Document) -> bool {
        self.completion = None;
        let Some(path) = doc.path.clone() else {
            return false;
        };
        let Some(lang_id) = language_id_for_path(&path) else {
            return false;
        };
        self.ensure_document_opened(workspace_root, doc);
        let group = server_group_for_language(lang_id);
        if !self.servers.get(group).is_some_and(|s| s.initialized) {
            return false;
        }
        let canonical = path.canonicalize().unwrap_or(path);
        if self.debounced_changes.remove(&canonical).is_some() {
            self.send_doc_changes(&canonical, doc);
        }
        let id = self.alloc_id();
        let line_str = doc.line_string(doc.cursor.line);
        let utf16_col = char_col_to_utf16(&line_str, doc.cursor.col);
        self.pending_requests.insert(id, PendingKind::Hover);
        if let Some(srv) = self.servers.get(group) {
            srv.send(build_position_request(
                id,
                "textDocument/hover",
                &canonical,
                doc.cursor.line,
                utf16_col,
            ));
        }
        true
    }

    pub fn request_definition(&mut self, workspace_root: &Path, doc: &mut Document) -> bool {
        self.close_popups();
        let Some(path) = doc.path.clone() else {
            return false;
        };
        let Some(lang_id) = language_id_for_path(&path) else {
            return false;
        };
        self.ensure_document_opened(workspace_root, doc);
        let group = server_group_for_language(lang_id);
        if !self.servers.get(group).is_some_and(|s| s.initialized) {
            return false;
        }
        let canonical = path.canonicalize().unwrap_or(path);
        if self.debounced_changes.remove(&canonical).is_some() {
            self.send_doc_changes(&canonical, doc);
        }
        self.jump_history
            .push((canonical.clone(), doc.cursor.line, doc.cursor.col));
        if self.jump_history.len() > 64 {
            self.jump_history.remove(0);
        }

        let id = self.alloc_id();
        let line_str = doc.line_string(doc.cursor.line);
        let utf16_col = char_col_to_utf16(&line_str, doc.cursor.col);
        self.pending_requests.insert(id, PendingKind::Definition);
        if let Some(srv) = self.servers.get(group) {
            srv.send(build_position_request(
                id,
                "textDocument/definition",
                &canonical,
                doc.cursor.line,
                utf16_col,
            ));
        }
        true
    }

    pub fn pop_jump_back(&mut self) -> Option<(PathBuf, usize, usize)> {
        self.jump_history.pop()
    }

    /// Drains all incoming JSON-RPC notifications/responses from active language servers.
    pub fn poll(&mut self, active_doc: Option<&Document>) -> Vec<LspUiEvent> {
        let mut events = Vec::new();

        while let Ok(msg) = self.incoming_rx.try_recv() {
            // 1. Server notifications (e.g. `textDocument/publishDiagnostics`).
            if let Some(method) = msg.payload.get("method").and_then(|m| m.as_str()) {
                if method == "textDocument/publishDiagnostics"
                    && let Some(params) = msg.payload.get("params")
                    && let Some((path, diags)) = parse_publish_diagnostics(params, &msg.server_name)
                {
                    events.push(LspUiEvent::DiagnosticsUpdated(path, diags));
                }
                continue;
            }

            // 2. Responses to our outgoing requests.
            let Some(id) = msg.payload.get("id").and_then(|v| v.as_u64()) else {
                continue;
            };

            // Check initialize handshake response.
            if let Some(srv) = self.servers.get_mut(&msg.group)
                && srv.init_request_id == id
            {
                srv.initialized = true;
                if let Some(res) = msg.payload.get("result") {
                    srv.incremental_sync = server_supports_incremental_sync(res);
                }
                srv.send(build_initialized_notification());
                if let Some(queued) = self.pending_docs.remove(&msg.group) {
                    for (path, lang_id, ver, text) in queued {
                        srv.send(build_did_open(&path, &lang_id, ver, &text));
                    }
                }
                events.push(LspUiEvent::ServerReady(srv.name.clone()));
                continue;
            }

            let Some(kind) = self.pending_requests.remove(&id) else {
                continue;
            };
            let Some(result) = msg.payload.get("result") else {
                continue;
            };

            match kind {
                PendingKind::Completion => {
                    let mut items = parse_completion_response(result);
                    if items.is_empty()
                        && let Some(doc) = active_doc
                    {
                        let (_, prefix) = extract_identifier_prefix(doc);
                        items = local_buffer_completions(doc, &prefix);
                    }
                    if items.is_empty() {
                        if self.completion.as_ref().is_some_and(|p| p.items.is_empty()) {
                            self.completion = None;
                        }
                    } else if let Some(existing) = &mut self.completion {
                        for item in items {
                            if !existing.items.iter().any(|e| e.label == item.label) {
                                existing.items.push(item);
                            }
                        }
                        existing.selected = 0;
                        existing.scroll = 0;
                        existing.refilter();
                        if existing.filtered.is_empty() {
                            self.completion = None;
                        }
                    } else if let Some(doc) = active_doc {
                        let (start_col, prefix) = extract_identifier_prefix(doc);
                        let popup = CompletionPopup::new(items, doc.cursor.line, start_col, prefix);
                        if !popup.filtered.is_empty() {
                            self.completion = Some(popup);
                        }
                    }
                }
                PendingKind::Hover => {
                    if let Some(text) = parse_hover_response(result) {
                        self.hover = Some(HoverPopup {
                            title: format!("Hover · {}", msg.server_name),
                            content: text,
                        });
                    } else {
                        events.push(LspUiEvent::Notice(
                            "No hover documentation at cursor".into(),
                        ));
                    }
                }
                PendingKind::Definition => {
                    if let Some((path, line, col)) = parse_definition_response(result) {
                        events.push(LspUiEvent::GoToLocation(path, line, col));
                    } else {
                        self.jump_history.pop();
                        events.push(LspUiEvent::Notice("No definition found at cursor".into()));
                    }
                }
            }
        }

        events
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_req_id;
        self.next_req_id = self.next_req_id.wrapping_add(1);
        id
    }
}

pub fn extract_identifier_prefix(doc: &Document) -> (usize, String) {
    let line = doc.line_string(doc.cursor.line);
    let chars: Vec<char> = line.chars().collect();
    let col = doc.cursor.col.min(chars.len());
    let mut start = col;
    while start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '_') {
        start -= 1;
    }
    let prefix: String = chars[start..col].iter().collect();
    (start, prefix)
}

pub fn has_tailwind_or_nativewind(workspace_root: &Path) -> bool {
    for marker in [
        "tailwind.config.js",
        "tailwind.config.ts",
        "tailwind.config.mjs",
        "tailwind.config.cjs",
        "global.css",
        "src/global.css",
        "app/global.css",
    ] {
        if workspace_root.join(marker).exists() {
            return true;
        }
    }
    if let Ok(raw) = std::fs::read_to_string(workspace_root.join("package.json")) {
        return raw.contains("\"tailwindcss\"") || raw.contains("\"nativewind\"");
    }
    false
}

fn cursor_in_classname_attr(doc: &Document) -> bool {
    let line = doc.line_string(doc.cursor.line);
    let before: String = line.chars().take(doc.cursor.col).collect();
    before.contains("className=") || before.contains("class=")
}

fn local_buffer_completions(doc: &Document, prefix: &str) -> Vec<CompletionCandidate> {
    let mut seen = HashSet::new();
    let lower_prefix = prefix.to_lowercase();
    let total_lines = doc.line_count().min(2000);

    for line_idx in 0..total_lines {
        let text = doc.line_string(line_idx);
        let mut word = String::new();
        for ch in text.chars().chain(std::iter::once(' ')) {
            if ch.is_alphanumeric() || ch == '_' {
                word.push(ch);
            } else {
                if word.len() >= 2
                    && word != prefix
                    && (lower_prefix.is_empty() || word.to_lowercase().starts_with(&lower_prefix))
                {
                    seen.insert(word.clone());
                }
                word.clear();
            }
        }
    }

    let mut list: Vec<String> = seen.into_iter().collect();
    list.sort();
    list.into_iter()
        .take(40)
        .map(|w| CompletionCandidate {
            label: w.clone(),
            insert_text: w,
            detail: "buffer".to_string(),
            kind: CompletionKind::Text,
            documentation: String::new(),
        })
        .collect()
}
