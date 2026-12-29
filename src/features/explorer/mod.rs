pub mod view;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use ratatui::layout::Rect;

use crate::core::error::NimodoError;

#[derive(Debug, Clone)]
pub struct TreeEntry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExplorerPromptKind {
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
    ConfirmDelete(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplorerClipboardOp {
    Copy,
    Cut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplorerClipboard {
    pub path: PathBuf,
    pub op: ExplorerClipboardOp,
}

#[derive(Debug, Clone)]
pub struct ExplorerPrompt {
    pub kind: ExplorerPromptKind,
    pub input: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityIcon {
    Explorer,
    Tasks,
    Search,
    Git,
    Extensions,
    Problems,
    Blockchain,
    CommandPalette,
    Terminal,
    Theme,
    Help,
    Quit,
}

#[derive(Debug, Default, Clone)]
pub struct ExplorerGeometry {
    pub activity_bar_area: Rect,
    pub activity_hits: Vec<(Rect, ActivityIcon)>,
    pub sidebar_area: Rect,
    pub resize_border_rect: Rect,
    pub open_folder_btn_rect: Rect,
    pub open_file_btn_rect: Rect,
    pub new_file_btn_rect: Rect,
    pub new_folder_btn_rect: Rect,
    pub list_area: Rect,
}

pub struct ExplorerState {
    pub root: PathBuf,
    pub visible: bool,
    pub width: u16,
    pub expanded_dirs: HashSet<PathBuf>,
    pub entries: Vec<TreeEntry>,
    pub selected: usize,
    pub scroll: usize,
    pub show_hidden: bool,
    pub prompt: Option<ExplorerPrompt>,
    pub clipboard: Option<ExplorerClipboard>,
    pub geometry: ExplorerGeometry,
}

impl ExplorerState {
    pub fn new(root: PathBuf) -> Self {
        let mut expanded_dirs = HashSet::new();
        expanded_dirs.insert(root.clone());
        let mut state = Self {
            root,
            visible: true,
            width: 30,
            expanded_dirs,
            entries: Vec::new(),
            selected: 0,
            scroll: 0,
            show_hidden: false,
            prompt: None,
            clipboard: None,
            geometry: ExplorerGeometry::default(),
        };
        state.refresh();
        state
    }

    pub fn set_width(&mut self, width: u16) {
        self.width = width.clamp(16, 64);
    }

    pub fn widen(&mut self) -> u16 {
        self.set_width(self.width.saturating_add(3));
        self.width
    }

    pub fn narrow(&mut self) -> u16 {
        self.set_width(self.width.saturating_sub(3));
        self.width
    }

    pub fn refresh(&mut self) {
        let prev_path = self.selected_entry().map(|e| e.path.clone());
        self.entries.clear();
        let root = self.root.clone();
        self.walk_dir(&root, 0);

        if let Some(prev) = prev_path
            && let Some(idx) = self.entries.iter().position(|e| e.path == prev)
        {
            self.selected = idx;
        }
        if self.selected >= self.entries.len() {
            self.selected = self.entries.len().saturating_sub(1);
        }
    }

    fn walk_dir(&mut self, dir: &Path, depth: usize) {
        let Ok(read_dir) = fs::read_dir(dir) else {
            return;
        };
        let mut children: Vec<(PathBuf, String, bool)> = read_dir
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                if !self.show_hidden && is_ignored_dir_or_hidden(&name, is_dir) {
                    return None;
                }
                Some((path, name, is_dir))
            })
            .collect();

        // VS Code sort order: directories first, then case-insensitive alphabetical.
        children.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
        });

        for (path, name, is_dir) in children {
            let expanded = is_dir && self.expanded_dirs.contains(&path);
            self.entries.push(TreeEntry {
                path: path.clone(),
                name,
                depth,
                is_dir,
                expanded,
            });
            if expanded {
                self.walk_dir(&path, depth + 1);
            }
        }
    }

    pub fn selected_entry(&self) -> Option<&TreeEntry> {
        self.entries.get(self.selected)
    }

    pub fn target_dir_for_creation(&self) -> PathBuf {
        match self.selected_entry() {
            Some(entry) if entry.is_dir => entry.path.clone(),
            Some(entry) => entry
                .path
                .parent()
                .map_or_else(|| self.root.clone(), Path::to_path_buf),
            None => self.root.clone(),
        }
    }

    pub fn move_up(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if self.selected + 1 < self.entries.len() {
            self.selected += 1;
        }
    }

    /// Toggles a directory or returns the file path to open.
    pub fn activate_selected(&mut self) -> Option<PathBuf> {
        let entry = self.selected_entry()?.clone();
        if entry.is_dir {
            if self.expanded_dirs.contains(&entry.path) {
                self.expanded_dirs.remove(&entry.path);
            } else {
                self.expanded_dirs.insert(entry.path);
            }
            self.refresh();
            None
        } else {
            Some(entry.path)
        }
    }

