use std::path::{Path, PathBuf};

use egui::{Key, Rect, Vec2, ViewportCommand};

use crate::canvas::{
    Camera, CanvasAction, CanvasSettings, CanvasTool, focus_world_rect_for_node, render_canvas,
};
use crate::highlight::SyntaxHighlighter;
use crate::layout::{
    LayoutMode, compute_tree_bounds, layout_on_editor_toggle, layout_on_expand, layout_tree,
    layout_tree_animated, layout_tree_with_options,
};
#[cfg(target_os = "macos")]
use crate::macos_menu::{self, MacMenuCommand};
use crate::palette::QuickJumpPalette;
use crate::persistence::AppStorage;
use crate::theme::{ThemeMode, apply_egui_theme, install_bold_font};
use crate::toolbar::{
    ActiveDialog, DialogOutcome, ToastMessage, ToolbarAction, render_active_dialog,
    render_status_bar, render_top_toolbar,
};
use crate::tree::{FileTree, NodeId};
use crate::watcher::WorkspaceWatcher;

enum PendingSwitchTarget {
    PickFolder,
    OpenDir(PathBuf),
    OpenFileInParent { dir: PathBuf, file: PathBuf },
}

pub struct SwiftViewApp {
    tree: FileTree,
    camera: Camera,
    highlighter: SyntaxHighlighter,
    settings: CanvasSettings,
    selected_node: Option<NodeId>,

    storage: AppStorage,
    persist_to_disk: bool,
    watcher: Option<WorkspaceWatcher>,
    watcher_needs_start: bool,
    palette: QuickJumpPalette,

    maximized_editor: Option<NodeId>,
    ext_filter: Option<String>,
    pending_switch: Option<PendingSwitchTarget>,

    search_query: String,
    search_matches: Vec<NodeId>,
    search_index: usize,
    focus_search: bool,

    active_dialog: Option<ActiveDialog>,
    toast: Option<ToastMessage>,

    needs_initial_fit: bool,
    last_canvas_rect: Rect,
    theme_applied: Option<ThemeMode>,
    fonts_installed: bool,
    #[cfg(target_os = "macos")]
    macos_menu_installed: bool,
    last_window_title: String,
}

