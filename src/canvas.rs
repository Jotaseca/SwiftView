use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use egui::epaint::{CubicBezierShape, PathStroke};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, PointerButton, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::editor::{
    EditorAction, EditorRenderConfig, render_editor_card, render_maximized_editor,
};
use crate::highlight::SyntaxHighlighter;
use crate::layout::{
    DirectoryBubble, LayoutMode, LtrTrunk, bubble_padding_for_depth, compute_directory_bubbles,
    compute_ltr_trunks, compute_tree_bounds, node_editor_rect_in, node_pill_rect_in,
    node_pill_size_at_depth, node_total_rect_in, radial_arrow_bezier, radial_root_arrows,
    resolve_overlaps_around,
};
use crate::theme::{DIR_BOLD_FONT_FAMILY, Palette, SubdirColors, ThemeMode};
use crate::tree::{FileTree, NodeId};

pub const MIN_ZOOM: f32 = 0.01;
pub const MAX_ZOOM: f32 = 2.40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasTool {
    Select,
    Pan,
}

/// 2D infinite canvas camera with optional smooth animation to a target view.
#[derive(Debug, Clone)]
pub struct Camera {
    /// World-space coordinate at the center of the canvas viewport.
    pub center: Vec2,
    pub zoom: f32,
    pub viewport: Option<Vec2>,
    target_center: Option<Vec2>,
    target_zoom: Option<f32>,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: Vec2::ZERO,
            zoom: 1.0,
            viewport: None,
            target_center: None,
            target_zoom: None,
        }
    }
}

impl Camera {
    pub fn world_to_screen(&self, canvas_rect: Rect, world: Vec2) -> Pos2 {
        canvas_rect.center() + (world - self.center) * self.zoom
    }

    pub fn screen_to_world(&self, canvas_rect: Rect, screen: Pos2) -> Vec2 {
        self.center + (screen - canvas_rect.center()) / self.zoom
    }

    pub fn world_rect_to_screen(&self, canvas_rect: Rect, world_rect: Rect) -> Rect {
        let min = self.world_to_screen(canvas_rect, world_rect.min.to_vec2());
        let max = self.world_to_screen(canvas_rect, world_rect.max.to_vec2());
        Rect::from_min_max(min, max)
    }

    pub fn cancel_animation(&mut self) {
        self.target_center = None;
        self.target_zoom = None;
    }

    pub fn animate_to(&mut self, center: Vec2, zoom: f32) {
        self.target_center = Some(center);
        self.target_zoom = Some(zoom.clamp(MIN_ZOOM, MAX_ZOOM));
    }

    fn resize_to_canvas(&mut self, tree: &FileTree, canvas: Rect) {
        let size = canvas.size();
        if size.x <= 60.0 || size.y <= 60.0 || self.viewport == Some(size) {
            return;
        }
        self.viewport = Some(size);
        if let Some(bounds) = compute_tree_bounds(tree) {
            self.fit_rect(bounds, canvas, true);
        }
    }

    pub fn fit_rect(&mut self, world_bounds: Rect, canvas_rect: Rect, instant: bool) {
        let padded = world_bounds.expand(80.0);
        let zx = (canvas_rect.width() / padded.width().max(1.0)).clamp(MIN_ZOOM, 1.25);
        let zy = (canvas_rect.height() / padded.height().max(1.0)).clamp(MIN_ZOOM, 1.25);
        let zoom = zx.min(zy).clamp(MIN_ZOOM, 1.20);
        let center = padded.center().to_vec2();
        if instant {
            self.center = center;
            self.zoom = zoom;
            self.cancel_animation();
        } else {
            self.animate_to(center, zoom);
        }
    }

    /// Zoom around a screen-space anchor point so the point under the cursor stays stationary.
    pub fn zoom_at(&mut self, canvas_rect: Rect, anchor_screen: Pos2, factor: f32) {
        self.cancel_animation();
        let before = self.screen_to_world(canvas_rect, anchor_screen);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let after = self.screen_to_world(canvas_rect, anchor_screen);
        self.center += before - after;
    }

    pub fn step_animation(&mut self, ctx: &egui::Context) {
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
        let t = 1.0 - (-12.0 * dt).exp();
        let mut animating = false;

        if let Some(tc) = self.target_center {
            let diff = tc - self.center;
            if diff.length() < 0.75 {
                self.center = tc;
                self.target_center = None;
            } else {
                self.center += diff * t;
                animating = true;
            }
        }
        if let Some(tz) = self.target_zoom {
            let diff = tz - self.zoom;
            if diff.abs() < 0.003 {
                self.zoom = tz;
                self.target_zoom = None;
            } else {
                self.zoom += diff * t;
                animating = true;
            }
        }

        if animating {
            ctx.request_repaint();
        }
    }
}

/// High-level interactions emitted by the spatial canvas back to `SwiftViewApp`.
#[derive(Debug, Clone)]
pub enum CanvasAction {
    ToggleDirectory(NodeId),
    ToggleFileEditor(NodeId),
    SelectNode(Option<NodeId>),
    SaveFile(NodeId),
    RevertFile(NodeId),
    CloseEditor(NodeId),
    RequestNewFileIn(NodeId),
    RequestNewFolderIn(NodeId),
    RequestRename(NodeId),
    RequestDelete(NodeId),
    ExpandSubtreeDirs(NodeId),
    CollapseSubtreeDirs(NodeId),
    ExpandEditorsInDir(NodeId),
    FocusAndZoomNode(NodeId),
    CopyRelativePath(NodeId),
    OpenFolderDialog,
    OpenRecentFolder(PathBuf),
    ToggleMaximizeEditor(NodeId),
    MoveNodeToDir {
        node_id: NodeId,
        target_dir_id: NodeId,
    },
    FocusOpenEditor(NodeId),
}

/// Options governing canvas appearance and editing behavior.
pub struct CanvasSettings {
    pub theme_mode: ThemeMode,
    pub layout_mode: LayoutMode,
    pub tool: CanvasTool,
    pub show_grid: bool,
    pub show_minimap: bool,
    pub syntax_highlighting: bool,
    pub show_line_numbers: bool,
    pub base_font_size: f32,
    pub has_bold_font: bool,
}

