use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use egui::Vec2;

pub type NodeId = usize;

/// Maximum file size (in bytes) opened automatically without warning (2 MiB).
pub const MAX_EDITABLE_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// Default world-space size of a file's scrollable editor rectangle.
pub const DEFAULT_EDITOR_SIZE: Vec2 = Vec2::new(390.0, 275.0);
pub const MIN_EDITOR_SIZE: Vec2 = Vec2::new(250.0, 150.0);
pub const MAX_EDITOR_SIZE: Vec2 = Vec2::new(1100.0, 900.0);

/// Directories skipped by default when `show_hidden` is false.
const IGNORED_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "target",
    "node_modules",
    "__pycache__",
    ".venv",
    ".idea",
    ".vscode",
    "dist",
    "build",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Directory,
    File,
}

#[derive(Debug, Clone)]
pub struct FileEditorState {
    pub content: String,
    pub saved_content: String,
    pub dirty: bool,
    pub revision: u64,
    pub is_binary: bool,
    pub deleted_on_disk: bool,
    pub load_error: Option<String>,
    pub save_feedback: Option<(String, Instant)>,
    pub find_open: bool,
    pub find_query: String,
    pub undo_stack: Vec<String>,
    pub redo_stack: Vec<String>,
    pub last_snapshot: String,
    pub last_edit_at: Option<Instant>,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub bracket_hint: Option<String>,
}

const MAX_UNDO_HISTORY: usize = 120;

impl FileEditorState {
    pub fn from_text(text: String) -> Self {
        Self {
            saved_content: text.clone(),
            last_snapshot: text.clone(),
            content: text,
            dirty: false,
            revision: 1,
            is_binary: false,
            deleted_on_disk: false,
            load_error: None,
            save_feedback: None,
            find_open: false,
            find_query: String::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit_at: None,
            cursor_line: 1,
            cursor_col: 1,
            bracket_hint: None,
        }
    }

    pub fn binary_placeholder(size_bytes: u64) -> Self {
        Self {
            content: String::new(),
            saved_content: String::new(),
            last_snapshot: String::new(),
            dirty: false,
            revision: 1,
            is_binary: true,
            deleted_on_disk: false,
            load_error: Some(format!(
                "Binary or non-UTF-8 file ({size_bytes} bytes). Editing is disabled to prevent corruption."
            )),
            save_feedback: None,
            find_open: false,
            find_query: String::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit_at: None,
            cursor_line: 1,
            cursor_col: 1,
            bracket_hint: None,
        }
    }

    pub fn error_placeholder(message: String) -> Self {
        Self {
            content: String::new(),
            saved_content: String::new(),
            last_snapshot: String::new(),
            dirty: false,
            revision: 1,
            is_binary: false,
            deleted_on_disk: false,
            load_error: Some(message),
            save_feedback: None,
            find_open: false,
            find_query: String::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit_at: None,
            cursor_line: 1,
            cursor_col: 1,
            bracket_hint: None,
        }
    }

    /// Record an edit into the per-file multi-step undo stack (coalescing rapid keystrokes).
    pub fn mark_edited(&mut self) {
        self.record_edit_with_force(false);
    }

    /// Record an explicit structural edit (indent, auto-indent, paste) as its own undo step.
    pub fn record_edit_with_force(&mut self, force_checkpoint: bool) {
        let now = Instant::now();
        let len_diff = self.content.len().abs_diff(self.last_snapshot.len());
        let elapsed_ok = self
            .last_edit_at
            .is_none_or(|ts| now.duration_since(ts).as_millis() > 550);
        let newline_changed = self.content.bytes().filter(|&b| b == b'\n').count()
            != self.last_snapshot.bytes().filter(|&b| b == b'\n').count();

        if self.content != self.last_snapshot {
            let should_checkpoint = force_checkpoint
                || elapsed_ok
                || newline_changed
                || len_diff > 12
                || self.undo_stack.is_empty();
            if should_checkpoint && self.undo_stack.last() != Some(&self.last_snapshot) {
                self.undo_stack.push(self.last_snapshot.clone());
                if self.undo_stack.len() > MAX_UNDO_HISTORY {
                    self.undo_stack.remove(0);
                }
            }
            self.last_snapshot = self.content.clone();
            self.redo_stack.clear();
            self.last_edit_at = Some(now);
        }

        self.revision = self.revision.wrapping_add(1);
        self.dirty = self.content != self.saved_content;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.content.clone());
        self.content = prev.clone();
        self.last_snapshot = prev;
        self.last_edit_at = None;
        self.revision = self.revision.wrapping_add(1);
        self.dirty = self.content != self.saved_content;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.content.clone());
        self.content = next.clone();
        self.last_snapshot = next;
        self.last_edit_at = None;
        self.revision = self.revision.wrapping_add(1);
        self.dirty = self.content != self.saved_content;
        true
    }

    pub fn mark_saved(&mut self) {
        self.saved_content = self.content.clone();
        self.last_snapshot = self.content.clone();
        self.dirty = false;
        self.deleted_on_disk = false;
        self.save_feedback = Some(("Saved".to_owned(), Instant::now()));
    }

    pub fn line_count(&self) -> usize {
        self.content.bytes().filter(|&b| b == b'\n').count() + 1
    }
}

#[derive(Debug, Clone)]
pub struct TreeNode {
    pub id: NodeId,
    pub path: PathBuf,
    pub name: String,
    pub kind: NodeKind,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub children_loaded: bool,
    /// For Directory: whether child nodes are visible in the tree.
    /// For File: whether the scrollable editor rectangle is open.
    pub expanded: bool,
    /// Live rendered world-space center of the node pill.
    pub pos: Vec2,
    /// Layout target world-space center that `pos` springs smoothly toward.
    pub target_pos: Vec2,
    /// Current spring velocity in world units per second.
    pub velocity: Vec2,
    /// True once manually dragged by the user; cleared by Auto-Layout.
    pub pinned: bool,
    /// Cached child item count for collapsed directories (purely visual badge).
    pub cached_child_count: Option<usize>,
    /// World-space dimensions of the file's scrollable editor card.
    pub editor_size: Vec2,
    /// Lazily loaded editor buffer for File nodes.
    pub editor: Option<FileEditorState>,
}

impl TreeNode {
    pub fn is_dir(&self) -> bool {
        self.kind == NodeKind::Directory
    }

    pub fn is_file(&self) -> bool {
        self.kind == NodeKind::File
    }

    pub fn is_dirty(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| e.dirty)
    }

    pub fn is_editor_open(&self) -> bool {
        self.is_file() && self.expanded
    }
}

