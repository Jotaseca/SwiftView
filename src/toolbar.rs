use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, RichText, Stroke,
    TextEdit, Ui, Vec2,
};

use crate::canvas::{Camera, CanvasSettings, CanvasTool, MAX_ZOOM, MIN_ZOOM};
use crate::layout::LayoutMode;
use crate::theme::{Palette, ThemeMode};
use crate::tree::{FileTree, NodeId};

/// Actions triggered from the top toolbar or modal dialogs.
#[derive(Debug, Clone)]
pub enum ToolbarAction {
    OpenFolder,
    OpenRecentFolder(PathBuf),
    OpenQuickJump,
    SetExtFilter(Option<String>),
    RequestNewFile,
    RequestNewFolder,
    SaveAll,
    Refresh,
    SetTool(CanvasTool),
    SetLayout(LayoutMode),
    AutoLayout,
    FitView,
    ZoomStep(f32),
    ResetZoom,
    ToggleGrid,
    ExpandAllEditors,
    CollapseAllEditors,
    ExpandAllFolders,
    CollapseAllFolders,
    SearchPrev,
    SearchNext,
    ToggleSyntax,
    ToggleLineNumbers,
    AdjustFontSize(f32),
    ToggleMinimap,
    ToggleShowHidden,
    ToggleTheme,
}

/// Active modal dialog state.
#[derive(Debug, Clone)]
pub enum ActiveDialog {
    NewFile {
        parent_dir: NodeId,
        parent_label: String,
        name: String,
        error: Option<String>,
    },
    NewFolder {
        parent_dir: NodeId,
        parent_label: String,
        name: String,
        error: Option<String>,
    },
    Rename {
        node_id: NodeId,
        old_name: String,
        new_name: String,
        error: Option<String>,
    },
    ConfirmDelete {
        node_id: NodeId,
        name: String,
        is_dir: bool,
    },
    ConfirmUnsavedBeforeSwitch {
        dirty_count: usize,
    },
}

/// Result returned when a modal dialog is confirmed.
#[derive(Debug, Clone)]
pub enum DialogOutcome {
    CreateFile { parent_dir: NodeId, name: String },
    CreateFolder { parent_dir: NodeId, name: String },
    RenameNode { node_id: NodeId, new_name: String },
    DeleteNode { node_id: NodeId },
    ProceedSwitch { save_first: bool },
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub text: String,
    pub is_error: bool,
    pub created_at: Instant,
}

impl ToastMessage {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
            created_at: Instant::now(),
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
            created_at: Instant::now(),
        }
    }

    pub fn is_expired(&self) -> bool {
        self.created_at.elapsed() > Duration::from_secs(4)
    }
}

