use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use egui::Vec2;
use serde::{Deserialize, Serialize};

use crate::canvas::{Camera, CanvasSettings, MAX_ZOOM, MIN_ZOOM};
use crate::layout::LayoutMode;
use crate::theme::ThemeMode;
use crate::tree::{FileTree, MAX_EDITOR_SIZE, MIN_EDITOR_SIZE};

const MAX_RECENT_FOLDERS: usize = 10;
const MAX_SAVED_WORKSPACES: usize = 24;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedOpenFile {
    pub rel_path: String,
    pub editor_size: [f32; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPinnedPos {
    pub rel_path: String,
    pub pos: [f32; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    pub layout_is_radial: bool,
    pub show_hidden: bool,
    pub camera_center: [f32; 2],
    pub camera_zoom: f32,
    #[serde(default)]
    pub viewport: Option<[f32; 2]>,
    #[serde(default)]
    pub root_collapsed: bool,
    pub expanded_dirs: Vec<String>,
    pub open_files: Vec<SavedOpenFile>,
    pub pinned_positions: Vec<SavedPinnedPos>,
}

/// Global user preferences, recent folders, and per-workspace saved spatial layouts.
/// Stored in the OS application support/config directory so user repositories stay untouched.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppStorage {
    pub recent_folders: Vec<PathBuf>,
    pub theme_is_dark: bool,
    pub show_grid: bool,
    pub show_minimap: bool,
    pub syntax_highlighting: bool,
    pub show_line_numbers: bool,
    pub base_font_size: f32,
    pub workspaces: HashMap<String, WorkspaceSnapshot>,
}

impl Default for AppStorage {
    fn default() -> Self {
        Self {
            recent_folders: Vec::new(),
            theme_is_dark: true,
            show_grid: true,
            show_minimap: true,
            syntax_highlighting: true,
            show_line_numbers: true,
            base_font_size: 13.0,
            workspaces: HashMap::new(),
        }
    }
}

impl AppStorage {
    pub fn storage_path() -> Option<PathBuf> {
        #[cfg(target_os = "macos")]
        {
            std::env::var_os("HOME").map(|home| {
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("SwiftView")
                    .join("state.json")
            })
        }
        #[cfg(target_os = "windows")]
        {
            std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .map(|dir| dir.join("SwiftView").join("state.json"))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"))
                })
                .map(|dir| dir.join("swiftview").join("state.json"))
        }
    }

    pub fn load() -> Self {
        let Some(path) = Self::storage_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut parsed: Self = serde_json::from_str(&raw).unwrap_or_default();
        parsed.recent_folders.retain(|p| p.is_dir());
        parsed.base_font_size = parsed.base_font_size.clamp(9.0, 24.0);
        parsed
    }

    pub fn save(&self) {
        let Some(path) = Self::storage_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(&path, json);
        }
    }

    pub fn apply_global_prefs(&self, settings: &mut CanvasSettings) {
        settings.theme_mode = if self.theme_is_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        settings.show_grid = self.show_grid;
        settings.show_minimap = self.show_minimap;
        settings.syntax_highlighting = self.syntax_highlighting;
        settings.show_line_numbers = self.show_line_numbers;
        settings.base_font_size = self.base_font_size.clamp(9.0, 24.0);
    }

    pub fn record_global_prefs(&mut self, settings: &CanvasSettings) {
        self.theme_is_dark = settings.theme_mode.is_dark();
        self.show_grid = settings.show_grid;
        self.show_minimap = settings.show_minimap;
        self.syntax_highlighting = settings.syntax_highlighting;
        self.show_line_numbers = settings.show_line_numbers;
        self.base_font_size = settings.base_font_size;
    }

    pub fn record_recent_folder(&mut self, folder: &Path) {
        let canonical = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        self.recent_folders.retain(|p| p != &canonical);
        self.recent_folders.insert(0, canonical);
        self.recent_folders.truncate(MAX_RECENT_FOLDERS);
    }

    pub fn capture_workspace(
        &mut self,
        tree: &FileTree,
        camera: &Camera,
        settings: &CanvasSettings,
    ) {
        self.record_global_prefs(settings);
        let Some(root_path) = &tree.root_path else {
            return;
        };
        let key = root_path.to_string_lossy().into_owned();

        // Anchored repacks translate the entire tree. Unpinned roots start at
        // zero on reload, so store camera and pins in that same coordinate frame.
        let origin = tree
            .root_id
            .and_then(|id| tree.get(id))
            .filter(|root| !root.pinned)
            .map_or(Vec2::ZERO, |root| root.target_pos);
        let mut expanded_dirs = Vec::new();
        let mut open_files = Vec::new();
        let mut pinned_positions = Vec::new();

        for id in tree.visible_nodes() {
            let Some(node) = tree.get(id) else {
                continue;
            };
            let rel = match node.path.strip_prefix(root_path) {
                Ok(p) => p.to_string_lossy().into_owned(),
                Err(_) => continue,
            };
            if rel.is_empty() {
                if node.pinned {
                    pinned_positions.push(SavedPinnedPos {
                        rel_path: String::new(),
                        pos: (node.target_pos - origin).into(),
                    });
                }
                continue;
            }

            if node.is_dir() && node.expanded {
                expanded_dirs.push(rel.clone());
            } else if node.is_editor_open() {
                open_files.push(SavedOpenFile {
                    rel_path: rel.clone(),
                    editor_size: [node.editor_size.x, node.editor_size.y],
                });
            }

            if node.pinned {
                pinned_positions.push(SavedPinnedPos {
                    rel_path: rel,
                    pos: (node.target_pos - origin).into(),
                });
            }
        }

        // Keep map bounded
        if self.workspaces.len() >= MAX_SAVED_WORKSPACES
            && !self.workspaces.contains_key(&key)
            && let Some(oldest_key) = self.workspaces.keys().next().cloned()
        {
            self.workspaces.remove(&oldest_key);
        }

        self.workspaces.insert(
            key,
            WorkspaceSnapshot {
                layout_is_radial: settings.layout_mode == LayoutMode::Radial,
                show_hidden: tree.show_hidden,
                camera_center: (camera.center - origin).into(),
                camera_zoom: camera.zoom,
                viewport: camera.viewport.map(Into::into),
                root_collapsed: tree
                    .root_id
                    .and_then(|id| tree.get(id))
                    .is_some_and(|root| !root.expanded),
                expanded_dirs,
                open_files,
                pinned_positions,
            },
        );
    }

    pub fn saved_show_hidden(&self, root_path: &Path) -> Option<bool> {
        let key = root_path.to_string_lossy();
        self.workspaces.get(key.as_ref()).map(|s| s.show_hidden)
    }

    /// Restore a saved workspace snapshot (expanded dirs, open editors & sizes, pinned nodes,
    /// layout mode, and camera). Returns `true` if a snapshot existed and was applied.
    pub fn restore_workspace(
        &self,
        tree: &mut FileTree,
        camera: &mut Camera,
        settings: &mut CanvasSettings,
    ) -> bool {
        let Some(root_path) = tree.root_path.clone() else {
            return false;
        };
        let key = root_path.to_string_lossy();
        let Some(snap) = self.workspaces.get(key.as_ref()) else {
            return false;
        };

        settings.layout_mode = if snap.layout_is_radial {
            LayoutMode::Radial
        } else {
            LayoutMode::LeftToRight
        };

        // Expand directories shallowest-first so parents exist before children
        let mut dirs = snap.expanded_dirs.clone();
        dirs.sort_by_key(|s| s.matches(['/', '\\']).count());
        for rel in dirs {
            let full = root_path.join(&rel);
            if let Some(id) = tree.ensure_path_visible(&full)
                && tree.get(id).is_some_and(|n| n.is_dir())
            {
                let _ = tree.load_directory_children(id);
                if let Some(n) = tree.get_mut(id) {
                    n.expanded = true;
                }
            }
        }

        // Re-open previously open file editors with their custom dimensions
        for saved_file in &snap.open_files {
            let full = root_path.join(&saved_file.rel_path);
            if let Some(id) = tree.ensure_path_visible(&full) {
                tree.open_file_editor(id);
                if let Some(n) = tree.get_mut(id) {
                    n.editor_size = Vec2::new(
                        saved_file.editor_size[0].clamp(MIN_EDITOR_SIZE.x, MAX_EDITOR_SIZE.x),
                        saved_file.editor_size[1].clamp(MIN_EDITOR_SIZE.y, MAX_EDITOR_SIZE.y),
                    );
                }
            }
        }

        // Restore manually pinned positions
        for pinned in &snap.pinned_positions {
            let target_id = if pinned.rel_path.is_empty() {
                tree.root_id
            } else {
                tree.path_to_id
                    .get(&root_path.join(&pinned.rel_path))
                    .copied()
            };
            if let Some(id) = target_id
                && let Some(n) = tree.get_mut(id)
            {
                let p = Vec2::new(pinned.pos[0], pinned.pos[1]);
                n.pos = p;
                n.target_pos = p;
                n.pinned = true;
            }
        }

        if snap.root_collapsed
            && let Some(root) = tree.root_id.and_then(|id| tree.get_mut(id))
        {
            root.expanded = false;
        }
        camera.center = Vec2::new(snap.camera_center[0], snap.camera_center[1]);
        camera.zoom = snap.camera_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        camera.viewport = snap.viewport.map(Vec2::from);
        camera.cancel_animation();

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::CanvasTool;
    use tempfile::tempdir;

    #[test]
    fn workspace_snapshot_roundtrips_json_and_restores_open_files() {
        let tmp = tempdir().unwrap();
        fs::create_dir(tmp.path().join("src")).unwrap();
        fs::write(tmp.path().join("src/lib.rs"), "pub fn hi() {}\n").unwrap();

        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let root = tree.root_id.unwrap();
        let src_id = tree.get(root).unwrap().children[0];
        tree.toggle_directory(src_id).unwrap();
        let lib_id = tree.get(src_id).unwrap().children[0];
        tree.open_file_editor(lib_id);
        tree.get_mut(lib_id).unwrap().editor_size = Vec2::new(510.0, 340.0);

        let mut camera = Camera::default();
        camera.center = Vec2::new(42.0, -18.0);
        camera.zoom = 0.85;
        camera.viewport = Some(Vec2::new(800.0, 600.0));
        tree.get_mut(root).unwrap().target_pos = Vec2::new(100.0, 50.0);
        tree.get_mut(src_id).unwrap().pinned = true;
        tree.get_mut(src_id).unwrap().target_pos = Vec2::new(400.0, 80.0);
        let settings = CanvasSettings {
            theme_mode: ThemeMode::Light,
            layout_mode: LayoutMode::LeftToRight,
            tool: CanvasTool::Select,
            show_grid: false,
            show_minimap: true,
            syntax_highlighting: true,
            show_line_numbers: true,
            base_font_size: 15.0,
            has_bold_font: false,
        };

        let mut storage = AppStorage::default();
        storage.capture_workspace(&tree, &camera, &settings);

        let json = serde_json::to_string(&storage).unwrap();
        let restored_storage: AppStorage = serde_json::from_str(&json).unwrap();

        let mut fresh_tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let mut fresh_cam = Camera::default();
        let mut fresh_settings = CanvasSettings {
            theme_mode: ThemeMode::Dark,
            layout_mode: LayoutMode::Radial,
            tool: CanvasTool::Select,
            show_grid: true,
            show_minimap: true,
            syntax_highlighting: true,
            show_line_numbers: true,
            base_font_size: 13.0,
            has_bold_font: false,
        };
        restored_storage.apply_global_prefs(&mut fresh_settings);
        assert!(restored_storage.restore_workspace(
            &mut fresh_tree,
            &mut fresh_cam,
            &mut fresh_settings
        ));

        assert_eq!(fresh_settings.layout_mode, LayoutMode::LeftToRight);
        assert_eq!(fresh_settings.theme_mode, ThemeMode::Light);
        assert_eq!(fresh_tree.open_editor_count(), 1);
        assert_eq!(fresh_cam.viewport, camera.viewport);
        assert_eq!(fresh_cam.center, Vec2::new(-58.0, -68.0));
        crate::layout::layout_tree(&mut fresh_tree, fresh_settings.layout_mode, false);
        assert_eq!(fresh_tree.get(src_id).unwrap().pos, Vec2::new(300.0, 30.0));
        assert!((fresh_cam.zoom - 0.85).abs() < 1e-3);
    }
}
