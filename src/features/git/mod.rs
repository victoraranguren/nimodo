pub mod view;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use ratatui::layout::Rect;

use crate::shared::icons::IconMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitFileStatus {
    Modified,
    Untracked,
    Added,
    Deleted,
    Renamed,
}

impl GitFileStatus {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Untracked => "U",
            Self::Added => "A",
            Self::Deleted => "D",
            Self::Renamed => "R",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitLineDiff {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone)]
pub struct GitChangedFile {
    pub path: PathBuf,
    pub rel_path: String,
    pub status: GitFileStatus,
    pub staged: bool,
    pub unstaged: bool,
    pub added_lines: usize,
    pub removed_lines: usize,
}

#[derive(Debug, Clone)]
pub struct GitBlameInfo {
    pub short_hash: String,
    pub author: String,
    pub relative_time: String,
    pub summary: String,
    pub uncommitted: bool,
}

impl GitBlameInfo {
    pub fn inline_lens(&self, icon_mode: IconMode) -> String {
        let icon = match icon_mode {
            IconMode::Nerd => "\u{f418}",
            IconMode::Unicode => "⎇",
            IconMode::Ascii => "git",
        };
        if self.uncommitted {
            format!("{icon} You, Uncommitted changes")
        } else if self.summary.is_empty() {
            format!(
                "{icon} {}, {} ({})",
                self.author, self.relative_time, self.short_hash
            )
        } else {
            format!(
                "{icon} {}, {} · {} · {}",
                self.author, self.relative_time, self.short_hash, self.summary
            )
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Meta,
    HunkHeader,
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct GitHunk {
    pub new_start: usize,
    pub added: usize,
    pub removed: usize,
}

#[derive(Debug, Clone)]
pub struct GitCommitEntry {
    pub hash: String,
    pub short_hash: String,
    pub author: String,
    pub relative_time: String,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitDiffTab {
    Working,
    Staged,
    History,
}

impl GitDiffTab {
    pub fn next(self) -> Self {
        match self {
            Self::Working => Self::Staged,
            Self::Staged => Self::History,
            Self::History => Self::Working,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Working => "Working Diff",
            Self::Staged => "Staged Diff",
            Self::History => "File History",
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct GitModalGeometry {
    pub modal_area: Rect,
    pub files_area: Rect,
    pub diff_area: Rect,
}

#[derive(Debug, Clone)]
pub struct GitDiffModalState {
    pub open: bool,
    pub tab: GitDiffTab,
    pub selected_file: usize,
    pub files_scroll: usize,
    pub diff_scroll: usize,
    pub diff_lines: Vec<DiffLine>,
    pub commits: Vec<GitCommitEntry>,
    pub selected_commit: usize,
    pub commits_scroll: usize,
    pub target_file: Option<PathBuf>,
    pub target_label: String,
    pub geometry: GitModalGeometry,
}

impl Default for GitDiffModalState {
    fn default() -> Self {
        Self {
            open: false,
            tab: GitDiffTab::Working,
            selected_file: 0,
            files_scroll: 0,
            diff_scroll: 0,
            diff_lines: Vec::new(),
            commits: Vec::new(),
            selected_commit: 0,
            commits_scroll: 0,
            target_file: None,
            target_label: String::new(),
            geometry: GitModalGeometry::default(),
        }
    }
}

type BlamePayload = (PathBuf, HashMap<usize, GitBlameInfo>);

pub struct GitState {
    pub branch: Option<String>,
    pub git_root: Option<PathBuf>,
    pub file_statuses: HashMap<PathBuf, GitFileStatus>,
    pub dir_statuses: HashMap<PathBuf, GitFileStatus>,
    pub changed_files: Vec<GitChangedFile>,
    pub modal: GitDiffModalState,
    blame_cache: HashMap<PathBuf, HashMap<usize, GitBlameInfo>>,
    blame_in_flight: HashSet<PathBuf>,
    blame_tx: Sender<BlamePayload>,
    blame_rx: Receiver<BlamePayload>,
    blame_dirty: Arc<AtomicBool>,
}

impl GitState {
    pub fn refresh(workspace_root: &Path) -> Self {
        let (blame_tx, blame_rx) = mpsc::channel();
        let mut state = Self {
            branch: None,
            git_root: None,
            file_statuses: HashMap::new(),
            dir_statuses: HashMap::new(),
            changed_files: Vec::new(),
            modal: GitDiffModalState::default(),
            blame_cache: HashMap::new(),
            blame_in_flight: HashSet::new(),
            blame_tx,
            blame_rx,
            blame_dirty: Arc::new(AtomicBool::new(false)),
        };
        state.refresh_workspace(workspace_root);
        state
    }

    pub fn refresh_workspace(&mut self, workspace_root: &Path) {
        self.branch = read_branch(workspace_root);
        self.git_root = read_git_root(workspace_root);
        let (statuses, dir_statuses, changed) =
            read_file_statuses(workspace_root, self.git_root.as_deref());
        self.file_statuses = statuses;
        self.dir_statuses = dir_statuses;
        self.changed_files = changed;
        if self.modal.selected_file >= self.changed_files.len() {
            self.modal.selected_file = self.changed_files.len().saturating_sub(1);
        }
    }

    pub fn changed_count(&self) -> usize {
        self.file_statuses.len()
    }

    pub fn staged_count(&self) -> usize {
        self.changed_files.iter().filter(|f| f.staged).count()
    }

    pub fn status_for(&self, path: &Path) -> Option<GitFileStatus> {
        let canonical = canonical_key(path);
        if let Some(status) = self.file_statuses.get(&canonical).copied() {
            return Some(status);
        }
        if let Some(status) = self.dir_statuses.get(&canonical).copied() {
            return Some(status);
        }
        let git_root = self.git_root.as_deref().map(canonical_key);
        for ancestor in canonical.ancestors().skip(1) {
            if git_root.as_deref() == Some(ancestor) {
                break;
            }
            if self.file_statuses.get(ancestor) == Some(&GitFileStatus::Untracked) {
                return Some(GitFileStatus::Untracked);
            }
        }
        None
    }

    /// Requests asynchronous `git blame --porcelain` for `file_path` if not cached yet.
    pub fn request_blame(&mut self, file_path: &Path, force: bool) {
        if !file_path.exists() || self.git_root.is_none() {
            return;
        }
        let key = canonical_key(file_path);
        if force {
            self.blame_cache.remove(&key);
        } else if self.blame_cache.contains_key(&key) {
            return;
        }
        if !self.blame_in_flight.insert(key.clone()) {
            return;
        }
        let tx = self.blame_tx.clone();
        let dirty = Arc::clone(&self.blame_dirty);
        let path_owned = key.clone();
        thread::spawn(move || {
            let parsed = run_git_blame(&path_owned);
            let _ = tx.send((path_owned, parsed));
            dirty.store(true, Ordering::Relaxed);
        });
    }

    pub fn take_blame_dirty(&mut self) -> bool {
        if !self.blame_dirty.swap(false, Ordering::Relaxed) {
            return false;
        }
        let mut updated = false;
        while let Ok((key, map)) = self.blame_rx.try_recv() {
            self.blame_in_flight.remove(&key);
            self.blame_cache.insert(key, map);
            updated = true;
        }
        updated
    }

    pub fn blame_for(&self, path: &Path, line: usize) -> Option<&GitBlameInfo> {
        let key = canonical_key(path);
        self.blame_cache.get(&key)?.get(&line)
    }

    pub fn open_diff_modal(&mut self, workspace_root: &Path, focus_file: Option<&Path>) {
        self.refresh_workspace(workspace_root);
        self.modal.open = true;
        self.modal.tab = GitDiffTab::Working;
        self.modal.diff_scroll = 0;
        self.modal.selected_commit = 0;
        self.modal.commits_scroll = 0;

        if let Some(fp) = focus_file {
            let key = canonical_key(fp);
            if let Some(idx) = self.changed_files.iter().position(|f| f.path == key) {
                self.modal.selected_file = idx;
                self.modal.target_file = Some(key);
            } else {
                self.modal.target_file = Some(key);
            }
        } else {
            self.modal.target_file = self
                .changed_files
                .get(self.modal.selected_file)
                .map(|f| f.path.clone());
        }

        self.reload_modal_content(workspace_root);
    }

    pub fn close_diff_modal(&mut self) {
        self.modal.open = false;
    }

    pub fn modal_select_file(&mut self, workspace_root: &Path, idx: usize) {
        if idx < self.changed_files.len() {
            self.modal.selected_file = idx;
            self.modal.target_file = Some(self.changed_files[idx].path.clone());
            self.modal.diff_scroll = 0;
            self.modal.selected_commit = 0;
            self.modal.commits_scroll = 0;
            self.reload_modal_content(workspace_root);
        }
    }

    pub fn modal_move_up(&mut self, workspace_root: &Path) {
        if self.modal.tab == GitDiffTab::History {
            if self.modal.selected_commit > 0 {
                self.modal.selected_commit -= 1;
                self.modal.diff_scroll = 0;
                self.reload_selected_commit_diff(workspace_root);
            }
        } else if self.modal.selected_file > 0 {
            let next = self.modal.selected_file - 1;
            self.modal_select_file(workspace_root, next);
        }
    }

    pub fn modal_move_down(&mut self, workspace_root: &Path) {
        if self.modal.tab == GitDiffTab::History {
            if self.modal.selected_commit + 1 < self.modal.commits.len() {
                self.modal.selected_commit += 1;
                self.modal.diff_scroll = 0;
                self.reload_selected_commit_diff(workspace_root);
            }
        } else if self.modal.selected_file + 1 < self.changed_files.len() {
            let next = self.modal.selected_file + 1;
            self.modal_select_file(workspace_root, next);
        }
    }

    pub fn modal_scroll_diff(&mut self, delta: isize) {
        let max_scroll = self.modal.diff_lines.len().saturating_sub(1);
        if delta < 0 {
            self.modal.diff_scroll = self.modal.diff_scroll.saturating_sub(delta.unsigned_abs());
        } else {
            self.modal.diff_scroll = (self.modal.diff_scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn modal_cycle_tab(&mut self, workspace_root: &Path) {
        self.modal.tab = self.modal.tab.next();
        self.modal.diff_scroll = 0;
        self.modal.selected_commit = 0;
        self.modal.commits_scroll = 0;
        self.reload_modal_content(workspace_root);
    }

    pub fn modal_active_path(&self) -> Option<PathBuf> {
        self.modal.target_file.clone().or_else(|| {
            self.changed_files
                .get(self.modal.selected_file)
                .map(|f| f.path.clone())
        })
    }

    pub fn modal_first_changed_line(&self) -> Option<usize> {
        self.modal
            .diff_lines
            .iter()
            .find(|l| matches!(l.kind, DiffLineKind::Added | DiffLineKind::Removed))
            .and_then(|l| l.new_line.or(l.old_line))
    }

    pub fn toggle_stage_selected(&mut self, workspace_root: &Path) -> Result<String, String> {
        let Some(entry) = self.changed_files.get(self.modal.selected_file).cloned() else {
            return Err("No changed file selected".to_string());
        };
        let root = self
            .git_root
            .clone()
            .unwrap_or_else(|| workspace_root.to_path_buf());

        let action_msg = if entry.staged && !entry.unstaged {
            let status = Command::new("git")
                .args(["restore", "--staged", "--"])
                .arg(&entry.rel_path)
                .current_dir(&root)
                .status();
            let ok = status.is_ok_and(|s| s.success());
            if !ok {
                let fallback = Command::new("git")
                    .args(["reset", "HEAD", "--"])
                    .arg(&entry.rel_path)
                    .current_dir(&root)
                    .status()
                    .map_err(|e| format!("git unstage failed: {e}"))?;
                if !fallback.success() {
                    return Err(format!("Could not unstage {}", entry.rel_path));
                }
            }
            format!("Unstaged {}", entry.rel_path)
        } else {
            let status = Command::new("git")
                .args(["add", "--"])
                .arg(&entry.rel_path)
                .current_dir(&root)
                .status()
                .map_err(|e| format!("git add failed: {e}"))?;
            if !status.success() {
                return Err(format!("Could not stage {}", entry.rel_path));
            }
            format!("Staged {} ✓", entry.rel_path)
        };

        self.refresh_workspace(workspace_root);
        self.reload_modal_content(workspace_root);
        Ok(action_msg)
    }

    pub fn reload_modal_content(&mut self, workspace_root: &Path) {
        let root = self
            .git_root
            .clone()
            .unwrap_or_else(|| workspace_root.to_path_buf());
        let target = self.modal_active_path();
        self.modal.target_label = target
            .as_deref()
            .map(|p| {
                p.strip_prefix(&root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|| "Repository".to_string());

        match self.modal.tab {
            GitDiffTab::Working => {
                if let Some(path) = target.as_deref() {
                    let is_untracked = self.status_for(path) == Some(GitFileStatus::Untracked);
                    self.modal.diff_lines = if is_untracked {
                        build_untracked_diff(path, &self.modal.target_label)
                    } else {
                        load_unified_diff(&root, path, false)
                    };
                    if self.modal.diff_lines.is_empty() {
                        // Fall back to staged diff hint if only staged changes exist.
                        let staged = load_unified_diff(&root, path, true);
                        if !staged.is_empty() {
                            self.modal.diff_lines = vec![DiffLine {
                                kind: DiffLineKind::Meta,
                                old_line: None,
                                new_line: None,
                                text: "No unstaged changes — showing Staged diff (press Tab to switch view):"
                                    .to_string(),
                            }];
                            self.modal.diff_lines.extend(staged);
                        }
                    }
                } else {
                    self.modal.diff_lines.clear();
                }
            }
            GitDiffTab::Staged => {
                if let Some(path) = target.as_deref() {
                    self.modal.diff_lines = load_unified_diff(&root, path, true);
                } else {
                    self.modal.diff_lines.clear();
                }
            }
            GitDiffTab::History => {
                self.modal.commits = load_git_history(&root, target.as_deref());
                if self.modal.selected_commit >= self.modal.commits.len() {
                    self.modal.selected_commit = 0;
                }
                self.reload_selected_commit_diff(workspace_root);
            }
        }
    }

    fn reload_selected_commit_diff(&mut self, workspace_root: &Path) {
        let root = self
            .git_root
            .clone()
            .unwrap_or_else(|| workspace_root.to_path_buf());
        if let Some(commit) = self.modal.commits.get(self.modal.selected_commit) {
            let target = self.modal_active_path();
            self.modal.diff_lines = load_commit_diff(&root, &commit.hash, target.as_deref());
        } else {
            self.modal.diff_lines.clear();
        }
    }
}

fn canonical_key(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn read_branch(root: &Path) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(root)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if name.is_empty() { None } else { Some(name) }
}

fn read_git_root(root: &Path) -> Option<PathBuf> {
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(root)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if raw.is_empty() {
        None
    } else {
        Some(PathBuf::from(raw))
    }
}

fn read_numstat(root: &Path, staged: bool) -> HashMap<String, (usize, usize)> {
    let mut map = HashMap::new();
    let mut cmd = Command::new("git");
    cmd.arg("diff").arg("--numstat");
    if staged {
        cmd.arg("--cached");
    }
    let Ok(output) = cmd.current_dir(root).output() else {
        return map;
    };
    if !output.status.success() {
        return map;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        let mut parts = line.split('\t');
        let added = parts
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let removed = parts
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        if let Some(rel) = parts.next() {
            let entry = map.entry(rel.trim().to_string()).or_insert((0, 0));
            entry.0 += added;
            entry.1 += removed;
        }
    }
    map
}

fn status_priority(status: GitFileStatus) -> u8 {
    match status {
        GitFileStatus::Untracked => 1,
        GitFileStatus::Added => 2,
        GitFileStatus::Renamed => 3,
        GitFileStatus::Deleted => 4,
        GitFileStatus::Modified => 5,
    }
}

fn read_file_statuses(
    root: &Path,
    git_root_opt: Option<&Path>,
) -> (
    HashMap<PathBuf, GitFileStatus>,
    HashMap<PathBuf, GitFileStatus>,
    Vec<GitChangedFile>,
) {
    let mut map = HashMap::new();
    let mut dir_map: HashMap<PathBuf, GitFileStatus> = HashMap::new();
    let mut changed = Vec::new();
    let Ok(output) = Command::new("git")
        .args([
            "-c",
            "core.quotepath=false",
            "status",
            "--porcelain",
            "-uall",
        ])
        .current_dir(root)
        .output()
    else {
        return (map, dir_map, changed);
    };
    if !output.status.success() {
        return (map, dir_map, changed);
    }

    let git_root = git_root_opt
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.to_path_buf());
    let canonical_git_root = canonical_key(&git_root);
    let mut stats = read_numstat(&git_root, false);
    for (k, (a, r)) in read_numstat(&git_root, true) {
        let entry = stats.entry(k).or_insert((0, 0));
        entry.0 += a;
        entry.1 += r;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if line.len() < 4 {
            continue;
        }
        let bytes = line.as_bytes();
        let x = bytes[0] as char;
        let y = bytes[1] as char;
        let code = &line[..2];
        let raw_path = line[3..].trim();
        let rel_path = raw_path
            .rsplit_once(" -> ")
            .map_or(raw_path, |(_, dst)| dst)
            .trim_matches('"')
            .to_string();

        let status = match code {
            "??" => GitFileStatus::Untracked,
            s if s.contains('A') => GitFileStatus::Added,
            s if s.contains('D') => GitFileStatus::Deleted,
            s if s.contains('R') => GitFileStatus::Renamed,
            _ => GitFileStatus::Modified,
        };

        let staged = x != ' ' && x != '?';
        let unstaged = y != ' ' || code == "??";

        let full = git_root.join(&rel_path);
        let canonical = canonical_key(&full);
        let (added_lines, removed_lines) = stats.get(&rel_path).copied().unwrap_or_else(|| {
            if status == GitFileStatus::Untracked {
                let lc = fs::read_to_string(&canonical)
                    .map(|s| s.lines().count())
                    .unwrap_or(0);
                (lc, 0)
            } else {
                (0, 0)
            }
        });

        for ancestor in canonical.ancestors().skip(1) {
            if ancestor == canonical_git_root.as_path() {
                break;
            }
            dir_map
                .entry(ancestor.to_path_buf())
                .and_modify(|existing| {
                    if status_priority(status) > status_priority(*existing) {
                        *existing = status;
                    }
                })
                .or_insert(status);
        }

        map.insert(canonical.clone(), status);
        changed.push(GitChangedFile {
            path: canonical,
            rel_path,
            status,
            staged,
            unstaged,
            added_lines,
            removed_lines,
        });
    }

    changed.sort_by(|a, b| {
        b.staged
            .cmp(&a.staged)
            .then_with(|| a.rel_path.cmp(&b.rel_path))
    });
    (map, dir_map, changed)
}

/// Computes per-line git diff markers (0-indexed line numbers) for gutter indicators.
pub fn compute_line_diffs(file_path: &Path) -> HashMap<usize, GitLineDiff> {
    let mut diffs = HashMap::new();
    let Some(parent) = file_path.parent() else {
        return diffs;
    };
    let Ok(output) = Command::new("git")
        .args(["diff", "--unified=0", "--no-color", "--"])
        .arg(file_path)
        .current_dir(parent)
        .output()
    else {
        return diffs;
    };
    if !output.status.success() {
        return diffs;
    }

    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if !line.starts_with("@@ ") {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let (_, old_count) = parse_hunk_range(parts[1].trim_start_matches('-'));
        let (new_start, new_count) = parse_hunk_range(parts[2].trim_start_matches('+'));

        if new_count == 0 {
            let marker_line = new_start.saturating_sub(1);
            diffs.insert(marker_line, GitLineDiff::Deleted);
        } else if old_count == 0 {
            for offset in 0..new_count {
                let idx = new_start.saturating_sub(1) + offset;
                diffs.insert(idx, GitLineDiff::Added);
            }
        } else {
            let modified = old_count.min(new_count);
            for offset in 0..modified {
                let idx = new_start.saturating_sub(1) + offset;
                diffs.insert(idx, GitLineDiff::Modified);
            }
            for offset in modified..new_count {
                let idx = new_start.saturating_sub(1) + offset;
                diffs.insert(idx, GitLineDiff::Added);
            }
        }
    }
    diffs
}

/// Computes ordered changed hunks in `file_path` for `Alt+]` / `Alt+[` hunk jumping.
pub fn compute_hunks(file_path: &Path) -> Vec<GitHunk> {
    let mut hunks = Vec::new();
    let Some(parent) = file_path.parent() else {
        return hunks;
    };
    let Ok(output) = Command::new("git")
        .args(["diff", "--unified=0", "--no-color", "--"])
        .arg(file_path)
        .current_dir(parent)
        .output()
    else {
        return hunks;
    };
    if !output.status.success() {
        return hunks;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if !line.starts_with("@@ ") {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let (_, old_count) = parse_hunk_range(parts[1].trim_start_matches('-'));
        let (new_start, new_count) = parse_hunk_range(parts[2].trim_start_matches('+'));
        hunks.push(GitHunk {
            new_start: new_start.saturating_sub(1),
            added: new_count,
            removed: old_count,
        });
    }
    hunks
}

fn load_unified_diff(root: &Path, file_path: &Path, staged: bool) -> Vec<DiffLine> {
    let mut cmd = Command::new("git");
    cmd.args(["diff", "--no-color", "--unified=3"]);
    if staged {
        cmd.arg("--cached");
    }
    cmd.arg("--").arg(file_path);
    let Ok(output) = cmd.current_dir(root).output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_unified_diff(&String::from_utf8_lossy(&output.stdout))
}

fn build_untracked_diff(file_path: &Path, label: &str) -> Vec<DiffLine> {
    let Ok(content) = fs::read_to_string(file_path) else {
        return Vec::new();
    };
    let total = content.lines().count();
    let mut out = vec![
        DiffLine {
            kind: DiffLineKind::Meta,
            old_line: None,
            new_line: None,
            text: format!("New untracked file: {label} ({total} lines)"),
        },
        DiffLine {
            kind: DiffLineKind::HunkHeader,
            old_line: None,
            new_line: None,
            text: format!("@@ -0,0 +1,{total} @@"),
        },
    ];
    for (idx, line) in content.lines().take(2000).enumerate() {
        out.push(DiffLine {
            kind: DiffLineKind::Added,
            old_line: None,
            new_line: Some(idx + 1),
            text: line.to_string(),
        });
    }
    out
}

fn load_git_history(root: &Path, file_path: Option<&Path>) -> Vec<GitCommitEntry> {
    let mut cmd = Command::new("git");
    cmd.args(["log", "-n", "25", "--format=%H%x1f%h%x1f%an%x1f%ar%x1f%s"]);
    if let Some(p) = file_path {
        cmd.arg("--").arg(p);
    }
    let Ok(output) = cmd.current_dir(root).output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\x1f');
            let hash = parts.next()?.to_string();
            let short_hash = parts.next()?.to_string();
            let author = parts.next()?.to_string();
            let relative_time = parts.next()?.to_string();
            let summary = parts.next().unwrap_or("").to_string();
            Some(GitCommitEntry {
                hash,
                short_hash,
                author,
                relative_time,
                summary,
            })
        })
        .collect()
}

fn load_commit_diff(root: &Path, commit_hash: &str, file_path: Option<&Path>) -> Vec<DiffLine> {
    let mut cmd = Command::new("git");
    cmd.args(["show", "--no-color", "--unified=3", commit_hash]);
    if let Some(p) = file_path {
        cmd.arg("--").arg(p);
    }
    let Ok(output) = cmd.current_dir(root).output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_unified_diff(&String::from_utf8_lossy(&output.stdout))
}

/// Parses standard `git diff` / `git show` unified output into typed, numbered lines.
pub fn parse_unified_diff(raw: &str) -> Vec<DiffLine> {
    let mut out = Vec::new();
    let mut old_ln = 0usize;
    let mut new_ln = 0usize;
    let mut in_hunk = false;

    for line in raw.lines() {
        if line.starts_with("@@ ") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 3 {
                let (o, _) = parse_hunk_range(parts[1].trim_start_matches('-'));
                let (n, _) = parse_hunk_range(parts[2].trim_start_matches('+'));
                old_ln = o;
                new_ln = n;
            }
            in_hunk = true;
            out.push(DiffLine {
                kind: DiffLineKind::HunkHeader,
                old_line: None,
                new_line: None,
                text: line.to_string(),
            });
            continue;
        }

        if line.starts_with("diff --git ")
            || line.starts_with("index ")
            || line.starts_with("--- ")
            || line.starts_with("+++ ")
            || !in_hunk
        {
            if line.starts_with("diff --git ") {
                in_hunk = false;
            }
            out.push(DiffLine {
                kind: DiffLineKind::Meta,
                old_line: None,
                new_line: None,
                text: line.to_string(),
            });
            continue;
        }

        if let Some(rest) = line.strip_prefix('+') {
            out.push(DiffLine {
                kind: DiffLineKind::Added,
                old_line: None,
                new_line: Some(new_ln),
                text: rest.to_string(),
            });
            new_ln += 1;
        } else if let Some(rest) = line.strip_prefix('-') {
            out.push(DiffLine {
                kind: DiffLineKind::Removed,
                old_line: Some(old_ln),
                new_line: None,
                text: rest.to_string(),
            });
            old_ln += 1;
        } else if let Some(rest) = line.strip_prefix(' ') {
            out.push(DiffLine {
                kind: DiffLineKind::Context,
                old_line: Some(old_ln),
                new_line: Some(new_ln),
                text: rest.to_string(),
            });
            old_ln += 1;
            new_ln += 1;
        } else {
            out.push(DiffLine {
                kind: DiffLineKind::Meta,
                old_line: None,
                new_line: None,
                text: line.to_string(),
            });
        }
    }

    out
}

fn run_git_blame(file_path: &Path) -> HashMap<usize, GitBlameInfo> {
    let Some(parent) = file_path.parent() else {
        return HashMap::new();
    };
    let Ok(output) = Command::new("git")
        .args(["blame", "--porcelain", "--"])
        .arg(file_path)
        .current_dir(parent)
        .output()
    else {
        return HashMap::new();
    };
    if !output.status.success() {
        return HashMap::new();
    }
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    parse_porcelain_blame(&String::from_utf8_lossy(&output.stdout), now_secs)
}

/// Parses `git blame --porcelain` into a 0-indexed line -> `GitBlameInfo` map.
pub fn parse_porcelain_blame(raw: &str, now_secs: i64) -> HashMap<usize, GitBlameInfo> {
    #[derive(Clone, Default)]
    struct CommitMeta {
        author: String,
        author_time: i64,
        summary: String,
    }

    let mut commits: HashMap<String, CommitMeta> = HashMap::new();
    let mut lines_map: HashMap<usize, GitBlameInfo> = HashMap::new();

    let mut current_hash: Option<String> = None;
    let mut current_final_line: usize = 0;

    for line in raw.lines() {
        if line.starts_with('\t') {
            if let Some(hash) = current_hash.take() {
                let uncommitted = hash.chars().all(|c| c == '0');
                let meta = commits.get(&hash).cloned().unwrap_or_default();
                let short_hash: String = hash.chars().take(7).collect();
                let info = GitBlameInfo {
                    short_hash,
                    author: if uncommitted || meta.author.is_empty() {
                        "You".to_string()
                    } else {
                        meta.author
                    },
                    relative_time: if uncommitted {
                        "Uncommitted".to_string()
                    } else {
                        format_relative_time(now_secs, meta.author_time)
                    },
                    summary: if uncommitted {
                        "Not committed yet".to_string()
                    } else {
                        meta.summary
                    },
                    uncommitted,
                };
                if current_final_line > 0 {
                    lines_map.insert(current_final_line - 1, info);
                }
            }
            continue;
        }

        if current_hash.is_none() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 3
                && parts[0].len() >= 40
                && parts[0].chars().all(|c| c.is_ascii_hexdigit())
            {
                current_hash = Some(parts[0].to_string());
                current_final_line = parts[2].parse().unwrap_or(0);
                commits.entry(parts[0].to_string()).or_default();
            }
            continue;
        }

        if let Some(hash) = &current_hash
            && let Some(meta) = commits.get_mut(hash)
        {
            if let Some(author) = line.strip_prefix("author ") {
                meta.author = author.trim().to_string();
            } else if let Some(ts) = line.strip_prefix("author-time ") {
                meta.author_time = ts.trim().parse().unwrap_or(0);
            } else if let Some(summary) = line.strip_prefix("summary ") {
                meta.summary = summary.trim().to_string();
            }
        }
    }

    lines_map
}

fn format_relative_time(now_secs: i64, then_secs: i64) -> String {
    if then_secs <= 0 || now_secs <= then_secs {
        return "just now".to_string();
    }
    let diff = now_secs - then_secs;
    if diff < 60 {
        "just now".to_string()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else if diff < 2_592_000 {
        format!("{}d ago", diff / 86_400)
    } else if diff < 31_536_000 {
        format!("{}mo ago", diff / 2_592_000)
    } else {
        format!("{}y ago", diff / 31_536_000)
    }
}

fn parse_hunk_range(spec: &str) -> (usize, usize) {
    if let Some((start, count)) = spec.split_once(',') {
        (start.parse().unwrap_or(1), count.parse().unwrap_or(1))
    } else {
        (spec.parse().unwrap_or(1), 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unified_diff_with_line_numbers_and_kinds() {
        let sample = "\
diff --git a/src/Counter.sol b/src/Counter.sol
index 1111111..2222222 100644
--- a/src/Counter.sol
+++ b/src/Counter.sol
@@ -4,3 +4,4 @@ contract Counter {
     uint256 public number;
-    function increment() public { number++; }
+    function increment() external {
+        unchecked { number++; }
+    }
";
        let lines = parse_unified_diff(sample);
        assert!(lines.iter().any(|l| l.kind == DiffLineKind::HunkHeader));
        let removed = lines
            .iter()
            .find(|l| l.kind == DiffLineKind::Removed)
            .expect("removed line");
        assert_eq!(removed.old_line, Some(5));
        assert_eq!(removed.new_line, None);

        let added: Vec<&DiffLine> = lines
            .iter()
            .filter(|l| l.kind == DiffLineKind::Added)
            .collect();
        assert_eq!(added.len(), 3);
        assert_eq!(added[0].new_line, Some(5));
        assert_eq!(added[2].new_line, Some(7));
    }

    #[test]
    fn parses_git_blame_porcelain_committed_and_uncommitted() {
        let raw = "\
1234567890abcdef1234567890abcdef12345678 1 1 1
author Victor Aranguren
author-time 1700000000
summary feat: add Solidity grammar
\tpragma solidity ^0.8.28;
0000000000000000000000000000000000000000 2 2 1
author Not Committed Yet
author-time 1700007200
summary Version of file
\tuint256 public number;
";
        let map = parse_porcelain_blame(raw, 1_700_007_200);
        let first = map.get(&0).expect("line 0 blame");
        assert!(!first.uncommitted);
        assert_eq!(first.author, "Victor Aranguren");
        assert_eq!(first.relative_time, "2h ago");
        assert_eq!(first.summary, "feat: add Solidity grammar");

        let second = map.get(&1).expect("line 1 blame");
        assert!(second.uncommitted);
        assert!(
            second
                .inline_lens(IconMode::Unicode)
                .contains("Uncommitted")
        );
    }

    #[test]
    fn untracked_nested_directory_marks_parent_dirs_and_files_as_untracked() {
        let dir =
            std::env::temp_dir().join(format!("nimodo_git_nested_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("design/assets")).expect("mkdir design/assets");
        fs::create_dir_all(dir.join("design/previews/mobile")).expect("mkdir previews/mobile");

        let run = |args: &[&str]| {
            let status = Command::new("git")
                .args(args)
                .current_dir(&dir)
                .status()
                .expect("run git");
            assert!(status.success(), "git {args:?} failed");
        };

        run(&["init"]);
        run(&["config", "user.email", "test@nimodo.local"]);
        run(&["config", "user.name", "Nimodo Test"]);
        fs::write(dir.join("README.md"), "# demo\n").expect("write readme");
        run(&["add", "README.md"]);
        run(&["commit", "-m", "init"]);

        let photo = dir.join("design/assets/photo.jpg");
        let card = dir.join("design/previews/mobile/card.png");
        fs::write(&photo, "fake-jpg").expect("write photo");
        fs::write(&card, "fake-png").expect("write card");

        let git = GitState::refresh(&dir);
        assert_eq!(git.status_for(&dir.join("README.md")), None);
        for p in [
            dir.join("design"),
            dir.join("design/assets"),
            photo,
            dir.join("design/previews"),
            dir.join("design/previews/mobile"),
            card,
        ] {
            assert_eq!(
                git.status_for(&p),
                Some(GitFileStatus::Untracked),
                "expected Untracked for {}",
                p.display()
            );
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