/// Render the top toolbar with grouped File, Canvas, Layout, Search, and Editor tools.
#[allow(clippy::too_many_arguments)]
pub fn render_top_toolbar(
    ui: &mut Ui,
    tree: &FileTree,
    camera: &Camera,
    settings: &CanvasSettings,
    recent_folders: &[PathBuf],
    available_exts: &[String],
    active_ext_filter: Option<&str>,
    search_query: &mut String,
    search_match_count: usize,
    search_index: usize,
    focus_search: &mut bool,
) -> Vec<ToolbarAction> {
    let mut actions = Vec::new();
    let pal = Palette::for_mode(settings.theme_mode);
    let dirty_count = tree.dirty_file_count();
    let has_workspace = !tree.is_empty();

    let frame = Frame::NONE
        .fill(pal.toolbar_bg)
        .inner_margin(Margin::symmetric(8, 5))
        .stroke(Stroke::new(1.0, pal.toolbar_border));

    egui::Panel::top("swiftview_top_toolbar")
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                ui.spacing_mut().button_padding = Vec2::new(6.0, 3.0);

                // Vector brand mark (3-node mini tree) + SwiftView title
                let (icon_rect, _) =
                    ui.allocate_exact_size(Vec2::new(16.0, 16.0), egui::Sense::hover());
                let ip = ui.painter();
                let root_pt = egui::Pos2::new(icon_rect.min.x + 3.5, icon_rect.center().y);
                let top_pt = egui::Pos2::new(icon_rect.max.x - 3.0, icon_rect.min.y + 3.5);
                let bot_pt = egui::Pos2::new(icon_rect.max.x - 3.0, icon_rect.max.y - 3.5);
                ip.line_segment([root_pt, top_pt], Stroke::new(1.4, pal.accent));
                ip.line_segment([root_pt, bot_pt], Stroke::new(1.4, pal.accent));
                ip.circle_filled(root_pt, 2.4, pal.accent);
                ip.circle_filled(top_pt, 2.1, pal.dir_text);
                ip.circle_filled(bot_pt, 2.1, pal.dir_text);

                ui.label(
                    RichText::new("SwiftView")
                        .strong()
                        .size(13.5)
                        .color(pal.accent),
                );
                ui.separator();

                // ── File Operations ──
                if toolbar_btn(ui, "Open", false, pal)
                    .on_hover_text("Open a folder on disk (Cmd/Ctrl+O)")
                    .clicked()
                {
                    actions.push(ToolbarAction::OpenFolder);
                }

                if !recent_folders.is_empty() {
                    ui.menu_button(
                        RichText::new("Recent").size(11.5).color(pal.dir_text),
                        |ui| {
                            ui.set_min_width(220.0);
                            for folder in recent_folders.iter().take(10) {
                                let label = folder
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| folder.display().to_string());
                                let full = folder.display().to_string();
                                if ui
                                    .button(RichText::new(label).strong())
                                    .on_hover_text(full)
                                    .clicked()
                                {
                                    actions.push(ToolbarAction::OpenRecentFolder(folder.clone()));
                                    ui.close();
                                }
                            }
                        },
                    );
                }

                if ui
                    .add_enabled(has_workspace, make_btn("+ File", false, pal))
                    .on_hover_text("Create a new file in the selected or root folder")
                    .clicked()
                {
                    actions.push(ToolbarAction::RequestNewFile);
                }

                if ui
                    .add_enabled(has_workspace, make_btn("+ Dir", false, pal))
                    .on_hover_text("Create a new folder in the selected or root folder")
                    .clicked()
                {
                    actions.push(ToolbarAction::RequestNewFolder);
                }

                let save_label = if dirty_count > 0 {
                    format!("Save ({dirty_count})")
                } else {
                    "Save All".to_owned()
                };
                let save_btn = if dirty_count > 0 {
                    egui::Button::new(
                        RichText::new(save_label)
                            .size(11.5)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(pal.save_accent)
                    .corner_radius(CornerRadius::same(5))
                } else {
                    make_btn(&save_label, false, pal)
                };
                if ui
                    .add_enabled(dirty_count > 0, save_btn)
                    .on_hover_text("Save all modified files (Cmd/Ctrl+Shift+S)")
                    .clicked()
                {
                    actions.push(ToolbarAction::SaveAll);
                }

                if ui
                    .add_enabled(has_workspace, make_btn("Refresh", false, pal))
                    .on_hover_text("Refresh directory tree from disk (Cmd/Ctrl+R / F5)")
                    .clicked()
                {
                    actions.push(ToolbarAction::Refresh);
                }

                ui.separator();

                // ── Canvas & Layout Tools ──
                if toolbar_btn(ui, "Select", settings.tool == CanvasTool::Select, pal)
                    .on_hover_text("Select & drag nodes / edit files (V)")
                    .clicked()
                {
                    actions.push(ToolbarAction::SetTool(CanvasTool::Select));
                }
                if toolbar_btn(ui, "Pan", settings.tool == CanvasTool::Pan, pal)
                    .on_hover_text("Pan canvas by dragging anywhere (H, or hold Space)")
                    .clicked()
                {
                    actions.push(ToolbarAction::SetTool(CanvasTool::Pan));
                }

                ui.separator();

                if toolbar_btn(
                    ui,
                    "Radial",
                    settings.layout_mode == LayoutMode::Radial,
                    pal,
                )
                .on_hover_text("Compact 2D radial subtree packing")
                .clicked()
                {
                    actions.push(ToolbarAction::SetLayout(LayoutMode::Radial));
                }
                if toolbar_btn(
                    ui,
                    "Tree",
                    settings.layout_mode == LayoutMode::LeftToRight,
                    pal,
                )
                .on_hover_text("Compact left-to-right hierarchical tree")
                .clicked()
                {
                    actions.push(ToolbarAction::SetLayout(LayoutMode::LeftToRight));
                }

                if ui
                    .add_enabled(has_workspace, make_btn("Pack", false, pal))
                    .on_hover_text("Re-pack all nodes cleanly (Cmd/Ctrl+L)")
                    .clicked()
                {
                    actions.push(ToolbarAction::AutoLayout);
                }

                if ui
                    .add_enabled(has_workspace, make_btn("Fit", false, pal))
                    .on_hover_text("Fit entire visible tree in view (Cmd/Ctrl+0)")
                    .clicked()
                {
                    actions.push(ToolbarAction::FitView);
                }

                // Zoom controls
                if ui
                    .add_enabled(camera.zoom > MIN_ZOOM + 0.01, make_btn("-", false, pal))
                    .on_hover_text("Zoom out (Cmd/Ctrl+-)")
                    .clicked()
                {
                    actions.push(ToolbarAction::ZoomStep(1.0 / 1.18));
                }
                let zoom_pct = format!("{}%", (camera.zoom * 100.0).round() as i32);
                if toolbar_btn(ui, &zoom_pct, false, pal)
                    .on_hover_text("Click to reset zoom to 100%")
                    .clicked()
                {
                    actions.push(ToolbarAction::ResetZoom);
                }
                if ui
                    .add_enabled(camera.zoom < MAX_ZOOM - 0.01, make_btn("+", false, pal))
                    .on_hover_text("Zoom in (Cmd/Ctrl+=)")
                    .clicked()
                {
                    actions.push(ToolbarAction::ZoomStep(1.18));
                }

                if toolbar_btn(ui, "Grid", settings.show_grid, pal)
                    .on_hover_text("Toggle dotted background grid")
                    .clicked()
                {
                    actions.push(ToolbarAction::ToggleGrid);
                }

                // Bulk Expand/Collapse dropdown menu
                ui.menu_button(
                    RichText::new("Nodes").size(11.5).color(pal.dir_text),
                    |ui| {
                        ui.set_min_width(175.0);
                        if ui.button("Expand All Visible Editors").clicked() {
                            actions.push(ToolbarAction::ExpandAllEditors);
                            ui.close();
                        }
                        if ui.button("Collapse All Editors").clicked() {
                            actions.push(ToolbarAction::CollapseAllEditors);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Expand All Folders").clicked() {
                            actions.push(ToolbarAction::ExpandAllFolders);
                            ui.close();
                        }
                        if ui.button("Collapse All Folders").clicked() {
                            actions.push(ToolbarAction::CollapseAllFolders);
                            ui.close();
                        }
                    },
                );

                ui.separator();

                // ── Quick-Jump, Search & Extension Filter ──
                if ui
                    .add_enabled(has_workspace, make_btn("Jump", false, pal))
                    .on_hover_text("Quick-Jump fuzzy file finder (Cmd/Ctrl+K or Cmd/Ctrl+P)")
                    .clicked()
                {
                    actions.push(ToolbarAction::OpenQuickJump);
                }

                let search_id = Id::unique("swiftview_global_search");
                let search_resp = ui.add(
                    TextEdit::singleline(search_query)
                        .id(search_id)
                        .hint_text("Search...")
                        .desired_width(114.0)
                        .font(FontId::proportional(11.5)),
                );
                if *focus_search {
                    search_resp.request_focus();
                    *focus_search = false;
                }
                if search_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    if ui.input(|i| i.modifiers.shift) {
                        actions.push(ToolbarAction::SearchPrev);
                    } else {
                        actions.push(ToolbarAction::SearchNext);
                    }
                }
                if !search_query.is_empty() {
                    let count_str = if search_match_count == 0 {
                        "0".to_owned()
                    } else {
                        format!("{}/{}", search_index + 1, search_match_count)
                    };
                    ui.label(RichText::new(count_str).size(11.0).color(pal.muted_text));

                    if ui
                        .add_enabled(search_match_count > 0, make_btn("<", false, pal))
                        .on_hover_text("Previous match")
                        .clicked()
                    {
                        actions.push(ToolbarAction::SearchPrev);
                    }
                    if ui
                        .add_enabled(search_match_count > 0, make_btn(">", false, pal))
                        .on_hover_text("Next match")
                        .clicked()
                    {
                        actions.push(ToolbarAction::SearchNext);
                    }
                    if toolbar_btn(ui, "×", false, pal)
                        .on_hover_text("Clear search")
                        .clicked()
                    {
                        search_query.clear();
                    }
                }

                if has_workspace && !available_exts.is_empty() {
                    let filter_lbl = match active_ext_filter {
                        Some(ext) => RichText::new(format!(".{ext}"))
                            .size(11.5)
                            .strong()
                            .color(pal.accent),
                        None => RichText::new("Filter").size(11.5).color(pal.dir_text),
                    };
                    ui.menu_button(filter_lbl, |ui| {
                        ui.set_min_width(135.0);
                        let all_lbl = if active_ext_filter.is_none() {
                            RichText::new("All files (active)")
                                .strong()
                                .color(pal.accent)
                        } else {
                            RichText::new("All files")
                        };
                        if ui.button(all_lbl).clicked() {
                            actions.push(ToolbarAction::SetExtFilter(None));
                            ui.close();
                        }
                        ui.separator();
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .show(ui, |ui| {
                                for ext in available_exts {
                                    let is_active = active_ext_filter == Some(ext.as_str());
                                    let lbl = if is_active {
                                        RichText::new(format!(".{ext} (active)"))
                                            .strong()
                                            .color(pal.accent)
                                    } else {
                                        RichText::new(format!(".{ext}"))
                                    };
                                    if ui.button(lbl).clicked() {
                                        if is_active {
                                            actions.push(ToolbarAction::SetExtFilter(None));
                                        } else {
                                            actions.push(ToolbarAction::SetExtFilter(Some(
                                                ext.clone(),
                                            )));
                                        }
                                        ui.close();
                                    }
                                }
                            });
                    });
                }

                ui.separator();

                // ── Editor & Display Toggles ──
                if toolbar_btn(ui, "Syntax", settings.syntax_highlighting, pal)
                    .on_hover_text("Toggle syntax highlighting")
                    .clicked()
                {
                    actions.push(ToolbarAction::ToggleSyntax);
                }
                if toolbar_btn(ui, "#", settings.show_line_numbers, pal)
                    .on_hover_text("Toggle editor line numbers")
                    .clicked()
                {
                    actions.push(ToolbarAction::ToggleLineNumbers);
                }
                if toolbar_btn(ui, "A-", false, pal)
                    .on_hover_text("Decrease editor font size")
                    .clicked()
                {
                    actions.push(ToolbarAction::AdjustFontSize(-1.0));
                }
                if toolbar_btn(ui, "A+", false, pal)
                    .on_hover_text("Increase editor font size")
                    .clicked()
                {
                    actions.push(ToolbarAction::AdjustFontSize(1.0));
                }
                if toolbar_btn(ui, "Map", settings.show_minimap, pal)
                    .on_hover_text("Toggle minimap overlay")
                    .clicked()
                {
                    actions.push(ToolbarAction::ToggleMinimap);
                }
                if toolbar_btn(ui, "Hidden", tree.show_hidden, pal)
                    .on_hover_text(
                        "Show/hide dotfiles and build directories (.git, target, node_modules)",
                    )
                    .clicked()
                {
                    actions.push(ToolbarAction::ToggleShowHidden);
                }

                let theme_label = match settings.theme_mode {
                    ThemeMode::Dark => "Light",
                    ThemeMode::Light => "Dark",
                };
                if toolbar_btn(ui, theme_label, false, pal)
                    .on_hover_text("Switch between Dark and Light themes")
                    .clicked()
                {
                    actions.push(ToolbarAction::ToggleTheme);
                }
            });
        });

    actions
}

