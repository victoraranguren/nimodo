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

#[derive(Debug, Clone)]
pub struct ExplorerPrompt {
    pub kind: ExplorerPromptKind,
    pub input: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityIcon {
    Explorer,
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