impl SwiftViewApp {
    pub fn new(initial_dir: Option<PathBuf>) -> Self {
        let persist_to_disk = !cfg!(test);
        let mut storage = if persist_to_disk {
            AppStorage::load()
        } else {
            AppStorage::default()
        };

        let mut settings = CanvasSettings {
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
        storage.apply_global_prefs(&mut settings);

        let mut camera = Camera::default();
        let mut needs_initial_fit = true;
        let mut watcher_needs_start = false;

        let (mut tree, toast) = match initial_dir {
            Some(dir) => {
                let canon = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
                let show_hidden = storage.saved_show_hidden(&canon).unwrap_or(false);
                match FileTree::open_directory(dir.clone(), show_hidden) {
                    Ok(mut t) => {
                        let restored =
                            storage.restore_workspace(&mut t, &mut camera, &mut settings);
                        if restored {
                            layout_tree(&mut t, settings.layout_mode, false);
                            needs_initial_fit = false;
                        } else {
                            layout_tree(&mut t, settings.layout_mode, true);
                        }
                        if let Some(root_p) = &t.root_path {
                            storage.record_recent_folder(root_p);
                            if persist_to_disk {
                                storage.save();
                            }
                        }
                        watcher_needs_start = true;
                        (
                            t,
                            Some(ToastMessage::info(format!("Opened {}", dir.display()))),
                        )
                    }
                    Err(err) => (FileTree::empty(), Some(ToastMessage::error(err))),
                }
            }
            None => (FileTree::empty(), None),
        };

        if tree.is_empty() {
            layout_tree(&mut tree, settings.layout_mode, true);
        }
        let initial_sel = tree.root_id;

        Self {
            tree,
            camera,
            highlighter: SyntaxHighlighter::new(),
            settings,
            selected_node: initial_sel,
            storage,
            persist_to_disk,
            watcher: None,
            watcher_needs_start,
            palette: QuickJumpPalette::default(),
            maximized_editor: None,
            ext_filter: None,
            pending_switch: None,
            search_query: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            focus_search: false,
            active_dialog: None,
            toast,
            needs_initial_fit,
            last_canvas_rect: Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1280.0, 760.0)),
            theme_applied: None,
            fonts_installed: false,
            #[cfg(target_os = "macos")]
            macos_menu_installed: false,
            last_window_title: String::new(),
        }
    }

    fn set_toast(&mut self, msg: ToastMessage) {
        self.toast = Some(msg);
    }

    fn persist_state(&mut self) {
        self.storage
            .capture_workspace(&self.tree, &self.camera, &self.settings);
        if self.persist_to_disk {
            self.storage.save();
        }
    }

    fn start_watcher(&mut self, ctx: &egui::Context) {
        self.watcher = None;
        self.watcher_needs_start = false;
        if let Some(root) = self.tree.root_path.as_deref()
            && let Ok(w) = WorkspaceWatcher::start(root, self.tree.show_hidden, ctx.clone())
        {
            self.watcher = Some(w);
        }
    }

    fn suppress_watcher(&self) {
        if let Some(w) = &self.watcher {
            w.suppress_briefly();
        }
    }

    fn request_workspace_switch(
        &mut self,
        target: PendingSwitchTarget,
        ctx: Option<&egui::Context>,
    ) {
        let dirty = self.tree.dirty_file_count();
        if dirty > 0 {
            self.pending_switch = Some(target);
            self.active_dialog =
                Some(ActiveDialog::ConfirmUnsavedBeforeSwitch { dirty_count: dirty });
            return;
        }
        self.execute_workspace_switch(target, ctx);
    }

    fn execute_workspace_switch(
        &mut self,
        target: PendingSwitchTarget,
        ctx: Option<&egui::Context>,
    ) {
        match target {
            PendingSwitchTarget::PickFolder => self.pick_and_open_folder(ctx),
            PendingSwitchTarget::OpenDir(dir) => self.open_directory_path(dir, None, ctx),
            PendingSwitchTarget::OpenFileInParent { dir, file } => {
                self.open_directory_path(dir, None, ctx);
                self.jump_to_workspace_path(&file);
            }
        }
    }

    fn open_folder_with_guard(&mut self, ctx: Option<&egui::Context>) {
        self.request_workspace_switch(PendingSwitchTarget::PickFolder, ctx);
    }

    fn pick_and_open_folder(&mut self, ctx: Option<&egui::Context>) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("Open Folder in SwiftView")
            .pick_folder()
        {
            self.open_directory_path(folder, None, ctx);
        }
    }

    fn open_directory_path(
        &mut self,
        path: PathBuf,
        override_show_hidden: Option<bool>,
        ctx: Option<&egui::Context>,
    ) {
        if !self.tree.is_empty() {
            self.storage
                .capture_workspace(&self.tree, &self.camera, &self.settings);
        }

        let canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        let show_hidden = override_show_hidden
            .or_else(|| self.storage.saved_show_hidden(&canon))
            .unwrap_or(self.tree.show_hidden);

        match FileTree::open_directory(path.clone(), show_hidden) {
            Ok(mut new_tree) => {
                self.maximized_editor = None;
                self.ext_filter = None;
                self.highlighter.clear_cache();
                self.palette.invalidate_index();
                self.search_query.clear();
                self.search_matches.clear();

                let restored = if override_show_hidden.is_none() {
                    self.storage.restore_workspace(
                        &mut new_tree,
                        &mut self.camera,
                        &mut self.settings,
                    )
                } else {
                    false
                };

                if restored {
                    layout_tree(&mut new_tree, self.settings.layout_mode, false);
                    self.needs_initial_fit = false;
                } else {
                    layout_tree(&mut new_tree, self.settings.layout_mode, true);
                    self.needs_initial_fit = true;
                }

                self.selected_node = new_tree.root_id;
                if let Some(root_p) = &new_tree.root_path {
                    self.storage.record_recent_folder(root_p);
                }
                self.tree = new_tree;
                self.persist_state();

                if let Some(c) = ctx {
                    self.start_watcher(c);
                } else {
                    self.watcher = None;
                    self.watcher_needs_start = true;
                }

                let note = if restored {
                    format!("Opened {} (restored workspace layout)", path.display())
                } else {
                    format!("Opened {}", path.display())
                };
                self.set_toast(ToastMessage::info(note));
            }
            Err(err) => {
                self.set_toast(ToastMessage::error(err));
            }
        }
    }

    fn jump_to_workspace_path(&mut self, path: &Path) {
        let Some(id) = self.tree.ensure_path_visible(path) else {
            self.set_toast(ToastMessage::error(format!(
                "Could not locate {}",
                path.display()
            )));
            return;
        };
        let is_dir = self.tree.get(id).is_some_and(|n| n.is_dir());
        if is_dir {
            if self.tree.get(id).is_some_and(|n| !n.expanded) {
                let _ = self.tree.toggle_directory(id);
            }
            layout_on_expand(&mut self.tree, id, self.settings.layout_mode);
        } else {
            if self.tree.get(id).is_some_and(|n| !n.is_editor_open()) {
                self.tree.open_file_editor(id);
            }
            layout_on_editor_toggle(&mut self.tree, id, self.settings.layout_mode);
        }
        self.selected_node = Some(id);
        self.focus_node(id);
    }

    fn handle_external_os_drop(&mut self, dropped_paths: Vec<PathBuf>, ctx: &egui::Context) {
        let Some(path) = dropped_paths.into_iter().next() else {
            return;
        };
        if path.is_dir() {
            self.request_workspace_switch(PendingSwitchTarget::OpenDir(path), Some(ctx));
            return;
        }
        if path.is_file() {
            if !self.tree.is_empty() && self.tree.ensure_path_visible(&path).is_some() {
                self.jump_to_workspace_path(&path);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                self.set_toast(ToastMessage::info(format!("Opened {name}")));
            } else if let Some(parent) = path.parent().map(Path::to_path_buf) {
                self.request_workspace_switch(
                    PendingSwitchTarget::OpenFileInParent {
                        dir: parent,
                        file: path,
                    },
                    Some(ctx),
                );
            }
        }
    }

    fn fit_view(&mut self, instant: bool) {
        if let Some(bounds) = compute_tree_bounds(&self.tree)
            && self.last_canvas_rect.width() > 60.0
            && self.last_canvas_rect.height() > 60.0
        {
            self.camera.fit_rect(bounds, self.last_canvas_rect, instant);
        }
    }

    fn focus_node(&mut self, id: NodeId) {
        if let Some(rect) = focus_world_rect_for_node(&self.tree, id) {
            let target_zoom = if self.tree.get(id).is_some_and(|n| n.is_editor_open()) {
                1.0
            } else {
                self.camera.zoom.clamp(0.85, 1.25)
            };
            self.camera.animate_to(rect.center().to_vec2(), target_zoom);
        }
    }

    fn update_search_matches(&mut self) {
        if self.search_query.trim().is_empty() {
            self.search_matches.clear();
            self.search_index = 0;
            return;
        }
        self.search_matches = self.tree.search_visible_nodes(&self.search_query);
        if self.search_matches.is_empty() || self.search_index >= self.search_matches.len() {
            self.search_index = 0;
        }
    }

    fn step_search(&mut self, forward: bool) {
        if self.search_matches.is_empty() {
            return;
        }
        let n = self.search_matches.len();
        self.search_index = if forward {
            (self.search_index + 1) % n
        } else {
            (self.search_index + n - 1) % n
        };
        if let Some(&target_id) = self.search_matches.get(self.search_index) {
            self.selected_node = Some(target_id);
            self.focus_node(target_id);
        }
    }

    fn save_single_file(&mut self, id: NodeId) {
        self.suppress_watcher();
        match self.tree.save_file(id) {
            Ok(name) => self.set_toast(ToastMessage::info(format!("Saved {name}"))),
            Err(err) => self.set_toast(ToastMessage::error(err)),
        }
    }

    fn save_all_files(&mut self) {
        self.suppress_watcher();
        let (saved, errors) = self.tree.save_all_dirty();
        if !errors.is_empty() {
            self.set_toast(ToastMessage::error(errors.join(" | ")));
        } else if !saved.is_empty() {
            self.set_toast(ToastMessage::info(format!(
                "Saved {} file(s): {}",
                saved.len(),
                saved.join(", ")
            )));
        }
    }

    fn open_new_file_dialog(&mut self, parent_dir: Option<NodeId>) {
        let Some(dir_id) =
            parent_dir.or_else(|| self.tree.target_dir_for_creation(self.selected_node))
        else {
            return;
        };
        let parent_label = self.tree.relative_path_display(dir_id);
        self.active_dialog = Some(ActiveDialog::NewFile {
            parent_dir: dir_id,
            parent_label,
            name: String::new(),
            error: None,
        });
    }

    fn open_new_folder_dialog(&mut self, parent_dir: Option<NodeId>) {
        let Some(dir_id) =
            parent_dir.or_else(|| self.tree.target_dir_for_creation(self.selected_node))
        else {
            return;
        };
        let parent_label = self.tree.relative_path_display(dir_id);
        self.active_dialog = Some(ActiveDialog::NewFolder {
            parent_dir: dir_id,
            parent_label,
            name: String::new(),
            error: None,
        });
    }

    fn save_focused_file(&mut self) {
        let target = self.maximized_editor.or(self.selected_node);
        if let Some(sel) = target
            && self
                .tree
                .get(sel)
                .is_some_and(|n| n.is_file() && n.editor.is_some())
        {
            if self.tree.get(sel).is_some_and(|n| n.is_dirty()) {
                self.save_single_file(sel);
            } else if let Some(name) = self.tree.get(sel).map(|n| n.name.clone()) {
                self.set_toast(ToastMessage::info(format!("{name} already saved")));
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn undo_focused_editor(&mut self) {
        if self.active_dialog.is_some() || self.palette.open {
            return;
        }
        let target = self.maximized_editor.or(self.selected_node);
        if let Some(sel) = target
            && let Some(ed) = self.tree.get_mut(sel).and_then(|n| n.editor.as_mut())
        {
            ed.undo();
        }
    }

    #[cfg(target_os = "macos")]
    fn redo_focused_editor(&mut self) {
        if self.active_dialog.is_some() || self.palette.open {
            return;
        }
        let target = self.maximized_editor.or(self.selected_node);
        if let Some(sel) = target
            && let Some(ed) = self.tree.get_mut(sel).and_then(|n| n.editor.as_mut())
        {
            ed.redo();
        }
    }

    fn open_quick_jump(&mut self) {
        if !self.tree.is_empty() {
            self.palette
                .open_for_workspace(self.tree.root_path.as_deref(), self.tree.show_hidden);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.active_dialog.is_some() || self.palette.open {
            return;
        }

        let wants_kb = ctx.egui_wants_keyboard_input();

        let (
            cmd_o,
            cmd_k_or_p,
            cmd_n,
            cmd_shift_n,
            cmd_s,
            cmd_shift_s,
            cmd_f,
            cmd_l,
            cmd_0,
            cmd_1,
            cmd_2,
            cmd_plus,
            cmd_minus,
            cmd_r,
            esc,
            key_v,
            key_h,
        ) = ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            let shift = i.modifiers.shift;
            (
                cmd && i.key_pressed(Key::O),
                cmd && (i.key_pressed(Key::K) || i.key_pressed(Key::P)),
                cmd && !shift && i.key_pressed(Key::N),
                cmd && shift && i.key_pressed(Key::N),
                cmd && !shift && i.key_pressed(Key::S),
                cmd && shift && i.key_pressed(Key::S),
                cmd && i.key_pressed(Key::F),
                cmd && i.key_pressed(Key::L),
                cmd && i.key_pressed(Key::Num0),
                cmd && i.key_pressed(Key::Num1),
                cmd && i.key_pressed(Key::Num2),
                cmd && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)),
                cmd && i.key_pressed(Key::Minus),
                (cmd && i.key_pressed(Key::R)) || i.key_pressed(Key::F5),
                i.key_pressed(Key::Escape),
                !wants_kb && !cmd && i.key_pressed(Key::V),
                !wants_kb && !cmd && i.key_pressed(Key::H),
            )
        });

        if cmd_o {
            self.open_folder_with_guard(Some(ctx));
        }
        if cmd_k_or_p {
            self.open_quick_jump();
        }
        if cmd_n {
            self.open_new_file_dialog(None);
        }
        if cmd_shift_n {
            self.open_new_folder_dialog(None);
        }
        if cmd_shift_s {
            self.save_all_files();
        } else if cmd_s {
            self.save_focused_file();
        }
        if cmd_f {
            let target = self.maximized_editor.or(self.selected_node);
            if wants_kb
                && let Some(sel) = target
                && let Some(ed) = self.tree.get_mut(sel).and_then(|n| n.editor.as_mut())
            {
                ed.find_open = true;
                return;
            }
            self.focus_search = true;
        }
        if cmd_l {
            layout_tree_animated(&mut self.tree, self.settings.layout_mode, true);
            self.fit_view(false);
            self.set_toast(ToastMessage::info("Re-packed tree layout"));
        }
        if cmd_0 {
            self.fit_view(false);
        }
        if cmd_1 && self.settings.layout_mode != LayoutMode::Radial {
            self.settings.layout_mode = LayoutMode::Radial;
            layout_tree_animated(&mut self.tree, LayoutMode::Radial, true);
            self.fit_view(false);
            self.persist_state();
        }
        if cmd_2 && self.settings.layout_mode != LayoutMode::LeftToRight {
            self.settings.layout_mode = LayoutMode::LeftToRight;
            layout_tree_animated(&mut self.tree, LayoutMode::LeftToRight, true);
            self.fit_view(false);
            self.persist_state();
        }
        if cmd_plus {
            self.camera
                .zoom_at(self.last_canvas_rect, self.last_canvas_rect.center(), 1.18);
        }
        if cmd_minus {
            self.camera.zoom_at(
                self.last_canvas_rect,
                self.last_canvas_rect.center(),
                1.0 / 1.18,
            );
        }
        if cmd_r {
            self.refresh_workspace(false);
        }
        if key_v {
            self.settings.tool = CanvasTool::Select;
        }
        if key_h {
            self.settings.tool = CanvasTool::Pan;
        }
        if esc {
            if self.maximized_editor.is_some() {
                self.maximized_editor = None;
            } else if !self.search_query.is_empty() && !wants_kb {
                self.search_query.clear();
                self.search_matches.clear();
            } else if self.ext_filter.is_some() && !wants_kb {
                self.ext_filter = None;
            }
        }
    }

    fn refresh_workspace(&mut self, from_watcher: bool) {
        let visible_before = self.tree.visible_nodes().len();
        match self.tree.refresh_from_disk() {
            Ok(added) => {
                self.palette.invalidate_index();
                self.highlighter.clear_cache();
                if let Some(max_id) = self.maximized_editor
                    && self.tree.get(max_id).is_none()
                {
                    self.maximized_editor = None;
                }
                let visible_after = self.tree.visible_nodes().len();
                if added > 0 || visible_after != visible_before {
                    layout_tree_animated(&mut self.tree, self.settings.layout_mode, false);
                }
                if from_watcher {
                    let msg = if added > 0 {
                        format!("Synced external changes ({added} new)")
                    } else {
                        "Synced external changes".to_owned()
                    };
                    self.set_toast(ToastMessage::info(msg));
                } else {
                    self.set_toast(ToastMessage::info(format!(
                        "Refreshed workspace ({added} new item(s))"
                    )));
                }
            }
            Err(err) => {
                if !from_watcher {
                    self.set_toast(ToastMessage::error(err));
                }
            }
        }
    }

    fn handle_toolbar_actions(&mut self, ctx: Option<&egui::Context>, actions: Vec<ToolbarAction>) {
        for action in actions {
            match action {
                ToolbarAction::OpenFolder => self.open_folder_with_guard(ctx),
                ToolbarAction::OpenRecentFolder(path) => {
                    self.request_workspace_switch(PendingSwitchTarget::OpenDir(path), ctx);
                }
                ToolbarAction::OpenQuickJump => self.open_quick_jump(),
                ToolbarAction::SetExtFilter(ext) => {
                    self.ext_filter = ext;
                }
                ToolbarAction::RequestNewFile => self.open_new_file_dialog(None),
                ToolbarAction::RequestNewFolder => self.open_new_folder_dialog(None),
                ToolbarAction::SaveAll => self.save_all_files(),
                ToolbarAction::Refresh => self.refresh_workspace(false),
                ToolbarAction::SetTool(tool) => self.settings.tool = tool,
                ToolbarAction::SetLayout(mode) => {
                    if self.settings.layout_mode != mode {
                        self.settings.layout_mode = mode;
                        layout_tree_animated(&mut self.tree, mode, true);
                        self.fit_view(false);
                        self.persist_state();
                    }
                }
                ToolbarAction::AutoLayout => {
                    layout_tree_animated(&mut self.tree, self.settings.layout_mode, true);
                    self.fit_view(false);
                }
                ToolbarAction::FitView => self.fit_view(false),
                ToolbarAction::ZoomStep(factor) => {
                    self.camera.zoom_at(
                        self.last_canvas_rect,
                        self.last_canvas_rect.center(),
                        factor,
                    );
                }
                ToolbarAction::ResetZoom => {
                    self.camera.animate_to(self.camera.center, 1.0);
                }
                ToolbarAction::ToggleGrid => {
                    self.settings.show_grid = !self.settings.show_grid;
                    self.persist_state();
                }
                ToolbarAction::ExpandAllEditors => {
                    let count = self.tree.expand_all_visible_editors(16);
                    layout_tree_animated(&mut self.tree, self.settings.layout_mode, false);
                    self.fit_view(false);
                    self.set_toast(ToastMessage::info(format!(
                        "Opened {count} file editor rectangle(s)"
                    )));
                }
                ToolbarAction::CollapseAllEditors => {
                    self.maximized_editor = None;
                    self.tree.collapse_all_editors();
                    layout_tree_animated(&mut self.tree, self.settings.layout_mode, false);
                    self.fit_view(false);
                }
                ToolbarAction::ExpandAllFolders => {
                    if let Some(root) = self.tree.root_id {
                        let dirs = self.tree.expand_all_dirs(root);
                        layout_tree_animated(&mut self.tree, self.settings.layout_mode, true);
                        self.fit_view(false);
                        self.set_toast(ToastMessage::info(format!(
                            "Expanded all {dirs} folder(s) ({} visible nodes)",
                            self.tree.visible_nodes().len()
                        )));
                    }
                }
                ToolbarAction::CollapseAllFolders => {
                    if let Some(root) = self.tree.root_id {
                        self.tree.collapse_subtree_dirs(root, true);
                        layout_tree_animated(&mut self.tree, self.settings.layout_mode, true);
                        self.fit_view(false);
                    }
                }
                ToolbarAction::SearchPrev => self.step_search(false),
                ToolbarAction::SearchNext => self.step_search(true),
                ToolbarAction::ToggleSyntax => {
                    self.settings.syntax_highlighting = !self.settings.syntax_highlighting;
                    self.persist_state();
                }
                ToolbarAction::ToggleLineNumbers => {
                    self.settings.show_line_numbers = !self.settings.show_line_numbers;
                    self.persist_state();
                }
                ToolbarAction::AdjustFontSize(delta) => {
                    self.settings.base_font_size =
                        (self.settings.base_font_size + delta).clamp(9.0, 24.0);
                    self.persist_state();
                }
                ToolbarAction::ToggleMinimap => {
                    self.settings.show_minimap = !self.settings.show_minimap;
                    self.persist_state();
                }
                ToolbarAction::ToggleShowHidden => {
                    let next_hidden = !self.tree.show_hidden;
                    self.tree.show_hidden = next_hidden;
                    if let Some(w) = &self.watcher {
                        w.set_show_hidden(next_hidden);
                    }
                    self.palette.invalidate_index();
                    if let Some(root_path) = self.tree.root_path.clone() {
                        if self.tree.dirty_file_count() == 0 {
                            self.open_directory_path(root_path, Some(next_hidden), ctx);
                        } else {
                            self.refresh_workspace(false);
                        }
                    }
                }
                ToolbarAction::ToggleTheme => {
                    self.settings.theme_mode.toggle();
                    self.highlighter.clear_cache();
                    self.persist_state();
                }
            }
        }
    }

    fn handle_canvas_actions(&mut self, ctx: &egui::Context, actions: Vec<CanvasAction>) {
        for action in actions {
            match action {
                CanvasAction::SelectNode(id) => {
                    self.selected_node = id;
                }
                CanvasAction::ToggleDirectory(dir_id) => match self.tree.toggle_directory(dir_id) {
                    Ok(now_expanded) => {
                        if now_expanded {
                            layout_on_expand(&mut self.tree, dir_id, self.settings.layout_mode);
                        } else {
                            layout_tree_with_options(
                                &mut self.tree,
                                self.settings.layout_mode,
                                false,
                                Some(dir_id),
                                true,
                            );
                        }
                    }
                    Err(err) => self.set_toast(ToastMessage::error(err)),
                },
                CanvasAction::ToggleFileEditor(file_id) => {
                    match self.tree.toggle_file_editor(file_id) {
                        Ok(now_open) => {
                            if !now_open && self.maximized_editor == Some(file_id) {
                                self.maximized_editor = None;
                            }
                            layout_on_editor_toggle(
                                &mut self.tree,
                                file_id,
                                self.settings.layout_mode,
                            );
                            if now_open {
                                self.selected_node = Some(file_id);
                            }
                        }
                        Err(err) => self.set_toast(ToastMessage::error(err)),
                    }
                }
                CanvasAction::SaveFile(file_id) => self.save_single_file(file_id),
                CanvasAction::RevertFile(file_id) => match self.tree.revert_file(file_id) {
                    Ok(name) => self.set_toast(ToastMessage::info(format!("Reverted {name}"))),
                    Err(err) => self.set_toast(ToastMessage::error(err)),
                },
                CanvasAction::CloseEditor(file_id) => {
                    if self.maximized_editor == Some(file_id) {
                        self.maximized_editor = None;
                    }
                    if let Some(node) = self.tree.get_mut(file_id) {
                        node.expanded = false;
                    }
                    layout_on_editor_toggle(&mut self.tree, file_id, self.settings.layout_mode);
                }
                CanvasAction::ToggleMaximizeEditor(file_id) => {
                    if self.maximized_editor == Some(file_id) {
                        self.maximized_editor = None;
                    } else {
                        self.tree.open_file_editor(file_id);
                        self.selected_node = Some(file_id);
                        self.maximized_editor = Some(file_id);
                    }
                }
                CanvasAction::FocusOpenEditor(file_id) => {
                    self.selected_node = Some(file_id);
                    self.focus_node(file_id);
                }
                CanvasAction::MoveNodeToDir {
                    node_id,
                    target_dir_id,
                } => {
                    self.suppress_watcher();
                    match self.tree.move_node(node_id, target_dir_id) {
                        Ok((name, dir_name)) => {
                            self.palette.invalidate_index();
                            self.highlighter.clear_cache();
                            layout_tree_with_options(
                                &mut self.tree,
                                self.settings.layout_mode,
                                false,
                                Some(target_dir_id),
                                true,
                            );
                            self.selected_node = Some(node_id);
                            self.set_toast(ToastMessage::info(format!(
                                "Moved {name} -> {dir_name}/"
                            )));
                        }
                        Err(err) => self.set_toast(ToastMessage::error(err)),
                    }
                }
                CanvasAction::RequestNewFileIn(dir_id) => {
                    self.open_new_file_dialog(Some(dir_id));
                }
                CanvasAction::RequestNewFolderIn(dir_id) => {
                    self.open_new_folder_dialog(Some(dir_id));
                }
                CanvasAction::RequestRename(node_id) => {
                    if let Some(name) = self.tree.get(node_id).map(|n| n.name.clone()) {
                        self.active_dialog = Some(ActiveDialog::Rename {
                            node_id,
                            old_name: name.clone(),
                            new_name: name,
                            error: None,
                        });
                    }
                }
                CanvasAction::RequestDelete(node_id) => {
                    if let Some(node) = self.tree.get(node_id) {
                        self.active_dialog = Some(ActiveDialog::ConfirmDelete {
                            node_id,
                            name: node.name.clone(),
                            is_dir: node.is_dir(),
                        });
                    }
                }
                CanvasAction::ExpandSubtreeDirs(dir_id) => {
                    let dirs = self.tree.expand_all_dirs(dir_id);
                    layout_tree_with_options(
                        &mut self.tree,
                        self.settings.layout_mode,
                        false,
                        Some(dir_id),
                        true,
                    );
                    self.fit_view(false);
                    self.set_toast(ToastMessage::info(format!(
                        "Expanded {dirs} folder(s) in branch"
                    )));
                }
                CanvasAction::CollapseSubtreeDirs(dir_id) => {
                    self.tree.collapse_subtree_dirs(dir_id, false);
                    layout_tree_with_options(
                        &mut self.tree,
                        self.settings.layout_mode,
                        false,
                        Some(dir_id),
                        true,
                    );
                }
                CanvasAction::ExpandEditorsInDir(dir_id) => {
                    let count = self.tree.expand_editors_in_dir(dir_id);
                    layout_tree_with_options(
                        &mut self.tree,
                        self.settings.layout_mode,
                        false,
                        Some(dir_id),
                        true,
                    );
                    self.set_toast(ToastMessage::info(format!("Opened {count} editor(s)")));
                }
                CanvasAction::FocusAndZoomNode(node_id) => {
                    self.selected_node = Some(node_id);
                    self.focus_node(node_id);
                }
                CanvasAction::CopyRelativePath(node_id) => {
                    let rel = self.tree.relative_path_display(node_id);
                    ctx.copy_text(rel.clone());
                    self.set_toast(ToastMessage::info(format!("Copied path: {rel}")));
                }
                CanvasAction::OpenFolderDialog => self.open_folder_with_guard(Some(ctx)),
                CanvasAction::OpenRecentFolder(path) => {
                    self.request_workspace_switch(PendingSwitchTarget::OpenDir(path), Some(ctx));
                }
            }
        }
    }

    fn handle_dialog_outcome(&mut self, outcome: DialogOutcome, ctx: &egui::Context) {
        match outcome {
            DialogOutcome::CreateFile { parent_dir, name } => {
                self.suppress_watcher();
                match self.tree.create_file(parent_dir, &name) {
                    Ok(new_id) => {
                        self.active_dialog = None;
                        self.palette.invalidate_index();
                        self.selected_node = Some(new_id);
                        layout_tree_animated(&mut self.tree, self.settings.layout_mode, false);
                        self.focus_node(new_id);
                        self.set_toast(ToastMessage::info(format!("Created file {name}")));
                    }
                    Err(err) => {
                        if let Some(ActiveDialog::NewFile { error, .. }) = &mut self.active_dialog {
                            *error = Some(err);
                        }
                    }
                }
            }
            DialogOutcome::CreateFolder { parent_dir, name } => {
                self.suppress_watcher();
                match self.tree.create_directory(parent_dir, &name) {
                    Ok(new_id) => {
                        self.active_dialog = None;
                        self.palette.invalidate_index();
                        self.selected_node = Some(new_id);
                        layout_tree_animated(&mut self.tree, self.settings.layout_mode, false);
                        self.focus_node(new_id);
                        self.set_toast(ToastMessage::info(format!("Created folder {name}")));
                    }
                    Err(err) => {
                        if let Some(ActiveDialog::NewFolder { error, .. }) = &mut self.active_dialog
                        {
                            *error = Some(err);
                        }
                    }
                }
            }
            DialogOutcome::RenameNode { node_id, new_name } => {
                self.suppress_watcher();
                match self.tree.rename_node(node_id, &new_name) {
                    Ok(final_name) => {
                        self.active_dialog = None;
                        self.palette.invalidate_index();
                        self.highlighter.clear_cache();
                        self.set_toast(ToastMessage::info(format!("Renamed to {final_name}")));
                    }
                    Err(err) => {
                        if let Some(ActiveDialog::Rename { error, .. }) = &mut self.active_dialog {
                            *error = Some(err);
                        }
                    }
                }
            }
            DialogOutcome::DeleteNode { node_id } => {
                self.suppress_watcher();
                match self.tree.delete_node(node_id) {
                    Ok(name) => {
                        if self.maximized_editor == Some(node_id) {
                            self.maximized_editor = None;
                        }
                        if self.selected_node == Some(node_id) {
                            self.selected_node = self.tree.root_id;
                        }
                        self.palette.invalidate_index();
                        layout_tree_animated(&mut self.tree, self.settings.layout_mode, false);
                        self.set_toast(ToastMessage::info(format!("Deleted {name}")));
                    }
                    Err(err) => self.set_toast(ToastMessage::error(err)),
                }
            }
            DialogOutcome::ProceedSwitch { save_first } => {
                if save_first {
                    self.save_all_files();
                }
                let target = self
                    .pending_switch
                    .take()
                    .unwrap_or(PendingSwitchTarget::PickFolder);
                self.execute_workspace_switch(target, Some(ctx));
            }
        }
    }

    fn sync_window_title(&mut self, ctx: &egui::Context) {
        let dirty = self.tree.dirty_file_count();
        let title = match self
            .tree
            .root_id
            .and_then(|id| self.tree.get(id))
            .map(|n| n.name.as_str())
        {
            Some(workspace) if dirty > 0 => format!("SwiftView — {workspace} • {dirty} unsaved"),
            Some(workspace) => format!("SwiftView — {workspace}"),
            None => "SwiftView".to_owned(),
        };

        if title != self.last_window_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_window_title = title;
        }
    }
}