/// Render the slim bottom status bar showing workspace path, counts, toast feedback, and hints.
pub fn render_status_bar(
    ui: &mut Ui,
    tree: &FileTree,
    selected_node: Option<NodeId>,
    settings: &CanvasSettings,
    toast: Option<&ToastMessage>,
    open_folder_clicked: &mut bool,
) {
    let pal = Palette::for_mode(settings.theme_mode);

    let frame = Frame::NONE
        .fill(pal.status_bg)
        .inner_margin(Margin::symmetric(12, 4))
        .stroke(Stroke::new(1.0, pal.toolbar_border));

    egui::Panel::bottom("swiftview_status_bar")
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;

                if let Some(root) = &tree.root_path {
                    ui.label(
                        RichText::new(root.display().to_string())
                            .size(11.5)
                            .color(pal.muted_text),
                    );
                } else if ui
                    .link(
                        RichText::new("No folder open — click to open...")
                            .size(11.5)
                            .color(pal.accent),
                    )
                    .clicked()
                {
                    *open_folder_clicked = true;
                }

                if let Some(sel_id) = selected_node {
                    let rel = tree.relative_path_display(sel_id);
                    if !rel.is_empty() {
                        ui.label(RichText::new("›").size(11.5).color(pal.muted_text));
                        ui.label(RichText::new(rel).size(11.5).color(pal.dir_text));
                    }
                }

                // Active toast notification
                if let Some(msg) = toast
                    && !msg.is_expired()
                {
                    ui.separator();
                    let col = if msg.is_error {
                        pal.danger_accent
                    } else {
                        pal.save_accent
                    };
                    ui.label(RichText::new(&msg.text).size(11.5).strong().color(col));
                }

                // Right-aligned live counts and hint
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let visible = tree.visible_nodes().len();
                    let open_eds = tree.open_editor_count();
                    let dirty = tree.dirty_file_count();

                    let hint = format!(
                        "{} font  •  {} mode  •  Cmd/Ctrl+K jump  •  Cmd/Ctrl+S save",
                        settings.base_font_size as i32,
                        settings.layout_mode.label()
                    );
                    ui.label(RichText::new(hint).size(11.0).color(pal.muted_text));

                    ui.separator();

                    let dirty_str = if dirty > 0 {
                        format!(" • {dirty} unsaved")
                    } else {
                        String::new()
                    };
                    let stats = format!("{visible} nodes • {open_eds} open{dirty_str}");
                    let stat_col = if dirty > 0 {
                        pal.dirty_accent
                    } else {
                        pal.muted_text
                    };
                    ui.label(RichText::new(stats).size(11.5).color(stat_col));
                });
            });
        });
}