/// Manages the directory tree, open file editors, and disk I/O.
pub struct FileTree {
    pub nodes: Vec<Option<TreeNode>>,
    pub path_to_id: HashMap<PathBuf, NodeId>,
    pub root_id: Option<NodeId>,
    pub root_path: Option<PathBuf>,
    pub show_hidden: bool,
}

impl Default for FileTree {
    fn default() -> Self {
        Self::empty()
    }
}

impl FileTree {
    pub fn empty() -> Self {
        Self {
            nodes: Vec::new(),
            path_to_id: HashMap::new(),
            root_id: None,
            root_path: None,
            show_hidden: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.root_id.is_none()
    }

    pub fn get(&self, id: NodeId) -> Option<&TreeNode> {
        self.nodes.get(id).and_then(|n| n.as_ref())
    }

    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut TreeNode> {
        self.nodes.get_mut(id).and_then(|n| n.as_mut())
    }

    fn alloc_node(&mut self, mut node: TreeNode) -> NodeId {
        let id = self.nodes.len();
        node.id = id;
        let path = node.path.clone();
        self.nodes.push(Some(node));
        self.path_to_id.insert(path, id);
        id
    }

    /// Open a real directory on disk as the root of the tree.
    pub fn open_directory(path: PathBuf, show_hidden: bool) -> Result<Self, String> {
        let canonical = fs::canonicalize(&path).unwrap_or(path);
        if !canonical.is_dir() {
            return Err(format!("Path is not a directory: {}", canonical.display()));
        }

        let name = canonical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| canonical.display().to_string());

        let mut tree = Self {
            nodes: Vec::new(),
            path_to_id: HashMap::new(),
            root_id: None,
            root_path: Some(canonical.clone()),
            show_hidden,
        };

        let root_id = tree.alloc_node(TreeNode {
            id: 0,
            path: canonical,
            name,
            kind: NodeKind::Directory,
            parent: None,
            children: Vec::new(),
            children_loaded: false,
            expanded: true,
            pos: Vec2::ZERO,
            target_pos: Vec2::ZERO,
            velocity: Vec2::ZERO,
            pinned: false,
            cached_child_count: None,
            editor_size: DEFAULT_EDITOR_SIZE,
            editor: None,
        });

        tree.root_id = Some(root_id);
        tree.load_directory_children(root_id)?;
        Ok(tree)
    }

    fn should_skip_entry(&self, name: &str, is_dir: bool) -> bool {
        if self.show_hidden {
            return false;
        }
        if name.starts_with('.') {
            return true;
        }
        if is_dir && IGNORED_DIRS.contains(&name) {
            return true;
        }
        false
    }