impl eframe::App for SwiftViewApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        if !self.fonts_installed {
            self.settings.has_bold_font = install_bold_font(&ctx);
            self.fonts_installed = true;
        }

        if self.watcher_needs_start && self.tree.root_path.is_some() {
            self.start_watcher(&ctx);
        }

        // Auto-sync external filesystem changes from live recursive watcher
        if self
            .watcher
            .as_ref()
            .is_some_and(WorkspaceWatcher::poll_ready)
        {
            self.refresh_workspace(true);
        }

        // Handle OS Finder/Explorer drag-and-drop onto SwiftView window
        let (os_files_hovering, dropped_paths) = ctx.input(|i| {
            (
                !i.raw.hovered_files.is_empty(),
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .collect::<Vec<_>>(),
            )
        });
        if !dropped_paths.is_empty() {
            self.handle_external_os_drop(dropped_paths, &ctx);
        }

        #[cfg(target_os = "macos")]
        {
            if !self.macos_menu_installed {
                macos_menu::install(&ctx);
                self.macos_menu_installed = true;
            }
            let menu_cmds = macos_menu::drain_commands();
            let mut forwarded = Vec::new();
            for cmd in menu_cmds {
                match cmd {
                    MacMenuCommand::Toolbar(act) => forwarded.push(act),
                    MacMenuCommand::SaveFocusedFile => self.save_focused_file(),
                    MacMenuCommand::FocusSearch => self.focus_search = true,
                    MacMenuCommand::UndoFocusedEditor => self.undo_focused_editor(),
                    MacMenuCommand::RedoFocusedEditor => self.redo_focused_editor(),
                }
            }
            if !forwarded.is_empty() {
                self.handle_toolbar_actions(Some(&ctx), forwarded);
            }
        }

        if self.theme_applied != Some(self.settings.theme_mode) {
            apply_egui_theme(&ctx, self.settings.theme_mode);
            self.theme_applied = Some(self.settings.theme_mode);
        }

        // Advance silky spring physics for nodes & bubbles
        let dt = ctx.input(|i| i.stable_dt);
        if self.tree.step_springs(dt) {
            ctx.request_repaint();
        }

        self.sync_window_title(&ctx);
        self.handle_shortcuts(&ctx);

        // Expire old toast smoothly
        if self.toast.as_ref().is_some_and(ToastMessage::is_expired) {
            self.toast = None;
        }

        // 1. Top Toolbar
        let available_exts = self.tree.available_extensions();
        if let Some(active) = &self.ext_filter
            && !available_exts.contains(active)
        {
            self.ext_filter = None;
        }
        let prev_query = self.search_query.clone();
        let toolbar_actions = render_top_toolbar(
            ui,
            &self.tree,
            &self.camera,
            &self.settings,
            &self.storage.recent_folders,
            &available_exts,
            self.ext_filter.as_deref(),
            &mut self.search_query,
            self.search_matches.len(),
            self.search_index,
            &mut self.focus_search,
        );
        if self.search_query != prev_query {
            self.update_search_matches();
            if let Some(&first_id) = self.search_matches.first() {
                self.search_index = 0;
                self.selected_node = Some(first_id);
                self.focus_node(first_id);
            }
        }
        self.handle_toolbar_actions(Some(&ctx), toolbar_actions);

        // 2. Bottom Status Bar
        let mut status_open_folder = false;
        render_status_bar(
            ui,
            &self.tree,
            self.selected_node,
            &self.settings,
            self.toast.as_ref(),
            &mut status_open_folder,
        );
        if status_open_folder {
            self.open_folder_with_guard(Some(&ctx));
        }

        // 3. Central Infinite Dotted Canvas
        let active_search_match = self.search_matches.get(self.search_index).copied();
        let mut canvas_actions = Vec::new();
        let mut canvas_rect = self.last_canvas_rect;

        egui::CentralPanel::no_frame().show(ui, |ui| {
            let (rect, acts) = render_canvas(
                ui,
                &mut self.tree,
                &mut self.camera,
                &mut self.highlighter,
                self.selected_node,
                &self.search_query,
                &self.search_matches,
                active_search_match,
                &self.storage.recent_folders,
                self.ext_filter.as_deref(),
                self.maximized_editor,
                os_files_hovering,
                &self.settings,
            );
            canvas_rect = rect;
            canvas_actions = acts;
        });

        self.last_canvas_rect = canvas_rect;
        if self.needs_initial_fit && canvas_rect.width() > 60.0 && canvas_rect.height() > 60.0 {
            self.fit_view(true);
            self.needs_initial_fit = false;
        }

        self.handle_canvas_actions(&ctx, canvas_actions);

        // 4. Quick-Jump Fuzzy Palette Overlay
        if let Some(chosen_path) = self.palette.show(&ctx, self.settings.theme_mode) {
            self.jump_to_workspace_path(&chosen_path);
        }

        // 5. Modal Dialogs
        if let Some(outcome) =
            render_active_dialog(&ctx, &mut self.active_dialog, self.settings.theme_mode)
        {
            self.handle_dialog_outcome(outcome, &ctx);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_state();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolbar::ToolbarAction;

    impl SwiftViewApp {
        fn render_frame_for_test(&mut self, ctx: &egui::Context) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(1360.0, 860.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                // Mirror eframe::App::ui without requiring a native window
                if self.theme_applied != Some(self.settings.theme_mode) {
                    apply_egui_theme(ui.ctx(), self.settings.theme_mode);
                    self.theme_applied = Some(self.settings.theme_mode);
                }

                let available_exts = self.tree.available_extensions();
                let toolbar_actions = render_top_toolbar(
                    ui,
                    &self.tree,
                    &self.camera,
                    &self.settings,
                    &self.storage.recent_folders,
                    &available_exts,
                    self.ext_filter.as_deref(),
                    &mut self.search_query,
                    self.search_matches.len(),
                    self.search_index,
                    &mut self.focus_search,
                );
                self.handle_toolbar_actions(None, toolbar_actions);

                let mut open_clicked = false;
                render_status_bar(
                    ui,
                    &self.tree,
                    self.selected_node,
                    &self.settings,
                    self.toast.as_ref(),
                    &mut open_clicked,
                );

                let active_match = self.search_matches.get(self.search_index).copied();
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    let (rect, acts) = render_canvas(
                        ui,
                        &mut self.tree,
                        &mut self.camera,
                        &mut self.highlighter,
                        self.selected_node,
                        &self.search_query,
                        &self.search_matches,
                        active_match,
                        &self.storage.recent_folders,
                        self.ext_filter.as_deref(),
                        self.maximized_editor,
                        false,
                        &self.settings,
                    );
                    self.last_canvas_rect = rect;
                    if self.needs_initial_fit {
                        self.fit_view(true);
                        self.needs_initial_fit = false;
                    }
                    self.handle_canvas_actions(ui.ctx(), acts);
                });

                let _ = self.palette.show(ui.ctx(), self.settings.theme_mode);
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn headless_ui_renders_all_modes_cleanly() {
        let ctx = egui::Context::default();

        // Empty welcome state renders cleanly
        let mut empty_app = SwiftViewApp::new(None);
        empty_app.render_frame_for_test(&ctx);
        assert!(empty_app.tree.is_empty());

        // Real directory workspace renders cleanly across layouts, themes, search,
        // quick-jump palette, extension filter, maximized focus editor, and zoom
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("Sim")).unwrap();
        std::fs::write(tmp.path().join("Sim/Sim.rs"), "pub fn tick() {}\n").unwrap();
        std::fs::write(tmp.path().join("Sim/Lib.rs"), "pub mod sim;\n").unwrap();
        std::fs::write(tmp.path().join("README.md"), "# Project\n").unwrap();

        let mut app = SwiftViewApp::new(Some(tmp.path().to_path_buf()));
        let root = app.tree.root_id.unwrap();
        let sim_id = app.tree.get(root).unwrap().children[0];
        app.tree.toggle_directory(sim_id).unwrap();
        layout_tree(&mut app.tree, LayoutMode::Radial, true);

        // Frame 1: Dark Radial mode + extension filter
        app.ext_filter = Some("rs".to_owned());
        app.render_frame_for_test(&ctx);
        assert!(!app.needs_initial_fit);

        // Open quick-jump palette and verify it renders cleanly
        app.open_quick_jump();
        app.render_frame_for_test(&ctx);
        app.palette.open = false;

        // Expand all editors, switch to Left-to-Right Tree, toggle Light mode, search
        app.handle_toolbar_actions(
            None,
            vec![
                ToolbarAction::ExpandAllEditors,
                ToolbarAction::SetLayout(LayoutMode::LeftToRight),
                ToolbarAction::ToggleTheme,
            ],
        );
        app.search_query = "Sim".to_owned();
        app.update_search_matches();
        assert!(!app.search_matches.is_empty());
        app.render_frame_for_test(&ctx);

        // Maximize one editor and verify full-canvas distraction-free mode renders cleanly
        let first_open = app.tree.open_editor_ids()[0];
        app.maximized_editor = Some(first_open);
        app.render_frame_for_test(&ctx);
        app.maximized_editor = None;

        // Zoom out below preview threshold and verify zoomed-out preview rendering
        app.camera.zoom = 0.35;
        app.render_frame_for_test(&ctx);

        // Collapse all editors and return to Dark Radial
        app.handle_toolbar_actions(
            None,
            vec![
                ToolbarAction::CollapseAllEditors,
                ToolbarAction::SetLayout(LayoutMode::Radial),
                ToolbarAction::ToggleTheme,
            ],
        );
        app.render_frame_for_test(&ctx);
        assert_eq!(app.tree.open_editor_count(), 0);
    }
}