    pub fn collapse_or_parent(&mut self) {
        let Some(entry) = self.selected_entry().cloned() else {
            return;
        };
        if entry.is_dir && entry.expanded {
            self.expanded_dirs.remove(&entry.path);
            self.refresh();
        } else if let Some(parent) = entry.path.parent()
            && let Some(idx) = self.entries.iter().position(|e| e.path == parent)
        {
            self.selected = idx;
        }
    }

    pub fn expand_selected(&mut self) {
        let Some(entry) = self.selected_entry().cloned() else {
            return;
        };
        if entry.is_dir && !entry.expanded {
            self.expanded_dirs.insert(entry.path);
            self.refresh();
        }
    }

    pub fn start_new_file(&mut self) {
        let dir = self.target_dir_for_creation();
        self.expanded_dirs.insert(dir.clone());
        self.prompt = Some(ExplorerPrompt {
            kind: ExplorerPromptKind::NewFile(dir),
            input: String::new(),
        });
    }

    pub fn start_new_folder(&mut self) {
        let dir = self.target_dir_for_creation();
        self.expanded_dirs.insert(dir.clone());
        self.prompt = Some(ExplorerPrompt {
            kind: ExplorerPromptKind::NewFolder(dir),
            input: String::new(),
        });
    }

    pub fn start_rename(&mut self) {
        let Some(entry) = self.selected_entry().cloned() else {
            return;
        };
        self.prompt = Some(ExplorerPrompt {
            kind: ExplorerPromptKind::Rename(entry.path),
            input: entry.name,
        });
    }

    pub fn start_delete(&mut self) {
        let Some(entry) = self.selected_entry().cloned() else {
            return;
        };
        self.prompt = Some(ExplorerPrompt {
            kind: ExplorerPromptKind::ConfirmDelete(entry.path),
            input: String::new(),
        });
    }

    pub fn has_clipboard(&self) -> bool {
        self.clipboard
            .as_ref()
            .is_some_and(|item| item.path.exists())
    }

    pub fn copy_selected(&mut self) -> Option<String> {
        let entry = self.selected_entry()?.clone();
        self.clipboard = Some(ExplorerClipboard {
            path: entry.path,
            op: ExplorerClipboardOp::Copy,
        });
        Some(entry.name)
    }

    pub fn cut_selected(&mut self) -> Option<String> {
        let entry = self.selected_entry()?.clone();
        self.clipboard = Some(ExplorerClipboard {
            path: entry.path,
            op: ExplorerClipboardOp::Cut,
        });
        Some(entry.name)
    }

    /// Pastes the clipboard file/folder into the selected folder (or workspace root if `into_root`).
    /// Returns `(toast_message, optional (old_path, new_path) if a Cut moved an item)`.
    pub fn paste_clipboard(
        &mut self,
        into_root: bool,
    ) -> Result<(String, Option<(PathBuf, PathBuf)>), NimodoError> {
        let Some(item) = self.clipboard.clone() else {
            return Ok((String::new(), None));
        };
        if !item.path.exists() {
            self.clipboard = None;
            return Ok(("Clipboard source no longer exists".to_string(), None));
        }

        let target_dir = if into_root {
            self.root.clone()
        } else {
            self.target_dir_for_creation()
        };

        // Prevent pasting a directory into itself or one of its own descendants.
        if item.path.is_dir() {
            let src_canon = item
                .path
                .canonicalize()
                .unwrap_or_else(|_| item.path.clone());
            let dst_canon = target_dir
                .canonicalize()
                .unwrap_or_else(|_| target_dir.clone());
            if dst_canon == src_canon || dst_canon.starts_with(&src_canon) {
                return Ok(("Cannot paste a folder inside itself".to_string(), None));
            }
        }

        let dest = unique_destination_path(&target_dir, &item.path);
        let dest_name = dest
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("item")
            .to_string();

        let moved_pair = match item.op {
            ExplorerClipboardOp::Copy => {
                copy_path_recursive(&item.path, &dest)?;
                None
            }
            ExplorerClipboardOp::Cut => {
                if item.path == dest {
                    self.clipboard = None;
                    return Ok((format!("Kept {dest_name} in place"), None));
                }
                if fs::rename(&item.path, &dest).is_err() {
                    copy_path_recursive(&item.path, &dest)?;
                    if item.path.is_dir() {
                        fs::remove_dir_all(&item.path).map_err(|source| NimodoError::FileIo {
                            path: item.path.clone(),
                            source,
                        })?;
                    } else {
                        fs::remove_file(&item.path).map_err(|source| NimodoError::FileIo {
                            path: item.path.clone(),
                            source,
                        })?;
                    }
                }
                self.clipboard = None;
                Some((item.path, dest.clone()))
            }
        };

        self.expanded_dirs.insert(target_dir);
        self.refresh();
        if let Some(idx) = self.entries.iter().position(|e| e.path == dest) {
            self.selected = idx;
        }

        let verb = if moved_pair.is_some() {
            "Moved"
        } else {
            "Pasted"
        };
        Ok((format!("{verb} {dest_name}"), moved_pair))
    }