    fn count_visible_entries(&self, dir_path: &Path) -> Option<usize> {
        let read = fs::read_dir(dir_path).ok()?;
        let mut count = 0usize;
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if !self.should_skip_entry(&name, is_dir) {
                count += 1;
            }
        }
        Some(count)
    }

    /// Lazily reads immediate children of a directory node from disk.
    pub fn load_directory_children(&mut self, dir_id: NodeId) -> Result<Vec<NodeId>, String> {
        self.load_directory_children_opts(dir_id, true)
    }

    fn load_directory_children_opts(
        &mut self,
        dir_id: NodeId,
        count_subdirs: bool,
    ) -> Result<Vec<NodeId>, String> {
        let (dir_path, already_loaded, parent_pos) = match self.get(dir_id) {
            Some(n) if n.is_dir() => (n.path.clone(), n.children_loaded, n.pos),
            _ => return Ok(Vec::new()),
        };

        if already_loaded {
            return Ok(self
                .get(dir_id)
                .map(|n| n.children.clone())
                .unwrap_or_default());
        }

        let read_dir = fs::read_dir(&dir_path)
            .map_err(|e| format!("Failed to read {}: {e}", dir_path.display()))?;

        let mut entries: Vec<(String, PathBuf, NodeKind)> = Vec::new();
        for entry in read_dir.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let file_type = match entry.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            // Follow symlinks gracefully via metadata check for directories
            let is_dir = if file_type.is_symlink() {
                fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false)
            } else {
                file_type.is_dir()
            };
            if self.should_skip_entry(&name, is_dir) {
                continue;
            }
            let kind = if is_dir {
                NodeKind::Directory
            } else {
                NodeKind::File
            };
            entries.push((name, path, kind));
        }

        // Sort: directories first, then case-insensitive alphabetical
        entries.sort_by(|a, b| {
            let kind_ord = (a.2 != NodeKind::Directory).cmp(&(b.2 != NodeKind::Directory));
            kind_ord.then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()))
        });

        let mut new_children = Vec::with_capacity(entries.len());
        for (name, path, kind) in entries {
            let child_id = if let Some(&existing_id) = self.path_to_id.get(&path) {
                existing_id
            } else {
                let cached_child_count = if count_subdirs && kind == NodeKind::Directory {
                    self.count_visible_entries(&path)
                } else {
                    None
                };
                self.alloc_node(TreeNode {
                    id: 0,
                    path,
                    name,
                    kind,
                    parent: Some(dir_id),
                    children: Vec::new(),
                    children_loaded: false,
                    expanded: false,
                    pos: parent_pos,
                    target_pos: parent_pos,
                    velocity: Vec2::ZERO,
                    pinned: false,
                    cached_child_count,
                    editor_size: DEFAULT_EDITOR_SIZE,
                    editor: None,
                })
            };
            new_children.push(child_id);
        }

        if let Some(dir_node) = self.get_mut(dir_id) {
            dir_node.children = new_children.clone();
            dir_node.children_loaded = true;
            dir_node.cached_child_count = Some(new_children.len());
        }

        Ok(new_children)
    }

    /// Toggle a directory open/closed. Returns `Ok(true)` if it is now expanded.
    pub fn toggle_directory(&mut self, dir_id: NodeId) -> Result<bool, String> {
        let is_expanded = match self.get(dir_id) {
            Some(n) if n.is_dir() => n.expanded,
            _ => return Ok(false),
        };
        if is_expanded {
            if let Some(n) = self.get_mut(dir_id) {
                n.expanded = false;
            }
            Ok(false)
        } else {
            self.load_directory_children(dir_id)?;
            if let Some(n) = self.get_mut(dir_id) {
                n.expanded = true;
            }
            Ok(true)
        }
    }

    /// Toggle a file's scrollable editor rectangle open/closed. Loads file lazily on first open.
    pub fn toggle_file_editor(&mut self, file_id: NodeId) -> Result<bool, String> {
        let (is_open, has_editor) = match self.get(file_id) {
            Some(n) if n.is_file() => (n.expanded, n.editor.is_some()),
            _ => return Ok(false),
        };

        if is_open {
            if let Some(n) = self.get_mut(file_id) {
                n.expanded = false;
            }
            Ok(false)
        } else {
            if !has_editor {
                self.load_file_content(file_id);
            }
            if let Some(n) = self.get_mut(file_id) {
                n.expanded = true;
            }
            Ok(true)
        }
    }

    /// Ensure a file's editor is loaded and open.
    pub fn open_file_editor(&mut self, file_id: NodeId) {
        let needs_load = self
            .get(file_id)
            .is_some_and(|n| n.is_file() && n.editor.is_none());
        if needs_load {
            self.load_file_content(file_id);
        }
        if let Some(n) = self.get_mut(file_id)
            && n.is_file()
        {
            n.expanded = true;
        }
    }

    /// Read a file from disk into `FileEditorState` (safely handles binary / huge files).
    pub fn load_file_content(&mut self, file_id: NodeId) {
        let path = match self.get(file_id) {
            Some(n) if n.is_file() => n.path.clone(),
            _ => return,
        };

        let state = match fs::metadata(&path) {
            Err(e) => FileEditorState::error_placeholder(format!("Could not read metadata: {e}")),
            Ok(meta) if meta.len() > MAX_EDITABLE_FILE_BYTES => {
                FileEditorState::error_placeholder(format!(
                    "File is too large for inline editing ({:.1} MB, limit {:.1} MB).",
                    meta.len() as f64 / (1024.0 * 1024.0),
                    MAX_EDITABLE_FILE_BYTES as f64 / (1024.0 * 1024.0),
                ))
            }
            Ok(meta) => match fs::read(&path) {
                Err(e) => FileEditorState::error_placeholder(format!("Failed to read file: {e}")),
                Ok(bytes) => {
                    // Check for NUL bytes in first 8 KiB to quickly detect binaries
                    let sample_len = bytes.len().min(8192);
                    if bytes[..sample_len].contains(&0) {
                        FileEditorState::binary_placeholder(meta.len())
                    } else {
                        match String::from_utf8(bytes) {
                            Ok(text) => FileEditorState::from_text(text),
                            Err(_) => FileEditorState::binary_placeholder(meta.len()),
                        }
                    }
                }
            },
        };

        if let Some(n) = self.get_mut(file_id) {
            n.editor = Some(state);
        }
    }

    /// Save a single file individually to disk.
    pub fn save_file(&mut self, file_id: NodeId) -> Result<String, String> {
        let (path, name, content, can_save) = match self.get(file_id) {
            Some(n) if n.is_file() => match &n.editor {
                Some(ed) if !ed.is_binary && ed.load_error.is_none() => {
                    (n.path.clone(), n.name.clone(), ed.content.clone(), true)
                }
                _ => (n.path.clone(), n.name.clone(), String::new(), false),
            },
            _ => return Err("Node is not an open file".to_owned()),
        };

        if !can_save {
            return Err(format!("Cannot save {name} (not loaded as editable text)"));
        }

        if let Some(parent) = path.parent()
            && !parent.exists()
        {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create parent directory for {name}: {e}"))?;
        }
        fs::write(&path, content.as_bytes())
            .map_err(|e| format!("Failed to save {}: {e}", path.display()))?;

        if let Some(ed) = self.get_mut(file_id).and_then(|n| n.editor.as_mut()) {
            ed.mark_saved();
        }
        Ok(name)
    }

    /// Save all files that currently have unsaved edits.
    pub fn save_all_dirty(&mut self) -> (Vec<String>, Vec<String>) {
        let dirty_ids: Vec<NodeId> = self
            .nodes
            .iter()
            .filter_map(|opt| opt.as_ref())
            .filter(|n| n.is_dirty())
            .map(|n| n.id)
            .collect();

        let mut saved = Vec::new();
        let mut errors = Vec::new();
        for id in dirty_ids {
            match self.save_file(id) {
                Ok(name) => saved.push(name),
                Err(err) => errors.push(err),
            }
        }
        (saved, errors)
    }

    /// Revert an individual file back to its on-disk contents.
    pub fn revert_file(&mut self, file_id: NodeId) -> Result<String, String> {
        let name = self
            .get(file_id)
            .map(|n| n.name.clone())
            .ok_or_else(|| "File not found".to_owned())?;
        self.load_file_content(file_id);
        if let Some(ed) = self.get_mut(file_id).and_then(|n| n.editor.as_mut()) {
            ed.save_feedback = Some(("Reloaded".to_owned(), Instant::now()));
        }
        Ok(name)
    }

    /// Create a new file inside `parent_dir_id` (expands parent and opens its editor).
    pub fn create_file(
        &mut self,
        parent_dir_id: NodeId,
        file_name: &str,
    ) -> Result<NodeId, String> {
        let trimmed = file_name.trim();
        validate_entry_name(trimmed)?;

        let (parent_path, parent_pos) = match self.get(parent_dir_id) {
            Some(n) if n.is_dir() => (n.path.clone(), n.pos),
            _ => return Err("Target parent is not a directory".to_owned()),
        };

        self.load_directory_children(parent_dir_id)?;
        let new_path = parent_path.join(trimmed);

        if self.path_to_id.contains_key(&new_path) || new_path.exists() {
            return Err(format!("'{trimmed}' already exists in this folder"));
        }

        fs::write(&new_path, b"")
            .map_err(|e| format!("Failed to create file '{}': {e}", new_path.display()))?;

        let child_id = self.alloc_node(TreeNode {
            id: 0,
            path: new_path,
            name: trimmed.to_owned(),
            kind: NodeKind::File,
            parent: Some(parent_dir_id),
            children: Vec::new(),
            children_loaded: true,
            expanded: true,
            pos: parent_pos + Vec2::new(140.0, 40.0),
            target_pos: parent_pos + Vec2::new(140.0, 40.0),
            velocity: Vec2::ZERO,
            pinned: false,
            cached_child_count: None,
            editor_size: DEFAULT_EDITOR_SIZE,
            editor: Some(FileEditorState::from_text(String::new())),
        });

        if let Some(p) = self.get_mut(parent_dir_id) {
            p.expanded = true;
            p.children.push(child_id);
            p.cached_child_count = Some(p.children.len());
        }
        self.sort_children(parent_dir_id);

        Ok(child_id)
    }

    /// Create a new subdirectory inside `parent_dir_id`.
    pub fn create_directory(
        &mut self,
        parent_dir_id: NodeId,
        dir_name: &str,
    ) -> Result<NodeId, String> {
        let trimmed = dir_name.trim();
        validate_entry_name(trimmed)?;

        let (parent_path, parent_pos) = match self.get(parent_dir_id) {
            Some(n) if n.is_dir() => (n.path.clone(), n.pos),
            _ => return Err("Target parent is not a directory".to_owned()),
        };

        self.load_directory_children(parent_dir_id)?;
        let new_path = parent_path.join(trimmed);

        if self.path_to_id.contains_key(&new_path) || new_path.exists() {
            return Err(format!("'{trimmed}' already exists in this folder"));
        }

        fs::create_dir(&new_path)
            .map_err(|e| format!("Failed to create folder '{}': {e}", new_path.display()))?;

        let child_id = self.alloc_node(TreeNode {
            id: 0,
            path: new_path,
            name: trimmed.to_owned(),
            kind: NodeKind::Directory,
            parent: Some(parent_dir_id),
            children: Vec::new(),
            children_loaded: true,
            expanded: true,
            pos: parent_pos + Vec2::new(140.0, -40.0),
            target_pos: parent_pos + Vec2::new(140.0, -40.0),
            velocity: Vec2::ZERO,
            pinned: false,
            cached_child_count: Some(0),
            editor_size: DEFAULT_EDITOR_SIZE,
            editor: None,
        });

        if let Some(p) = self.get_mut(parent_dir_id) {
            p.expanded = true;
            p.children.push(child_id);
            p.cached_child_count = Some(p.children.len());
        }
        self.sort_children(parent_dir_id);

        Ok(child_id)
    }

    /// Rename a file or directory (cannot rename workspace root).
    pub fn rename_node(&mut self, node_id: NodeId, new_name: &str) -> Result<String, String> {
        let trimmed = new_name.trim();
        validate_entry_name(trimmed)?;

        if Some(node_id) == self.root_id {
            return Err("Cannot rename the workspace root folder".to_owned());
        }

        let (old_path, parent_id) = match self.get(node_id) {
            Some(n) => (n.path.clone(), n.parent),
            None => return Err("Node not found".to_owned()),
        };

        let new_path = old_path
            .parent()
            .map(|p| p.join(trimmed))
            .unwrap_or_else(|| PathBuf::from(trimmed));

        if new_path == old_path {
            return Ok(trimmed.to_owned());
        }

        if self.path_to_id.contains_key(&new_path) || new_path.exists() {
            return Err(format!("'{trimmed}' already exists"));
        }

        fs::rename(&old_path, &new_path)
            .map_err(|e| format!("Failed to rename to '{trimmed}': {e}"))?;

        // Update this node and recursively rewrite descendant paths
        let subtree = self.collect_subtree_ids(node_id);
        for id in subtree {
            let path_update = if let Some(node) = self.get_mut(id) {
                let old_p = node.path.clone();
                let updated = if id == node_id {
                    node.name = trimmed.to_owned();
                    new_path.clone()
                } else if let Ok(rel) = old_p.strip_prefix(&old_path) {
                    new_path.join(rel)
                } else {
                    old_p.clone()
                };
                node.path = updated.clone();
                Some((old_p, updated))
            } else {
                None
            };
            if let Some((old_p, updated)) = path_update {
                self.path_to_id.remove(&old_p);
                self.path_to_id.insert(updated, id);
            }
        }

        if let Some(pid) = parent_id {
            self.sort_children(pid);
        }

        Ok(trimmed.to_owned())
    }

    /// Delete a file or directory (cannot delete workspace root).
    pub fn delete_node(&mut self, node_id: NodeId) -> Result<String, String> {
        if Some(node_id) == self.root_id {
            return Err("Cannot delete the workspace root folder".to_owned());
        }
        let (path, name, kind, parent_id) = match self.get(node_id) {
            Some(n) => (n.path.clone(), n.name.clone(), n.kind, n.parent),
            None => return Err("Node not found".to_owned()),
        };

        if path.exists() {
            match kind {
                NodeKind::Directory => fs::remove_dir_all(&path)
                    .map_err(|e| format!("Failed to delete folder '{name}': {e}"))?,
                NodeKind::File => fs::remove_file(&path)
                    .map_err(|e| format!("Failed to delete file '{name}': {e}"))?,
            }
        }

        if let Some(pid) = parent_id
            && let Some(p) = self.get_mut(pid)
        {
            p.children.retain(|&c| c != node_id);
            p.cached_child_count = Some(p.children.len());
        }

        let to_remove = self.collect_subtree_ids(node_id);
        for id in to_remove {
            if let Some(removed) = self.nodes.get_mut(id).and_then(|slot| slot.take()) {
                self.path_to_id.remove(&removed.path);
            }
        }

        Ok(name)
    }

    /// Non-destructively refresh all loaded directories from disk while preserving
    /// positions, open states, and unsaved editor contents.
    pub fn refresh_from_disk(&mut self) -> Result<usize, String> {
        let Some(root_id) = self.root_id else {
            return Ok(0);
        };

        let mut added_count = 0usize;
        let mut queue = vec![root_id];

        while let Some(dir_id) = queue.pop() {
            let (dir_path, loaded, dir_pos) = match self.get(dir_id) {
                Some(n) if n.is_dir() => (n.path.clone(), n.children_loaded, n.pos),
                _ => continue,
            };

            if !loaded {
                let count = self.count_visible_entries(&dir_path);
                if let Some(n) = self.get_mut(dir_id) {
                    n.cached_child_count = count;
                }
                continue;
            }

            let Ok(read_dir) = fs::read_dir(&dir_path) else {
                continue;
            };

            let mut disk_entries: Vec<(String, PathBuf, NodeKind)> = Vec::new();
            let mut disk_paths: HashSet<PathBuf> = HashSet::new();

            for entry in read_dir.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let file_type = match entry.file_type() {
                    Ok(t) => t,
                    Err(_) => continue,
                };
                let is_dir = if file_type.is_symlink() {
                    fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false)
                } else {
                    file_type.is_dir()
                };
                if self.should_skip_entry(&name, is_dir) {
                    continue;
                }
                disk_paths.insert(path.clone());
                disk_entries.push((
                    name,
                    path,
                    if is_dir {
                        NodeKind::Directory
                    } else {
                        NodeKind::File
                    },
                ));
            }

            let existing_children = self
                .get(dir_id)
                .map(|n| n.children.clone())
                .unwrap_or_default();

            let mut kept_children = Vec::new();
            for cid in existing_children {
                let Some(cnode) = self.get(cid) else {
                    continue;
                };
                if disk_paths.contains(&cnode.path) {
                    kept_children.push(cid);
                    if cnode.is_dir() {
                        queue.push(cid);
                    } else if cnode.editor.is_some() && !cnode.is_dirty() {
                        // Silently reload clean files so external changes show up!
                        self.load_file_content(cid);
                    }
                } else if self.subtree_has_dirty(cid) {
                    // Keep unsaved files so user never loses edits!
                    if let Some(ed) = self.get_mut(cid).and_then(|n| n.editor.as_mut()) {
                        ed.deleted_on_disk = true;
                    }
                    kept_children.push(cid);
                } else {
                    // Remove cleanly deleted nodes
                    let subtree = self.collect_subtree_ids(cid);
                    for rid in subtree {
                        if let Some(removed) = self.nodes.get_mut(rid).and_then(|s| s.take()) {
                            self.path_to_id.remove(&removed.path);
                        }
                    }
                }
            }

            for (name, path, kind) in disk_entries {
                if !self.path_to_id.contains_key(&path) {
                    let cached_child_count = if kind == NodeKind::Directory {
                        self.count_visible_entries(&path)
                    } else {
                        None
                    };
                    let new_id = self.alloc_node(TreeNode {
                        id: 0,
                        path,
                        name,
                        kind,
                        parent: Some(dir_id),
                        children: Vec::new(),
                        children_loaded: false,
                        expanded: false,
                        pos: dir_pos + Vec2::new(120.0, 0.0),
                        target_pos: dir_pos + Vec2::new(120.0, 0.0),
                        velocity: Vec2::ZERO,
                        pinned: false,
                        cached_child_count,
                        editor_size: DEFAULT_EDITOR_SIZE,
                        editor: None,
                    });
                    kept_children.push(new_id);
                    added_count += 1;
                }
            }

            if let Some(dir_node) = self.get_mut(dir_id) {
                dir_node.children = kept_children;
                dir_node.cached_child_count = Some(dir_node.children.len());
            }
            self.sort_children(dir_id);
        }

        Ok(added_count)
    }

    fn sort_children(&mut self, dir_id: NodeId) {
        let mut children = match self.get(dir_id) {
            Some(n) => n.children.clone(),
            None => return,
        };
        children.sort_by(|&a, &b| {
            let na = self.get(a);
            let nb = self.get(b);
            match (na, nb) {
                (Some(a), Some(b)) => {
                    let kind_ord = (!a.is_dir()).cmp(&(!b.is_dir()));
                    kind_ord.then_with(|| {
                        a.name
                            .to_ascii_lowercase()
                            .cmp(&b.name.to_ascii_lowercase())
                    })
                }
                _ => std::cmp::Ordering::Equal,
            }
        });
        if let Some(dir_node) = self.get_mut(dir_id) {
            dir_node.children = children;
        }
    }

    /// Collect every currently visible node in BFS/pre-order starting from root.
    pub fn visible_nodes(&self) -> Vec<NodeId> {
        let Some(root) = self.root_id else {
            return Vec::new();
        };
        let mut out = Vec::new();
        self.collect_visible_recursive(root, &mut out);
        out
    }

    fn collect_visible_recursive(&self, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(node) = self.get(id) else {
            return;
        };
        out.push(id);
        if node.is_dir() && node.expanded {
            for &child in &node.children {
                self.collect_visible_recursive(child, out);
            }
        }
    }

    pub fn collect_subtree_ids(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![id];
        while let Some(curr) = stack.pop() {
            if let Some(n) = self.get(curr) {
                out.push(curr);
                for &c in &n.children {
                    stack.push(c);
                }
            }
        }
        out
    }

    /// Collect visible descendant IDs (excluding `id` itself) for Shift+Drag subtree move.
    pub fn visible_descendants(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        if let Some(node) = self.get(id)
            && node.is_dir()
            && node.expanded
        {
            for &c in &node.children {
                self.collect_visible_recursive(c, &mut out);
            }
        }
        out
    }

    fn subtree_has_dirty(&self, id: NodeId) -> bool {
        self.collect_subtree_ids(id)
            .into_iter()
            .any(|nid| self.get(nid).is_some_and(TreeNode::is_dirty))
    }

    /// Expand every currently visible file node's scrollable editor rectangle (capped for safety).
    pub fn expand_all_visible_editors(&mut self, max_to_open: usize) -> usize {
        let visible = self.visible_nodes();
        let mut opened = 0usize;
        for id in visible {
            if opened >= max_to_open {
                break;
            }
            if self.get(id).is_some_and(|n| n.is_file() && !n.expanded) {
                self.open_file_editor(id);
                opened += 1;
            }
        }
        opened
    }

    /// Collapse all open file editor rectangles across the tree.
    pub fn collapse_all_editors(&mut self) {
        for slot in &mut self.nodes {
            if let Some(n) = slot.as_mut()
                && n.is_file()
            {
                n.expanded = false;
            }
        }
    }

    /// Expand all file editors inside a specific directory.
    pub fn expand_editors_in_dir(&mut self, dir_id: NodeId) -> usize {
        let _ = self.load_directory_children(dir_id);
        if let Some(d) = self.get_mut(dir_id) {
            d.expanded = true;
        }
        let children = self
            .get(dir_id)
            .map(|n| n.children.clone())
            .unwrap_or_default();
        let mut opened = 0usize;
        for cid in children {
            if self.get(cid).is_some_and(|n| n.is_file()) {
                self.open_file_editor(cid);
                opened += 1;
            }
        }
        opened
    }

    /// Recursively expand `dir_id` and EVERY nested subdirectory beneath it (all levels)
    /// using single-pass directory scanning (no redundant pre-counting or canonicalize syscalls
    /// on non-symlinks), guarding against symlink cycles.
    pub fn expand_all_dirs(&mut self, dir_id: NodeId) -> usize {
        let mut visited_symlinks: HashSet<PathBuf> = HashSet::new();
        let mut stack = vec![dir_id];
        let mut expanded_count = 0usize;

        while let Some(curr) = stack.pop() {
            let Some(path) = self
                .get(curr)
                .filter(|n| n.is_dir())
                .map(|n| n.path.clone())
            else {
                continue;
            };

            // Only pay for `canonicalize` on symlinks to prevent cycle loops without slowing down normal trees
            let is_symlink = fs::symlink_metadata(&path)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
            if is_symlink {
                let canonical = fs::canonicalize(&path).unwrap_or(path);
                if !visited_symlinks.insert(canonical) {
                    continue;
                }
            }

            if self.load_directory_children_opts(curr, false).is_err() {
                continue;
            }
            if let Some(d) = self.get_mut(curr) {
                d.expanded = true;
            }
            expanded_count += 1;

            if let Some(children) = self.get(curr).map(|n| n.children.clone()) {
                for cid in children.into_iter().rev() {
                    if self.get(cid).is_some_and(|n| n.is_dir()) {
                        stack.push(cid);
                    }
                }
            }
        }

        expanded_count
    }

    /// Immediately snap every node's live position to its layout target (zero animation).
    pub fn snap_all_to_targets(&mut self) {
        for slot in &mut self.nodes {
            if let Some(n) = slot.as_mut() {
                n.pos = n.target_pos;
                n.velocity = Vec2::ZERO;
            }
        }
    }

    /// Advance damped spring physics for every node toward `target_pos`.
    /// Returns `true` if any node is still animating (caller should request repaint).
    pub fn step_springs(&mut self, dt: f32) -> bool {
        let clamped_dt = dt.clamp(0.001, 0.05);
        let substeps = if clamped_dt > 0.018 { 2 } else { 1 };
        let h = clamped_dt / (substeps as f32);

        // Critically damped spring (zeta ~ 1.0): fluid, organic glide with ZERO overshoot
        const STIFFNESS: f32 = 180.0;
        const DAMPING: f32 = 26.85;

        let mut any_moving = false;
        for slot in &mut self.nodes {
            let Some(n) = slot.as_mut() else {
                continue;
            };
            let diff = n.target_pos - n.pos;
            if diff.length_sq() < 0.04 && n.velocity.length_sq() < 1.0 {
                if n.pos != n.target_pos || n.velocity != Vec2::ZERO {
                    n.pos = n.target_pos;
                    n.velocity = Vec2::ZERO;
                }
                continue;
            }

            for _ in 0..substeps {
                let d = n.target_pos - n.pos;
                let acc = d * STIFFNESS - n.velocity * DAMPING;
                n.velocity += acc * h;
                n.pos += n.velocity * h;
            }

            let rem = n.target_pos - n.pos;
            if rem.length_sq() < 0.04 && n.velocity.length_sq() < 1.0 {
                n.pos = n.target_pos;
                n.velocity = Vec2::ZERO;
            } else {
                any_moving = true;
            }
        }
        any_moving
    }

    /// Collapse all nested subdirectories beneath `dir_id`.
    /// When `keep_dir_expanded` is true, `dir_id` itself remains expanded while its child folders collapse.
    pub fn collapse_subtree_dirs(&mut self, dir_id: NodeId, keep_dir_expanded: bool) {
        let subtree = self.collect_subtree_ids(dir_id);
        for id in subtree {
            if keep_dir_expanded && id == dir_id {
                continue;
            }
            if let Some(n) = self.get_mut(id)
                && n.is_dir()
            {
                n.expanded = false;
            }
        }
    }

    /// Deterministic color index (0..12) for every visible directory so adjacent siblings and
    /// parent/child subdirectories always receive distinct bubble colors.
    pub fn directory_color_map(&self) -> HashMap<NodeId, usize> {
        let mut map = HashMap::new();
        let Some(root_id) = self.root_id else {
            return map;
        };
        map.insert(root_id, 0);
        self.assign_dir_colors_recursive(root_id, 0, 0, &mut map);
        map
    }

    fn assign_dir_colors_recursive(
        &self,
        dir_id: NodeId,
        parent_color: usize,
        depth: usize,
        map: &mut HashMap<NodeId, usize>,
    ) {
        let Some(node) = self.get(dir_id) else {
            return;
        };
        let mut dir_sibling_idx = 0usize;
        for &cid in &node.children {
            if self.get(cid).is_some_and(|n| n.is_dir()) {
                let mut color = if depth == 0 {
                    // Top-level subdirs get sequential distinct hues (starting at 1 so root=0 is distinct)
                    (dir_sibling_idx + 1) % 12
                } else {
                    (parent_color + (depth * 3) + dir_sibling_idx + 1) % 12
                };
                if color == parent_color {
                    color = (color + 1) % 12;
                }
                map.insert(cid, color);
                self.assign_dir_colors_recursive(cid, color, depth + 1, map);
                dir_sibling_idx += 1;
            }
        }
    }

    /// Find all visible nodes whose name (or open file content) matches `query` case-insensitively.
    pub fn search_visible_nodes(&self, query: &str) -> Vec<NodeId> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        self.visible_nodes()
            .into_iter()
            .filter(|&id| {
                let Some(n) = self.get(id) else {
                    return false;
                };
                if n.name.to_ascii_lowercase().contains(&q) {
                    return true;
                }
                if let Some(ed) = &n.editor
                    && ed.content.to_ascii_lowercase().contains(&q)
                {
                    return true;
                }
                false
            })
            .collect()
    }

    pub fn dirty_file_count(&self) -> usize {
        self.nodes
            .iter()
            .filter_map(|o| o.as_ref())
            .filter(|n| n.is_dirty())
            .count()
    }

    pub fn open_editor_count(&self) -> usize {
        self.visible_nodes()
            .into_iter()
            .filter(|&id| self.get(id).is_some_and(TreeNode::is_editor_open))
            .count()
    }

    /// Returns IDs of all currently visible open file editors (for the Open Editors jump bar).
    pub fn open_editor_ids(&self) -> Vec<NodeId> {
        self.visible_nodes()
            .into_iter()
            .filter(|&id| self.get(id).is_some_and(TreeNode::is_editor_open))
            .collect()
    }

    /// Sorted distinct lowercase file extensions present among visible files (for extension filter).
    pub fn available_extensions(&self) -> Vec<String> {
        let mut exts: HashSet<String> = HashSet::new();
        for id in self.visible_nodes() {
            if let Some(n) = self.get(id)
                && n.is_file()
                && let Some(ext) = n.path.extension().and_then(|e| e.to_str())
            {
                let lower = ext.to_ascii_lowercase();
                if !lower.is_empty() && lower.len() <= 12 {
                    exts.insert(lower);
                }
            }
        }
        let mut sorted: Vec<String> = exts.into_iter().collect();
        sorted.sort();
        sorted
    }

    /// Expand every ancestor directory from root down to `target_path` so it becomes loaded
    /// and visible in the tree, returning its `NodeId` if found inside the current workspace.
    pub fn ensure_path_visible(&mut self, target_path: &Path) -> Option<NodeId> {
        let root_path = self.root_path.clone()?;
        let root_id = self.root_id?;

        let canonical_target =
            fs::canonicalize(target_path).unwrap_or_else(|_| target_path.to_path_buf());
        let rel = canonical_target.strip_prefix(&root_path).ok()?;

        let mut curr_id = root_id;
        let mut curr_path = root_path;

        for comp in rel.components() {
            let std::path::Component::Normal(part) = comp else {
                continue;
            };
            let _ = self.load_directory_children(curr_id);
            if let Some(d) = self.get_mut(curr_id) {
                d.expanded = true;
            }
            curr_path = curr_path.join(part);
            if let Some(&next_id) = self.path_to_id.get(&curr_path) {
                curr_id = next_id;
            } else {
                // Force reload in case the file was newly created
                if let Some(d) = self.get_mut(curr_id) {
                    d.children_loaded = false;
                }
                let _ = self.load_directory_children(curr_id);
                curr_id = *self.path_to_id.get(&curr_path)?;
            }
        }

        Some(curr_id)
    }

    /// Move a file or directory on disk into `target_dir_id`, preserving open editor buffers
    /// and updating internal path mappings & parent/child lists cleanly.
    pub fn move_node(
        &mut self,
        node_id: NodeId,
        target_dir_id: NodeId,
    ) -> Result<(String, String), String> {
        if Some(node_id) == self.root_id {
            return Err("Cannot move the workspace root folder".to_owned());
        }
        if node_id == target_dir_id {
            return Err("Cannot move a folder into itself".to_owned());
        }
        let (old_path, name, old_parent) = match self.get(node_id) {
            Some(n) => (n.path.clone(), n.name.clone(), n.parent),
            None => return Err("Node not found".to_owned()),
        };
        if old_parent == Some(target_dir_id) {
            return Err(format!("'{name}' is already in that folder"));
        }

        // Prevent moving a folder into its own descendant
        if self.collect_subtree_ids(node_id).contains(&target_dir_id) {
            return Err("Cannot move a folder into one of its subfolders".to_owned());
        }

        let (target_dir_path, target_dir_name) = match self.get(target_dir_id) {
            Some(n) if n.is_dir() => (n.path.clone(), n.name.clone()),
            _ => return Err("Drop target is not a directory".to_owned()),
        };

        self.load_directory_children(target_dir_id)?;
        let new_path = target_dir_path.join(&name);

        if self.path_to_id.contains_key(&new_path) || new_path.exists() {
            return Err(format!("'{name}' already exists in '{target_dir_name}'"));
        }

        fs::rename(&old_path, &new_path)
            .map_err(|e| format!("Failed to move '{name}' into '{target_dir_name}': {e}"))?;

        // Detach from old parent
        if let Some(pid) = old_parent
            && let Some(p) = self.get_mut(pid)
        {
            p.children.retain(|&c| c != node_id);
            p.cached_child_count = Some(p.children.len());
        }

        // Attach to new parent and expand it so the moved item stays visible
        if let Some(tp) = self.get_mut(target_dir_id) {
            tp.expanded = true;
            if !tp.children.contains(&node_id) {
                tp.children.push(node_id);
            }
            tp.cached_child_count = Some(tp.children.len());
        }
        if let Some(node) = self.get_mut(node_id) {
            node.parent = Some(target_dir_id);
            node.pinned = false;
        }

        // Rewrite paths across the moved node & any descendants
        let subtree = self.collect_subtree_ids(node_id);
        for id in subtree {
            let update = if let Some(n) = self.get_mut(id) {
                let prev = n.path.clone();
                let updated = if id == node_id {
                    new_path.clone()
                } else if let Ok(rel) = prev.strip_prefix(&old_path) {
                    new_path.join(rel)
                } else {
                    prev.clone()
                };
                n.path = updated.clone();
                Some((prev, updated))
            } else {
                None
            };
            if let Some((prev, updated)) = update {
                self.path_to_id.remove(&prev);
                self.path_to_id.insert(updated, id);
            }
        }

        self.sort_children(target_dir_id);
        Ok((name, target_dir_name))
    }

    /// Returns the relative display path of a node from the workspace root.
    pub fn relative_path_display(&self, id: NodeId) -> String {
        let Some(node) = self.get(id) else {
            return String::new();
        };
        if let Some(root) = &self.root_path
            && let Ok(rel) = node.path.strip_prefix(root)
        {
            let s = rel.display().to_string();
            if !s.is_empty() {
                return s;
            }
        }
        node.name.clone()
    }

    /// Returns the directory ID suitable for creating a new file/folder based on current selection.
    pub fn target_dir_for_creation(&self, selected: Option<NodeId>) -> Option<NodeId> {
        if let Some(sel) = selected
            && let Some(node) = self.get(sel)
        {
            return if node.is_dir() {
                Some(sel)
            } else {
                node.parent.or(self.root_id)
            };
        }
        self.root_id
    }

    /// Nesting depth of `id` relative to the workspace root (root = 0, top-level = 1, ...).
    pub fn node_depth(&self, id: NodeId) -> usize {
        let mut depth = 0usize;
        let mut curr = self.get(id).and_then(|n| n.parent);
        while let Some(pid) = curr {
            depth += 1;
            curr = self.get(pid).and_then(|n| n.parent);
        }
        depth
    }

    /// Ancestor chain (including `node_id` up to root) for highlighting active tree paths.
    pub fn ancestor_set(&self, node_id: Option<NodeId>) -> HashSet<NodeId> {
        let mut set = HashSet::new();
        let mut curr = node_id;
        while let Some(id) = curr {
            set.insert(id);
            curr = self.get(id).and_then(|n| n.parent);
        }
        set
    }
}