/// Renders the entire infinite dotted canvas, curved tree arrows, directory/file nodes,
/// open scrollable editor rectangles, and the interactive corner minimap.
#[allow(clippy::too_many_arguments)]
pub fn render_canvas(
    ui: &mut Ui,
    tree: &mut FileTree,
    camera: &mut Camera,
    highlighter: &mut SyntaxHighlighter,
    selected_node: Option<NodeId>,
    search_query: &str,
    search_matches: &[NodeId],
    active_search_match: Option<NodeId>,
    recent_folders: &[PathBuf],
    ext_filter: Option<&str>,
    maximized_editor: Option<NodeId>,
    os_files_hovering: bool,
    settings: &CanvasSettings,
) -> (Rect, Vec<CanvasAction>) {
    let mut actions = Vec::new();
    let pal = Palette::for_mode(settings.theme_mode);

    let canvas_rect = ui.available_rect_before_wrap();
    camera.resize_to_canvas(tree, canvas_rect);
    let painter = ui.painter().with_clip_rect(canvas_rect);

    // 1. Canvas background + dotted grid (matching the sketch!)
    painter.rect_filled(canvas_rect, CornerRadius::ZERO, pal.canvas_bg);
    if settings.show_grid {
        draw_dotted_grid(&painter, canvas_rect, camera, pal);
    }

    // Empty-state welcome overlay if no folder is loaded
    if tree.is_empty() {
        render_welcome_overlay(ui, canvas_rect, recent_folders, pal, &mut actions);
        if os_files_hovering {
            draw_os_drop_overlay(&painter, canvas_rect, settings.theme_mode, pal);
        }
        return (canvas_rect, actions);
    }

    camera.step_animation(ui.ctx());

    let is_maximized = maximized_editor.is_some_and(|id| {
        tree.get(id)
            .is_some_and(|n| n.is_file() && n.editor.is_some())
    });

    // Precompute open editor screen rects so wheel events inside an editor scroll its text
    // instead of zooming the canvas.
    let visible_ids = tree.visible_nodes();
    let open_editor_rects: Vec<(NodeId, Rect)> = visible_ids
        .iter()
        .filter_map(|&id| {
            let node = tree.get(id)?;
            let world_r = node_editor_rect_in(tree, node)?;
            let screen_r = camera.world_rect_to_screen(canvas_rect, world_r);
            Some((id, screen_r))
        })
        .collect();

    let open_editor_ids = tree.open_editor_ids();
    let open_bar_rect = if !is_maximized && !open_editor_ids.is_empty() {
        Some(compute_open_editors_bar_rect(canvas_rect))
    } else {
        None
    };

    let minimap_rect = if settings.show_minimap
        && !is_maximized
        && canvas_rect.width() >= 320.0
        && canvas_rect.height() >= 240.0
    {
        Some(compute_minimap_rect(canvas_rect))
    } else {
        None
    };

    let pointer_pos = ui.input(|i| i.pointer.hover_pos());
    let pointer_in_canvas = pointer_pos.is_some_and(|p| canvas_rect.contains(p));
    let pointer_in_editor =
        pointer_pos.is_some_and(|p| open_editor_rects.iter().any(|(_, r)| r.contains(p)));
    let pointer_in_minimap =
        pointer_pos.is_some_and(|p| minimap_rect.is_some_and(|m| m.contains(p)));
    let pointer_in_open_bar =
        pointer_pos.is_some_and(|p| open_bar_rect.is_some_and(|r| r.contains(p)));

    let space_held = ui.input(|i| i.key_down(Key::Space)) && !ui.ctx().egui_wants_keyboard_input();

    // 2. Canvas zoom & pan gestures (paused while a maximized focus editor is active)
    if !is_maximized && pointer_in_canvas && !pointer_in_minimap && !pointer_in_open_bar {
        let (zoom_delta, smooth_scroll, shift_held, cmd_or_ctrl) = ui.input(|i| {
            (
                i.zoom_delta(),
                i.smooth_scroll_delta,
                i.modifiers.shift,
                i.modifiers.command || i.modifiers.ctrl,
            )
        });

        let anchor = pointer_pos.unwrap_or_else(|| canvas_rect.center());

        // Pinch gesture or Cmd/Ctrl + scroll always zooms smoothly
        if (zoom_delta - 1.0).abs() > 0.001 {
            camera.zoom_at(canvas_rect, anchor, zoom_delta);
        } else if !pointer_in_editor && smooth_scroll != Vec2::ZERO {
            if cmd_or_ctrl {
                let factor = (1.0 + smooth_scroll.y * 0.003).clamp(0.75, 1.35);
                camera.zoom_at(canvas_rect, anchor, factor);
            } else if shift_held || smooth_scroll.x.abs() > 0.5 {
                // Two-finger trackpad pan or Shift+scroll pans smoothly
                camera.cancel_animation();
                camera.center -= smooth_scroll / camera.zoom;
            } else {
                // Plain vertical scroll wheel over open canvas zooms smoothly around cursor
                let factor = (1.0 + smooth_scroll.y * 0.0025).clamp(0.80, 1.25);
                camera.zoom_at(canvas_rect, anchor, factor);
            }
        }
    }

    // Background interaction layer (allocated before nodes so nodes & editors receive clicks first)
    if !is_maximized {
        let bg_resp = ui.interact(
            canvas_rect,
            Id::unique("swiftview_canvas_bg"),
            Sense::click_and_drag(),
        );

        let force_pan_drag = settings.tool == CanvasTool::Pan
            || space_held
            || ui.input(|i| {
                i.pointer.button_down(PointerButton::Middle)
                    || i.pointer.button_down(PointerButton::Secondary)
            });

        if !pointer_in_open_bar
            && (bg_resp.dragged_by(PointerButton::Primary)
                || bg_resp.dragged_by(PointerButton::Middle)
                || (bg_resp.dragged_by(PointerButton::Secondary) && !pointer_in_editor))
        {
            camera.cancel_animation();
            camera.center -= bg_resp.drag_delta() / camera.zoom;
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if force_pan_drag
            && pointer_in_canvas
            && !pointer_in_minimap
            && !pointer_in_open_bar
            && !pointer_in_editor
        {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }

        // Also allow Middle-mouse or Space+Left drag panning even when starting over an editor/node
        if pointer_in_canvas && !pointer_in_minimap && !pointer_in_open_bar {
            let mid_or_space_pan = ui.input(|i| {
                let middle = i.pointer.button_down(PointerButton::Middle);
                let space_left = space_held && i.pointer.button_down(PointerButton::Primary);
                if middle || space_left {
                    Some(i.pointer.delta())
                } else {
                    None
                }
            });
            if let Some(delta) = mid_or_space_pan
                && delta != Vec2::ZERO
                && !bg_resp.dragged()
            {
                camera.cancel_animation();
                camera.center -= delta / camera.zoom;
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
        }

        if bg_resp.clicked() && !force_pan_drag && !pointer_in_open_bar {
            actions.push(CanvasAction::SelectNode(None));
        }
    }

    // 2.5. Draw depth-tiered color-coded directory grouping bubbles (outermost -> innermost)
    let dir_color_map = tree.directory_color_map();
    let bubbles = compute_directory_bubbles(tree, settings.layout_mode, &dir_color_map);
    for bubble in &bubbles {
        let b_screen = camera.world_rect_to_screen(canvas_rect, bubble.rect);
        if !b_screen.intersects(canvas_rect) {
            continue;
        }
        draw_directory_bubble(
            &painter,
            tree,
            bubble,
            b_screen,
            camera.zoom,
            settings.layout_mode,
            settings.theme_mode,
        );
    }

    // 3. Draw arrows (strictly zero-intersection in BOTH modes!):
    //    - In Radial mode: collision-verified Bezier arrows from Root Hub to Major Directories.
    //    - In Tree mode: crisp orthogonal rounded-corner bus routing in the empty corridor.
    let active_ancestors = tree.ancestor_set(selected_node);
    let search_set: HashSet<NodeId> = search_matches.iter().copied().collect();

    if settings.layout_mode == LayoutMode::Radial {
        for (parent_id, child_id, from_world, to_world) in radial_root_arrows(tree, &bubbles) {
            let bez_world = radial_arrow_bezier(from_world, to_world);
            let pts_screen = [
                camera.world_to_screen(canvas_rect, bez_world[0].to_vec2()),
                camera.world_to_screen(canvas_rect, bez_world[1].to_vec2()),
                camera.world_to_screen(canvas_rect, bez_world[2].to_vec2()),
                camera.world_to_screen(canvas_rect, bez_world[3].to_vec2()),
            ];

            let edge_bounds = Rect::from_two_pos(pts_screen[0], pts_screen[3]).expand(60.0);
            if !edge_bounds.intersects(canvas_rect) {
                continue;
            }

            let is_search = search_set.contains(&child_id);
            let is_active =
                active_ancestors.contains(&parent_id) && active_ancestors.contains(&child_id);

            let color = if is_search {
                pal.edge_highlight
            } else if let Some(&cidx) = dir_color_map.get(&child_id) {
                let sc = SubdirColors::for_index(cidx, 1, settings.theme_mode);
                if is_active {
                    sc.accent
                } else {
                    sc.bubble_border
                }
            } else if is_active {
                pal.edge_active
            } else {
                pal.edge_normal
            };
            let width = if is_active || is_search {
                (2.6 * camera.zoom.clamp(0.65, 1.3)).clamp(1.4, 3.4)
            } else {
                (1.9 * camera.zoom.clamp(0.65, 1.25)).clamp(1.15, 2.6)
            };

            draw_bezier_arrow(&painter, pts_screen, color, width, camera.zoom);
        }
    } else {
        for trunk in compute_ltr_trunks(tree) {
            draw_ltr_trunk(
                &painter,
                canvas_rect,
                camera,
                &trunk,
                &active_ancestors,
                &search_set,
                &dir_color_map,
                settings.theme_mode,
                pal,
            );
        }
    }

    // 4. Draw vertical connector stems from open file pills down to their editor rectangles
    for &(file_id, ed_screen_rect) in &open_editor_rects {
        if let Some(node) = tree.get(file_id) {
            let pill_screen =
                camera.world_rect_to_screen(canvas_rect, node_pill_rect_in(tree, node));
            let stem_top = Pos2::new(pill_screen.center().x, pill_screen.max.y);
            let stem_bot = Pos2::new(ed_screen_rect.center().x, ed_screen_rect.min.y);
            let stem_color = if selected_node == Some(file_id) {
                pal.editor_border_focused
            } else if node.is_dirty() {
                pal.dirty_accent
            } else {
                pal.editor_border
            };
            painter.line_segment(
                [stem_top, stem_bot],
                Stroke::new(
                    (1.6 * camera.zoom.clamp(0.7, 1.25)).clamp(1.0, 2.2),
                    stem_color,
                ),
            );
        }
    }

    // Precompute visible directory pill screen rects for drag-to-move drop hit-testing
    let visible_dir_pills: Vec<(NodeId, Rect)> = visible_ids
        .iter()
        .filter_map(|&id| {
            let n = tree.get(id)?;
            if !n.is_dir() {
                return None;
            }
            let r = camera.world_rect_to_screen(canvas_rect, node_pill_rect_in(tree, n));
            r.intersects(canvas_rect).then_some((id, r))
        })
        .collect();

    // 5. Render interactive directory & file node pills
    let shift_for_subtree = ui.input(|i| i.modifiers.shift);
    let mut drag_moves: Vec<(NodeId, Vec2, bool)> = Vec::new();
    let mut drag_finished: Vec<NodeId> = Vec::new();
    let mut active_drop_preview: Option<(NodeId, NodeId)> = None;

    for &node_id in &visible_ids {
        let Some(node) = tree.get(node_id) else {
            continue;
        };
        let depth = tree.node_depth(node_id);
        let pill_screen = camera.world_rect_to_screen(canvas_rect, node_pill_rect_in(tree, node));
        if !pill_screen.intersects(canvas_rect) {
            continue;
        }

        let is_selected = selected_node == Some(node_id);
        let is_search_hit = search_set.contains(&node_id);
        let is_active_search = active_search_match == Some(node_id);
        let is_dir = node.is_dir();
        let is_expanded = node.expanded;
        let is_dirty = node.is_dirty();
        let is_root = tree.root_id == Some(node_id);
        let child_count = node.cached_child_count;
        let name = node.name.clone();
        let rel_path = tree.relative_path_display(node_id);

        let filter_active = ext_filter.is_some();
        let filter_matched = !is_dir && filter_active && node_matches_ext_filter(&name, ext_filter);
        let is_dimmed = !is_dir && filter_active && !filter_matched && !is_expanded && !is_selected;

        let dir_tint = if is_dir {
            dir_color_map
                .get(&node_id)
                .map(|&idx| SubdirColors::for_index(idx, depth, settings.theme_mode))
        } else {
            None
        };

        if is_maximized {
            // Still draw pills cleanly behind the maximized focus scrim without capturing clicks
            draw_node_pill(
                &painter,
                pill_screen,
                &name,
                is_dir,
                depth,
                is_expanded,
                is_dirty,
                is_selected,
                is_search_hit,
                is_active_search,
                false,
                is_dimmed,
                filter_matched,
                child_count,
                dir_tint,
                settings.has_bold_font,
                camera.zoom,
                pal,
            );
            continue;
        }

        let sense = if settings.tool == CanvasTool::Pan || space_held {
            Sense::drag()
        } else {
            Sense::click_and_drag()
        };

        let resp = ui.interact(
            pill_screen.intersect(canvas_rect),
            Id::unique(("tree_node_pill", node_id)),
            sense,
        );

        let hovered = resp.hovered() && !pointer_in_minimap && !pointer_in_open_bar;

        // Paint pill
        draw_node_pill(
            &painter,
            pill_screen,
            &name,
            is_dir,
            depth,
            is_expanded,
            is_dirty,
            is_selected,
            is_search_hit,
            is_active_search,
            hovered,
            is_dimmed,
            filter_matched,
            child_count,
            dir_tint,
            settings.has_bold_font,
            camera.zoom,
            pal,
        );

        // Tooltip
        let resp = resp.on_hover_ui(|ui| {
            ui.label(RichText::new(&rel_path).strong());
            if is_dir {
                ui.label(
                    RichText::new(
                        "Click to expand/collapse • Drag to move directory • Right-click for menu",
                    )
                    .small()
                    .color(pal.muted_text),
                );
            } else {
                ui.label(
                    RichText::new(
                        "Click to open editor • Drag onto a folder to move • Right-click for menu",
                    )
                    .small()
                    .color(pal.muted_text),
                );
            }
        });

        let can_drop_move = !is_dir || (!is_expanded && !is_root);

        if settings.tool == CanvasTool::Pan || space_held {
            if resp.dragged() {
                camera.cancel_animation();
                camera.center -= resp.drag_delta() / camera.zoom;
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
        } else {
            if hovered {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                actions.push(CanvasAction::SelectNode(Some(node_id)));
                if is_dir {
                    actions.push(CanvasAction::ToggleDirectory(node_id));
                } else {
                    actions.push(CanvasAction::ToggleFileEditor(node_id));
                }
            }
            if resp.dragged_by(PointerButton::Primary) {
                actions.push(CanvasAction::SelectNode(Some(node_id)));
                // Dragging an expanded directory moves its whole bubble cohesively
                let move_branch = (is_dir && is_expanded) || shift_for_subtree;
                drag_moves.push((node_id, resp.drag_delta() / camera.zoom, move_branch));
                if can_drop_move
                    && !shift_for_subtree
                    && let Some(ptr) = resp.interact_pointer_pos().or(pointer_pos)
                    && let Some(target_dir_id) = find_drop_target_dir(
                        tree,
                        &bubbles,
                        &visible_dir_pills,
                        camera,
                        canvas_rect,
                        node_id,
                        ptr,
                    )
                {
                    active_drop_preview = Some((node_id, target_dir_id));
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
            if resp.drag_stopped_by(PointerButton::Primary) {
                let moved_into = if can_drop_move
                    && !shift_for_subtree
                    && let Some(ptr) = resp.interact_pointer_pos().or(pointer_pos)
                {
                    find_drop_target_dir(
                        tree,
                        &bubbles,
                        &visible_dir_pills,
                        camera,
                        canvas_rect,
                        node_id,
                        ptr,
                    )
                } else {
                    None
                };

                if let Some(target_dir_id) = moved_into {
                    actions.push(CanvasAction::MoveNodeToDir {
                        node_id,
                        target_dir_id,
                    });
                } else {
                    drag_finished.push(node_id);
                }
            }
            if resp.dragged_by(PointerButton::Middle) {
                camera.cancel_animation();
                camera.center -= resp.drag_delta() / camera.zoom;
            }
        }

        // Right-click context menu on every directory or file node
        resp.context_menu(|ui| {
            ui.set_min_width(190.0);
            ui.label(RichText::new(&name).strong());
            ui.separator();

            if is_dir {
                let toggle_lbl = if is_expanded {
                    "Collapse Folder"
                } else {
                    "Expand Folder"
                };
                if ui.button(toggle_lbl).clicked() {
                    actions.push(CanvasAction::ToggleDirectory(node_id));
                    ui.close();
                }
                if ui.button("Expand Subtree Completely").clicked() {
                    actions.push(CanvasAction::ExpandSubtreeDirs(node_id));
                    ui.close();
                }
                if is_expanded && ui.button("Collapse Subtree").clicked() {
                    actions.push(CanvasAction::CollapseSubtreeDirs(node_id));
                    ui.close();
                }
                if ui.button("Open All File Editors Here").clicked() {
                    actions.push(CanvasAction::ExpandEditorsInDir(node_id));
                    ui.close();
                }
                ui.separator();
                if ui.button("New File Here...").clicked() {
                    actions.push(CanvasAction::RequestNewFileIn(node_id));
                    ui.close();
                }
                if ui.button("New Folder Here...").clicked() {
                    actions.push(CanvasAction::RequestNewFolderIn(node_id));
                    ui.close();
                }
            } else {
                let toggle_lbl = if is_expanded {
                    "Close Editor Box"
                } else {
                    "Open Editor Box"
                };
                if ui.button(toggle_lbl).clicked() {
                    actions.push(CanvasAction::ToggleFileEditor(node_id));
                    ui.close();
                }
                if is_expanded && ui.button("Maximize Editor").clicked() {
                    actions.push(CanvasAction::ToggleMaximizeEditor(node_id));
                    ui.close();
                }
                if is_dirty && ui.button("Save This File").clicked() {
                    actions.push(CanvasAction::SaveFile(node_id));
                    ui.close();
                }
                if ui.button("Focus & Zoom Here").clicked() {
                    actions.push(CanvasAction::FocusAndZoomNode(node_id));
                    ui.close();
                }
            }

            ui.separator();
            if ui.button("Copy Relative Path").clicked() {
                actions.push(CanvasAction::CopyRelativePath(node_id));
                ui.close();
            }
            if !is_root {
                if ui.button("Rename...").clicked() {
                    actions.push(CanvasAction::RequestRename(node_id));
                    ui.close();
                }
                if ui
                    .button(RichText::new("Delete...").color(pal.danger_accent))
                    .clicked()
                {
                    actions.push(CanvasAction::RequestDelete(node_id));
                    ui.close();
                }
            }
        });
    }

    // Highlight active drag-to-move drop target folder bubble/pill clearly
    if let Some((drag_id, target_dir_id)) = active_drop_preview {
        draw_drop_target_highlight(
            &painter,
            tree,
            &bubbles,
            camera,
            canvas_rect,
            drag_id,
            target_dir_id,
            pal,
        );
    }

    // Apply node pill drags immediately for zero-latency responsiveness
    for (id, delta, move_subtree) in drag_moves {
        apply_node_drag(tree, id, delta, move_subtree);
    }
    for dropped_id in drag_finished {
        resolve_overlaps_around(tree, dropped_id, settings.layout_mode);
    }

    // 6. Render open scrollable file editor rectangles (or maximized focus editor overlay)
    let mut editor_actions = Vec::new();
    if is_maximized && let Some(max_id) = maximized_editor {
        let cfg = EditorRenderConfig {
            theme_mode: settings.theme_mode,
            palette: pal,
            zoom: 1.0,
            base_font_size: settings.base_font_size,
            syntax_highlighting: settings.syntax_highlighting,
            show_line_numbers: settings.show_line_numbers,
            is_focused: true,
            global_search: search_query.to_owned(),
        };
        render_maximized_editor(
            ui,
            canvas_rect,
            tree,
            max_id,
            highlighter,
            &cfg,
            &mut editor_actions,
        );
    } else {
        let mut editor_order = open_editor_rects;
        editor_order.sort_by_key(|(id, _)| usize::from(selected_node == Some(*id)));

        for (file_id, _old_rect) in editor_order {
            let Some(world_rect) = tree.get(file_id).and_then(|n| node_editor_rect_in(tree, n))
            else {
                continue;
            };
            let screen_rect = camera.world_rect_to_screen(canvas_rect, world_rect);
            let cfg = EditorRenderConfig {
                theme_mode: settings.theme_mode,
                palette: pal,
                zoom: camera.zoom,
                base_font_size: settings.base_font_size,
                syntax_highlighting: settings.syntax_highlighting,
                show_line_numbers: settings.show_line_numbers,
                is_focused: selected_node == Some(file_id),
                global_search: search_query.to_owned(),
            };
            render_editor_card(
                ui,
                canvas_rect,
                screen_rect,
                tree,
                file_id,
                highlighter,
                &cfg,
                &mut editor_actions,
            );
        }
    }

    for act in editor_actions {
        match act {
            EditorAction::Focus(id) => actions.push(CanvasAction::SelectNode(Some(id))),
            EditorAction::Save(id) => actions.push(CanvasAction::SaveFile(id)),
            EditorAction::Revert(id) => actions.push(CanvasAction::RevertFile(id)),
            EditorAction::Close(id) => actions.push(CanvasAction::CloseEditor(id)),
            EditorAction::ToggleMaximize(id) => {
                actions.push(CanvasAction::ToggleMaximizeEditor(id));
            }
            EditorAction::DragNode { id, world_delta } => {
                apply_node_drag(tree, id, world_delta, false);
            }
            EditorAction::DragNodeStopped(id) => {
                resolve_overlaps_around(tree, id, settings.layout_mode);
            }
            EditorAction::Resize { id, new_world_size } => {
                if let Some(n) = tree.get_mut(id) {
                    n.editor_size = new_world_size;
                    n.pinned = true;
                }
                resolve_overlaps_around(tree, id, settings.layout_mode);
            }
            EditorAction::ZoomToFitNode(id) => actions.push(CanvasAction::FocusAndZoomNode(id)),
        }
    }

    // 7. Floating Open Editors Quick-Jump Bar (top-left of canvas when 1+ editors are open)
    if let Some(bar_rect) = open_bar_rect {
        render_open_editors_bar(
            ui,
            canvas_rect,
            bar_rect,
            tree,
            &open_editor_ids,
            selected_node,
            pal,
            &mut actions,
        );
    }

    // 8. Interactive corner minimap overlay
    if let Some(m_rect) = minimap_rect {
        render_minimap(
            ui,
            canvas_rect,
            m_rect,
            tree,
            &bubbles,
            camera,
            selected_node,
            settings.theme_mode,
            pal,
        );
    }

    // 9. External OS drag-and-drop overlay
    if os_files_hovering {
        draw_os_drop_overlay(&painter, canvas_rect, settings.theme_mode, pal);
    }

    (canvas_rect, actions)
}

fn apply_node_drag(tree: &mut FileTree, id: NodeId, world_delta: Vec2, move_subtree: bool) {
    if let Some(node) = tree.get_mut(id) {
        node.pos += world_delta;
        node.target_pos = node.pos;
        node.velocity = Vec2::ZERO;
        node.pinned = true;
    }
    if move_subtree {
        let descendants = tree.visible_descendants(id);
        for desc_id in descendants {
            if let Some(d) = tree.get_mut(desc_id) {
                d.pos += world_delta;
                d.target_pos = d.pos;
                d.velocity = Vec2::ZERO;
                d.pinned = true;
            }
        }
    }
}

fn draw_dotted_grid(painter: &egui::Painter, canvas_rect: Rect, camera: &Camera, pal: Palette) {
    let mut world_step = 28.0_f32;
    while world_step * camera.zoom < 14.0 {
        world_step *= 2.0;
    }
    while world_step * camera.zoom > 64.0 {
        world_step *= 0.5;
    }

    let world_min = camera.screen_to_world(canvas_rect, canvas_rect.min);
    let world_max = camera.screen_to_world(canvas_rect, canvas_rect.max);

    let ix_start = (world_min.x / world_step).floor() as i32 - 1;
    let ix_end = (world_max.x / world_step).ceil() as i32 + 1;
    let iy_start = (world_min.y / world_step).floor() as i32 - 1;
    let iy_end = (world_max.y / world_step).ceil() as i32 + 1;

    // Guard against absurd dot counts on giant screens
    let cols = (ix_end - ix_start).max(1);
    let rows = (iy_end - iy_start).max(1);
    if cols * rows > 12_000 {
        return;
    }

    let dot_r = (1.15 * camera.zoom.clamp(0.75, 1.35)).clamp(0.85, 1.8);
    let major_r = (dot_r * 1.35).min(2.3);

    for ix in ix_start..=ix_end {
        let wx = ix as f32 * world_step;
        let is_major_x = ix.rem_euclid(5) == 0;
        for iy in iy_start..=iy_end {
            let wy = iy as f32 * world_step;
            let pos = camera.world_to_screen(canvas_rect, Vec2::new(wx, wy));
            if !canvas_rect.contains(pos) {
                continue;
            }
            if is_major_x && iy.rem_euclid(5) == 0 {
                painter.circle_filled(pos, major_r, pal.grid_dot_major);
            } else {
                painter.circle_filled(pos, dot_r, pal.grid_dot);
            }
        }
    }
}

fn draw_directory_bubble(
    painter: &egui::Painter,
    tree: &FileTree,
    bubble: &DirectoryBubble,
    b_screen: Rect,
    zoom: f32,
    layout_mode: LayoutMode,
    theme_mode: ThemeMode,
) {
    let sc = SubdirColors::for_index(bubble.color_idx, bubble.depth, theme_mode);
    let base_radius = match bubble.depth {
        0 => 15.0,
        1 => 13.0,
        2 => 10.0,
        _ => 8.0,
    };
    let radius = (base_radius * zoom.clamp(0.45, 1.35))
        .round()
        .clamp(4.0, 20.0) as u8;

    // Subtle elevation shadow for Workspace Root (0) and Major Top-Level Directories (1)
    if bubble.depth <= 1 && layout_mode == LayoutMode::Radial {
        let shadow_off = if bubble.depth == 0 { 6.0 } else { 4.5 } * zoom.min(1.2);
        let shadow_alpha = if theme_mode.is_dark() { 82 } else { 26 };
        painter.rect_filled(
            b_screen.translate(Vec2::new(0.0, shadow_off)),
            CornerRadius::same(radius),
            Color32::from_rgba_unmultiplied(0, 0, 0, shadow_alpha),
        );
    }

    // Soft outer glow halo around the Workspace Root Hub so you can spot root instantly
    if bubble.depth == 0 && layout_mode == LayoutMode::Radial {
        let halo = b_screen.expand((4.5 * zoom).min(6.5));
        let halo_col = Color32::from_rgba_unmultiplied(
            sc.accent.r(),
            sc.accent.g(),
            sc.accent.b(),
            if theme_mode.is_dark() { 64 } else { 48 },
        );
        painter.rect_stroke(
            halo,
            CornerRadius::same(radius.saturating_add(3)),
            Stroke::new((2.0 * zoom).min(2.8), halo_col),
            StrokeKind::Outside,
        );
    }

    painter.rect_filled(b_screen, CornerRadius::same(radius), sc.bubble_fill);

    // Tinted top header strip for Root (0) and Major Top-Level Directories (1) in Radial mode
    // so primary directories read unmistakably as top-level zones vs nested subfolders
    if bubble.depth <= 1
        && layout_mode == LayoutMode::Radial
        && let Some(dir_node) = tree.get(bubble.dir_id)
    {
        let pad = bubble_padding_for_depth(bubble.depth);
        let pill_h = node_pill_size_at_depth(dir_node, bubble.depth).y;
        let band_world_h = pad.top + pill_h + pad.header_gap * 0.55;
        let band_screen_h = (band_world_h * zoom).min(b_screen.height());
        if band_screen_h > 8.0 && b_screen.height() > band_screen_h + 6.0 {
            let band_rect =
                Rect::from_min_size(b_screen.min, Vec2::new(b_screen.width(), band_screen_h));
            painter.rect_filled(
                band_rect,
                CornerRadius {
                    nw: radius,
                    ne: radius,
                    sw: 0,
                    se: 0,
                },
                sc.header_band_fill,
            );
            let div_col = Color32::from_rgba_unmultiplied(
                sc.accent.r(),
                sc.accent.g(),
                sc.accent.b(),
                if theme_mode.is_dark() { 70 } else { 58 },
            );
            painter.line_segment(
                [
                    Pos2::new(band_rect.min.x + 1.0, band_rect.max.y),
                    Pos2::new(band_rect.max.x - 1.0, band_rect.max.y),
                ],
                Stroke::new((1.0 * zoom.clamp(0.7, 1.2)).clamp(0.7, 1.4), div_col),
            );
        }
    }

    let base_stroke = match bubble.depth {
        0 => 2.6,
        1 => 2.15,
        2 => 1.4,
        _ => 1.0,
    };
    let stroke_w = (base_stroke * zoom.clamp(0.60, 1.3)).clamp(0.75, 3.4);
    painter.rect_stroke(
        b_screen,
        CornerRadius::same(radius),
        Stroke::new(stroke_w, sc.bubble_border),
        StrokeKind::Inside,
    );
}

fn draw_bezier_arrow(
    painter: &egui::Painter,
    pts: [Pos2; 4],
    color: Color32,
    stroke_width: f32,
    zoom: f32,
) {
    if (pts[3] - pts[0]).length() < 2.0 {
        return;
    }
    let curve = CubicBezierShape::from_points_stroke(
        pts,
        false,
        Color32::TRANSPARENT,
        PathStroke::new(stroke_width, color),
    );
    painter.add(curve);
    draw_arrowhead(
        painter,
        pts[3],
        (pts[3] - pts[2]).normalized(),
        color,
        stroke_width,
        zoom,
    );
}

fn draw_arrowhead(
    painter: &egui::Painter,
    tip: Pos2,
    tangent: Vec2,
    color: Color32,
    stroke_width: f32,
    zoom: f32,
) {
    if tangent.length_sq() < 1e-4 {
        return;
    }
    let head_len = (7.5 * zoom).min(10.5);
    let wing_angle = 0.46_f32;
    let back = -tangent.normalized();
    let left = rotate_vec(back, wing_angle) * head_len;
    let right = rotate_vec(back, -wing_angle) * head_len;

    let head_stroke = Stroke::new(stroke_width, color);
    painter.line_segment([tip, tip + left], head_stroke);
    painter.line_segment([tip, tip + right], head_stroke);
}

#[allow(clippy::too_many_arguments)]
fn draw_ltr_trunk(
    painter: &egui::Painter,
    canvas_rect: Rect,
    camera: &Camera,
    trunk: &LtrTrunk,
    active_ancestors: &HashSet<NodeId>,
    search_set: &HashSet<NodeId>,
    dir_color_map: &HashMap<NodeId, usize>,
    theme_mode: ThemeMode,
    pal: Palette,
) {
    let base_width = (1.55 * camera.zoom.clamp(0.65, 1.25)).clamp(0.95, 2.2);
    let active_width = (2.2 * camera.zoom.clamp(0.65, 1.3)).clamp(1.2, 3.0);

    // 1. Orthogonal rounded-corner bus for every laid-out child (100% node-intersection-free!)
    if !trunk.branches.is_empty() {
        let p_scr = camera.world_to_screen(canvas_rect, trunk.parent_anchor.to_vec2());
        let tx_scr = camera
            .world_to_screen(canvas_rect, Vec2::new(trunk.trunk_x, trunk.parent_anchor.y))
            .x;

        let mut min_y = p_scr.y;
        let mut max_y = p_scr.y;
        let mut max_x = p_scr.x.max(tx_scr);
        let screen_branches: Vec<(NodeId, Pos2)> = trunk
            .branches
            .iter()
            .map(|&(cid, wpos)| {
                let s = camera.world_to_screen(canvas_rect, wpos.to_vec2());
                min_y = min_y.min(s.y);
                max_y = max_y.max(s.y);
                max_x = max_x.max(s.x);
                (cid, s)
            })
            .collect();

        let bounds = Rect::from_min_max(
            Pos2::new(p_scr.x.min(tx_scr) - 20.0, min_y - 20.0),
            Pos2::new(max_x + 20.0, max_y + 20.0),
        );
        if bounds.intersects(canvas_rect) {
            let bus_color = dir_color_map
                .get(&trunk.parent_id)
                .map(|&idx| SubdirColors::for_index(idx, 1, theme_mode).bubble_border)
                .unwrap_or(pal.edge_normal);
            let r_max = (9.0 * camera.zoom).min(12.0);

            // Parent horizontal stem into the vertical bus
            painter.line_segment(
                [p_scr, Pos2::new(tx_scr, p_scr.y)],
                Stroke::new(base_width, bus_color),
            );

            // Vertical bus spine trimmed cleanly so top/bottom rounded elbows never protrude
            let top_trim = if min_y < p_scr.y - 1.5 {
                r_max.min((p_scr.y - min_y) * 0.5)
            } else {
                0.0
            };
            let bot_trim = if max_y > p_scr.y + 1.5 {
                r_max.min((max_y - p_scr.y) * 0.5)
            } else {
                0.0
            };
            if max_y - bot_trim > min_y + top_trim {
                painter.line_segment(
                    [
                        Pos2::new(tx_scr, min_y + top_trim),
                        Pos2::new(tx_scr, max_y - bot_trim),
                    ],
                    Stroke::new(base_width, bus_color),
                );
            }

            // Draw individual child branches (regular pass, then active/search highlights on top)
            for highlight_pass in [false, true] {
                for &(cid, end_scr) in &screen_branches {
                    let is_search = search_set.contains(&cid);
                    let is_active = active_ancestors.contains(&trunk.parent_id)
                        && active_ancestors.contains(&cid);
                    let is_hi = is_search || is_active;
                    if is_hi != highlight_pass {
                        continue;
                    }

                    let col = if is_search {
                        pal.edge_highlight
                    } else if is_active {
                        pal.edge_active
                    } else if let Some(&cidx) = dir_color_map.get(&cid) {
                        SubdirColors::for_index(cidx, 1, theme_mode).bubble_border
                    } else {
                        pal.edge_normal
                    };
                    let sw = if is_hi { active_width } else { base_width };
                    let stroke = Stroke::new(sw, col);

                    let dy = end_scr.y - p_scr.y;
                    let horiz_avail = (end_scr.x - tx_scr).max(0.0);
                    let r = r_max.min(dy.abs() * 0.5).min(horiz_avail * 0.45);

                    if highlight_pass {
                        // Trace active stem + vertical spine segment cleanly onto highlight color
                        painter.line_segment([p_scr, Pos2::new(tx_scr, p_scr.y)], stroke);
                        if dy.abs() > r {
                            painter.line_segment(
                                [
                                    Pos2::new(tx_scr, p_scr.y),
                                    Pos2::new(tx_scr, end_scr.y - dy.signum() * r),
                                ],
                                stroke,
                            );
                        }
                    }

                    if dy.abs() < 1.5 || r < 1.0 {
                        painter.line_segment([Pos2::new(tx_scr, end_scr.y), end_scr], stroke);
                    } else {
                        let elbow_start = Pos2::new(tx_scr, end_scr.y - dy.signum() * r);
                        let corner = Pos2::new(tx_scr, end_scr.y);
                        let elbow_end = Pos2::new(tx_scr + r, end_scr.y);
                        let c1 = elbow_start.lerp(corner, 0.55);
                        let c2 = elbow_end.lerp(corner, 0.55);
                        painter.add(CubicBezierShape::from_points_stroke(
                            [elbow_start, c1, c2, elbow_end],
                            false,
                            Color32::TRANSPARENT,
                            PathStroke::new(sw, col),
                        ));
                        painter.line_segment([elbow_end, end_scr], stroke);
                    }
                    draw_arrowhead(painter, end_scr, Vec2::new(1.0, 0.0), col, sw, camera.zoom);
                }
            }
        }
    }

    // 2. Fallback smooth curve for any manually dragged out-of-order child
    for &(cid, p_world, c_world) in &trunk.fallback_edges {
        let p_rect = camera.world_rect_to_screen(canvas_rect, p_world);
        let c_rect = camera.world_rect_to_screen(canvas_rect, c_world);
        if !p_rect.union(c_rect).expand(60.0).intersects(canvas_rect) {
            continue;
        }
        let is_search = search_set.contains(&cid);
        let is_active =
            active_ancestors.contains(&trunk.parent_id) && active_ancestors.contains(&cid);
        let col = if is_search {
            pal.edge_highlight
        } else if is_active {
            pal.edge_active
        } else {
            pal.edge_normal
        };
        let sw = if is_active || is_search {
            active_width
        } else {
            base_width
        };
        let s = Pos2::new(p_rect.max.x + 2.0, p_rect.center().y);
        let e = Pos2::new(c_rect.min.x - 4.0, c_rect.center().y);
        let dx = ((e.x - s.x).abs() * 0.45).max(36.0 * camera.zoom);
        draw_bezier_arrow(
            painter,
            [s, Pos2::new(s.x + dx, s.y), Pos2::new(e.x - dx, e.y), e],
            col,
            sw,
            camera.zoom,
        );
    }
}

fn rotate_vec(v: Vec2, angle: f32) -> Vec2 {
    let (s, c) = angle.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

#[allow(clippy::too_many_arguments)]
fn draw_node_pill(
    painter: &egui::Painter,
    rect: Rect,
    name: &str,
    is_dir: bool,
    depth: usize,
    is_expanded: bool,
    is_dirty: bool,
    is_selected: bool,
    is_search_hit: bool,
    is_active_search: bool,
    hovered: bool,
    is_dimmed: bool,
    filter_matched: bool,
    child_count: Option<usize>,
    dir_tint: Option<SubdirColors>,
    has_bold_font: bool,
    zoom: f32,
    pal: Palette,
) {
    let base_round = if is_dir {
        match depth {
            0 => 11.0,
            1 => 9.5,
            2 => 8.0,
            _ => 7.0,
        }
    } else {
        6.5
    };
    let rounding = CornerRadius::same(
        (base_round * zoom.clamp(0.55, 1.3))
            .round()
            .clamp(3.0, 14.0) as u8,
    );

    // Search glow ring
    if is_search_hit {
        let glow_r = rect.expand(if is_active_search { 4.5 } else { 2.5 });
        painter.rect_filled(glow_r, rounding, pal.node_search_fill);
        painter.rect_stroke(
            glow_r,
            rounding,
            Stroke::new(
                if is_active_search { 2.2 } else { 1.3 },
                pal.node_search_border,
            ),
            StrokeKind::Outside,
        );
    }

    let dim = |c: Color32| -> Color32 { if is_dimmed { c.gamma_multiply(0.30) } else { c } };

    let bg = dim(if is_dir {
        if let Some(sc) = dir_tint {
            sc.pill_fill
        } else if is_expanded {
            pal.dir_bg_expanded
        } else {
            pal.dir_bg
        }
    } else if is_expanded {
        pal.file_bg_open
    } else {
        pal.file_bg
    });

    let border_col = dim(if is_selected {
        pal.node_selected_border
    } else if filter_matched {
        pal.accent
    } else if is_dirty {
        pal.dirty_accent
    } else if is_dir {
        if let Some(sc) = dir_tint {
            if depth == 0 || is_expanded || hovered {
                sc.accent
            } else {
                sc.bubble_border
            }
        } else if is_expanded || hovered {
            pal.dir_border_expanded
        } else {
            pal.dir_border
        }
    } else if is_expanded || hovered {
        pal.file_border_open
    } else {
        pal.file_border
    });

    let border_w = if is_selected || hovered {
        2.3
    } else if filter_matched {
        1.75
    } else if is_dir {
        match depth {
            0 => 2.4,
            1 => 2.0,
            2 => 1.5,
            _ => 1.15,
        }
    } else if is_expanded {
        1.4
    } else {
        0.95
    };

    painter.rect_filled(rect, rounding, bg);
    painter.rect_stroke(
        rect,
        rounding,
        Stroke::new(border_w, border_col),
        StrokeKind::Inside,
    );

    if zoom < 0.20 {
        return;
    }

    let font_size = if is_dir {
        match depth {
            0 => 16.0,
            1 => 14.6,
            2 => 13.0,
            _ => 11.4,
        }
    } else {
        11.3
    };
    let painter = &painter.with_clip_rect(rect);
    if rect.height() < font_size * 1.15 {
        return;
    }
    let draw_label = |left: f32, right: f32, font: FontId, color: Color32| {
        let width = right - left;
        if width < font.size {
            return;
        }
        let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        let galley = painter.layout_job(job);
        let pos = Pos2::new(left, rect.center().y - galley.size().y * 0.5);
        painter.galley(pos, galley.clone(), color);
        if is_dir && !has_bold_font {
            painter.galley(pos + Vec2::new(0.65, 0.0), galley, color);
        }
    };
    let pad_x = (if is_dir && depth <= 1 { 10.0 } else { 8.0 } * zoom).clamp(3.5, 15.0);

    if is_dir {
        let accent = dir_tint.map(|sc| sc.accent).unwrap_or(pal.dir_icon);
        let icon_scale = match depth {
            0 => 1.25,
            1 => 1.12,
            2 => 0.96,
            _ => 0.84,
        };

        // 1. Vector chevron triangle
        let cx = rect.min.x + pad_x + (3.2 * icon_scale * zoom).clamp(1.8, 6.0);
        let cy = rect.center().y;
        let r = (3.3 * icon_scale * zoom).clamp(1.7, 5.8);
        let tri = if is_expanded {
            vec![
                Pos2::new(cx - r, cy - r * 0.55),
                Pos2::new(cx + r, cy - r * 0.55),
                Pos2::new(cx, cy + r * 0.8),
            ]
        } else {
            vec![
                Pos2::new(cx - r * 0.55, cy - r),
                Pos2::new(cx + r * 0.85, cy),
                Pos2::new(cx - r * 0.55, cy + r),
            ]
        };
        painter.add(egui::Shape::convex_polygon(tri, accent, Stroke::NONE));

        // 2. Crisp vector folder silhouette icon scaled by directory tier
        let fx = cx + r + (4.5 * zoom).clamp(2.5, 7.0);
        let fw = (11.0 * icon_scale * zoom).clamp(5.0, 19.0);
        let fh = (8.4 * icon_scale * zoom).clamp(4.0, 14.5);
        let f_top = cy - fh * 0.5;
        let folder_body =
            Rect::from_min_size(Pos2::new(fx, f_top + fh * 0.22), Vec2::new(fw, fh * 0.78));
        let folder_tab = Rect::from_min_size(Pos2::new(fx, f_top), Vec2::new(fw * 0.48, fh * 0.34));
        let f_round = CornerRadius::same((1.8 * zoom).round().clamp(1.0, 3.0) as u8);
        painter.rect_filled(folder_tab, f_round, accent);
        painter.rect_filled(folder_body, f_round, accent);

        // Reserve right-side badge width (ROOT tag + count badge)
        let mut right_cursor = rect.max.x - pad_x * 0.65;
        if let Some(count) = child_count
            && rect.height() >= 20.0
            && right_cursor - fx - fw > 55.0 + count.to_string().len() as f32 * 6.4
        {
            let badge_text = count.to_string();
            let badge_w = badge_text.len() as f32 * 6.4 + 9.0;
            let badge_h = 15.5 * icon_scale.min(1.12);
            let badge_rect = Rect::from_center_size(
                Pos2::new(right_cursor - badge_w * 0.5, rect.center().y),
                Vec2::new(badge_w, badge_h),
            );
            painter.rect_filled(badge_rect, CornerRadius::same(7), pal.badge_bg);
            painter.text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                badge_text,
                FontId::proportional(9.6),
                pal.badge_text,
            );
            right_cursor = badge_rect.min.x - (5.0 * zoom).clamp(2.5, 7.0);
        }

        // Prominent "ROOT" accent pill badge on Workspace Root (depth 0)
        if depth == 0 && right_cursor - fx - fw > 88.0 {
            let tag_w = 36.0;
            let tag_h = 16.5;
            let tag_rect = Rect::from_center_size(
                Pos2::new(right_cursor - tag_w * 0.5, rect.center().y),
                Vec2::new(tag_w, tag_h),
            );
            painter.rect_filled(tag_rect, CornerRadius::same(5), accent);
            painter.text(
                tag_rect.center(),
                Align2::CENTER_CENTER,
                "ROOT",
                FontId::proportional(8.8),
                Color32::WHITE,
            );
            right_cursor = tag_rect.min.x - (6.0 * zoom).clamp(3.0, 8.0);
        }

        // 3. Bold directory name
        let text_x = fx + fw + (5.5 * zoom).clamp(3.0, 8.5);
        let dir_font = if has_bold_font {
            FontId::new(
                font_size,
                egui::FontFamily::Name(DIR_BOLD_FONT_FAMILY.into()),
            )
        } else {
            FontId::proportional(font_size)
        };
        draw_label(text_x, right_cursor, dir_font, pal.dir_text);
    } else {
        // File extension color dot
        let dot_r = (3.6 * zoom).clamp(2.0, 5.5);
        let dot_pos = Pos2::new(rect.min.x + pad_x + dot_r, rect.center().y);
        let dot_col = dim(if is_dirty {
            pal.dirty_accent
        } else {
            pal.file_extension_color(name)
        });
        painter.circle_filled(dot_pos, dot_r, dot_col);

        let text_x = dot_pos.x + dot_r + (6.5 * zoom).clamp(3.0, 9.0);
        draw_label(
            text_x,
            rect.max.x - pad_x - if is_dirty { 8.0 } else { 0.0 },
            FontId::monospace(font_size * 0.94),
            dim(pal.file_text),
        );
        // Unsaved dirty dot on far right
        if is_dirty {
            painter.circle_filled(
                Pos2::new(rect.max.x - pad_x * 0.85, rect.center().y),
                (3.2 * zoom).clamp(2.0, 5.0),
                pal.dirty_accent,
            );
        }
    }
}

fn compute_minimap_rect(canvas_rect: Rect) -> Rect {
    let size = Vec2::new(210.0, 142.0)
        * (canvas_rect.width() / 840.0)
            .min(canvas_rect.height() / 568.0)
            .clamp(0.0, 1.0);
    let pad = 14.0;
    Rect::from_min_size(
        Pos2::new(
            canvas_rect.max.x - size.x - pad,
            canvas_rect.max.y - size.y - pad,
        ),
        size,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_minimap(
    ui: &mut Ui,
    canvas_rect: Rect,
    minimap_rect: Rect,
    tree: &FileTree,
    bubbles: &[DirectoryBubble],
    camera: &mut Camera,
    selected_node: Option<NodeId>,
    theme_mode: ThemeMode,
    pal: Palette,
) {
    let Some(tree_bounds) = compute_tree_bounds(tree) else {
        return;
    };

    // Include current viewport inside minimap bounds so user never gets lost
    let vp_world_min = camera.screen_to_world(canvas_rect, canvas_rect.min);
    let vp_world_max = camera.screen_to_world(canvas_rect, canvas_rect.max);
    let vp_world = Rect::from_min_max(vp_world_min.to_pos2(), vp_world_max.to_pos2());
    let world_bounds = tree_bounds.union(vp_world).expand(120.0);

    let painter = ui.painter().with_clip_rect(canvas_rect);
    let rounding = CornerRadius::same(8);
    painter.rect_filled(minimap_rect, rounding, pal.minimap_bg);
    painter.rect_stroke(
        minimap_rect,
        rounding,
        Stroke::new(1.0, pal.minimap_border),
        StrokeKind::Inside,
    );

    let inner = minimap_rect.shrink(10.0);
    let scale_x = inner.width() / world_bounds.width().max(1.0);
    let scale_y = inner.height() / world_bounds.height().max(1.0);
    let scale = scale_x.min(scale_y);

    let content_size = world_bounds.size() * scale;
    let origin = inner.center() - content_size * 0.5;

    let to_mini = |w: Pos2| -> Pos2 { origin + (w - world_bounds.min) * scale };
    let from_mini = |m: Pos2| -> Vec2 { world_bounds.min.to_vec2() + (m - origin) / scale };

    // Colored subdirectory bubbles in miniature
    for bubble in bubbles {
        let r = Rect::from_min_max(to_mini(bubble.rect.min), to_mini(bubble.rect.max));
        let sc = SubdirColors::for_index(bubble.color_idx, bubble.depth, theme_mode);
        painter.rect_filled(r, CornerRadius::same(2), sc.bubble_fill);
        painter.rect_stroke(
            r,
            CornerRadius::same(2),
            Stroke::new(0.7, sc.bubble_border),
            StrokeKind::Inside,
        );
    }

    // Nodes & open editor rects
    for id in tree.visible_nodes() {
        let Some(node) = tree.get(id) else {
            continue;
        };
        if let Some(ed_w) = node_editor_rect_in(tree, node) {
            let r = Rect::from_min_max(to_mini(ed_w.min), to_mini(ed_w.max));
            painter.rect_filled(r, CornerRadius::same(1), pal.editor_header_bg);
            painter.rect_stroke(
                r,
                CornerRadius::same(1),
                Stroke::new(
                    0.8,
                    if node.is_dirty() {
                        pal.dirty_accent
                    } else {
                        pal.editor_border
                    },
                ),
                StrokeKind::Inside,
            );
        }
        let p = to_mini(node.pos.to_pos2());
        let col = if selected_node == Some(id) {
            pal.accent
        } else if node.is_dirty() {
            pal.dirty_accent
        } else if node.is_dir() {
            pal.dir_icon
        } else {
            pal.file_text
        };
        painter.circle_filled(p, if node.is_dir() { 2.8 } else { 2.1 }, col);
    }

    // Current viewport rectangle
    let vp_mini = Rect::from_min_max(to_mini(vp_world.min), to_mini(vp_world.max))
        .intersect(minimap_rect.shrink(2.0));
    painter.rect_filled(vp_mini, CornerRadius::same(2), pal.minimap_viewport_fill);
    painter.rect_stroke(
        vp_mini,
        CornerRadius::same(2),
        Stroke::new(1.2, pal.minimap_viewport_stroke),
        StrokeKind::Inside,
    );

    // Click or drag minimap to pan main camera smoothly
    let resp = ui.interact(
        minimap_rect,
        Id::unique("swiftview_minimap"),
        Sense::click_and_drag(),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        camera.cancel_animation();
        camera.center = from_mini(pos);
    }
}

fn node_matches_ext_filter(name: &str, ext_filter: Option<&str>) -> bool {
    let Some(ext) = ext_filter else {
        return true;
    };
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn find_drop_target_dir(
    tree: &FileTree,
    bubbles: &[DirectoryBubble],
    visible_dir_pills: &[(NodeId, Rect)],
    camera: &Camera,
    canvas_rect: Rect,
    dragged_id: NodeId,
    pointer_screen: Pos2,
) -> Option<NodeId> {
    let current_parent = tree.get(dragged_id).and_then(|n| n.parent);
    let subtree = tree.collect_subtree_ids(dragged_id);

    let is_valid = |dir_id: NodeId| -> bool {
        dir_id != dragged_id
            && current_parent != Some(dir_id)
            && !subtree.contains(&dir_id)
            && tree.get(dir_id).is_some_and(|n| n.is_dir())
    };

    // 1. Direct drop onto a directory pill (highest priority, supports collapsed folders too)
    for &(dir_id, pill_r) in visible_dir_pills {
        if is_valid(dir_id) && pill_r.expand(6.0).contains(pointer_screen) {
            return Some(dir_id);
        }
    }

    // 2. Drop anywhere inside a directory bubble (deepest nested bubble checked first)
    for bubble in bubbles.iter().rev() {
        if is_valid(bubble.dir_id) {
            let b_screen = camera.world_rect_to_screen(canvas_rect, bubble.rect);
            if b_screen.contains(pointer_screen) {
                return Some(bubble.dir_id);
            }
        }
    }

    None
}

#[allow(clippy::too_many_arguments)]
fn draw_drop_target_highlight(
    painter: &egui::Painter,
    tree: &FileTree,
    bubbles: &[DirectoryBubble],
    camera: &Camera,
    canvas_rect: Rect,
    drag_id: NodeId,
    target_dir_id: NodeId,
    pal: Palette,
) {
    let target_rect = bubbles
        .iter()
        .find(|b| b.dir_id == target_dir_id)
        .map(|b| camera.world_rect_to_screen(canvas_rect, b.rect))
        .or_else(|| {
            tree.get(target_dir_id).map(|n| {
                camera
                    .world_rect_to_screen(canvas_rect, node_pill_rect_in(tree, n))
                    .expand(4.0)
            })
        });

    let Some(r) = target_rect else {
        return;
    };

    let fill = Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 34);
    painter.rect_filled(r, CornerRadius::same(10), fill);
    painter.rect_stroke(
        r,
        CornerRadius::same(10),
        Stroke::new(2.4, pal.accent),
        StrokeKind::Inside,
    );

    let item_name = tree.get(drag_id).map(|n| n.name.as_str()).unwrap_or("item");
    let dir_name = tree
        .get(target_dir_id)
        .map(|n| n.name.as_str())
        .unwrap_or("folder");
    let badge_text = format!("Move {item_name} -> {dir_name}/");
    let badge_w = (badge_text.chars().count() as f32 * 6.8 + 18.0).clamp(130.0, 320.0);
    if canvas_rect.width() < badge_w + 16.0 {
        return;
    }
    let badge_pos = Pos2::new(
        (r.center().x).clamp(
            canvas_rect.min.x + badge_w * 0.5 + 8.0,
            canvas_rect.max.x - badge_w * 0.5 - 8.0,
        ),
        (r.min.y - 16.0).max(canvas_rect.min.y + 18.0),
    );
    let badge_rect = Rect::from_center_size(badge_pos, Vec2::new(badge_w, 24.0));
    painter.rect_filled(badge_rect, CornerRadius::same(6), pal.accent);
    painter.text(
        badge_rect.center(),
        Align2::CENTER_CENTER,
        badge_text,
        FontId::proportional(11.5),
        Color32::WHITE,
    );
}

fn compute_open_editors_bar_rect(canvas_rect: Rect) -> Rect {
    let w = (canvas_rect.width() - 24.0).clamp(180.0, 760.0);
    Rect::from_min_size(
        Pos2::new(canvas_rect.min.x + 12.0, canvas_rect.min.y + 10.0),
        Vec2::new(w, 32.0),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_open_editors_bar(
    ui: &mut Ui,
    canvas_rect: Rect,
    bar_rect: Rect,
    tree: &FileTree,
    open_ids: &[NodeId],
    selected_node: Option<NodeId>,
    pal: Palette,
    actions: &mut Vec<CanvasAction>,
) {
    let painter = ui.painter().with_clip_rect(canvas_rect);
    let bar_bg = Color32::from_rgba_unmultiplied(
        pal.toolbar_bg.r(),
        pal.toolbar_bg.g(),
        pal.toolbar_bg.b(),
        235,
    );
    painter.rect_filled(bar_rect, CornerRadius::same(8), bar_bg);
    painter.rect_stroke(
        bar_rect,
        CornerRadius::same(8),
        Stroke::new(1.0, pal.toolbar_border),
        StrokeKind::Inside,
    );

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(bar_rect.shrink2(Vec2::new(8.0, 3.0)))
            .id_salt("open_editors_quick_bar"),
        |ui| {
            ui.set_clip_rect(canvas_rect.intersect(bar_rect));
            egui::ScrollArea::horizontal()
                .id_salt("open_editors_quick_scroll")
                .auto_shrink([false, true])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(
                            RichText::new(format!("Open ({}):", open_ids.len()))
                                .size(11.0)
                                .strong()
                                .color(pal.muted_text),
                        );

                        for &id in open_ids {
                            let Some(node) = tree.get(id) else {
                                continue;
                            };
                            let is_sel = selected_node == Some(id);
                            let is_dirty = node.is_dirty();
                            let chip_fill = if is_sel {
                                Color32::from_rgba_unmultiplied(
                                    pal.accent.r(),
                                    pal.accent.g(),
                                    pal.accent.b(),
                                    52,
                                )
                            } else {
                                pal.badge_bg
                            };
                            let chip_border = if is_sel {
                                pal.accent
                            } else if is_dirty {
                                pal.dirty_accent
                            } else {
                                pal.toolbar_border
                            };

                            egui::Frame::NONE
                                .fill(chip_fill)
                                .stroke(Stroke::new(1.0, chip_border))
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(egui::Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.horizontal_centered(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        let (dot_r, _) = ui
                                            .allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                        let dot_col = if is_dirty {
                                            pal.dirty_accent
                                        } else {
                                            pal.file_extension_color(&node.name)
                                        };
                                        ui.painter().circle_filled(dot_r.center(), 3.0, dot_col);

                                        let lbl = if is_dirty {
                                            format!("{} •", node.name)
                                        } else {
                                            node.name.clone()
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(lbl).size(11.0).color(
                                                        if is_dirty {
                                                            pal.dirty_accent
                                                        } else {
                                                            pal.dir_text
                                                        },
                                                    ),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_text(tree.relative_path_display(id))
                                            .clicked()
                                        {
                                            actions.push(CanvasAction::FocusOpenEditor(id));
                                        }

                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("×")
                                                        .size(11.5)
                                                        .color(pal.muted_text),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_text("Close editor")
                                            .clicked()
                                        {
                                            actions.push(CanvasAction::CloseEditor(id));
                                        }
                                    });
                                });
                        }
                    });
                });
        },
    );
}

fn draw_os_drop_overlay(
    painter: &egui::Painter,
    canvas_rect: Rect,
    theme_mode: ThemeMode,
    pal: Palette,
) {
    painter.rect_filled(
        canvas_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(0, 0, 0, if theme_mode.is_dark() { 130 } else { 65 }),
    );
    let box_rect = Rect::from_center_size(canvas_rect.center(), Vec2::new(400.0, 118.0));
    painter.rect_filled(box_rect, CornerRadius::same(14), pal.toolbar_bg);
    painter.rect_stroke(
        box_rect,
        CornerRadius::same(14),
        Stroke::new(2.2, pal.accent),
        StrokeKind::Inside,
    );
    painter.text(
        Pos2::new(box_rect.center().x, box_rect.center().y - 12.0),
        Align2::CENTER_CENTER,
        "Drop Folder or File to Open",
        FontId::proportional(17.0),
        pal.dir_text,
    );
    painter.text(
        Pos2::new(box_rect.center().x, box_rect.center().y + 16.0),
        Align2::CENTER_CENTER,
        "Folders switch workspace • Files open directly in an editor",
        FontId::proportional(12.0),
        pal.muted_text,
    );
}

fn render_welcome_overlay(
    ui: &mut Ui,
    canvas_rect: Rect,
    recent_folders: &[PathBuf],
    pal: Palette,
    actions: &mut Vec<CanvasAction>,
) {
    let visible_recents = recent_folders.len().min(5);
    let extra_h = if visible_recents > 0 {
        38.0 + visible_recents as f32 * 30.0
    } else {
        0.0
    };
    let card_size = Vec2::new(460.0, 226.0 + extra_h);
    let card_rect = Rect::from_center_size(canvas_rect.center(), card_size);
    let painter = ui.painter().with_clip_rect(canvas_rect);

    painter.rect_filled(card_rect, CornerRadius::same(12), pal.toolbar_bg);
    painter.rect_stroke(
        card_rect,
        CornerRadius::same(12),
        Stroke::new(1.2, pal.toolbar_border),
        StrokeKind::Inside,
    );

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(card_rect.shrink(24.0))
            .id_salt("welcome_card"),
        |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("SwiftView")
                        .size(26.0)
                        .strong()
                        .color(pal.dir_text),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Explore directories as a spatial tree and edit files side-by-side in individual scrollable rectangles.",
                    )
                    .size(13.0)
                    .color(pal.muted_text),
                );
                ui.add_space(20.0);

                if ui
                    .add_sized(
                        Vec2::new(200.0, 40.0),
                        egui::Button::new(
                            RichText::new("Open Folder...")
                                .size(14.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(pal.accent)
                        .corner_radius(CornerRadius::same(8)),
                    )
                    .clicked()
                {
                    actions.push(CanvasAction::OpenFolderDialog);
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new("or press Cmd/Ctrl+O • or drop a folder here")
                        .size(11.5)
                        .color(pal.muted_text),
                );

                if visible_recents > 0 {
                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Recent Folders")
                            .size(11.5)
                            .strong()
                            .color(pal.muted_text),
                    );
                    ui.add_space(4.0);
                    for folder in recent_folders.iter().take(5) {
                        let name = folder
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| folder.display().to_string());
                        let full = folder.display().to_string();
                        if ui
                            .add_sized(
                                Vec2::new(390.0, 24.0),
                                egui::Button::new(
                                    RichText::new(format!("{name}  —  {full}"))
                                        .size(11.5)
                                        .color(pal.dir_text),
                                )
                                .fill(pal.badge_bg)
                                .corner_radius(CornerRadius::same(6)),
                            )
                            .on_hover_text(&full)
                            .clicked()
                        {
                            actions.push(CanvasAction::OpenRecentFolder(folder.clone()));
                        }
                    }
                }
            });
        },
    );
}