/// Render any active modal dialog and return an outcome if confirmed.
pub fn render_active_dialog(
    ctx: &egui::Context,
    dialog: &mut Option<ActiveDialog>,
    theme_mode: ThemeMode,
) -> Option<DialogOutcome> {
    let pal = Palette::for_mode(theme_mode);
    let mut outcome: Option<DialogOutcome> = None;
    let mut close_dialog = false;

    if let Some(active) = dialog.as_mut() {
        let title = match active {
            ActiveDialog::NewFile { .. } => "New File",
            ActiveDialog::NewFolder { .. } => "New Folder",
            ActiveDialog::Rename { .. } => "Rename",
            ActiveDialog::ConfirmDelete { is_dir, .. } => {
                if *is_dir {
                    "Delete Folder"
                } else {
                    "Delete File"
                }
            }
            ActiveDialog::ConfirmUnsavedBeforeSwitch { .. } => "Unsaved Changes",
        };

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(360.0, 120.0))
            .show(ctx, |ui| {
                ui.add_space(4.0);
                match active {
                    ActiveDialog::NewFile {
                        parent_dir,
                        parent_label,
                        name,
                        error,
                    } => {
                        ui.label(
                            RichText::new(format!("Create inside '{parent_label}':"))
                                .color(pal.muted_text),
                        );
                        ui.add_space(6.0);
                        let resp = ui.add(
                            TextEdit::singleline(name)
                                .hint_text("e.g. notes.md or helper.rs")
                                .desired_width(f32::INFINITY),
                        );
                        resp.request_focus();
                        let submitted = ui.input(|i| i.key_pressed(Key::Enter));

                        if let Some(err) = error {
                            ui.add_space(4.0);
                            ui.label(RichText::new(err.as_str()).color(pal.danger_accent));
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Create").clicked() || submitted {
                                    outcome = Some(DialogOutcome::CreateFile {
                                        parent_dir: *parent_dir,
                                        name: name.clone(),
                                    });
                                }
                                if ui.button("Cancel").clicked()
                                    || ui.input(|i| i.key_pressed(Key::Escape))
                                {
                                    close_dialog = true;
                                }
                            });
                        });
                    }
                    ActiveDialog::NewFolder {
                        parent_dir,
                        parent_label,
                        name,
                        error,
                    } => {
                        ui.label(
                            RichText::new(format!("Create folder inside '{parent_label}':"))
                                .color(pal.muted_text),
                        );
                        ui.add_space(6.0);
                        let resp = ui.add(
                            TextEdit::singleline(name)
                                .hint_text("e.g. docs or modules")
                                .desired_width(f32::INFINITY),
                        );
                        resp.request_focus();
                        let submitted = ui.input(|i| i.key_pressed(Key::Enter));

                        if let Some(err) = error {
                            ui.add_space(4.0);
                            ui.label(RichText::new(err.as_str()).color(pal.danger_accent));
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Create").clicked() || submitted {
                                    outcome = Some(DialogOutcome::CreateFolder {
                                        parent_dir: *parent_dir,
                                        name: name.clone(),
                                    });
                                }
                                if ui.button("Cancel").clicked()
                                    || ui.input(|i| i.key_pressed(Key::Escape))
                                {
                                    close_dialog = true;
                                }
                            });
                        });
                    }
                    ActiveDialog::Rename {
                        node_id,
                        old_name,
                        new_name,
                        error,
                    } => {
                        ui.label(
                            RichText::new(format!("Rename '{old_name}' to:"))
                                .color(pal.muted_text),
                        );
                        ui.add_space(6.0);
                        let resp = ui.add(
                            TextEdit::singleline(new_name).desired_width(f32::INFINITY),
                        );
                        resp.request_focus();
                        let submitted = ui.input(|i| i.key_pressed(Key::Enter));

                        if let Some(err) = error {
                            ui.add_space(4.0);
                            ui.label(RichText::new(err.as_str()).color(pal.danger_accent));
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Rename").clicked() || submitted {
                                    outcome = Some(DialogOutcome::RenameNode {
                                        node_id: *node_id,
                                        new_name: new_name.clone(),
                                    });
                                }
                                if ui.button("Cancel").clicked()
                                    || ui.input(|i| i.key_pressed(Key::Escape))
                                {
                                    close_dialog = true;
                                }
                            });
                        });
                    }
                    ActiveDialog::ConfirmDelete {
                        node_id,
                        name,
                        is_dir,
                    } => {
                        let kind_word = if *is_dir {
                            "folder and all of its contents"
                        } else {
                            "file"
                        };
                        ui.label(format!("Permanently delete {kind_word} '{name}'?"));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Delete").color(Color32::WHITE).strong(),
                                        )
                                        .fill(pal.danger_accent),
                                    )
                                    .clicked()
                                {
                                    outcome = Some(DialogOutcome::DeleteNode {
                                        node_id: *node_id,
                                    });
                                    close_dialog = true;
                                }
                                if ui.button("Cancel").clicked()
                                    || ui.input(|i| i.key_pressed(Key::Escape))
                                {
                                    close_dialog = true;
                                }
                            });
                        });
                    }
                    ActiveDialog::ConfirmUnsavedBeforeSwitch { dirty_count } => {
                        ui.label(format!(
                            "You have {dirty_count} unsaved file(s). Save them before opening another folder?"
                        ));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Save & Continue")
                                                .color(Color32::WHITE)
                                                .strong(),
                                        )
                                        .fill(pal.save_accent),
                                    )
                                    .clicked()
                                {
                                    outcome = Some(DialogOutcome::ProceedSwitch {
                                        save_first: true,
                                    });
                                    close_dialog = true;
                                }
                                if ui.button("Discard & Continue").clicked() {
                                    outcome = Some(DialogOutcome::ProceedSwitch {
                                        save_first: false,
                                    });
                                    close_dialog = true;
                                }
                                if ui.button("Cancel").clicked()
                                    || ui.input(|i| i.key_pressed(Key::Escape))
                                {
                                    close_dialog = true;
                                }
                            });
                        });
                    }
                }
            });
    }

    if close_dialog {
        *dialog = None;
    }

    outcome
}

fn make_btn(label: &str, active: bool, pal: Palette) -> egui::Button<'static> {
    let text = if active {
        RichText::new(label.to_owned())
            .size(11.5)
            .strong()
            .color(Color32::WHITE)
    } else {
        RichText::new(label.to_owned())
            .size(11.5)
            .color(pal.dir_text)
    };
    let mut btn = egui::Button::new(text).corner_radius(CornerRadius::same(5));
    if active {
        btn = btn.fill(pal.accent);
    } else {
        btn = btn.fill(pal.badge_bg);
    }
    btn
}

fn toolbar_btn(ui: &mut Ui, label: &str, active: bool, pal: Palette) -> egui::Response {
    ui.add(make_btn(label, active, pal))
}
