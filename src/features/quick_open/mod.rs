pub mod view;

use std::fs;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;

use crate::shared::fuzzy::{FuzzyMatch, fuzzy_match};

const MAX_INDEXED_FILES: usize = 8000;
const MAX_GREP_RESULTS: usize = 250;
const MAX_GREP_FILE_BYTES: u64 = 512 * 1024;

#[derive(Debug, Clone)]
pub struct QuickOpenMatch {
    pub abs_path: PathBuf,
    pub rel_path: String,
    pub fuzzy: FuzzyMatch,
}

#[derive(Debug, Clone)]
pub struct GlobalSearchHit {
    pub abs_path: PathBuf,
    pub rel_path: String,
    pub line_number: usize, // 1-based
    pub line_preview: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchModalMode {
    QuickOpen,
    GlobalSearch,
}

/// Telescope + VS Code style fuzzy file finder (`Ctrl+P`) & workspace text grep (`Ctrl+Shift+F`)
/// with live syntax-highlighted file preview.
pub struct QuickOpenState {
    pub open: bool,
    pub mode: SearchModalMode,
    pub query: String,
    pub selected: usize,
    pub scroll: usize,
    all_files: Vec<(PathBuf, String)>,
    pub file_results: Vec<QuickOpenMatch>,
    pub grep_results: Vec<GlobalSearchHit>,
    preview_cache: Option<(PathBuf, String)>,
}

impl Default for QuickOpenState {
    fn default() -> Self {
        Self::new()
    }
}

impl QuickOpenState {
    pub fn new() -> Self {
        Self {
            open: false,
            mode: SearchModalMode::QuickOpen,
            query: String::new(),
            selected: 0,
            scroll: 0,
            all_files: Vec::new(),
            file_results: Vec::new(),
            grep_results: Vec::new(),
            preview_cache: None,
        }
    }

    pub fn open_quick_open(&mut self, root: &Path) {
        self.open = true;
        self.mode = SearchModalMode::QuickOpen;
        self.query.clear();
        self.selected = 0;
        self.scroll = 0;
        self.index_workspace(root);
        self.refresh_results();
    }

    pub fn open_global_search(&mut self, root: &Path, initial_query: Option<String>) {
        self.open = true;
        self.mode = SearchModalMode::GlobalSearch;
        self.query = initial_query.unwrap_or_default();
        self.selected = 0;
        self.scroll = 0;
        self.index_workspace(root);
        self.refresh_results();
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    fn index_workspace(&mut self, root: &Path) {
        self.all_files.clear();
        let walker = WalkBuilder::new(root)
            .hidden(false)
            .git_ignore(true)
            .git_global(true)
            .git_exclude(true)
            .filter_entry(|e| {
                let name = e.file_name().to_string_lossy();
                name != ".git" && name != "node_modules" && name != "target"
            })
            .build();

        for entry in walker.flatten() {
            if self.all_files.len() >= MAX_INDEXED_FILES {
                break;
            }
            if entry.file_type().is_some_and(|ft| ft.is_file()) {
                let abs = entry.into_path();
                let rel = abs
                    .strip_prefix(root)
                    .unwrap_or(&abs)
                    .to_string_lossy()
                    .into_owned();
                self.all_files.push((abs, rel));
            }
        }
        self.all_files.sort_by(|a, b| a.1.cmp(&b.1));
    }

    pub fn refresh_results(&mut self) {
        self.selected = 0;
        self.scroll = 0;
        match self.mode {
            SearchModalMode::QuickOpen => self.refresh_fuzzy_files(),
            SearchModalMode::GlobalSearch => self.refresh_global_grep(),
        }
    }

    fn refresh_fuzzy_files(&mut self) {
        self.file_results.clear();
        for (abs, rel) in &self.all_files {
            if let Some(m) = fuzzy_match(&self.query, rel) {
                self.file_results.push(QuickOpenMatch {
                    abs_path: abs.clone(),
                    rel_path: rel.clone(),
                    fuzzy: m,
                });
            }
        }
        if !self.query.trim().is_empty() {
            self.file_results.sort_by(|a, b| {
                b.fuzzy
                    .score
                    .cmp(&a.fuzzy.score)
                    .then_with(|| a.rel_path.len().cmp(&b.rel_path.len()))
            });
        }
        self.file_results.truncate(200);
    }

    fn refresh_global_grep(&mut self) {
        self.grep_results.clear();
        let needle = self.query.trim().to_lowercase();
        if needle.len() < 2 {
            return;
        }

        for (abs, rel) in &self.all_files {
            if self.grep_results.len() >= MAX_GREP_RESULTS {
                break;
            }
            if let Ok(meta) = fs::metadata(abs)
                && meta.len() > MAX_GREP_FILE_BYTES
            {
                continue;
            }
            let Ok(content) = fs::read_to_string(abs) else {
                continue;
            };
            for (idx, line) in content.lines().enumerate() {
                if line.to_lowercase().contains(&needle) {
                    self.grep_results.push(GlobalSearchHit {
                        abs_path: abs.clone(),
                        rel_path: rel.clone(),
                        line_number: idx + 1,
                        line_preview: line.trim().to_string(),
                    });
                    if self.grep_results.len() >= MAX_GREP_RESULTS {
                        break;
                    }
                }
            }
        }
    }

    pub fn result_len(&self) -> usize {
        match self.mode {
            SearchModalMode::QuickOpen => self.file_results.len(),
            SearchModalMode::GlobalSearch => self.grep_results.len(),
        }
    }

    pub fn move_up(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        }
    }

    pub fn move_down(&mut self) {
        let len = self.result_len();
        if self.selected + 1 < len {
            self.selected += 1;
        }
    }

    /// Returns `(path, optional_1_based_line)` for the highlighted result.
    pub fn selected_target(&self) -> Option<(PathBuf, Option<usize>)> {
        match self.mode {
            SearchModalMode::QuickOpen => self
                .file_results
                .get(self.selected)
                .map(|m| (m.abs_path.clone(), None)),
            SearchModalMode::GlobalSearch => self
                .grep_results
                .get(self.selected)
                .map(|h| (h.abs_path.clone(), Some(h.line_number))),
        }
    }

    /// Loads and caches the text of the currently highlighted file for the Telescope preview pane.
    pub fn preview_content(&mut self) -> Option<(PathBuf, String, Option<usize>)> {
        let (path, focus_line) = self.selected_target()?;
        let cached_matches = self.preview_cache.as_ref().is_some_and(|(p, _)| *p == path);
        if !cached_matches {
            let content = fs::read_to_string(&path)
                .unwrap_or_else(|_| "<binary or unreadable file>".to_string());
            // Keep preview read bounded so huge files stay snappy.
            let truncated: String = content.lines().take(300).collect::<Vec<_>>().join("\n");
            self.preview_cache = Some((path.clone(), truncated));
        }
        self.preview_cache
            .as_ref()
            .map(|(p, text)| (p.clone(), text.clone(), focus_line))
    }
}
