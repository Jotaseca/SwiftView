use std::time::Duration;

use egui::text::{CCursor, CCursorRange};
use egui::{
    Align, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Layout, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2,
};

use crate::highlight::{SyntaxHighlighter, count_matches};
use crate::theme::{Palette, ThemeMode};
use crate::tree::{FileEditorState, FileTree, MAX_EDITOR_SIZE, MIN_EDITOR_SIZE, NodeId};

/// Actions emitted by a file's scrollable editor rectangle during a frame.
#[derive(Debug, Clone)]
pub enum EditorAction {
    Focus(NodeId),
    Save(NodeId),
    Revert(NodeId),
    Close(NodeId),
    ToggleMaximize(NodeId),
    DragNode { id: NodeId, world_delta: Vec2 },
    DragNodeStopped(NodeId),
    Resize { id: NodeId, new_world_size: Vec2 },
    ZoomToFitNode(NodeId),
}

/// Configuration passed into each open file editor rectangle.
pub struct EditorRenderConfig {
    pub theme_mode: ThemeMode,
    pub palette: Palette,
    pub zoom: f32,
    pub base_font_size: f32,
    pub syntax_highlighting: bool,
    pub show_line_numbers: bool,
    pub is_focused: bool,
    pub global_search: String,
}

/// Render an open file's scrollable editor rectangle at `card_screen_rect`, clipped to `canvas_rect`.
#[allow(clippy::too_many_arguments)]
pub fn render_editor_card(
    canvas_ui: &mut Ui,
    canvas_rect: Rect,
    card_screen_rect: Rect,
    tree: &mut FileTree,
    node_id: NodeId,
    highlighter: &mut SyntaxHighlighter,
    cfg: &EditorRenderConfig,
    actions: &mut Vec<EditorAction>,
) {
    if !card_screen_rect.intersects(canvas_rect) {
        return;
    }

    if cfg.zoom < 0.48 || card_screen_rect.width() < 180.0 || card_screen_rect.height() < 108.0 {
        render_zoomed_out_preview(
            canvas_ui,
            canvas_rect,
            card_screen_rect,
            tree,
            node_id,
            cfg,
            actions,
        );
        return;
    }

    render_editor_surface(
        canvas_ui,
        canvas_rect,
        card_screen_rect,
        tree,
        node_id,
        highlighter,
        cfg,
        false,
        actions,
    );
}