/// Convenience helper returning the ideal target world rect when zooming to focus a node.
pub fn focus_world_rect_for_node(tree: &FileTree, id: NodeId) -> Option<Rect> {
    tree.get(id).map(|n| node_total_rect_in(tree, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_font_stays_constant_across_zoom_levels() {
        let ctx = egui::Context::default();
        for zoom in [0.65, 1.0, 2.0] {
            let mut frame = ctx.run_ui(Default::default(), |ui| {
                let rect =
                    Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::new(160.0, 25.0) * zoom);
                draw_node_pill(
                    ui.painter(),
                    rect,
                    "example.rs",
                    false,
                    1,
                    false,
                    false,
                    false,
                    false,
                    false,
                    false,
                    false,
                    false,
                    None,
                    None,
                    false,
                    zoom,
                    Palette::for_mode(ThemeMode::Dark),
                );
            });
            frame.textures_delta.clear();
            let label = frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(text) => Some(text),
                    _ => None,
                })
                .expect("visible file label");
            assert_eq!(
                label.galley.job.sections[0].format.font_id.size,
                11.3 * 0.94
            );
            assert!(label.galley.size().x <= 160.0 * zoom);
        }
    }

    #[test]
    fn resize_fits_large_tree_and_preserves_manual_zoom_between_resizes() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..60 {
            std::fs::write(tmp.path().join(format!("{i}.rs")), "").unwrap();
        }
        let mut tree = FileTree::open_directory(tmp.path().to_owned(), false).unwrap();
        crate::layout::layout_tree(&mut tree, LayoutMode::LeftToRight, true);
        let mut camera = Camera::default();
        camera.resize_to_canvas(
            &tree,
            Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0)),
        );
        let initial = camera.zoom;
        let small = Rect::from_min_size(Pos2::ZERO, Vec2::new(420.0, 280.0));
        camera.resize_to_canvas(&tree, small);
        assert!(camera.zoom < initial && camera.zoom < 0.22);
        assert!(small.contains_rect(
            camera.world_rect_to_screen(small, compute_tree_bounds(&tree).unwrap())
        ));
        camera.zoom_at(small, small.center(), 2.0);
        let manual = camera.zoom;
        camera.resize_to_canvas(&tree, small);
        assert_eq!(camera.zoom, manual);
    }

    #[test]
    fn camera_world_screen_roundtrip_and_zoom_anchor() {
        let canvas = Rect::from_min_size(Pos2::new(0.0, 40.0), Vec2::new(1200.0, 800.0));
        let mut cam = Camera {
            center: Vec2::new(120.0, -45.0),
            zoom: 1.25,
            ..Default::default()
        };

        let pt = Vec2::new(250.0, 90.0);
        let screen = cam.world_to_screen(canvas, pt);
        let back = cam.screen_to_world(canvas, screen);
        assert!((back - pt).length() < 1e-3);

        // Zooming around an anchor must keep that world coordinate pinned under the anchor
        let anchor = Pos2::new(820.0, 310.0);
        let world_before = cam.screen_to_world(canvas, anchor);
        cam.zoom_at(canvas, anchor, 1.4);
        let world_after = cam.screen_to_world(canvas, anchor);
        assert!((world_after - world_before).length() < 1e-3);
    }
}
