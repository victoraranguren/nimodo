use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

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

#[derive(Debug, Default, Clone)]
pub struct GitState {
    pub branch: Option<String>,
    pub file_statuses: HashMap<PathBuf, GitFileStatus>,
}

impl GitState {
    pub fn refresh(workspace_root: &Path) -> Self {
        let branch = read_branch(workspace_root);
        let file_statuses = read_file_statuses(workspace_root);
        Self {
            branch,
            file_statuses,
        }
    }

    pub fn changed_count(&self) -> usize {
        self.file_statuses.len()
    }

    pub fn status_for(&self, path: &Path) -> Option<GitFileStatus> {
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.file_statuses.get(&canonical).copied()
    }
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

fn read_file_statuses(root: &Path) -> HashMap<PathBuf, GitFileStatus> {
    let mut map = HashMap::new();
    let Ok(output) = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(root)
        .output()
    else {
        return map;
    };
    if !output.status.success() {
        return map;
    }

    let git_root = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
        .unwrap_or_else(|| root.to_path_buf());

    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if line.len() < 4 {
            continue;
        }
        let code = &line[..2];
        let raw_path = line[3..].trim();
        let rel_path = raw_path
            .rsplit_once(" -> ")
            .map_or(raw_path, |(_, dst)| dst)
            .trim_matches('"');

        let status = match code {
            "??" => GitFileStatus::Untracked,
            s if s.contains('A') => GitFileStatus::Added,
            s if s.contains('D') => GitFileStatus::Deleted,
            s if s.contains('R') => GitFileStatus::Renamed,
            _ => GitFileStatus::Modified,
        };

        let full = git_root.join(rel_path);
        let canonical = full.canonicalize().unwrap_or(full);
        map.insert(canonical, status);
    }
    map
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
        // Parse hunk header: `@@ -old_start[,old_count] +new_start[,new_count] @@`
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

fn parse_hunk_range(spec: &str) -> (usize, usize) {
    if let Some((start, count)) = spec.split_once(',') {
        (start.parse().unwrap_or(1), count.parse().unwrap_or(1))
    } else {
        (spec.parse().unwrap_or(1), 1)
    }
}