/// Render a full-canvas distraction-free maximized editor overlay for `node_id`.
#[allow(clippy::too_many_arguments)]
pub fn render_maximized_editor(
    canvas_ui: &mut Ui,
    canvas_rect: Rect,
    tree: &mut FileTree,
    node_id: NodeId,
    highlighter: &mut SyntaxHighlighter,
    cfg: &EditorRenderConfig,
    actions: &mut Vec<EditorAction>,
) {
    let painter = canvas_ui.painter().with_clip_rect(canvas_rect);
    // Soft scrim behind maximized focus editor
    painter.rect_filled(
        canvas_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(0, 0, 0, if cfg.theme_mode.is_dark() { 145 } else { 75 }),
    );

    let pad_x = (canvas_rect.width() * 0.045).clamp(18.0, 64.0);
    let pad_y = (canvas_rect.height() * 0.04).clamp(16.0, 44.0);
    let max_rect = canvas_rect.shrink2(Vec2::new(pad_x, pad_y));

    let max_cfg = EditorRenderConfig {
        theme_mode: cfg.theme_mode,
        palette: cfg.palette,
        zoom: 1.08,
        base_font_size: cfg.base_font_size,
        syntax_highlighting: cfg.syntax_highlighting,
        show_line_numbers: cfg.show_line_numbers,
        is_focused: true,
        global_search: cfg.global_search.clone(),
    };

    render_editor_surface(
        canvas_ui,
        canvas_rect,
        max_rect,
        tree,
        node_id,
        highlighter,
        &max_cfg,
        true,
        actions,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_editor_surface(
    canvas_ui: &mut Ui,
    canvas_rect: Rect,
    card_screen_rect: Rect,
    tree: &mut FileTree,
    node_id: NodeId,
    highlighter: &mut SyntaxHighlighter,
    cfg: &EditorRenderConfig,
    maximized: bool,
    actions: &mut Vec<EditorAction>,
) {
    let pal = cfg.palette;

    let (name, rel_path, is_dirty, has_error, lang_label, editor_world_size, can_undo, can_redo) = {
        let Some(node) = tree.get(node_id) else {
            return;
        };
        let dirty = node.is_dirty();
        let has_err = node
            .editor
            .as_ref()
            .is_some_and(|e| e.is_binary || e.load_error.is_some());
        let lang = highlighter.language_label(&node.name);
        let can_u = node.editor.as_ref().is_some_and(FileEditorState::can_undo);
        let can_r = node.editor.as_ref().is_some_and(FileEditorState::can_redo);
        (
            node.name.clone(),
            tree.relative_path_display(node_id),
            dirty,
            has_err,
            lang,
            node.editor_size,
            can_u,
            can_r,
        )
    };

    let clip_rect = canvas_rect.intersect(card_screen_rect.expand(4.0));
    let card_painter = canvas_ui.painter().with_clip_rect(canvas_rect);

    let shadow_rect = card_screen_rect.translate(Vec2::new(
        0.0,
        if maximized {
            8.0
        } else {
            4.0 * cfg.zoom.clamp(0.5, 1.3)
        },
    ));
    let rounding = CornerRadius::same(if maximized {
        10
    } else {
        (6.0 * cfg.zoom.clamp(0.6, 1.3)).round() as u8
    });
    card_painter.rect_filled(
        shadow_rect,
        rounding,
        Color32::from_rgba_unmultiplied(0, 0, 0, if cfg.theme_mode.is_dark() { 130 } else { 42 }),
    );

    let border_color = if cfg.is_focused {
        pal.editor_border_focused
    } else if is_dirty {
        pal.dirty_accent
    } else {
        pal.editor_border
    };
    let border_width = if cfg.is_focused { 1.8 } else { 1.35 };

    card_painter.rect_filled(card_screen_rect, rounding, pal.editor_bg);

    let header_h = if maximized {
        34.0
    } else {
        (28.0 * cfg.zoom.clamp(0.75, 1.25)).clamp(22.0, 36.0)
    };
    let footer_h = if maximized {
        24.0
    } else {
        (20.0 * cfg.zoom.clamp(0.75, 1.2)).clamp(17.0, 26.0)
    };
    let header_rect = Rect::from_min_size(
        card_screen_rect.min,
        Vec2::new(card_screen_rect.width(), header_h),
    );
    let footer_rect = Rect::from_min_size(
        Pos2::new(card_screen_rect.min.x, card_screen_rect.max.y - footer_h),
        Vec2::new(card_screen_rect.width(), footer_h),
    );

    card_painter.rect_filled(
        header_rect,
        CornerRadius {
            nw: rounding.nw,
            ne: rounding.ne,
            sw: 0,
            se: 0,
        },
        pal.editor_header_bg,
    );
    card_painter.rect_filled(
        footer_rect,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: rounding.sw,
            se: rounding.se,
        },
        pal.editor_footer_bg,
    );

    let divider_stroke = Stroke::new(1.0, pal.toolbar_border);
    card_painter.line_segment(
        [
            Pos2::new(header_rect.min.x, header_rect.max.y),
            Pos2::new(header_rect.max.x, header_rect.max.y),
        ],
        divider_stroke,
    );
    card_painter.line_segment(
        [
            Pos2::new(footer_rect.min.x, footer_rect.min.y),
            Pos2::new(footer_rect.max.x, footer_rect.min.y),
        ],
        divider_stroke,
    );

    let ui_font_size = if maximized { 12.5 } else { 11.5 };
    let code_font_size = cfg.base_font_size;
    let scope_tag = if maximized { "max" } else { "card" };

    let builder =
        UiBuilder::new()
            .max_rect(card_screen_rect)
            .id_salt(("editor_scope", scope_tag, node_id));

    canvas_ui.scope_builder(builder, |ui| {
        ui.set_clip_rect(clip_rect);

        let bg_catch = ui.interact(
            card_screen_rect.intersect(canvas_rect),
            Id::unique(("editor_bg_catch", scope_tag, node_id)),
            Sense::click(),
        );
        if bg_catch.clicked() {
            actions.push(EditorAction::Focus(node_id));
        }

        // ── 1. HEADER BAR ──────────────────────────────────────────────────────
        let header_ui_rect = header_rect.shrink2(Vec2::new(8.0, 2.0));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(header_ui_rect)
                .id_salt(("editor_hdr", scope_tag, node_id)),
            |ui| {
                ui.set_clip_rect(canvas_rect.intersect(header_rect));
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;

                    let ext_color = pal.file_extension_color(&name);
                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    ui.painter()
                        .circle_filled(dot_rect.center(), 3.5, ext_color);

                    let title_text = if maximized {
                        if is_dirty {
                            format!("{rel_path} •")
                        } else {
                            rel_path.clone()
                        }
                    } else if is_dirty {
                        format!("{name} •")
                    } else {
                        name.clone()
                    };
                    let title_color = if is_dirty {
                        pal.dirty_accent
                    } else {
                        pal.file_text
                    };
                    let title_sense = if maximized {
                        Sense::click()
                    } else {
                        Sense::click_and_drag()
                    };
                    let compact = header_ui_rect.width() < 420.0;
                    let controls_width = if compact { 118.0 } else { 300.0 };
                    let title_width = (ui.available_width() - controls_width).clamp(16.0, 280.0);
                    let title_resp = ui
                        .add_sized(
                            Vec2::new(title_width, header_ui_rect.height()),
                            egui::Label::new(
                                RichText::new(title_text)
                                    .size(ui_font_size)
                                    .strong()
                                    .color(title_color),
                            )
                            .truncate()
                            .sense(title_sense),
                        )
                        .on_hover_text(format!(
                            "{rel_path}\n{}",
                            if maximized {
                                "Press Esc or Restore to return to tree"
                            } else {
                                "Drag title bar to move node"
                            }
                        ));

                    if title_resp.clicked() {
                        actions.push(EditorAction::Focus(node_id));
                    }
                    if !maximized {
                        if title_resp.dragged() {
                            actions.push(EditorAction::Focus(node_id));
                            actions.push(EditorAction::DragNode {
                                id: node_id,
                                world_delta: title_resp.drag_delta() / cfg.zoom,
                            });
                        }
                        if title_resp.drag_stopped() {
                            actions.push(EditorAction::DragNodeStopped(node_id));
                        }
                        if title_resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::Grab);
                        }
                    }

                    let feedback_text = tree
                        .get(node_id)
                        .and_then(|n| n.editor.as_ref())
                        .and_then(|e| e.save_feedback.as_ref())
                        .filter(|(_, ts)| ts.elapsed() < Duration::from_secs(2))
                        .map(|(msg, _)| msg.clone());
                    if let Some(msg) =
                        feedback_text.filter(|_| ui.available_width() > controls_width + 100.0)
                    {
                        ui.label(
                            RichText::new(msg)
                                .size(ui_font_size * 0.88)
                                .strong()
                                .color(pal.save_accent),
                        );
                    }

                    // Right-aligned individual file actions
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("×")
                                        .size(ui_font_size + 1.0)
                                        .color(pal.muted_text),
                                )
                                .frame(false),
                            )
                            .on_hover_text(if maximized {
                                "Close editor"
                            } else {
                                "Collapse editor"
                            })
                            .clicked()
                        {
                            actions.push(EditorAction::Close(node_id));
                        }

                        // Maximize / Restore focus mode button
                        let max_lbl = if maximized { "Restore" } else { "Max" };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(max_lbl).size(ui_font_size * 0.86).color(
                                        if maximized {
                                            pal.accent
                                        } else {
                                            pal.muted_text
                                        },
                                    ),
                                )
                                .frame(false),
                            )
                            .on_hover_text(if maximized {
                                "Return to spatial tree canvas (Esc)"
                            } else {
                                "Maximize for distraction-free editing"
                            })
                            .clicked()
                        {
                            actions.push(EditorAction::ToggleMaximize(node_id));
                        }

                        if !has_error {
                            if !compact
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Reload")
                                                .size(ui_font_size * 0.86)
                                                .color(pal.muted_text),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Reload / revert this file from disk")
                                    .clicked()
                            {
                                actions.push(EditorAction::Revert(node_id));
                            }

                            let find_active = tree
                                .get(node_id)
                                .and_then(|n| n.editor.as_ref())
                                .is_some_and(|e| e.find_open);
                            let find_color = if find_active {
                                pal.accent
                            } else {
                                pal.muted_text
                            };
                            if !compact
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Find")
                                                .size(ui_font_size * 0.86)
                                                .color(find_color),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Find in this file")
                                    .clicked()
                            {
                                if let Some(ed) =
                                    tree.get_mut(node_id).and_then(|n| n.editor.as_mut())
                                {
                                    ed.find_open = !ed.find_open;
                                }
                                actions.push(EditorAction::Focus(node_id));
                            }

                            // Undo / Redo controls (shown in maximized view or when history exists)
                            if !compact
                                && (maximized || can_redo)
                                && ui
                                    .add_enabled(
                                        can_redo,
                                        egui::Button::new(
                                            RichText::new("Redo").size(ui_font_size * 0.84).color(
                                                if can_redo {
                                                    pal.file_text
                                                } else {
                                                    pal.muted_text
                                                },
                                            ),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Redo (Cmd/Ctrl+Shift+Z)")
                                    .clicked()
                                && let Some(ed) =
                                    tree.get_mut(node_id).and_then(|n| n.editor.as_mut())
                            {
                                ed.redo();
                            }
                            if !compact
                                && (maximized || can_undo)
                                && ui
                                    .add_enabled(
                                        can_undo,
                                        egui::Button::new(
                                            RichText::new("Undo").size(ui_font_size * 0.84).color(
                                                if can_undo {
                                                    pal.file_text
                                                } else {
                                                    pal.muted_text
                                                },
                                            ),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Undo (Cmd/Ctrl+Z)")
                                    .clicked()
                                && let Some(ed) =
                                    tree.get_mut(node_id).and_then(|n| n.editor.as_mut())
                            {
                                ed.undo();
                            }

                            // Individual Save button
                            let save_btn = if is_dirty {
                                egui::Button::new(
                                    RichText::new("Save")
                                        .size(ui_font_size * 0.90)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(pal.save_accent)
                                .corner_radius(CornerRadius::same(4))
                            } else {
                                egui::Button::new(
                                    RichText::new("Save")
                                        .size(ui_font_size * 0.90)
                                        .color(pal.muted_text),
                                )
                                .fill(pal.badge_bg)
                                .corner_radius(CornerRadius::same(4))
                            };

                            if ui
                                .add_enabled(is_dirty, save_btn)
                                .on_hover_text("Save this file individually (Cmd/Ctrl+S)")
                                .clicked()
                            {
                                actions.push(EditorAction::Save(node_id));
                            }
                        }
                    });
                });
            },
        );

        // ── 2. OPTIONAL IN-FILE FIND BAR ───────────────────────────────────────
        let find_open = tree
            .get(node_id)
            .and_then(|n| n.editor.as_ref())
            .is_some_and(|e| e.find_open);
        let find_bar_h = if find_open {
            (26.0 * cfg.zoom.clamp(0.8, 1.2)).clamp(22.0, 32.0)
        } else {
            0.0
        };

        if find_open {
            let find_rect = Rect::from_min_size(
                Pos2::new(card_screen_rect.min.x, header_rect.max.y),
                Vec2::new(card_screen_rect.width(), find_bar_h),
            );
            ui.painter().with_clip_rect(canvas_rect).rect_filled(
                find_rect,
                CornerRadius::ZERO,
                pal.editor_gutter_bg,
            );
            ui.painter().with_clip_rect(canvas_rect).line_segment(
                [
                    Pos2::new(find_rect.min.x, find_rect.max.y),
                    Pos2::new(find_rect.max.x, find_rect.max.y),
                ],
                divider_stroke,
            );

            let find_inner = find_rect.shrink2(Vec2::new(6.0, 2.0));
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(find_inner)
                    .id_salt(("editor_find", scope_tag, node_id)),
                |ui| {
                    ui.set_clip_rect(canvas_rect.intersect(find_rect));
                    ui.horizontal_centered(|ui| {
                        let matches = if let Some(ed) =
                            tree.get_mut(node_id).and_then(|n| n.editor.as_mut())
                        {
                            let edit_w = (find_inner.width() - 92.0).max(60.0);
                            ui.add(
                                TextEdit::singleline(&mut ed.find_query)
                                    .hint_text("Find in file...")
                                    .desired_width(edit_w)
                                    .font(FontId::proportional(ui_font_size * 0.92)),
                            );
                            let m = count_matches(&ed.content, &ed.find_query);
                            if !ed.find_query.is_empty()
                                && ui.small_button("×").on_hover_text("Clear").clicked()
                            {
                                ed.find_query.clear();
                            }
                            m
                        } else {
                            0
                        };
                        ui.label(
                            RichText::new(format!("{matches} hits"))
                                .size(ui_font_size * 0.85)
                                .color(pal.muted_text),
                        );
                    });
                },
            );
        }

        // ── 3. SCROLLABLE CODE / NOTEPAD BODY ──────────────────────────────────
        let body_rect = Rect::from_min_max(
            Pos2::new(
                card_screen_rect.min.x + 1.0,
                header_rect.max.y + find_bar_h + 1.0,
            ),
            Pos2::new(card_screen_rect.max.x - 1.0, footer_rect.min.y - 1.0),
        );

        let mut line_count = 1usize;
        let mut deleted_on_disk = false;
        let mut cursor_ln = 1usize;
        let mut cursor_col = 1usize;
        let mut bracket_hint: Option<String> = None;

        if body_rect.height() > 16.0 && body_rect.width() > 30.0 {
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(body_rect)
                    .id_salt(("editor_body", scope_tag, node_id)),
                |ui| {
                    ui.set_clip_rect(canvas_rect.intersect(body_rect));

                    let Some(ed) = tree.get_mut(node_id).and_then(|n| n.editor.as_mut()) else {
                        return;
                    };

                    deleted_on_disk = ed.deleted_on_disk;

                    if let Some(err_msg) = &ed.load_error {
                        ui.add_space(12.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(err_msg)
                                    .size(ui_font_size)
                                    .color(pal.muted_text),
                            );
                        });
                        return;
                    }

                    line_count = ed.line_count();
                    let active_find = if !ed.find_query.trim().is_empty() {
                        ed.find_query.clone()
                    } else {
                        cfg.global_search.clone()
                    };

                    let text_widget_id = Id::unique(("editor_text", scope_tag, node_id));
                    let has_kb_focus = ui.ctx().memory(|m| m.has_focus(text_widget_id));

                    // Intercept rich editor shortcuts BEFORE TextEdit runs when this editor has focus
                    let mut pending_tab: Option<bool> = None; // Some(true)=Shift+Tab, Some(false)=Tab
                    let mut enter_pressed = false;
                    if has_kb_focus {
                        let (do_undo, do_redo, tab_fwd, tab_rev, enter_now) = ui.input_mut(|i| {
                            let cmd = i.modifiers.command || i.modifiers.ctrl;
                            let shift = i.modifiers.shift;
                            let undo = cmd && !shift && i.consume_key(i.modifiers, Key::Z);
                            let redo = (cmd && shift && i.consume_key(i.modifiers, Key::Z))
                                || (cmd && !shift && i.consume_key(i.modifiers, Key::Y));
                            let t_rev =
                                !cmd && shift && i.consume_key(egui::Modifiers::SHIFT, Key::Tab);
                            let t_fwd =
                                !cmd && !shift && i.consume_key(egui::Modifiers::NONE, Key::Tab);
                            let ent = !cmd && i.key_pressed(Key::Enter);
                            (undo, redo, t_fwd, t_rev, ent)
                        });
                        if do_undo {
                            ed.undo();
                        } else if do_redo {
                            ed.redo();
                        }
                        if tab_rev {
                            pending_tab = Some(true);
                        } else if tab_fwd {
                            pending_tab = Some(false);
                        }
                        enter_pressed = enter_now;
                    }

                    let prev_len = ed.content.len();
                    let revision = ed.revision;
                    let theme_mode = cfg.theme_mode;
                    let syntax_on = cfg.syntax_highlighting;
                    let show_lines = cfg.show_line_numbers;
                    let default_fg = pal.editor_text;
                    let fname = name.clone();

                    ScrollArea::both()
                        .id_salt(("editor_scroll", scope_tag, node_id))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_space(4.0);
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;

                                if show_lines {
                                    let digits = line_count.to_string().len().max(2);
                                    let mut gutter =
                                        String::with_capacity(line_count * (digits + 2));
                                    for i in 1..=line_count {
                                        use std::fmt::Write;
                                        let _ = write!(gutter, "{i:>digits$}");
                                        if i < line_count {
                                            gutter.push('\n');
                                        }
                                    }
                                    let gutter_w =
                                        (digits as f32 * code_font_size * 0.65 + 12.0).max(26.0);
                                    ui.add_sized(
                                        Vec2::new(gutter_w, 0.0),
                                        egui::Label::new(
                                            RichText::new(gutter)
                                                .font(FontId::monospace(code_font_size))
                                                .color(pal.editor_gutter_text),
                                        )
                                        .selectable(false),
                                    );
                                } else {
                                    ui.add_space(6.0);
                                }

                                let mut layouter =
                                    |ui: &Ui, buf: &dyn egui::TextBuffer, _wrap_width: f32| {
                                        let job = highlighter.highlight_job(
                                            node_id,
                                            &fname,
                                            buf.as_str(),
                                            revision,
                                            theme_mode,
                                            syntax_on,
                                            code_font_size,
                                            &active_find,
                                            default_fg,
                                        );
                                        ui.fonts_mut(|f| f.layout_job(job))
                                    };

                                let min_edit_w = (body_rect.width() - 48.0).max(120.0);
                                let min_rows = ((body_rect.height() / (code_font_size * 1.35))
                                    as usize)
                                    .max(4);

                                let mut output = TextEdit::multiline(&mut ed.content)
                                    .id(text_widget_id)
                                    .frame(egui::Frame::NONE)
                                    .code_editor()
                                    .lock_focus(true)
                                    .desired_width(min_edit_w)
                                    .desired_rows(min_rows)
                                    .layouter(&mut layouter)
                                    .show(ui);

                                if output.response.gained_focus() || output.response.clicked() {
                                    actions.push(EditorAction::Focus(node_id));
                                }

                                // Apply Tab / Shift+Tab block indent or smart Auto-Indent on Enter
                                let mut modified_structurally = false;
                                if let Some(unindent) = pending_tab
                                    && let Some(range) = output.state.cursor.char_range()
                                {
                                    if let Some(new_range) =
                                        apply_block_indent(&mut ed.content, range, unindent)
                                    {
                                        output.state.cursor.set_char_range(Some(new_range));
                                        output.state.clone().store(ui.ctx(), output.response.id);
                                        ed.record_edit_with_force(true);
                                        modified_structurally = true;
                                    }
                                } else if enter_pressed
                                    && output.response.changed()
                                    && ed.content.len() == prev_len + 1
                                    && let Some(range) = output.state.cursor.char_range()
                                {
                                    let cidx: usize = range.primary.index.into();
                                    if let Some(new_idx) = apply_auto_indent(&mut ed.content, cidx)
                                    {
                                        output.state.cursor.set_char_range(Some(
                                            CCursorRange::one(CCursor::new(new_idx)),
                                        ));
                                        output.state.clone().store(ui.ctx(), output.response.id);
                                        ed.record_edit_with_force(true);
                                        modified_structurally = true;
                                    }
                                }

                                if output.response.changed() && !modified_structurally {
                                    ed.mark_edited();
                                    actions.push(EditorAction::Focus(node_id));
                                }

                                // Update live cursor line/col & matching bracket hint
                                if let Some(range) = output.state.cursor.char_range() {
                                    let cidx: usize = range.primary.index.into();
                                    let (ln, col) = char_index_to_line_col(&ed.content, cidx);
                                    ed.cursor_line = ln;
                                    ed.cursor_col = col;
                                    ed.bracket_hint = find_matching_bracket(&ed.content, cidx);
                                }
                            });
                            ui.add_space(8.0);
                        });

                    line_count = ed.line_count();
                    cursor_ln = ed.cursor_line;
                    cursor_col = ed.cursor_col;
                    bracket_hint = ed.bracket_hint.clone();
                },
            );
        }

        // ── 4. FOOTER BAR & RESIZE HANDLE ──────────────────────────────────────
        let footer_inner = footer_rect.shrink2(Vec2::new(8.0, 1.0));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(footer_inner)
                .id_salt(("editor_ftr", scope_tag, node_id)),
            |ui| {
                ui.set_clip_rect(canvas_rect.intersect(footer_rect));
                ui.horizontal_centered(|ui| {
                    let ftr_size = 10.0;
                    ui.label(
                        RichText::new(format!(
                            "Ln {cursor_ln}, Col {cursor_col}  •  {lang_label}  •  {line_count} ln"
                        ))
                        .size(ftr_size)
                        .color(pal.muted_text),
                    );

                    if let Some(bh) = &bracket_hint {
                        ui.label(
                            RichText::new(format!("• {bh}"))
                                .size(ftr_size)
                                .color(pal.accent),
                        );
                    }

                    if deleted_on_disk {
                        ui.label(
                            RichText::new("• deleted on disk")
                                .size(ftr_size)
                                .color(pal.danger_accent),
                        );
                    } else if is_dirty {
                        ui.label(
                            RichText::new("• Modified")
                                .size(ftr_size)
                                .color(pal.dirty_accent),
                        );
                    }
                });
            },
        );

        // Draggable resize grip at bottom-right corner (only in canvas card mode)
        if !maximized {
            let grip_size = (16.0 * cfg.zoom.clamp(0.8, 1.3)).clamp(14.0, 22.0);
            let grip_rect = Rect::from_min_max(
                Pos2::new(
                    card_screen_rect.max.x - grip_size,
                    card_screen_rect.max.y - grip_size,
                ),
                card_screen_rect.max,
            );
            let grip_resp = ui.interact(
                grip_rect,
                Id::unique(("editor_resize", node_id)),
                Sense::drag(),
            );
            if grip_resp.hovered() || grip_resp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe);
            }
            if grip_resp.dragged() {
                let world_delta = grip_resp.drag_delta() / cfg.zoom;
                let new_size = Vec2::new(
                    (editor_world_size.x + world_delta.x)
                        .clamp(MIN_EDITOR_SIZE.x, MAX_EDITOR_SIZE.x),
                    (editor_world_size.y + world_delta.y)
                        .clamp(MIN_EDITOR_SIZE.y, MAX_EDITOR_SIZE.y),
                );
                actions.push(EditorAction::Resize {
                    id: node_id,
                    new_world_size: new_size,
                });
            }

            let grip_painter = ui.painter().with_clip_rect(canvas_rect);
            let grip_stroke = Stroke::new(
                1.1,
                if grip_resp.hovered() || grip_resp.dragged() {
                    pal.accent
                } else {
                    pal.muted_text
                },
            );
            for offset in [4.0, 8.0, 12.0] {
                let o = offset * cfg.zoom.clamp(0.75, 1.2);
                grip_painter.line_segment(
                    [
                        Pos2::new(card_screen_rect.max.x - o, card_screen_rect.max.y - 2.0),
                        Pos2::new(card_screen_rect.max.x - 2.0, card_screen_rect.max.y - o),
                    ],
                    grip_stroke,
                );
            }
        }
    });

    card_painter.rect_stroke(
        card_screen_rect,
        rounding,
        Stroke::new(border_width, border_color),
        StrokeKind::Inside,
    );
}