fn validate_entry_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Name cannot be empty".to_owned());
    }
    if name == "." || name == ".." {
        return Err("Invalid name".to_owned());
    }
    if name.contains('/') || name.contains('\\') || name.contains('\0') {
        return Err("Name cannot contain path separators".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn empty_tree_starts_cleanly() {
        let tree = FileTree::empty();
        assert!(tree.is_empty());
        assert_eq!(tree.open_editor_count(), 0);
        assert_eq!(tree.dirty_file_count(), 0);
    }

    #[test]
    fn disk_create_edit_save_individual_files() {
        let tmp = tempdir().unwrap();
        fs::create_dir(tmp.path().join("src")).unwrap();
        fs::write(tmp.path().join("src/a.rs"), "fn a() {}\n").unwrap();
        fs::write(tmp.path().join("src/b.rs"), "fn b() {}\n").unwrap();

        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let root = tree.root_id.unwrap();
        let src_id = tree.get(root).unwrap().children[0];
        assert!(tree.toggle_directory(src_id).unwrap());

        let children = tree.get(src_id).unwrap().children.clone();
        assert_eq!(children.len(), 2);
        let a_id = children[0];
        let b_id = children[1];

        tree.open_file_editor(a_id);
        tree.open_file_editor(b_id);

        // Edit both files
        {
            let ed_a = tree.get_mut(a_id).unwrap().editor.as_mut().unwrap();
            ed_a.content.push_str("// edited a\n");
            ed_a.mark_edited();
        }
        {
            let ed_b = tree.get_mut(b_id).unwrap().editor.as_mut().unwrap();
            ed_b.content.push_str("// edited b\n");
            ed_b.mark_edited();
        }

        assert_eq!(tree.dirty_file_count(), 2);

        // Save ONLY file A individually
        tree.save_file(a_id).unwrap();
        assert_eq!(tree.dirty_file_count(), 1);
        assert!(!tree.get(a_id).unwrap().is_dirty());
        assert!(tree.get(b_id).unwrap().is_dirty());

        // Verify disk reflects ONLY A saved and B untouched
        assert_eq!(
            fs::read_to_string(tmp.path().join("src/a.rs")).unwrap(),
            "fn a() {}\n// edited a\n"
        );
        assert_eq!(
            fs::read_to_string(tmp.path().join("src/b.rs")).unwrap(),
            "fn b() {}\n"
        );

        // Create a new file on disk
        let new_id = tree.create_file(src_id, "notes.md").unwrap();
        assert!(tmp.path().join("src/notes.md").exists());
        assert!(tree.get(new_id).unwrap().is_editor_open());

        // Refresh should keep B's unsaved edit intact
        tree.refresh_from_disk().unwrap();
        assert!(tree.get(b_id).unwrap().is_dirty());
        assert!(
            tree.get(b_id)
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .content
                .contains("// edited b")
        );
    }

    #[test]
    fn binary_file_is_detected_safely() {
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("blob.bin"), [0u8, 159, 146, 150, 0, 1]).unwrap();
        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let root = tree.root_id.unwrap();
        let file_id = tree.get(root).unwrap().children[0];
        tree.open_file_editor(file_id);
        let ed = tree.get(file_id).unwrap().editor.as_ref().unwrap();
        assert!(ed.is_binary);
        assert!(tree.save_file(file_id).is_err());
    }

    #[test]
    fn rename_delete_and_search_work_end_to_end() {
        let tmp = tempdir().unwrap();
        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let root = tree.root_id.unwrap();

        let sub_id = tree.create_directory(root, "docs").unwrap();
        let f_id = tree.create_file(sub_id, "draft.md").unwrap();
        {
            let ed = tree.get_mut(f_id).unwrap().editor.as_mut().unwrap();
            ed.content = "# Architecture\nSwiftView tree notepad".to_owned();
            ed.mark_edited();
        }
        tree.save_file(f_id).unwrap();

        // Rename file and verify path update on disk & in map
        tree.rename_node(f_id, "design.md").unwrap();
        assert!(tmp.path().join("docs/design.md").exists());
        assert!(!tmp.path().join("docs/draft.md").exists());

        // Search by filename and by file contents
        assert_eq!(tree.search_visible_nodes("design"), vec![f_id]);
        assert_eq!(tree.search_visible_nodes("architecture"), vec![f_id]);

        // Delete folder cleanly
        tree.delete_node(sub_id).unwrap();
        assert!(!tmp.path().join("docs").exists());
        assert!(tree.get(sub_id).is_none());
        assert!(tree.get(f_id).is_none());
    }

    #[test]
    fn editor_undo_and_redo_preserve_dirty_state() {
        let mut ed = FileEditorState::from_text("v0".to_owned());
        assert!(!ed.dirty);
        assert!(!ed.can_undo());

        ed.content = "v1".to_owned();
        ed.record_edit_with_force(true);
        assert!(ed.dirty);
        assert!(ed.can_undo());

        ed.content = "v2".to_owned();
        ed.record_edit_with_force(true);
        assert_eq!(ed.content, "v2");

        assert!(ed.undo());
        assert_eq!(ed.content, "v1");
        assert!(ed.dirty);
        assert!(ed.can_redo());

        assert!(ed.undo());
        assert_eq!(ed.content, "v0");
        assert!(!ed.dirty); // back to saved_content!

        assert!(ed.redo());
        assert_eq!(ed.content, "v1");
        assert!(ed.dirty);
    }

    #[test]
    fn move_node_moves_file_on_disk_and_preserves_unsaved_buffer() {
        let tmp = tempdir().unwrap();
        fs::create_dir(tmp.path().join("alpha")).unwrap();
        fs::create_dir(tmp.path().join("beta")).unwrap();
        fs::write(tmp.path().join("alpha/note.md"), "initial\n").unwrap();

        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let root = tree.root_id.unwrap();
        let alpha_id = tree.get(root).unwrap().children[0];
        let beta_id = tree.get(root).unwrap().children[1];
        tree.toggle_directory(alpha_id).unwrap();
        let note_id = tree.get(alpha_id).unwrap().children[0];

        tree.open_file_editor(note_id);
        {
            let ed = tree.get_mut(note_id).unwrap().editor.as_mut().unwrap();
            ed.content = "unsaved edits".to_owned();
            ed.mark_edited();
        }

        let (moved_name, target_name) = tree.move_node(note_id, beta_id).unwrap();
        assert_eq!(moved_name, "note.md");
        assert_eq!(target_name, "beta");
        assert!(!tmp.path().join("alpha/note.md").exists());
        assert!(tmp.path().join("beta/note.md").exists());
        assert_eq!(tree.get(note_id).unwrap().parent, Some(beta_id));
        assert_eq!(
            tree.get(note_id).unwrap().editor.as_ref().unwrap().content,
            "unsaved edits"
        );
        // Saving now writes to the NEW path in beta/
        tree.save_file(note_id).unwrap();
        assert_eq!(
            fs::read_to_string(tmp.path().join("beta/note.md")).unwrap(),
            "unsaved edits"
        );

        // Guard against moving a folder into itself
        assert!(tree.move_node(beta_id, beta_id).is_err());
    }

    #[test]
    fn ensure_path_visible_auto_expands_nested_collapsed_folders() {
        let tmp = tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("a/b/c")).unwrap();
        let deep = tmp.path().join("a/b/c/deep.rs");
        fs::write(&deep, "fn deep() {}\n").unwrap();

        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        // Initially a/ is collapsed so deep.rs is not loaded
        assert!(tree.available_extensions().is_empty());

        let found = tree.ensure_path_visible(&deep).unwrap();
        assert_eq!(tree.get(found).unwrap().name, "deep.rs");
        assert!(tree.visible_nodes().contains(&found));
        assert_eq!(tree.available_extensions(), vec!["rs".to_owned()]);
    }
}
