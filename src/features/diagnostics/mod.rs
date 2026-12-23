pub mod runners;
pub mod view;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use ratatui::layout::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub path: PathBuf,
    pub line: usize, // 0-based
    pub col: usize,  // 0-based
    pub severity: Severity,
    pub source: String,
    pub code: Option<String>,
    pub message: String,
}

struct LintBatch {
    run_id: u64,
    runner_label: String,
    diagnostics: Vec<Diagnostic>,
}

/// Manages asynchronous background linters and workspace diagnostics (VS Code Problems + Error Lens).
pub struct DiagnosticsState {
    pub items: Vec<Diagnostic>,
    pub running: bool,
    pub last_runner: String,
    pub selected: usize,
    pub scroll: usize,
    pub list_area: Rect,
    run_counter: u64,
    tx: mpsc::Sender<LintBatch>,
    rx: mpsc::Receiver<LintBatch>,
    dirty: Arc<AtomicBool>,
}

impl Default for DiagnosticsState {
    fn default() -> Self {
        Self::new()
    }
}

impl DiagnosticsState {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            items: Vec::new(),
            running: false,
            last_runner: String::new(),
            selected: 0,
            scroll: 0,
            list_area: Rect::default(),
            run_counter: 0,
            tx,
            rx,
            dirty: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn trigger_lint(
        &mut self,
        workspace_root: &Path,
        active_file: &Path,
        installed_linters: &[String],
        blockchain_mode: bool,
    ) {
        self.run_counter = self.run_counter.wrapping_add(1);
        let run_id = self.run_counter;
        self.running = true;

        let root = workspace_root.to_path_buf();
        let file = active_file.to_path_buf();
        let linters = installed_linters.to_vec();
        let tx = self.tx.clone();
        let dirty = Arc::clone(&self.dirty);

        thread::spawn(move || {
            let (runner_label, mut diagnostics) =
                runners::run_linters(&root, &file, &linters, blockchain_mode);
            diagnostics.sort_by(|a, b| {
                a.severity
                    .cmp(&b.severity)
                    .then_with(|| a.path.cmp(&b.path))
                    .then_with(|| a.line.cmp(&b.line))
                    .then_with(|| a.col.cmp(&b.col))
            });
            let _ = tx.send(LintBatch {
                run_id,
                runner_label,
                diagnostics,
            });
            dirty.store(true, Ordering::Release);
        });
    }

    /// Drains finished linter results; returns a status toast label when a batch completes.
    pub fn poll(&mut self) -> Option<(String, usize, usize)> {
        let mut latest: Option<LintBatch> = None;
        while let Ok(batch) = self.rx.try_recv() {
            if batch.run_id == self.run_counter {
                latest = Some(batch);
            }
        }
        let batch = latest?;
        self.running = false;
        self.last_runner = batch.runner_label.clone();
        self.items = batch.diagnostics;
        if self.selected >= self.items.len() {
            self.selected = self.items.len().saturating_sub(1);
        }
        let (errors, warnings) = self.counts();
        Some((batch.runner_label, errors, warnings))
    }

    pub fn counts(&self) -> (usize, usize) {
        let mut errors = 0;
        let mut warnings = 0;
        for d in &self.items {
            match d.severity {
                Severity::Error => errors += 1,
                Severity::Warning => warnings += 1,
                Severity::Info => {}
            }
        }
        (errors, warnings)
    }

    pub fn for_file(&self, file_path: &Path) -> Vec<&Diagnostic> {
        let canonical = file_path
            .canonicalize()
            .unwrap_or_else(|_| file_path.to_path_buf());
        self.items
            .iter()
            .filter(|d| {
                let dp = d.path.canonicalize().unwrap_or_else(|_| d.path.clone());
                dp == canonical
            })
            .collect()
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

    pub fn selected_item(&self) -> Option<&Diagnostic> {
        self.items.get(self.selected)
    }

    /// Merges live `textDocument/publishDiagnostics` pushed by an LSP server for `file_path`
    /// while preserving Blockchain Mode (`nimodo-web3`) security findings intact.
    pub fn merge_lsp_diagnostics(&mut self, file_path: PathBuf, new_diags: Vec<Diagnostic>) {
        let canonical = file_path
            .canonicalize()
            .unwrap_or_else(|_| file_path.clone());
        self.items.retain(|d| {
            let dp = d.path.canonicalize().unwrap_or_else(|_| d.path.clone());
            dp != canonical || d.source.starts_with("nimodo-web3")
        });
        self.items.extend(new_diags);
        self.items.sort_by(|a, b| {
            a.severity
                .cmp(&b.severity)
                .then_with(|| a.path.cmp(&b.path))
                .then_with(|| a.line.cmp(&b.line))
                .then_with(|| a.col.cmp(&b.col))
        });
        if self.selected >= self.items.len() {
            self.selected = self.items.len().saturating_sub(1);
        }
    }
}