// ── RICH CODE EDITING HELPERS (AUTO-INDENT, BLOCK INDENT, BRACKET MATCH) ─────

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn char_index_to_line_col(s: &str, char_idx: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in s.chars().enumerate() {
        if i >= char_idx {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// Indent or unindent the current line (or all lines spanning a selection) by 4 spaces.
fn apply_block_indent(
    content: &mut String,
    range: CCursorRange,
    unindent: bool,
) -> Option<CCursorRange> {
    let [start_cc, end_cc] = range.sorted_cursors();
    let start_c: usize = start_cc.index.into();
    let end_c: usize = end_cc.index.into();

    // Single-cursor forward Tab inserts 4 spaces directly at cursor
    if !unindent && start_c == end_c {
        let byte_idx = char_to_byte_idx(content, start_c);
        content.insert_str(byte_idx, "    ");
        let next = CCursor::new(start_c + 4);
        return Some(CCursorRange::one(next));
    }

    let start_b = char_to_byte_idx(content, start_c);
    let end_b = char_to_byte_idx(content, end_c);
    let line_start_b = content[..start_b].rfind('\n').map_or(0, |p| p + 1);
    let line_end_b = content[end_b..]
        .find('\n')
        .map_or(content.len(), |rel| end_b + rel);

    let slice = &content[line_start_b..line_end_b];
    let mut rebuilt = String::with_capacity(slice.len() + 32);
    let mut first_line_delta: isize = 0;
    let mut total_delta: isize = 0;

    for (idx, line) in slice.split('\n').enumerate() {
        if idx > 0 {
            rebuilt.push('\n');
        }
        if unindent {
            let spaces = line.bytes().take(4).take_while(|&b| b == b' ').count();
            let remove = if spaces > 0 {
                spaces
            } else if line.starts_with('\t') {
                1
            } else {
                0
            };
            rebuilt.push_str(&line[remove..]);
            if idx == 0 {
                first_line_delta = -(remove as isize);
            }
            total_delta -= remove as isize;
        } else {
            rebuilt.push_str("    ");
            rebuilt.push_str(line);
            if idx == 0 {
                first_line_delta = 4;
            }
            total_delta += 4;
        }
    }

    if total_delta == 0 {
        return None;
    }

    content.replace_range(line_start_b..line_end_b, &rebuilt);
    let new_start = (start_c as isize + first_line_delta).max(0) as usize;
    let new_end = (end_c as isize + total_delta).max(new_start as isize) as usize;
    Some(CCursorRange::two(
        CCursor::new(new_start),
        CCursor::new(new_end),
    ))
}

/// Carry forward previous line's indentation after pressing Enter, adding an extra 4 spaces
/// when the previous line ends with `{`, `[`, `(`, or `:`.
fn apply_auto_indent(content: &mut String, cursor_char_idx: usize) -> Option<usize> {
    if cursor_char_idx == 0 {
        return None;
    }
    let byte_idx = char_to_byte_idx(content, cursor_char_idx);
    if !content[..byte_idx].ends_with('\n') {
        return None;
    }
    let prev_end = byte_idx - 1;
    let prev_start = content[..prev_end].rfind('\n').map_or(0, |p| p + 1);
    let prev_line = &content[prev_start..prev_end];

    let mut indent: String = prev_line
        .chars()
        .take_while(|&c| c == ' ' || c == '\t')
        .collect();
    if let Some(last_ch) = prev_line.trim_end().chars().last()
        && matches!(last_ch, '{' | '[' | '(' | ':')
    {
        indent.push_str("    ");
    }

    if indent.is_empty() {
        return None;
    }

    let added_chars = indent.chars().count();
    content.insert_str(byte_idx, &indent);
    Some(cursor_char_idx + added_chars)
}

/// Locate the matching opening/closing bracket adjacent to the cursor and return a concise hint.
fn find_matching_bracket(content: &str, char_idx: usize) -> Option<String> {
    let chars: Vec<char> = content.chars().collect();
    let probe_idx = if char_idx > 0 && is_bracket(chars[char_idx - 1]) {
        char_idx - 1
    } else if char_idx < chars.len() && is_bracket(chars[char_idx]) {
        char_idx
    } else {
        return None;
    };

    let ch = chars[probe_idx];
    let (partner, forward) = match ch {
        '(' => (')', true),
        '[' => (']', true),
        '{' => ('}', true),
        ')' => ('(', false),
        ']' => ('[', false),
        '}' => ('{', false),
        _ => return None,
    };

    let mut depth = 0i32;
    if forward {
        for (i, &c) in chars.iter().enumerate().skip(probe_idx) {
            if c == ch {
                depth += 1;
            } else if c == partner {
                depth -= 1;
                if depth == 0 {
                    let (ln, _) = char_index_to_line_col(content, i);
                    return Some(format!("match '{partner}' ln {ln}"));
                }
            }
        }
    } else {
        for i in (0..=probe_idx).rev() {
            let c = chars[i];
            if c == ch {
                depth += 1;
            } else if c == partner {
                depth -= 1;
                if depth == 0 {
                    let (ln, _) = char_index_to_line_col(content, i);
                    return Some(format!("match '{partner}' ln {ln}"));
                }
            }
        }
    }

    Some(format!("unmatched '{ch}'"))
}

fn is_bracket(c: char) -> bool {
    matches!(c, '(' | ')' | '[' | ']' | '{' | '}')
}

/// Lightweight zoomed-out code preview card when `zoom < 0.48`. Clicking smoothly zooms in to edit.
fn render_zoomed_out_preview(
    canvas_ui: &mut Ui,
    canvas_rect: Rect,
    card_screen_rect: Rect,
    tree: &FileTree,
    node_id: NodeId,
    cfg: &EditorRenderConfig,
    actions: &mut Vec<EditorAction>,
) {
    let Some(node) = tree.get(node_id) else {
        return;
    };
    let pal = cfg.palette;
    let painter = canvas_ui.painter().with_clip_rect(canvas_rect);
    let rounding = CornerRadius::same(4);

    let border_col = if node.is_dirty() {
        pal.dirty_accent
    } else if cfg.is_focused {
        pal.editor_border_focused
    } else {
        pal.editor_border
    };

    painter.rect_filled(card_screen_rect, rounding, pal.editor_bg);
    painter.rect_stroke(
        card_screen_rect,
        rounding,
        Stroke::new(1.2, border_col),
        StrokeKind::Inside,
    );

    if let Some(ed) = &node.editor {
        let pad = 6.0;
        let line_h = (4.0 * cfg.zoom * 2.0).clamp(2.0, 5.0);
        let mut y = card_screen_rect.min.y + pad + 6.0;
        let max_w = (card_screen_rect.width() - pad * 2.0).max(4.0);
        for line in ed.content.lines().take(28) {
            if y + line_h > card_screen_rect.max.y - pad {
                break;
            }
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                let indent = (line.len().saturating_sub(line.trim_start().len()) as f32 * 1.4)
                    .min(max_w * 0.4);
                let w = ((trimmed.len() as f32 * 2.2).min(max_w - indent)).max(6.0);
                let col = if trimmed.starts_with("//") || trimmed.starts_with('#') {
                    pal.muted_text
                } else if trimmed.starts_with("fn ")
                    || trimmed.starts_with("pub ")
                    || trimmed.starts_with("struct ")
                    || trimmed.starts_with("def ")
                {
                    pal.accent
                } else {
                    pal.editor_gutter_text
                };
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(card_screen_rect.min.x + pad + indent, y),
                        Vec2::new(w, (line_h * 0.55).max(1.5)),
                    ),
                    CornerRadius::same(1),
                    col,
                );
            }
            y += line_h + 1.5;
        }
    }

    let resp = canvas_ui.interact(
        card_screen_rect.intersect(canvas_rect),
        Id::unique(("editor_preview", node_id)),
        Sense::click(),
    );
    if resp.hovered() {
        canvas_ui.ctx().set_cursor_icon(CursorIcon::ZoomIn);
    }
    if resp.clicked() {
        actions.push(EditorAction::ZoomToFitNode(node_id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_indent_and_bracket_matching_work() {
        let mut src = "fn main() {\n".to_owned();
        let cursor_end = src.chars().count();
        let new_idx = apply_auto_indent(&mut src, cursor_end).unwrap();
        assert_eq!(src, "fn main() {\n    ");
        assert_eq!(new_idx, src.chars().count());

        let paired = "fn main() {\n    let x = [1, 2];\n}";
        assert_eq!(
            find_matching_bracket(paired, paired.len()),
            Some("match '{' ln 1".to_owned())
        );
    }
}
