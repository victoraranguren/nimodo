pub mod view;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use fancy_regex::RegexBuilder;
use ignore::WalkBuilder;

use crate::features::media_viewer::{MediaKind, detect_media_kind, format_file_size};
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

struct GrepBatch {
    run_id: u64,
    hits: Vec<GlobalSearchHit>,
    error: Option<String>,
}

/// Telescope + VS Code style fuzzy file finder (`Ctrl+P`) & async cancelable workspace grep (`Ctrl+Shift+F`)
/// with optional Regex (`Alt+R`) and live syntax-highlighted file preview.
pub struct QuickOpenState {
    pub open: bool,
    pub mode: SearchModalMode,
    pub query: String,
    pub regex_mode: bool,
    pub regex_error: Option<String>,
    pub searching: bool,
    pub selected: usize,
    pub scroll: usize,
    all_files: Arc<Vec<(PathBuf, String)>>,
    pub file_results: Vec<QuickOpenMatch>,
    pub grep_results: Vec<GlobalSearchHit>,
    preview_cache: Option<(PathBuf, String)>,
    run_counter: Arc<AtomicU64>,
    grep_tx: mpsc::Sender<GrepBatch>,
    grep_rx: mpsc::Receiver<GrepBatch>,
    dirty: Arc<AtomicBool>,
}

impl Default for QuickOpenState {
    fn default() -> Self {
        Self::new()
    }
}