    /// Duplicates the selected file or folder right next to it (`name copy.ext`).
    pub fn duplicate_selected(&mut self) -> Result<Option<String>, NimodoError> {
        let Some(entry) = self.selected_entry().cloned() else {
            return Ok(None);
        };
        let parent = entry
            .path
            .parent()
            .map_or_else(|| self.root.clone(), Path::to_path_buf);
        let dest = unique_destination_path(&parent, &entry.path);
        copy_path_recursive(&entry.path, &dest)?;
        let dest_name = dest
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("copy")
            .to_string();

        self.refresh();
        if let Some(idx) = self.entries.iter().position(|e| e.path == dest) {
            self.selected = idx;
        }
        Ok(Some(format!("Duplicated as {dest_name}")))
    }

    /// Executes the active explorer prompt and returns an optional newly created file to open.
    pub fn confirm_prompt(&mut self) -> Result<(String, Option<PathBuf>), NimodoError> {
        let Some(prompt) = self.prompt.take() else {
            return Ok((String::new(), None));
        };
        let name = prompt.input.trim().to_string();

        match prompt.kind {
            ExplorerPromptKind::NewFile(dir) => {
                if name.is_empty() {
                    return Ok(("Cancelled".to_string(), None));
                }
                let target = dir.join(&name);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|source| NimodoError::FileIo {
                        path: target.clone(),
                        source,
                    })?;
                }
                if !target.exists() {
                    fs::write(&target, "").map_err(|source| NimodoError::FileIo {
                        path: target.clone(),
                        source,
                    })?;
                }
                self.refresh();
                Ok((format!("Created {name}"), Some(target)))
            }
            ExplorerPromptKind::NewFolder(dir) => {
                if name.is_empty() {
                    return Ok(("Cancelled".to_string(), None));
                }
                let target = dir.join(&name);
                fs::create_dir_all(&target).map_err(|source| NimodoError::FileIo {
                    path: target.clone(),
                    source,
                })?;
                self.expanded_dirs.insert(target);
                self.refresh();
                Ok((format!("Created folder {name}"), None))
            }
            ExplorerPromptKind::Rename(old_path) => {
                if name.is_empty() {
                    return Ok(("Cancelled".to_string(), None));
                }
                let new_path = old_path.parent().unwrap_or(&self.root).join(&name);
                fs::rename(&old_path, &new_path).map_err(|source| NimodoError::FileIo {
                    path: new_path.clone(),
                    source,
                })?;
                self.refresh();
                Ok((format!("Renamed to {name}"), None))
            }
            ExplorerPromptKind::ConfirmDelete(path) => {
                if path.is_dir() {
                    fs::remove_dir_all(&path).map_err(|source| NimodoError::FileIo {
                        path: path.clone(),
                        source,
                    })?;
                } else {
                    fs::remove_file(&path).map_err(|source| NimodoError::FileIo {
                        path: path.clone(),
                        source,
                    })?;
                }
                let deleted_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("item")
                    .to_string();
                self.refresh();
                Ok((format!("Deleted {deleted_name}"), None))
            }
        }
    }

    pub fn ensure_selected_visible(&mut self, height: usize) {
        if height == 0 {
            return;
        }
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + height {
            self.scroll = self.selected + 1 - height;
        }
    }
}

fn is_ignored_dir_or_hidden(name: &str, is_dir: bool) -> bool {
    if name == ".git" || name == "node_modules" || name == "target" || name == ".next" {
        return is_dir;
    }
    false
}

/// Computes a collision-free destination path inside `target_dir` (`foo.rs` -> `foo copy.rs` -> `foo copy 2.rs`).
fn unique_destination_path(target_dir: &Path, source: &Path) -> PathBuf {
    let file_name = source
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("untitled");
    let direct = target_dir.join(file_name);
    if !direct.exists() {
        return direct;
    }

    let (stem, ext) = if source.is_dir() {
        (file_name, "")
    } else if let Some((s, e)) = file_name.rsplit_once('.')
        && !s.is_empty()
    {
        (s, e)
    } else {
        (file_name, "")
    };

    for idx in 1..10_000usize {
        let suffix = if idx == 1 {
            " copy".to_string()
        } else {
            format!(" copy {idx}")
        };
        let candidate_name = if ext.is_empty() {
            format!("{stem}{suffix}")
        } else {
            format!("{stem}{suffix}.{ext}")
        };
        let candidate = target_dir.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
    }
    direct
}

fn copy_path_recursive(src: &Path, dst: &Path) -> Result<(), NimodoError> {
    if src.is_dir() {
        fs::create_dir_all(dst).map_err(|source| NimodoError::FileIo {
            path: dst.to_path_buf(),
            source,
        })?;
        let entries = fs::read_dir(src).map_err(|source| NimodoError::FileIo {
            path: src.to_path_buf(),
            source,
        })?;
        for entry in entries.flatten() {
            let child_src = entry.path();
            let child_dst = dst.join(entry.file_name());
            copy_path_recursive(&child_src, &child_dst)?;
        }
    } else {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|source| NimodoError::FileIo {
                path: dst.to_path_buf(),
                source,
            })?;
        }
        fs::copy(src, dst).map_err(|source| NimodoError::FileIo {
            path: dst.to_path_buf(),
            source,
        })?;
    }
    Ok(())
}