impl QuickOpenState {
    pub fn new() -> Self {
        let (grep_tx, grep_rx) = mpsc::channel();
        Self {
            open: false,
            mode: SearchModalMode::QuickOpen,
            query: String::new(),
            regex_mode: false,
            regex_error: None,
            searching: false,
            selected: 0,
            scroll: 0,
            all_files: Arc::new(Vec::new()),
            file_results: Vec::new(),
            grep_results: Vec::new(),
            preview_cache: None,
            run_counter: Arc::new(AtomicU64::new(0)),
            grep_tx,
            grep_rx,
            dirty: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn poll_grep(&mut self) -> bool {
        let current_id = self.run_counter.load(Ordering::Acquire);
        let mut latest: Option<GrepBatch> = None;
        while let Ok(batch) = self.grep_rx.try_recv() {
            if batch.run_id == current_id {
                latest = Some(batch);
            }
        }
        let Some(batch) = latest else {
            return false;
        };
        self.searching = false;
        self.regex_error = batch.error;
        self.grep_results = batch.hits;
        self.selected = 0;
        self.scroll = 0;
        true
    }

    pub fn toggle_regex_mode(&mut self) {
        self.regex_mode = !self.regex_mode;
        if self.mode == SearchModalMode::GlobalSearch {
            self.refresh_results();
        }
    }

    pub fn open_quick_open(&mut self, root: &Path) {
        self.open = true;
        self.mode = SearchModalMode::QuickOpen;
        self.query.clear();
        self.regex_error = None;
        self.searching = false;
        self.selected = 0;
        self.scroll = 0;
        self.index_workspace(root);
        self.refresh_results();
    }

    pub fn open_global_search(&mut self, root: &Path, initial_query: Option<String>) {
        self.open = true;
        self.mode = SearchModalMode::GlobalSearch;
        self.query = initial_query.unwrap_or_default();
        self.regex_error = None;
        self.selected = 0;
        self.scroll = 0;
        self.index_workspace(root);
        self.refresh_results();
    }

    pub fn close(&mut self) {
        self.open = false;
        // Cancel any in-flight background grep immediately.
        self.run_counter.fetch_add(1, Ordering::AcqRel);
        self.searching = false;
    }

    fn index_workspace(&mut self, root: &Path) {
        let mut files = Vec::new();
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
            if files.len() >= MAX_INDEXED_FILES {
                break;
            }
            if entry.file_type().is_some_and(|ft| ft.is_file()) {
                let abs = entry.into_path();
                let rel = abs
                    .strip_prefix(root)
                    .unwrap_or(&abs)
                    .to_string_lossy()
                    .into_owned();
                files.push((abs, rel));
            }
        }
        files.sort_by(|a, b| a.1.cmp(&b.1));
        self.all_files = Arc::new(files);
    }

    pub fn refresh_results(&mut self) {
        self.selected = 0;
        self.scroll = 0;
        match self.mode {
            SearchModalMode::QuickOpen => self.refresh_fuzzy_files(),
            SearchModalMode::GlobalSearch => self.trigger_async_grep(),
        }
    }

    fn refresh_fuzzy_files(&mut self) {
        self.file_results.clear();
        for (abs, rel) in self.all_files.iter() {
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

    fn trigger_async_grep(&mut self) {
        let run_id = self.run_counter.fetch_add(1, Ordering::AcqRel) + 1;
        let query_trimmed = self.query.trim().to_string();
        if query_trimmed.len() < 2 {
            self.grep_results.clear();
            self.regex_error = None;
            self.searching = false;
            return;
        }

        self.searching = true;
        self.regex_error = None;

        let files = Arc::clone(&self.all_files);
        let counter = Arc::clone(&self.run_counter);
        let tx = self.grep_tx.clone();
        let dirty = Arc::clone(&self.dirty);
        let use_regex = self.regex_mode;

        thread::spawn(move || {
            let (hits, error) = execute_grep(&files, &query_trimmed, use_regex, &counter, run_id);
            if counter.load(Ordering::Acquire) == run_id {
                let _ = tx.send(GrepBatch {
                    run_id,
                    hits,
                    error,
                });
                dirty.store(true, Ordering::Release);
            }
        });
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
            let content = match detect_media_kind(&path) {
                Some(kind) if kind != MediaKind::Svg => {
                    let size = fs::metadata(&path)
                        .map(|m| format_file_size(m.len()))
                        .unwrap_or_else(|_| "unknown size".to_string());
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("MEDIA")
                        .to_ascii_uppercase();
                    format!(
                        "// nimodo Built-in Media Viewer ({})\n// Format: {ext} · Size: {size}\n// Press Enter to open visual preview in an editor tab.\n// Controls: Space (play/pause), Left/Right (step), +/- (zoom), 0 (fit), G (grid)",
                        kind.label()
                    )
                }
                _ => fs::read_to_string(&path)
                    .unwrap_or_else(|_| "<binary or unreadable file>".to_string()),
            };
            let truncated: String = content.lines().take(300).collect::<Vec<_>>().join("\n");
            self.preview_cache = Some((path.clone(), truncated));
        }
        self.preview_cache
            .as_ref()
            .map(|(p, text)| (p.clone(), text.clone(), focus_line))
    }
}

fn execute_grep(
    files: &[(PathBuf, String)],
    query: &str,
    regex_mode: bool,
    counter: &AtomicU64,
    run_id: u64,
) -> (Vec<GlobalSearchHit>, Option<String>) {
    let compiled_regex = if regex_mode {
        match RegexBuilder::new(query).case_insensitive(true).build() {
            Ok(re) => Some(re),
            Err(e) => {
                return (Vec::new(), Some(format!("Invalid regex: {e}")));
            }
        }
    } else {
        None
    };

    let needle_lower = query.to_lowercase();
    let mut hits = Vec::new();

    for (abs, rel) in files {
        if counter.load(Ordering::Relaxed) != run_id || hits.len() >= MAX_GREP_RESULTS {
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
            let matched = if let Some(re) = &compiled_regex {
                re.is_match(line).unwrap_or(false)
            } else {
                line.to_lowercase().contains(&needle_lower)
            };
            if matched {
                hits.push(GlobalSearchHit {
                    abs_path: abs.clone(),
                    rel_path: rel.clone(),
                    line_number: idx + 1,
                    line_preview: line.trim().to_string(),
                });
                if hits.len() >= MAX_GREP_RESULTS {
                    break;
                }
            }
        }
    }

    (hits, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn async_global_grep_supports_plain_and_regex_modes() {
        let dir = std::env::temp_dir().join(format!("nimodo_grep_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(
            dir.join("Vault.sol"),
            "contract Vault {\n    uint256 public total_01;\n    uint256 public total_99;\n}\n",
        )
        .expect("write");

        let mut qo = QuickOpenState::new();
        qo.open_global_search(&dir, Some("total_\\d+".to_string()));
        qo.toggle_regex_mode();

        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if qo.take_dirty() && qo.poll_grep() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }

        assert!(qo.regex_error.is_none());
        assert_eq!(qo.grep_results.len(), 2);

        // Invalid regex surfaces clean error without crashing.
        qo.query = "[unclosed".to_string();
        qo.refresh_results();
        let deadline2 = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline2 {
            if qo.take_dirty() && qo.poll_grep() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(qo.regex_error.is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
