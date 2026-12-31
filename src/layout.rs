use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use egui::{Pos2, Rect, Vec2};

use crate::tree::{FileTree, NodeId, TreeNode};

/// Tree arrangement mode selectable from the top toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutMode {
    /// Spacious radial layout of color-coded directory bubbles with unobstructed root arrows.
    Radial,
    /// Spacious left-to-right hierarchical tree with zero-crossing orthogonal bus routing.
    LeftToRight,
}

impl LayoutMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Radial => "Radial",
            Self::LeftToRight => "Tree",
        }
    }
}

/// Depth-scaled padding inside a directory grouping bubble.
#[derive(Debug, Clone, Copy)]
pub struct BubblePadding {
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
    pub header_gap: f32,
}

/// Returns generous padding for root & major top-level directories and tighter padding for
/// deeper nested subdirectories so hierarchy is immediately legible at a glance.
pub fn bubble_padding_for_depth(depth: usize) -> BubblePadding {
    match depth {
        0 => BubblePadding {
            x: 22.0,
            top: 16.0,
            bottom: 20.0,
            header_gap: 14.0,
        },
        1 => BubblePadding {
            x: 18.0,
            top: 14.0,
            bottom: 18.0,
            header_gap: 14.0,
        },
        2 => BubblePadding {
            x: 14.0,
            top: 11.0,
            bottom: 14.0,
            header_gap: 11.0,
        },
        _ => BubblePadding {
            x: 11.0,
            top: 9.0,
            bottom: 11.0,
            header_gap: 9.0,
        },
    }
}

/// Vertical gap in world space between a file pill and its attached scrollable editor rectangle.
pub const EDITOR_CARD_GAP: f32 = 8.0;

/// Clean breathing room between sibling leaf pills inside a directory bubble grid.
/// Must stay strictly greater than `NODE_CLEARANCE` so packed grids never trigger the fallback solver.
const LEAF_GRID_GAP: Vec2 = Vec2::new(14.0, 11.0);

/// Gap between sibling nested sub-bubbles / file groups / open editors inside a parent bubble.
const INNER_BLOCK_GAP: f32 = 22.0;

/// Generous corridor clearance between major top-level directory bubbles around the root.
const ROOT_BUBBLE_GAP: Vec2 = Vec2::new(48.0, 44.0);

/// Minimum unobstructed radial arrow distance from the Root Hub to every major top-level bubble.
const ROOT_ARROW_GAP: f32 = 74.0;

/// Minimum visual clearance kept by the fallback overlap solver (strictly smaller than layout gaps).
pub const NODE_CLEARANCE: Vec2 = Vec2::new(10.0, 8.0);

/// Spacious horizontal & vertical spacing for Left-to-Right Tree mode.
const LTR_COL_GAP: f32 = 128.0;
const LTR_ROW_GAP: f32 = 16.0;

/// A visual colored grouping bubble enclosing a directory and its contents.
#[derive(Debug, Clone)]
pub struct DirectoryBubble {
    pub dir_id: NodeId,
    pub depth: usize,
    pub color_idx: usize,
    pub rect: Rect,
}

/// Orthogonal bus/trunk routing geometry for a single expanded parent in `LeftToRight` tree mode.
#[derive(Debug, Clone)]
pub struct LtrTrunk {
    pub parent_id: NodeId,
    pub parent_anchor: Pos2,
    pub trunk_x: f32,
    pub branches: Vec<(NodeId, Pos2)>,
    /// Children dragged manually to the left of their parent fall back to direct curved edges.
    pub fallback_edges: Vec<(NodeId, Rect, Rect)>,
}

/// Compute the world-space pill size for a directory or file node at `depth`.
/// Root (0) > Major Top-Level (1) > Subdirectory (2) > Small Subdirectory (3+) > File.
pub fn node_pill_size_at_depth(node: &TreeNode, depth: usize) -> Vec2 {
    if node.is_dir() {
        let chars = node.name.chars().count() as f32;
        match depth {
            0 => {
                // Hero Workspace Root pill with extra space for the "ROOT" badge + count badge
                let width = (chars * 9.5 + 124.0).clamp(150.0, 340.0);
                Vec2::new(width, 44.0)
            }
            1 => {
                // Major Top-Level Directory
                let width = (chars * 8.6 + 76.0).clamp(104.0, 285.0);
                Vec2::new(width, 38.0)
            }
            2 => {
                // Secondary Subdirectory
                let width = (chars * 7.6 + 60.0).clamp(84.0, 244.0);
                Vec2::new(width, 32.0)
            }
            _ => {
                // Compact Nested Subdirectory
                let width = (chars * 6.8 + 50.0).clamp(72.0, 214.0);
                Vec2::new(width, 27.0)
            }
        }
    } else {
        let width = (node.name.chars().count() as f32 * 7.1 + 28.0).clamp(66.0, 226.0);
        Vec2::new(width, 25.0)
    }
}

/// World-space bounding rect of just the node label pill at its live `pos`.
pub fn node_pill_rect_in(tree: &FileTree, node: &TreeNode) -> Rect {
    let depth = tree.node_depth(node.id);
    Rect::from_center_size(node.pos.to_pos2(), node_pill_size_at_depth(node, depth))
}

/// World-space bounding rect of an open file's scrollable editor rectangle at its live `pos`.
pub fn node_editor_rect_in(tree: &FileTree, node: &TreeNode) -> Option<Rect> {
    let depth = tree.node_depth(node.id);
    node_editor_rect_at_depth(node, node.pos, depth)
}

fn node_editor_rect_at_depth(node: &TreeNode, pos: Vec2, depth: usize) -> Option<Rect> {
    if !node.is_editor_open() {
        return None;
    }
    let pill = Rect::from_center_size(pos.to_pos2(), node_pill_size_at_depth(node, depth));
    let top_center = Pos2::new(pos.x, pill.max.y + EDITOR_CARD_GAP);
    let min = Pos2::new(top_center.x - node.editor_size.x * 0.5, top_center.y);
    Some(Rect::from_min_size(min, node.editor_size))
}

/// Combined world-space footprint of a node at its live `pos` (pill + open editor box).
pub fn node_total_rect_in(tree: &FileTree, node: &TreeNode) -> Rect {
    let depth = tree.node_depth(node.id);
    node_total_rect_at_depth(node, node.pos, depth)
}

/// Combined world-space footprint of a node at an arbitrary world coordinate `pos`.
fn node_total_rect_at_depth(node: &TreeNode, pos: Vec2, depth: usize) -> Rect {
    let pill = Rect::from_center_size(pos.to_pos2(), node_pill_size_at_depth(node, depth));
    if let Some(ed) = node_editor_rect_at_depth(node, pos, depth) {
        pill.union(ed)
    } else {
        pill
    }
}

/// Node's total rect relative to its own pill center at `(0, 0)`.
fn local_node_rect_at_depth(node: &TreeNode, depth: usize) -> Rect {
    let pill_sz = node_pill_size_at_depth(node, depth);
    let pill = Rect::from_center_size(Pos2::ZERO, pill_sz);
    if node.is_editor_open() {
        let ed_min = Pos2::new(-node.editor_size.x * 0.5, pill.max.y + EDITOR_CARD_GAP);
        pill.union(Rect::from_min_size(ed_min, node.editor_size))
    } else {
        pill
    }
}

/// Expand a content bounds rect into its enclosing bubble rect for `depth`.
fn pad_bubble_rect(content: Rect, depth: usize) -> Rect {
    let pad = bubble_padding_for_depth(depth);
    Rect::from_min_max(
        Pos2::new(content.min.x - pad.x, content.min.y - pad.top),
        Pos2::new(content.max.x + pad.x, content.max.y + pad.bottom),
    )
}

/// Liang-Barsky test: returns true if closed segment `[p0, p1]` intersects `rect`.
pub fn segment_intersects_rect(p0: Pos2, p1: Pos2, rect: Rect) -> bool {
    let d = p1 - p0;
    let mut t0 = 0.0_f32;
    let mut t1 = 1.0_f32;
    let checks = [
        (-d.x, p0.x - rect.min.x),
        (d.x, rect.max.x - p0.x),
        (-d.y, p0.y - rect.min.y),
        (d.y, rect.max.y - p0.y),
    ];
    for (p, q) in checks {
        if p.abs() < 1e-6 {
            if q < 0.0 {
                return false;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return false;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return false;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    t0 <= t1
}

/// Point on the perimeter of `rect` along the ray from `rect.center()` toward `towards`.
pub fn rect_boundary_point(rect: Rect, towards: Pos2) -> Pos2 {
    let c = rect.center();
    let d = towards - c;
    if d.length_sq() < 1e-4 {
        return c;
    }
    let hw = (rect.width() * 0.5).max(1.0);
    let hh = (rect.height() * 0.5).max(1.0);
    let sx = if d.x.abs() > 1e-4 {
        hw / d.x.abs()
    } else {
        f32::INFINITY
    };
    let sy = if d.y.abs() > 1e-4 {
        hh / d.y.abs()
    } else {
        f32::INFINITY
    };
    c + d * sx.min(sy)
}

/// Canonical cubic Bezier control points for a radial root-to-bubble arrow in world space.
/// Shared identically between layout collision verification and canvas rendering so the
/// rendered curve is guaranteed obstacle-free!
pub fn radial_arrow_bezier(from_rect: Rect, to_rect: Rect) -> [Pos2; 4] {
    let from_center = from_rect.center();
    let to_center = to_rect.center();
    let start = rect_boundary_point(from_rect.expand(4.0), to_center);
    let end = rect_boundary_point(to_rect.expand(5.0), from_center);
    let v = end - start;
    // Keep each connector on its own ray from the hub, even for
    // adjacent destinations with very different distances.
    [start, start + v / 3.0, end - v / 3.0, end]
}

fn eval_cubic_bezier(pts: [Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    let b0 = u * u * u;
    let b1 = 3.0 * u * u * t;
    let b2 = 3.0 * u * t * t;
    let b3 = t * t * t;
    Pos2::new(
        b0 * pts[0].x + b1 * pts[1].x + b2 * pts[2].x + b3 * pts[3].x,
        b0 * pts[0].y + b1 * pts[1].y + b2 * pts[2].y + b3 * pts[3].y,
    )
}

/// Returns `true` if the cubic Bezier curve `pts` intersects `rect` at any sampled segment.
pub fn bezier_intersects_rect(pts: [Pos2; 4], rect: Rect) -> bool {
    const STEPS: usize = 10;
    let mut prev = pts[0];
    for step in 1..=STEPS {
        let t = step as f32 / STEPS as f32;
        let curr = eval_cubic_bezier(pts, t);
        if segment_intersects_rect(prev, curr, rect) {
            return true;
        }
        prev = curr;
    }
    false
}

/// Compute all visible colored directory bubbles sorted shallowest-first for clean layered painting.
pub fn compute_directory_bubbles(
    tree: &FileTree,
    mode: LayoutMode,
    colors: &HashMap<NodeId, usize>,
) -> Vec<DirectoryBubble> {
    let Some(root_id) = tree.root_id else {
        return Vec::new();
    };
    let mut bubbles = Vec::new();

    if mode == LayoutMode::Radial {
        for cid in visible_children(tree, root_id) {
            if tree.get(cid).is_some_and(|n| n.is_dir()) {
                collect_subdir_bubbles(tree, cid, 1, colors, &mut bubbles);
            }
        }
        // Always render the Workspace Root Hub bubble in Radial mode so the root is unmistakable
        if let Some(root_node) = tree.get(root_id) {
            let mut content = node_total_rect_at_depth(root_node, root_node.pos, 0);
            for cid in visible_children(tree, root_id) {
                if let Some(fnode) = tree.get(cid)
                    && fnode.is_file()
                {
                    content = content.union(node_total_rect_at_depth(fnode, fnode.pos, 1));
                }
            }
            bubbles.push(DirectoryBubble {
                dir_id: root_id,
                depth: 0,
                color_idx: *colors.get(&root_id).unwrap_or(&0),
                rect: pad_bubble_rect(content, 0),
            });
        }
    } else {
        for cid in visible_children(tree, root_id) {
            if tree.get(cid).is_some_and(|n| n.is_dir()) {
                collect_subdir_bubbles(tree, cid, 1, colors, &mut bubbles);
            }
        }
    }

    bubbles.sort_by_key(|b| (b.depth, b.dir_id));
    bubbles
}

fn collect_subdir_bubbles(
    tree: &FileTree,
    dir_id: NodeId,
    depth: usize,
    colors: &HashMap<NodeId, usize>,
    out: &mut Vec<DirectoryBubble>,
) -> Option<Rect> {
    let node = tree.get(dir_id)?;
    if !node.is_dir() || !node.expanded {
        return Some(node_total_rect_at_depth(node, node.pos, depth));
    }

    let children = visible_children(tree, dir_id);
    if children.is_empty() {
        return Some(node_total_rect_at_depth(node, node.pos, depth));
    }

    let mut content = node_total_rect_at_depth(node, node.pos, depth);
    for cid in children {
        if let Some(child_rect) = collect_subdir_bubbles(tree, cid, depth + 1, colors, out) {
            content = content.union(child_rect);
        }
    }

    let bubble_rect = pad_bubble_rect(content, depth);
    out.push(DirectoryBubble {
        dir_id,
        depth,
        color_idx: *colors.get(&dir_id).unwrap_or(&1),
        rect: bubble_rect,
    });
    Some(bubble_rect)
}

/// Returns unobstructed root -> top-level subdirectory arrows for `Radial` mode, reusing
/// precomputed `bubbles` to avoid duplicate tree traversal every frame.
pub fn radial_root_arrows(
    tree: &FileTree,
    bubbles: &[DirectoryBubble],
) -> Vec<(NodeId, NodeId, Rect, Rect)> {
    let Some(root_id) = tree.root_id else {
        return Vec::new();
    };
    let Some(root_node) = tree.get(root_id) else {
        return Vec::new();
    };

    let bubble_map: HashMap<NodeId, Rect> = bubbles.iter().map(|b| (b.dir_id, b.rect)).collect();
    let from_rect = bubble_map
        .get(&root_id)
        .copied()
        .unwrap_or_else(|| node_pill_rect_in(tree, root_node));

    let mut out = Vec::new();
    for cid in visible_children(tree, root_id) {
        let Some(cnode) = tree.get(cid) else {
            continue;
        };
        if !cnode.is_dir() {
            continue;
        }
        let to_rect = bubble_map
            .get(&cid)
            .copied()
            .unwrap_or_else(|| node_pill_rect_in(tree, cnode));
        out.push((root_id, cid, from_rect, to_rect));
    }
    out
}

/// Compute zero-crossing orthogonal trunk/bus geometry for every expanded parent in `LeftToRight` mode.
pub fn compute_ltr_trunks(tree: &FileTree) -> Vec<LtrTrunk> {
    let Some(root_id) = tree.root_id else {
        return Vec::new();
    };
    let mut trunks = Vec::new();
    collect_ltr_trunks_recursive(tree, root_id, 0, &mut trunks);
    trunks
}

fn ltr_trunk_offset(corridor: f32) -> f32 {
    // Keep 8 points clear on the child side even when the parent margin must shrink.
    (corridor * 0.44).max(10.0).min(corridor - 8.0)
}

fn collect_ltr_trunks_recursive(
    tree: &FileTree,
    parent_id: NodeId,
    depth: usize,
    out: &mut Vec<LtrTrunk>,
) {
    let Some(pnode) = tree.get(parent_id) else {
        return;
    };
    if !pnode.is_dir() || !pnode.expanded {
        return;
    }
    let children = visible_children(tree, parent_id);
    if children.is_empty() {
        return;
    }

    let p_pill = Rect::from_center_size(pnode.pos.to_pos2(), node_pill_size_at_depth(pnode, depth));
    let parent_right = p_pill.max.x;
    let parent_anchor = Pos2::new(parent_right + 2.0, p_pill.center().y);

    let mut right_side_children: Vec<(NodeId, Rect, f32)> = Vec::new();
    let mut fallback_edges: Vec<(NodeId, Rect, Rect)> = Vec::new();

    for &cid in &children {
        let Some(cnode) = tree.get(cid) else {
            continue;
        };
        let c_pill = Rect::from_center_size(
            cnode.pos.to_pos2(),
            node_pill_size_at_depth(cnode, depth + 1),
        );
        let c_total = node_total_rect_at_depth(cnode, cnode.pos, depth + 1);
        let c_left_guard =
            if cnode.is_dir() && cnode.expanded && !visible_children(tree, cid).is_empty() {
                c_total.min.x - bubble_padding_for_depth(depth + 1).x
            } else {
                c_total.min.x
            };

        if c_pill.min.x > parent_right + 22.0 {
            right_side_children.push((cid, c_pill, c_left_guard));
        } else {
            fallback_edges.push((cid, p_pill, c_pill));
        }
    }

    let min_guard_x = right_side_children
        .iter()
        .map(|(_, pill, guard)| guard.min(pill.min.x))
        .fold(f32::INFINITY, f32::min);
    let corridor = (min_guard_x - parent_right).clamp(16.0, LTR_COL_GAP);
    let trunk_x = parent_right + ltr_trunk_offset(corridor);

    let branches = right_side_children
        .into_iter()
        .map(|(cid, pill, _)| (cid, Pos2::new(pill.min.x - 4.0, pill.center().y)))
        .collect();

    out.push(LtrTrunk {
        parent_id,
        parent_anchor,
        trunk_x,
        branches,
        fallback_edges,
    });

    for cid in children {
        collect_ltr_trunks_recursive(tree, cid, depth + 1, out);
    }
}

/// Arrange all visible nodes immediately (snapping live positions to targets — ideal for initial open).
pub fn layout_tree(tree: &mut FileTree, mode: LayoutMode, reset_pinned: bool) {
    layout_tree_with_options(tree, mode, reset_pinned, None, false);
}

/// Arrange all visible nodes smoothly via spring targets (nodes glide into place!).
pub fn layout_tree_animated(tree: &mut FileTree, mode: LayoutMode, reset_pinned: bool) {
    layout_tree_with_options(tree, mode, reset_pinned, None, true);
}

/// Core layout driver.
///
/// - When `anchor_id` is `Some(aid)`, the ENTIRE computed target layout is translated so that
///   `aid` stays at its **exact pre-click position**, while every surrounding node and bubble
///   shuffles smoothly outward around it!
/// - When `animate` is `true`, updates `node.target_pos` so `FileTree::step_springs` glides
///   nodes organically with critically damped spring physics. When `false`, snaps `pos = target_pos`.
pub fn layout_tree_with_options(
    tree: &mut FileTree,
    mode: LayoutMode,
    reset_pinned: bool,
    anchor_id: Option<NodeId>,
    animate: bool,
) {
    let Some(root_id) = tree.root_id else {
        return;
    };

    let anchor_old_pos = anchor_id.and_then(|aid| tree.get(aid).map(|n| n.pos));

    if reset_pinned {
        for slot in &mut tree.nodes {
            if let Some(n) = slot.as_mut() {
                n.pinned = false;
            }
        }
    }

    let root_origin = tree
        .get(root_id)
        .filter(|n| n.pinned)
        .map(|n| n.target_pos)
        .unwrap_or(Vec2::ZERO);

    let positions = match mode {
        LayoutMode::Radial => layout_radial_bubbles(tree, root_id),
        LayoutMode::LeftToRight => pack_ltr_subtree(tree, root_id, 0).positions,
    };

    // If an anchor node was clicked, translate the entire new layout so the clicked node
    // stays at the EXACT same world coordinate while neighbors shuffle around it!
    let anchor_shift = if let (Some(aid), Some(old_pos)) = (anchor_id, anchor_old_pos) {
        positions
            .iter()
            .find(|&&(id, _)| id == aid)
            .map(|&(_, new_local)| old_pos - (root_origin + new_local))
            .unwrap_or(Vec2::ZERO)
    } else {
        Vec2::ZERO
    };

    let mut any_pinned = false;
    for (id, local_pos) in positions {
        if let Some(node) = tree.get_mut(id) {
            let desired = root_origin + local_pos + anchor_shift;
            if anchor_id == Some(id) {
                // Keep the clicked node rock-steady with zero drift
                node.target_pos = anchor_old_pos.unwrap_or(desired);
                node.pos = node.target_pos;
                node.velocity = Vec2::ZERO;
            } else if node.pinned && anchor_id.is_none() {
                any_pinned = true;
            } else {
                node.target_pos = desired;
                if anchor_id.is_some() {
                    // When re-packing around an anchored click, let pinned neighbors yield cleanly
                    node.pinned = false;
                }
            }
        }
    }

    let visible = tree.visible_nodes();
    if any_pinned && branches_clear(tree, root_id, 0, mode).is_none() {
        // A saved pin can now be inside a different branch after disk changes.
        layout_tree_with_options(tree, mode, true, Some(root_id), animate);
        return;
    }
    if has_any_overlap_targets(tree, &visible) {
        resolve_overlaps_guaranteed(tree, root_id, anchor_id);
    }

    if !animate {
        tree.snap_all_to_targets();
    }
}

/// Smoothly spring newly expanded directory children outward while keeping `parent_id` stationary.
pub fn layout_on_expand(tree: &mut FileTree, parent_id: NodeId, mode: LayoutMode) {
    if let Some(parent_pos) = tree.get(parent_id).map(|n| n.pos) {
        let children = visible_children(tree, parent_id);
        for cid in children {
            if let Some(c) = tree.get_mut(cid) {
                c.pos = parent_pos;
                c.velocity = Vec2::ZERO;
            }
        }
    }
    layout_tree_with_options(tree, mode, false, Some(parent_id), true);
}

/// Smoothly shuffle surrounding nodes & bubbles around `file_id` via spring animation while
/// keeping `file_id` **pinned at its exact current position**!
pub fn layout_on_editor_toggle(tree: &mut FileTree, file_id: NodeId, mode: LayoutMode) {
    layout_tree_with_options(tree, mode, false, Some(file_id), true);
}

/// Validate the actual target envelopes, including collapsed siblings and editors.
/// In radial mode the root encloses only direct files, with directories outside.
fn branches_clear(tree: &FileTree, id: NodeId, depth: usize, mode: LayoutMode) -> Option<Rect> {
    let node = tree.get(id)?;
    let own = node_total_rect_at_depth(node, node.target_pos, depth);
    let children = visible_children(tree, id);
    if children.is_empty() {
        return Some(own);
    }
    let hub = depth == 0 && mode == LayoutMode::Radial;
    let mut content = own;
    let mut blocks = vec![own];
    let mut destinations = Vec::new();
    for child in children {
        let rect = branches_clear(tree, child, depth + 1, mode)?;
        if mode == LayoutMode::LeftToRight && rect.left() < own.right() + 40.0 {
            return None;
        }
        if hub && tree.get(child)?.is_dir() {
            destinations.push(rect);
        } else {
            content = content.union(rect);
            blocks.push(rect);
        }
    }
    if mode == LayoutMode::LeftToRight {
        // Siblings share a bus. Even horizontally separated cards need
        // disjoint rows so a longer connector cannot pass through a nearer one.
        let rows = &mut blocks[1..];
        rows.sort_by(|a, b| a.top().total_cmp(&b.top()));
        if rows
            .windows(2)
            .any(|pair| pair[0].bottom() + NODE_CLEARANCE.y > pair[1].top())
        {
            return None;
        }
        return Some(pad_bubble_rect(content, depth));
    }
    blocks.sort_by(|a, b| a.left().total_cmp(&b.left()));
    for (i, a) in blocks.iter().enumerate() {
        for b in &blocks[i + 1..] {
            if b.left() > a.right() + NODE_CLEARANCE.x {
                break;
            }
            if box_collides_one(*a, *b, NODE_CLEARANCE) {
                return None;
            }
        }
    }
    let bounds = pad_bubble_rect(content, depth);
    for (i, &dest) in destinations.iter().enumerate() {
        if box_collides_one(bounds, dest, Vec2::splat(ROOT_ARROW_GAP - 1.0)) {
            return None;
        }
        let arrow = radial_arrow_bezier(bounds, dest);
        for (j, &other) in destinations.iter().enumerate() {
            if i != j
                && (box_collides_one(dest, other, ROOT_BUBBLE_GAP - Vec2::splat(1.0))
                    || bezier_intersects_rect(arrow, other.expand(16.0)))
            {
                return None;
            }
        }
    }
    Some(bounds)
}

/// Preserve free placement when clear. Repack whole branches around a conflicting drop.
pub fn resolve_overlaps_around(tree: &mut FileTree, anchor_id: NodeId, mode: LayoutMode) {
    let Some(root_id) = tree.root_id else {
        return;
    };
    if branches_clear(tree, root_id, 0, mode).is_none() {
        layout_tree_with_options(tree, mode, false, Some(anchor_id), true);
    }
}

// ── NESTED BUBBLE 2D SKYLINE PACKER ──────────────────────────────────────────

#[derive(Clone)]
struct BubbleBlock {
    /// Positions of every node in this block relative to the block's top-left corner `(0, 0)`.
    positions: Vec<(NodeId, Vec2)>,
    /// Outer dimensions `(width, height)` of this block (including bubble padding if expanded dir).
    size: Vec2,
    /// True if this block is a leaf file grid (eligible for centering in free space inside bubbles).
    is_leaf_group: bool,
}

impl BubbleBlock {
    fn from_single_node(node: &TreeNode, depth: usize) -> Self {
        let local = local_node_rect_at_depth(node, depth);
        let shift = -local.min.to_vec2();
        Self {
            positions: vec![(node.id, shift)],
            size: local.size(),
            is_leaf_group: node.is_file() && !node.is_editor_open(),
        }
    }

    /// Pack a group of closed leaf pills into a balanced multi-column grid, centering shorter
    /// trailing columns vertically so items never jam awkwardly into a corner.
    fn from_leaf_grid(nodes: &[&TreeNode], depth: usize, max_cols_hint: usize, gap: Vec2) -> Self {
        debug_assert!(!nodes.is_empty());
        let n = nodes.len();
        let cols = match n {
            1..=3 => 1,
            4..=10 => 2,
            11..=24 => 3,
            25..=56 => 4,
            _ => 5,
        }
        .min(max_cols_hint.max(1));
        let rows = n.div_ceil(cols);

        let mut col_w = vec![0.0_f32; cols];
        let mut col_counts = vec![0usize; cols];
        let mut row_h = vec![0.0_f32; rows];
        for (idx, node) in nodes.iter().enumerate() {
            let c = idx / rows;
            let r = idx % rows;
            let sz = node_pill_size_at_depth(node, depth);
            col_w[c] = col_w[c].max(sz.x);
            row_h[r] = row_h[r].max(sz.y);
            col_counts[c] += 1;
        }

        let mut col_x = Vec::with_capacity(cols);
        let mut x = 0.0_f32;
        for &w in &col_w {
            col_x.push(x);
            x += w + gap.x;
        }
        let total_w = (x - gap.x).max(0.0);

        let mut row_y = Vec::with_capacity(rows);
        let mut y = 0.0_f32;
        for &h in &row_h {
            row_y.push(y);
            y += h + gap.y;
        }
        let total_h = (y - gap.y).max(0.0);

        // Center partially-filled trailing columns vertically
        let mut col_y_shift = vec![0.0_f32; cols];
        for c in 0..cols {
            let cnt = col_counts[c];
            if cnt > 0 && cnt < rows {
                let col_used_h = row_y[cnt - 1] + row_h[cnt - 1];
                col_y_shift[c] = (total_h - col_used_h) * 0.5;
            }
        }

        let mut positions = Vec::with_capacity(n);
        for (idx, node) in nodes.iter().enumerate() {
            let c = idx / rows;
            let r = idx % rows;
            let sz = node_pill_size_at_depth(node, depth);
            let pos = Vec2::new(
                col_x[c] + sz.x * 0.5,
                row_y[r] + row_h[r] * 0.5 + col_y_shift[c],
            );
            positions.push((node.id, pos));
        }

        Self {
            positions,
            size: Vec2::new(total_w, total_h),
            is_leaf_group: true,
        }
    }
}

/// Recursively pack an expanded directory at `depth` and ALL of its descendants into a single
/// cleanly spaced, balanced, color-coded rectangular bubble (`top-left = (0, 0)`).
fn pack_directory_bubble(tree: &FileTree, dir_id: NodeId, depth: usize) -> BubbleBlock {
    let Some(node) = tree.get(dir_id) else {
        return BubbleBlock {
            positions: Vec::new(),
            size: Vec2::ZERO,
            is_leaf_group: false,
        };
    };

    let children = visible_children(tree, dir_id);
    if !node.is_dir() || !node.expanded || children.is_empty() {
        return BubbleBlock::from_single_node(node, depth);
    }

    let child_depth = depth + 1;
    let mut closed_leaves: Vec<&TreeNode> = Vec::new();
    let mut rich_blocks: Vec<BubbleBlock> = Vec::new();

    for &cid in &children {
        let Some(cnode) = tree.get(cid) else {
            continue;
        };
        if cnode.is_dir() && cnode.expanded && !visible_children(tree, cid).is_empty() {
            rich_blocks.push(pack_directory_bubble(tree, cid, child_depth));
        } else if cnode.is_editor_open() {
            rich_blocks.push(BubbleBlock::from_single_node(cnode, child_depth));
        } else {
            closed_leaves.push(cnode);
        }
    }

    let mut inner_blocks: Vec<BubbleBlock> = Vec::new();
    if !closed_leaves.is_empty() {
        if rich_blocks.is_empty() {
            inner_blocks.push(BubbleBlock::from_leaf_grid(
                &closed_leaves,
                child_depth,
                5,
                LEAF_GRID_GAP,
            ));
        } else if closed_leaves.len() <= 36 {
            // Keep a folder's direct files together in ONE cohesive, well-aligned grid block
            inner_blocks.push(BubbleBlock::from_leaf_grid(
                &closed_leaves,
                child_depth,
                3,
                LEAF_GRID_GAP,
            ));
        } else {
            for chunk in closed_leaves.chunks(36) {
                inner_blocks.push(BubbleBlock::from_leaf_grid(
                    chunk,
                    child_depth,
                    4,
                    LEAF_GRID_GAP,
                ));
            }
        }
    }
    inner_blocks.extend(rich_blocks);

    let body = skyline_pack_blocks(inner_blocks, INNER_BLOCK_GAP);

    let pad = bubble_padding_for_depth(depth);
    let pill_sz = node_pill_size_at_depth(node, depth);
    let content_w = body.size.x.max(pill_sz.x);
    let header_pos = Vec2::new(pad.x + pill_sz.x * 0.5, pad.top + pill_sz.y * 0.5);
    let body_center_x = (content_w - body.size.x) * 0.5;
    let body_offset = Vec2::new(pad.x + body_center_x, pad.top + pill_sz.y + pad.header_gap);

    let mut positions = Vec::with_capacity(body.positions.len() + 1);
    positions.push((dir_id, header_pos));
    for (nid, p) in body.positions {
        positions.push((nid, p + body_offset));
    }

    let total_w = content_w + pad.x * 2.0;
    let total_h = pad.top + pill_sz.y + pad.header_gap + body.size.y + pad.bottom;

    BubbleBlock {
        positions,
        size: Vec2::new(total_w, total_h),
        is_leaf_group: false,
    }
}

/// Pack a set of blocks into a balanced ~1.45:1 rectangle via multi-width 2D Skyline packing,
/// then center blocks cleanly inside their available free space pockets (with strict overlap guard).
fn skyline_pack_blocks(mut blocks: Vec<BubbleBlock>, gap: f32) -> BubbleBlock {
    if blocks.is_empty() {
        return BubbleBlock {
            positions: Vec::new(),
            size: Vec2::ZERO,
            is_leaf_group: false,
        };
    }
    if blocks.len() == 1 {
        return blocks.pop().unwrap();
    }

    blocks.sort_by(|a, b| {
        let ha = a.size.y.max(a.size.x * 0.5);
        let hb = b.size.y.max(b.size.x * 0.5);
        hb.total_cmp(&ha)
            .then_with(|| (b.size.x * b.size.y).total_cmp(&(a.size.x * a.size.y)))
    });

    let max_w = blocks
        .iter()
        .map(|b| b.size.x)
        .fold(0.0_f32, f32::max)
        .max(1.0);
    let sum_w: f32 = blocks.iter().map(|b| b.size.x).sum::<f32>()
        + (blocks.len().saturating_sub(1) as f32) * gap;
    let total_area: f32 = blocks
        .iter()
        .map(|b| (b.size.x + gap) * (b.size.y + gap))
        .sum();

    let ideal_w = (total_area * 1.45).sqrt().clamp(max_w, sum_w);

    let mut widths = vec![
        max_w,
        (max_w + ideal_w) * 0.5,
        ideal_w * 0.85,
        ideal_w,
        ideal_w * 1.18,
        ideal_w * 1.40,
        ideal_w * 1.70,
        sum_w.min(ideal_w * 2.2),
    ];
    if blocks.len() <= 5 {
        widths.push(sum_w);
    }

    let mut best_score = f32::INFINITY;
    let mut best_placements: Vec<Vec2> = Vec::new();
    let mut best_size = Vec2::ZERO;

    for target_w in widths {
        let w_cap = target_w.max(max_w);
        let (placements, used_w, used_h) = run_skyline_pack(&blocks, w_cap, gap);
        let area = used_w * used_h;
        let aspect_pen = (used_w / 1.45 - used_h).abs() * (used_w + used_h) * 0.35;
        let score = area + aspect_pen;
        if score < best_score {
            best_score = score;
            best_placements = placements;
            best_size = Vec2::new(used_w, used_h);
        }
    }

    center_blocks_in_free_space(&blocks, &mut best_placements, best_size, gap);

    let total_nodes: usize = blocks.iter().map(|b| b.positions.len()).sum();
    let mut positions = Vec::with_capacity(total_nodes);
    for (block, off) in blocks.into_iter().zip(best_placements) {
        for (nid, p) in block.positions {
            positions.push((nid, p + off));
        }
    }

    BubbleBlock {
        positions,
        size: best_size,
        is_leaf_group: false,
    }
}

/// For each placed block inside a bubble of size `container`, compute its maximal unobstructed
/// horizontal & vertical bay and center the block smoothly within that free space while strictly
/// verifying zero overlap with all sibling blocks.
fn center_blocks_in_free_space(
    blocks: &[BubbleBlock],
    placements: &mut [Vec2],
    container: Vec2,
    gap: f32,
) {
    if blocks.len() <= 1 {
        return;
    }

    let fits_cleanly = |cand_pos: Vec2, sz: Vec2, skip_idx: usize, cur_places: &[Vec2]| -> bool {
        if cand_pos.x < -0.1
            || cand_pos.y < -0.1
            || cand_pos.x + sz.x > container.x + 0.1
            || cand_pos.y + sz.y > container.y + 0.1
        {
            return false;
        }
        let ra = Rect::from_min_size(cand_pos.to_pos2(), sz);
        for (j, &oj) in cur_places.iter().enumerate() {
            if j == skip_idx {
                continue;
            }
            let rb = Rect::from_min_size(oj.to_pos2(), blocks[j].size);
            if box_collides_one(ra, rb, Vec2::splat(gap - 0.5)) {
                return false;
            }
        }
        true
    };

    for only_leaves in [true, false] {
        for i in 0..blocks.len() {
            if only_leaves != blocks[i].is_leaf_group {
                continue;
            }
            let sz = blocks[i].size;
            let mut pos = placements[i];

            // 1. Expand horizontal free bay `[min_x, max_x]` given current Y span
            let y0 = pos.y;
            let y1 = pos.y + sz.y;
            let mut free_min_x = 0.0_f32;
            let mut free_max_x = container.x;
            for j in 0..blocks.len() {
                if j == i {
                    continue;
                }
                let oj = placements[j];
                let sj = blocks[j].size;
                if oj.y + sj.y + gap > y0 + 0.1 && oj.y - gap < y1 - 0.1 {
                    if oj.x + sj.x <= pos.x + 0.5 {
                        free_min_x = free_min_x.max(oj.x + sj.x + gap);
                    } else if oj.x >= pos.x + sz.x - 0.5 {
                        free_max_x = free_max_x.min(oj.x - gap);
                    }
                }
            }
            if free_max_x - free_min_x > sz.x + 2.0 {
                let cand_x = free_min_x + (free_max_x - free_min_x - sz.x) * 0.5;
                let try_pos = Vec2::new(cand_x, pos.y);
                if fits_cleanly(try_pos, sz, i, placements) {
                    pos = try_pos;
                }
            }

            // 2. Expand vertical free bay `[min_y, max_y]` given centered X span
            let x0 = pos.x;
            let x1 = pos.x + sz.x;
            let mut free_min_y = 0.0_f32;
            let mut free_max_y = container.y;
            for j in 0..blocks.len() {
                if j == i {
                    continue;
                }
                let oj = placements[j];
                let sj = blocks[j].size;
                if oj.x + sj.x + gap > x0 + 0.1 && oj.x - gap < x1 - 0.1 {
                    if oj.y + sj.y <= pos.y + 0.5 {
                        free_min_y = free_min_y.max(oj.y + sj.y + gap);
                    } else if oj.y >= pos.y + sz.y - 0.5 {
                        free_max_y = free_max_y.min(oj.y - gap);
                    }
                }
            }
            if free_max_y - free_min_y > sz.y + 2.0 {
                let cand_y = free_min_y + (free_max_y - free_min_y - sz.y) * 0.5;
                let try_pos = Vec2::new(pos.x, cand_y);
                if fits_cleanly(try_pos, sz, i, placements) {
                    pos = try_pos;
                }
            }

            placements[i] = pos;
        }
    }
}

/// 2D Skyline Bottom-Left bin packer for a fixed `bin_width`.
fn run_skyline_pack(blocks: &[BubbleBlock], bin_width: f32, gap: f32) -> (Vec<Vec2>, f32, f32) {
    let mut skyline: Vec<(f32, f32, f32)> = vec![(0.0, bin_width + gap, 0.0)];
    let mut placements = Vec::with_capacity(blocks.len());
    let mut used_w = 0.0_f32;
    let mut used_h = 0.0_f32;

    for block in blocks {
        let bw = block.size.x;
        let bh = block.size.y;
        let bw_g = bw + gap;
        let bh_g = bh + gap;

        let mut best_x = 0.0_f32;
        let mut best_y = f32::INFINITY;

        for idx in 0..skyline.len() {
            let x = skyline[idx].0;
            if x + bw > bin_width + 0.5 {
                break;
            }
            let x_end = x + bw_g;
            let mut y = 0.0_f32;
            for &(sx0, sx1, sy) in &skyline[idx..] {
                if sx0 >= x_end - 1e-3 {
                    break;
                }
                if sx1 > x + 1e-3 && sy > y {
                    y = sy;
                }
            }
            if y < best_y - 0.5 || ((y - best_y).abs() <= 0.5 && x < best_x) {
                best_y = y;
                best_x = x;
            }
        }

        if !best_y.is_finite() {
            best_x = 0.0;
            best_y = skyline.iter().map(|s| s.2).fold(0.0_f32, f32::max);
        }

        placements.push(Vec2::new(best_x, best_y));
        used_w = used_w.max(best_x + bw);
        used_h = used_h.max(best_y + bh);

        let new_x0 = best_x;
        let new_x1 = (best_x + bw_g).min(bin_width + gap);
        let new_y = best_y + bh_g;

        let mut next_sky = Vec::with_capacity(skyline.len() + 2);
        let mut inserted = false;
        for (sx0, sx1, sy) in skyline {
            if sx1 <= new_x0 + 1e-3 {
                next_sky.push((sx0, sx1, sy));
            } else if sx0 >= new_x1 - 1e-3 {
                if !inserted {
                    next_sky.push((new_x0, new_x1, new_y));
                    inserted = true;
                }
                next_sky.push((sx0, sx1, sy));
            } else {
                if sx0 < new_x0 - 1e-3 {
                    next_sky.push((sx0, new_x0, sy));
                }
                if !inserted {
                    next_sky.push((new_x0, new_x1, new_y));
                    inserted = true;
                }
                if sx1 > new_x1 + 1e-3 {
                    next_sky.push((new_x1, sx1, sy));
                }
            }
        }
        if !inserted {
            next_sky.push((new_x0, new_x1, new_y));
        }

        skyline = Vec::with_capacity(next_sky.len());
        for seg in next_sky {
            if let Some(last) = skyline.last_mut()
                && (last.2 - seg.2).abs() < 1e-3
                && (last.1 - seg.0).abs() < 1e-2
            {
                last.1 = seg.1;
                continue;
            }
            skyline.push(seg);
        }
    }

    (placements, used_w, used_h)
}

// ── RADIAL PLACEMENT OF MAJOR TOP-LEVEL BUBBLES (STAR-VISIBILITY ZERO-CROSSING)

/// Allocate strictly-convex angular wedge spans summing to `TAU` via water-filling so no single
/// huge directory can ever exceed `max_span` (<= 140 deg) and cause wedge inversions.
fn allocate_wedge_spans(weights: &[f32]) -> Vec<f32> {
    let m = weights.len();
    if m == 0 {
        return Vec::new();
    }
    if m == 1 {
        return vec![TAU];
    }
    if m == 2 {
        return vec![PI, PI];
    }

    let max_span = 140.0_f32.to_radians();
    let min_span = (TAU / (m as f32 * 2.2)).min(0.42);
    let total_w: f32 = weights.iter().sum::<f32>().max(1.0);
    let mut spans: Vec<f32> = weights
        .iter()
        .map(|&w| ((w / total_w) * TAU).clamp(min_span, max_span))
        .collect();

    // Iteratively redistribute excess or deficit only among unclamped wedges
    for _ in 0..12 {
        let sum: f32 = spans.iter().sum();
        let diff = TAU - sum;
        if diff.abs() < 1e-4 {
            break;
        }
        let free: Vec<usize> = spans
            .iter()
            .enumerate()
            .filter_map(|(i, &s)| {
                if (diff > 0.0 && s < max_span - 1e-4) || (diff < 0.0 && s > min_span + 1e-4) {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        if free.is_empty() {
            break;
        }
        let share = diff / (free.len() as f32);
        for i in free {
            spans[i] = (spans[i] + share).clamp(min_span, max_span);
        }
    }
    spans
}

fn layout_radial_bubbles(tree: &FileTree, root_id: NodeId) -> Vec<(NodeId, Vec2)> {
    let Some(root_node) = tree.get(root_id) else {
        return Vec::new();
    };

    let children = visible_children(tree, root_id);
    if children.is_empty() {
        return vec![(root_id, Vec2::ZERO)];
    }

    let mut direct_files: Vec<&TreeNode> = Vec::new();
    let mut direct_open_editors: Vec<BubbleBlock> = Vec::new();
    let mut subdir_blocks: Vec<BubbleBlock> = Vec::new();

    for &cid in &children {
        let Some(cnode) = tree.get(cid) else {
            continue;
        };
        if cnode.is_dir() {
            subdir_blocks.push(pack_directory_bubble(tree, cid, 1));
        } else if cnode.is_editor_open() {
            direct_open_editors.push(BubbleBlock::from_single_node(cnode, 1));
        } else {
            direct_files.push(cnode);
        }
    }

    let root_block = build_root_center_block(root_node, &direct_files, direct_open_editors);
    let root_pill_local = root_block
        .positions
        .iter()
        .find(|&&(id, _)| id == root_id)
        .map(|&(_, p)| p)
        .unwrap_or(Vec2::ZERO);

    let root_shift = -root_pill_local;
    let root_box = Rect::from_min_size(root_shift.to_pos2(), root_block.size);
    let root_center = root_box.center();

    let mut all_positions: Vec<(NodeId, Vec2)> = root_block
        .positions
        .into_iter()
        .map(|(id, p)| (id, p + root_shift))
        .collect();

    if subdir_blocks.is_empty() {
        return all_positions;
    }

    let m = subdir_blocks.len();

    if m == 1 {
        let block = subdir_blocks.pop().unwrap();
        let dir = Vec2::new(1.0, 0.0);
        let d = root_clearance_distance(root_box, block.size * 0.5, dir, ROOT_ARROW_GAP);
        let r = Rect::from_center_size(root_center + dir * d, block.size);
        let tl = r.min.to_vec2();
        for (nid, p) in block.positions {
            all_positions.push((nid, p + tl));
        }
        return all_positions;
    }

    // Interleave large and small major directories around the root for natural visual balance
    subdir_blocks.sort_by(|a, b| (b.size.x * b.size.y).total_cmp(&(a.size.x * a.size.y)));
    let mut ordered: Vec<BubbleBlock> = Vec::with_capacity(m);
    let (mut lo_i, mut hi_i) = (0usize, m - 1);
    let mut take_large = true;
    while lo_i <= hi_i {
        if take_large {
            ordered.push(subdir_blocks[lo_i].clone());
            lo_i += 1;
        } else {
            ordered.push(subdir_blocks[hi_i].clone());
            if hi_i == 0 {
                break;
            }
            hi_i -= 1;
        }
        take_large = !take_large;
    }

    let weights: Vec<f32> = ordered
        .iter()
        .map(|b| (b.size.x + b.size.y).max(160.0))
        .collect();
    let spans = allocate_wedge_spans(&weights);

    let root_gap = Vec2::splat(ROOT_ARROW_GAP);
    let arrow_guard = 18.0;

    // 1. Place every major directory bubble in a guaranteed collision-free & crossing-free position
    let mut cursor = -PI * 0.5 - spans[0] * 0.5;
    let mut bubble_rects: Vec<Rect> = Vec::with_capacity(m);
    let mut cached_arrows: Vec<[Pos2; 4]> = Vec::with_capacity(m);

    for (i, block) in ordered.iter().enumerate() {
        let alpha = cursor;
        let beta = cursor + spans[i];
        let theta = 0.5 * (alpha + beta);
        cursor = beta;

        let dir = Vec2::new(theta.cos(), theta.sin());
        let d_root = root_clearance_distance(root_box, block.size * 0.5, dir, ROOT_ARROW_GAP);
        let d_wedge = if m == 2 {
            d_root
        } else {
            wedge_clearance_distance(
                block.size * 0.5,
                theta,
                alpha,
                beta,
                ROOT_BUBBLE_GAP.x * 0.65,
            )
        };
        let mut d = d_root.max(d_wedge);

        // Validate against all previously placed bubbles & their Bezier arrows before proceeding
        let mut cand = Rect::from_center_size(root_center + dir * d, block.size);
        let cand_valid = |r: Rect| -> bool {
            if box_collides_one(r, root_box, root_gap) {
                return false;
            }
            let bez = radial_arrow_bezier(root_box, r);
            for (j, &other) in bubble_rects.iter().enumerate() {
                if box_collides_one(r, other, ROOT_BUBBLE_GAP) {
                    return false;
                }
                if bezier_intersects_rect(bez, other.expand(arrow_guard)) {
                    return false;
                }
                if bezier_intersects_rect(cached_arrows[j], r.expand(arrow_guard)) {
                    return false;
                }
            }
            true
        };

        if !cand_valid(cand) {
            let mut step = 90.0_f32;
            for _ in 0..48 {
                d += step;
                cand = Rect::from_center_size(root_center + dir * d, block.size);
                if cand_valid(cand) {
                    break;
                }
                step *= 1.18;
            }
        }

        cached_arrows.push(radial_arrow_bezier(root_box, cand));
        bubble_rects.push(cand);
    }

    // 2. Smoothly compact major bubbles toward the root while strictly preserving:
    //    - ROOT_ARROW_GAP (74px) separation from the Root Hub (crisp visible arrows!)
    //    - ROOT_BUBBLE_GAP (48x44px) separation between every pair of major directories
    //    - Zero Bezier arrow crossings against every bubble (+18px safety guard)
    let rounds = if m > 24 { 2 } else { 3 };
    for _round in 0..rounds {
        for i in 0..m {
            let is_valid = |cand: Rect| -> bool {
                if box_collides_one(cand, root_box, root_gap) {
                    return false;
                }
                for (j, &other) in bubble_rects.iter().enumerate() {
                    if j != i && box_collides_one(cand, other, ROOT_BUBBLE_GAP) {
                        return false;
                    }
                }
                let arr_i = radial_arrow_bezier(root_box, cand);
                for (j, &other) in bubble_rects.iter().enumerate() {
                    if j != i && bezier_intersects_rect(arr_i, other.expand(arrow_guard)) {
                        return false;
                    }
                }
                let cand_guard = cand.expand(arrow_guard);
                for (j, &arr_j) in cached_arrows.iter().enumerate() {
                    if j != i && bezier_intersects_rect(arr_j, cand_guard) {
                        return false;
                    }
                }
                true
            };

            let mut cur = bubble_rects[i];
            let to_root = root_center - cur.center();
            let dist = to_root.length();

            if dist > 4.0 {
                let dir_out = -to_root / dist;
                let d_min =
                    root_clearance_distance(root_box, cur.size() * 0.5, dir_out, ROOT_ARROW_GAP);
                let max_pull = (dist - d_min).max(0.0);
                if max_pull > 1.0 {
                    let pull_vec = (to_root / dist) * max_pull;
                    let mut good = 0.0_f32;
                    let mut bad = 1.0_f32;
                    if is_valid(cur.translate(pull_vec)) {
                        good = 1.0;
                    } else {
                        for _ in 0..8 {
                            let mid = 0.5 * (good + bad);
                            if is_valid(cur.translate(pull_vec * mid)) {
                                good = mid;
                            } else {
                                bad = mid;
                            }
                        }
                    }
                    cur = cur.translate(pull_vec * good);
                }
            }

            let dx = root_center.x - cur.center().x;
            if dx.abs() > 4.0 {
                let mut good = 0.0_f32;
                let mut bad = dx;
                for _ in 0..6 {
                    let mid = 0.5 * (good + bad);
                    if is_valid(cur.translate(Vec2::new(mid, 0.0))) {
                        good = mid;
                    } else {
                        bad = mid;
                    }
                }
                cur = cur.translate(Vec2::new(good, 0.0));
            }

            let dy = root_center.y - cur.center().y;
            if dy.abs() > 4.0 {
                let mut good = 0.0_f32;
                let mut bad = dy;
                for _ in 0..6 {
                    let mid = 0.5 * (good + bad);
                    if is_valid(cur.translate(Vec2::new(0.0, mid))) {
                        good = mid;
                    } else {
                        bad = mid;
                    }
                }
                cur = cur.translate(Vec2::new(0.0, good));
            }

            bubble_rects[i] = cur;
            cached_arrows[i] = radial_arrow_bezier(root_box, cur);
        }
    }

    for (block, final_rect) in ordered.into_iter().zip(bubble_rects) {
        let top_left = final_rect.min.to_vec2();
        for (nid, p) in block.positions {
            all_positions.push((nid, p + top_left));
        }
    }

    all_positions
}

/// Exact analytical minimum distance along unit ray `dir` from `root_box.center()` so that a
/// rectangle of `half_size` has edge-to-edge clearance at least `gap` from `root_box`.
fn root_clearance_distance(root_box: Rect, half_size: Vec2, dir: Vec2, gap: f32) -> f32 {
    let root_half = root_box.size() * 0.5;
    let tx = if dir.x.abs() > 1e-4 {
        (root_half.x + half_size.x + gap) / dir.x.abs()
    } else {
        f32::INFINITY
    };
    let ty = if dir.y.abs() > 1e-4 {
        (root_half.y + half_size.y + gap) / dir.y.abs()
    } else {
        f32::INFINITY
    };
    tx.min(ty)
}

fn wedge_clearance_distance(half: Vec2, theta: f32, alpha: f32, beta: f32, pad: f32) -> f32 {
    let dir = Vec2::new(theta.cos(), theta.sin());
    let n_alpha = Vec2::new(-alpha.sin(), alpha.cos());
    let n_beta = Vec2::new(beta.sin(), -beta.cos());

    let denom_a = dir.dot(n_alpha).max(0.08);
    let denom_b = dir.dot(n_beta).max(0.08);

    let corners = [
        Vec2::new(-half.x, -half.y),
        Vec2::new(half.x, -half.y),
        Vec2::new(-half.x, half.y),
        Vec2::new(half.x, half.y),
    ];

    let mut min_d = 0.0_f32;
    for c in corners {
        let da = (pad - c.dot(n_alpha)) / denom_a;
        let db = (pad - c.dot(n_beta)) / denom_b;
        min_d = min_d.max(da).max(db);
    }
    min_d.max(0.0)
}

fn box_collides_one(a: Rect, b: Rect, gap: Vec2) -> bool {
    let inter = a.expand2(gap * 0.5).intersect(b.expand2(gap * 0.5));
    inter.width() > 0.1 && inter.height() > 0.1
}

fn build_root_center_block(
    root_node: &TreeNode,
    direct_files: &[&TreeNode],
    open_editors: Vec<BubbleBlock>,
) -> BubbleBlock {
    let pad = bubble_padding_for_depth(0);
    let pill_sz = node_pill_size_at_depth(root_node, 0);

    if direct_files.is_empty() && open_editors.is_empty() {
        return BubbleBlock {
            positions: vec![(
                root_node.id,
                Vec2::new(pad.x + pill_sz.x * 0.5, pad.top + pill_sz.y * 0.5),
            )],
            size: Vec2::new(pill_sz.x + pad.x * 2.0, pill_sz.y + pad.top + pad.bottom),
            is_leaf_group: false,
        };
    }

    let mut inner = Vec::new();
    if !direct_files.is_empty() {
        inner.push(BubbleBlock::from_leaf_grid(
            direct_files,
            1,
            3,
            LEAF_GRID_GAP,
        ));
    }
    inner.extend(open_editors);

    let body = skyline_pack_blocks(inner, INNER_BLOCK_GAP);
    let content_w = body.size.x.max(pill_sz.x);

    let header_pos = Vec2::new(pad.x + content_w * 0.5, pad.top + pill_sz.y * 0.5);
    let body_center_x = (content_w - body.size.x) * 0.5;
    let body_offset = Vec2::new(pad.x + body_center_x, pad.top + pill_sz.y + pad.header_gap);

    let mut positions = Vec::with_capacity(body.positions.len() + 1);
    positions.push((root_node.id, header_pos));
    for (nid, p) in body.positions {
        positions.push((nid, p + body_offset));
    }

    BubbleBlock {
        positions,
        size: Vec2::new(
            content_w + pad.x * 2.0,
            pad.top + pill_sz.y + pad.header_gap + body.size.y + pad.bottom,
        ),
        is_leaf_group: false,
    }
}

// ── SPACIOUS ZERO-CROSSING LEFT-TO-RIGHT HIERARCHICAL TREE ───────────────────

struct LtrCluster {
    positions: Vec<(NodeId, Vec2)>,
    rects: Vec<Rect>,
    bounds: Rect,
}

impl LtrCluster {
    fn single(node: &TreeNode, depth: usize) -> Self {
        let r = local_node_rect_at_depth(node, depth);
        Self {
            positions: vec![(node.id, Vec2::ZERO)],
            rects: vec![r],
            bounds: r,
        }
    }

    fn merge_translated(&mut self, other: &Self, offset: Vec2) {
        self.positions
            .extend(other.positions.iter().map(|&(id, p)| (id, p + offset)));
        self.rects
            .extend(other.rects.iter().map(|&r| r.translate(offset)));
        self.bounds = self.bounds.union(other.bounds.translate(offset));
    }
}

fn pack_ltr_subtree(tree: &FileTree, id: NodeId, depth: usize) -> LtrCluster {
    let Some(node) = tree.get(id) else {
        return LtrCluster {
            positions: Vec::new(),
            rects: Vec::new(),
            bounds: Rect::ZERO,
        };
    };

    let mut cluster = LtrCluster::single(node, depth);
    let children = visible_children(tree, id);
    if children.is_empty() {
        return cluster;
    }

    let parent_right = local_node_rect_at_depth(node, depth).max.x;
    let child_left_x = parent_right + LTR_COL_GAP;

    // Every direct child gets its own row in a single clean vertical column so the orthogonal
    // bus corridor between `parent_right` and `child_left_x` is 100% free of node intersections!
    let mut sub_blocks: Vec<LtrCluster> = Vec::with_capacity(children.len());
    for &cid in &children {
        let Some(cnode) = tree.get(cid) else {
            continue;
        };
        let mut sub = pack_ltr_subtree(tree, cid, depth + 1);
        if cnode.is_dir() && cnode.expanded && !visible_children(tree, cid).is_empty() {
            sub.bounds = pad_bubble_rect(sub.bounds, depth + 1);
            sub.rects.push(sub.bounds);
        }
        sub_blocks.push(sub);
    }

    let mut child_y_offsets: Vec<f32> = Vec::with_capacity(sub_blocks.len());
    let mut placed_siblings = LtrCluster {
        positions: Vec::new(),
        rects: Vec::new(),
        bounds: Rect::NOTHING,
    };
    let mut prev_root_y: Option<f32> = None;

    for sub in sub_blocks {
        let offset_x = child_left_x - sub.bounds.min.x;

        let offset_y = if placed_siblings.rects.is_empty() {
            0.0
        } else {
            let mut min_y = prev_root_y.unwrap_or(0.0) + 34.0;
            for &cr in &sub.rects {
                let cx_min = cr.min.x + offset_x - LTR_ROW_GAP;
                let cx_max = cr.max.x + offset_x + LTR_ROW_GAP;
                for &sr in &placed_siblings.rects {
                    if sr.max.x > cx_min && sr.min.x < cx_max {
                        let needed = sr.max.y + LTR_ROW_GAP - cr.min.y;
                        if needed > min_y {
                            min_y = needed;
                        }
                    }
                }
            }
            min_y
        };

        prev_root_y = Some(offset_y);
        placed_siblings.merge_translated(&sub, Vec2::new(offset_x, offset_y));
        child_y_offsets.push(offset_y);
    }

    let first_y = child_y_offsets.first().copied().unwrap_or(0.0);
    let last_y = child_y_offsets.last().copied().unwrap_or(0.0);
    let mid_y = 0.5 * (first_y + last_y);

    cluster.merge_translated(&placed_siblings, Vec2::new(0.0, -mid_y));
    cluster
}

// ── FAST O(N log N) SWEEP-AND-PRUNE OVERLAP SOLVER (OPERATES ON `target_pos`) ─

fn resolve_overlaps_guaranteed(tree: &mut FileTree, root_id: NodeId, anchor_id: Option<NodeId>) {
    let visible = tree.visible_nodes();
    if visible.len() <= 1 {
        return;
    }

    let root_center = tree
        .get(root_id)
        .map(|n| {
            node_total_rect_at_depth(n, n.target_pos, 0)
                .center()
                .to_vec2()
        })
        .unwrap_or(Vec2::ZERO);

    run_repulsion_pass(tree, &visible, root_center, 100, |n| {
        n.pinned || n.id == root_id || Some(n.id) == anchor_id
    });

    if has_any_overlap_targets(tree, &visible) {
        let keep_fixed = anchor_id.unwrap_or(root_id);
        run_repulsion_pass(tree, &visible, root_center, 120, |n| n.id == keep_fixed);
    }

    if has_any_overlap_targets(tree, &visible) {
        let keep_fixed = anchor_id.unwrap_or(root_id);
        deterministic_disjoint_sweep(tree, &visible, keep_fixed, root_center);
    }
}

fn padded_target_rect(tree: &FileTree, node: &TreeNode) -> Rect {
    let depth = tree.node_depth(node.id);
    node_total_rect_at_depth(node, node.target_pos, depth).expand2(NODE_CLEARANCE * 0.5)
}

/// O(N log N) Sweep-and-Prune overlap detection on target rects.
fn has_any_overlap_targets(tree: &FileTree, visible: &[NodeId]) -> bool {
    let mut rects: Vec<Rect> = visible
        .iter()
        .filter_map(|&id| tree.get(id).map(|n| padded_target_rect(tree, n)))
        .collect();
    rects.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));

    for i in 0..rects.len() {
        let ra = rects[i];
        for rb in &rects[(i + 1)..] {
            if rb.min.x >= ra.max.x - 0.5 {
                break;
            }
            let inter = ra.intersect(*rb);
            if inter.width() > 0.5 && inter.height() > 0.5 {
                return true;
            }
        }
    }
    false
}

/// O(N log N) Sweep-and-Prune repulsion pass operating on `node.target_pos`.
fn run_repulsion_pass<F>(
    tree: &mut FileTree,
    visible: &[NodeId],
    origin: Vec2,
    max_iters: usize,
    is_fixed: F,
) where
    F: Fn(&TreeNode) -> bool,
{
    let mut items: Vec<(NodeId, Rect, bool)> = Vec::with_capacity(visible.len());
    let mut deltas: HashMap<NodeId, Vec2> = HashMap::new();

    for _ in 0..max_iters {
        items.clear();
        for &id in visible {
            if let Some(n) = tree.get(id) {
                items.push((id, padded_target_rect(tree, n), is_fixed(n)));
            }
        }
        items.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));

        deltas.clear();
        let mut any_movable_overlap = false;

        for i in 0..items.len() {
            let (id_a, ra, fixed_a) = items[i];
            for (j, &(id_b, rb, fixed_b)) in items.iter().enumerate().skip(i + 1) {
                if rb.min.x >= ra.max.x - 0.1 {
                    break;
                }
                if fixed_a && fixed_b {
                    continue;
                }

                let inter = ra.intersect(rb);
                if inter.width() <= 0.1 || inter.height() <= 0.1 {
                    continue;
                }
                any_movable_overlap = true;

                let ca = ra.center().to_vec2();
                let cb = rb.center().to_vec2();
                let mut diff = cb - ca;
                if diff.length_sq() < 1e-3 {
                    let radial =
                        (cb - origin) + Vec2::new((j as f32 + 1.0) * 0.7, (i as f32 + 1.0) * 0.3);
                    diff = if radial.length_sq() > 1e-3 {
                        radial
                    } else {
                        Vec2::new(1.0, 0.5)
                    };
                }

                let push = if inter.width() < inter.height() {
                    let sign = if diff.x.abs() > 0.5 {
                        diff.x.signum()
                    } else if (cb.x - origin.x) >= 0.0 {
                        1.0
                    } else {
                        -1.0
                    };
                    Vec2::new(sign * (inter.width() + 2.0), 0.0)
                } else {
                    let sign = if diff.y.abs() > 0.5 {
                        diff.y.signum()
                    } else if (cb.y - origin.y) >= 0.0 {
                        1.0
                    } else {
                        -1.0
                    };
                    Vec2::new(0.0, sign * (inter.height() + 2.0))
                };

                match (fixed_a, fixed_b) {
                    (true, false) => *deltas.entry(id_b).or_default() += push * 1.02,
                    (false, true) => *deltas.entry(id_a).or_default() -= push * 1.02,
                    (false, false) => {
                        *deltas.entry(id_a).or_default() -= push * 0.52;
                        *deltas.entry(id_b).or_default() += push * 0.52;
                    }
                    (true, true) => {}
                }
            }
        }

        if !any_movable_overlap {
            break;
        }

        for (&id, &delta) in &deltas {
            if let Some(node) = tree.get_mut(id) {
                node.target_pos += delta;
            }
        }
    }
}

fn deterministic_disjoint_sweep(
    tree: &mut FileTree,
    visible: &[NodeId],
    fixed_id: NodeId,
    origin: Vec2,
) {
    let fixed_center = tree
        .get(fixed_id)
        .map(|n| {
            let d = tree.node_depth(fixed_id);
            node_total_rect_at_depth(n, n.target_pos, d)
                .center()
                .to_vec2()
        })
        .unwrap_or(origin);

    let mut order: Vec<NodeId> = visible.to_vec();
    order.sort_by(|&a, &b| {
        if a == fixed_id {
            return std::cmp::Ordering::Less;
        }
        if b == fixed_id {
            return std::cmp::Ordering::Greater;
        }
        let da = tree
            .get(a)
            .map(|n| {
                let d = tree.node_depth(a);
                (node_total_rect_at_depth(n, n.target_pos, d)
                    .center()
                    .to_vec2()
                    - fixed_center)
                    .length_sq()
            })
            .unwrap_or(f32::MAX);
        let db = tree
            .get(b)
            .map(|n| {
                let d = tree.node_depth(b);
                (node_total_rect_at_depth(n, n.target_pos, d)
                    .center()
                    .to_vec2()
                    - fixed_center)
                    .length_sq()
            })
            .unwrap_or(f32::MAX);
        da.total_cmp(&db)
    });

    let mut placed: Vec<Rect> = Vec::with_capacity(order.len());

    for (idx, id) in order.into_iter().enumerate() {
        let Some(mut rect) = tree.get(id).map(|n| padded_target_rect(tree, n)) else {
            continue;
        };

        if id == fixed_id {
            placed.push(rect);
            continue;
        }

        let raw_ray = rect.center().to_vec2() - fixed_center;
        let ray = if raw_ray.length_sq() > 1.0 {
            raw_ray.normalized()
        } else {
            let a = (idx as f32) * 2.399_963;
            Vec2::new(a.cos(), a.sin())
        };

        let mut total_shift = Vec2::ZERO;
        for _ in 0..200 {
            let blocking = placed.iter().find(|other| {
                let inter = rect.intersect(**other);
                inter.width() > 0.1 && inter.height() > 0.1
            });

            let Some(other) = blocking else {
                break;
            };

            let inter = rect.intersect(*other);
            let step_len = (inter.width().min(inter.height()) + 6.0).max(10.0);
            let step = ray * step_len;
            rect = rect.translate(step);
            total_shift += step;
        }

        if total_shift != Vec2::ZERO
            && let Some(node) = tree.get_mut(id)
        {
            node.target_pos += total_shift;
        }
        placed.push(rect);
    }
}

fn visible_children(tree: &FileTree, id: NodeId) -> Vec<NodeId> {
    match tree.get(id) {
        Some(n) if n.is_dir() && n.expanded => n
            .children
            .iter()
            .copied()
            .filter(|&cid| tree.get(cid).is_some())
            .collect(),
        _ => Vec::new(),
    }
}

/// Compute the combined world-space bounding rectangle of all visible nodes at their **target**
/// positions so `Fit View` frames smoothly even while springs are mid-flight!
pub fn compute_tree_bounds(tree: &FileTree) -> Option<Rect> {
    let mut bounds: Option<Rect> = None;
    for id in tree.visible_nodes() {
        if let Some(node) = tree.get(id) {
            let depth = tree.node_depth(id);
            let r = node_total_rect_at_depth(node, node.target_pos, depth);
            bounds = Some(match bounds {
                Some(b) => b.union(r),
                None => r,
            });
        }
    }
    bounds.map(|b| b.expand(24.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn assert_strictly_disjoint(tree: &FileTree, label: &str) {
        let vis = tree.visible_nodes();
        for i in 0..vis.len() {
            for j in (i + 1)..vis.len() {
                let na = tree.get(vis[i]).unwrap();
                let nb = tree.get(vis[j]).unwrap();
                let ra = node_total_rect_at_depth(na, na.target_pos, tree.node_depth(na.id));
                let rb = node_total_rect_at_depth(nb, nb.target_pos, tree.node_depth(nb.id));
                let inter = ra.intersect(rb);
                assert!(
                    inter.width() <= 0.1 || inter.height() <= 0.1,
                    "[{label}] Overlap between '{}' ({:?}) and '{}' ({:?}): {:?}",
                    na.name,
                    ra,
                    nb.name,
                    rb,
                    inter
                );
            }
        }
    }

    fn assert_no_radial_bubble_or_arrow_overlap(tree: &FileTree, label: &str) {
        let colors = tree.directory_color_map();
        let bubbles = compute_directory_bubbles(tree, LayoutMode::Radial, &colors);
        let arrows = radial_root_arrows(tree, &bubbles);

        // 1. Every pair of bubbles at depth <= 1 (root & major top-level directories) must be
        //    strictly disjoint with generous breathing room!
        let major: Vec<&DirectoryBubble> = bubbles.iter().filter(|b| b.depth <= 1).collect();
        for i in 0..major.len() {
            for j in (i + 1)..major.len() {
                let a = major[i];
                let b = major[j];
                let min_gap = if a.depth == 0 || b.depth == 0 {
                    Vec2::splat(ROOT_ARROW_GAP - 2.0)
                } else {
                    ROOT_BUBBLE_GAP - Vec2::splat(2.0)
                };
                assert!(
                    !box_collides_one(a.rect, b.rect, min_gap),
                    "[{label}] Major bubbles {} (depth {}) and {} (depth {}) too close/overlapping: {:?} vs {:?}",
                    a.dir_id,
                    a.depth,
                    b.dir_id,
                    b.depth,
                    a.rect,
                    b.rect
                );
            }
        }

        // 2. Sibling nested bubbles sharing the same parent must NEVER overlap!
        for i in 0..bubbles.len() {
            for j in (i + 1)..bubbles.len() {
                let a = &bubbles[i];
                let b = &bubbles[j];
                if a.depth >= 2
                    && a.depth == b.depth
                    && tree.get(a.dir_id).and_then(|n| n.parent)
                        == tree.get(b.dir_id).and_then(|n| n.parent)
                {
                    assert!(
                        !box_collides_one(a.rect, b.rect, Vec2::splat(INNER_BLOCK_GAP - 2.0)),
                        "[{label}] Sibling nested bubbles {} and {} too close/overlapping: {:?} vs {:?}",
                        a.dir_id,
                        b.dir_id,
                        a.rect,
                        b.rect
                    );
                }
            }
        }

        // 3. No drawn radial Bezier curve may intersect any non-endpoint bubble!
        for &(root_id, child_id, from_rect, to_rect) in &arrows {
            let bez = radial_arrow_bezier(from_rect, to_rect);
            for b in &major {
                if b.dir_id == root_id || b.dir_id == child_id {
                    continue;
                }
                assert!(
                    !bezier_intersects_rect(bez, b.rect.expand(4.0)),
                    "[{label}] Radial Bezier arrow to dir {child_id} intersects sibling bubble {}!",
                    b.dir_id
                );
            }
        }
    }

    fn assert_no_ltr_arrow_intersects_any_node(tree: &FileTree, label: &str) {
        let trunks = compute_ltr_trunks(tree);
        let vis = tree.visible_nodes();
        let node_rects: Vec<(NodeId, Rect)> = vis
            .iter()
            .filter_map(|&id| {
                let n = tree.get(id)?;
                Some((id, node_total_rect_in(tree, n)))
            })
            .collect();

        for trunk in &trunks {
            if trunk.branches.is_empty() {
                continue;
            }
            let min_y = trunk
                .branches
                .iter()
                .map(|(_, p)| p.y)
                .fold(trunk.parent_anchor.y, f32::min);
            let max_y = trunk
                .branches
                .iter()
                .map(|(_, p)| p.y)
                .fold(trunk.parent_anchor.y, f32::max);

            // Check stem, vertical bus, and every child horizontal branch
            let stem = (
                trunk.parent_anchor,
                Pos2::new(trunk.trunk_x, trunk.parent_anchor.y),
            );
            let bus = (
                Pos2::new(trunk.trunk_x, min_y),
                Pos2::new(trunk.trunk_x, max_y),
            );

            for &(nid, nrect) in &node_rects {
                if nid != trunk.parent_id {
                    assert!(
                        !segment_intersects_rect(stem.0, stem.1, nrect),
                        "[{label}] LTR stem from {} intersects node {}!",
                        trunk.parent_id,
                        nid
                    );
                }
                assert!(
                    !segment_intersects_rect(bus.0, bus.1, nrect),
                    "[{label}] LTR vertical bus from {} intersects node {}!",
                    trunk.parent_id,
                    nid
                );
            }

            for &(cid, end_pt) in &trunk.branches {
                let br_start = Pos2::new(trunk.trunk_x, end_pt.y);
                let br_end = Pos2::new(end_pt.x - 1.0, end_pt.y);
                for &(nid, nrect) in &node_rects {
                    if nid == cid {
                        continue;
                    }
                    assert!(
                        !segment_intersects_rect(br_start, br_end, nrect),
                        "[{label}] LTR branch {} -> {} intersects node {}!",
                        trunk.parent_id,
                        cid,
                        nid
                    );
                }
            }
        }
    }

    #[test]
    fn trunk_preserves_child_clearance_in_narrow_corridors() {
        assert_eq!(ltr_trunk_offset(16.0), 8.0);
        assert_eq!(ltr_trunk_offset(17.0), 9.0);
        assert_eq!(ltr_trunk_offset(18.0), 10.0);
        assert_eq!(ltr_trunk_offset(50.0), 22.0);
    }

    #[test]
    fn radial_and_ltr_layouts_avoid_overlaps_and_arrow_intersections() {
        let tmp = tempdir().unwrap();
        fs::create_dir(tmp.path().join("App")).unwrap();
        fs::create_dir(tmp.path().join("Sim")).unwrap();
        fs::create_dir(tmp.path().join("Tests")).unwrap();
        fs::write(tmp.path().join("Sim/Misc.rs"), "pub fn a() {}\n").unwrap();
        fs::write(tmp.path().join("Sim/Lib.rs"), "pub fn b() {}\n").unwrap();
        fs::write(tmp.path().join("Sim/Sim.rs"), "pub fn c() {}\n").unwrap();

        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let root = tree.root_id.unwrap();
        let sim_id = tree.get(root).unwrap().children[1];
        tree.toggle_directory(sim_id).unwrap();
        let sim_file = tree.get(sim_id).unwrap().children[2];
        tree.open_file_editor(sim_file);

        layout_tree(&mut tree, LayoutMode::Radial, true);
        assert_strictly_disjoint(&tree, "radial-basic");
        assert_no_radial_bubble_or_arrow_overlap(&tree, "radial-basic");

        layout_tree(&mut tree, LayoutMode::LeftToRight, true);
        assert_strictly_disjoint(&tree, "ltr-basic");
        assert_no_ltr_arrow_intersects_any_node(&tree, "ltr-basic");
    }

    #[test]
    fn imbalanced_real_world_project_has_zero_overlaps_and_zero_arrow_crossings() {
        // Mirrors a real-world asymmetric project: root files + 128-file folder + deep nested src +
        // medium folders + tiny 2-file folder!
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("README.md"), "# Project\n").unwrap();
        fs::write(tmp.path().join("input.txt"), "data\n").unwrap();

        let res = tmp.path().join("resultados-esperados");
        fs::create_dir(&res).unwrap();
        for i in 0..128 {
            fs::write(res.join(format!("command{i:03}_output.txt")), "ok\n").unwrap();
        }

        let guioes = tmp.path().join("guioes");
        fs::create_dir(&guioes).unwrap();
        fs::write(guioes.join("enunciado-fase1.pdf"), "1").unwrap();
        fs::write(guioes.join("enunciado-fase2.pdf"), "2").unwrap();

        let dataset = tmp.path().join("dataset-erros");
        fs::create_dir(&dataset).unwrap();
        for name in ["a.csv", "b.csv", "c.csv", "d.csv", "e.csv", "f.csv"] {
            fs::write(dataset.join(name), "x,y\n").unwrap();
        }

        let tp_src = tmp.path().join("trabalho-pratico/src");
        for sub in ["entidades", "gestores", "queries"] {
            let sdir = tp_src.join(sub);
            fs::create_dir_all(&sdir).unwrap();
            for k in 0..15 {
                fs::write(sdir.join(format!("{sub}_{k}.c")), "int x;\n").unwrap();
            }
        }
        for k in 0..21 {
            fs::write(tp_src.join(format!("mod_{k:02}.c")), "int m;\n").unwrap();
        }

        let gen_data = tmp.path().join("generator/src/data");
        fs::create_dir_all(&gen_data).unwrap();
        for k in 0..11 {
            fs::write(gen_data.join(format!("f_{k}.txt")), "d\n").unwrap();
        }
        let gen_cfg = tmp.path().join("generator/config");
        fs::create_dir_all(&gen_cfg).unwrap();
        fs::write(gen_cfg.join("phase2.toml"), "ok = true\n").unwrap();

        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let root = tree.root_id.unwrap();
        tree.expand_all_dirs(root);

        layout_tree(&mut tree, LayoutMode::Radial, true);
        assert_strictly_disjoint(&tree, "imbalanced-radial");
        assert_no_radial_bubble_or_arrow_overlap(&tree, "imbalanced-radial");

        // Verify depth hierarchy produces strictly decreasing pill heights (Root > Major > Sub > Small)
        let root_h = node_pill_size_at_depth(tree.get(root).unwrap(), 0).y;
        let major_id = tree.get(root).unwrap().children[0];
        let major_h = node_pill_size_at_depth(tree.get(major_id).unwrap(), 1).y;
        let sub_h = node_pill_size_at_depth(tree.get(major_id).unwrap(), 2).y;
        let small_h = node_pill_size_at_depth(tree.get(major_id).unwrap(), 3).y;
        assert!(root_h > major_h && major_h > sub_h && sub_h > small_h);

        // Tree mode with 24+ children in `trabalho-pratico/src` must have ZERO arrow-node intersections!
        layout_tree(&mut tree, LayoutMode::LeftToRight, true);
        assert_strictly_disjoint(&tree, "imbalanced-ltr");
        assert_no_ltr_arrow_intersects_any_node(&tree, "imbalanced-ltr");
    }

    #[test]
    fn clicking_file_keeps_it_anchored_while_neighbors_spring_away() {
        let tmp = tempdir().unwrap();
        fs::create_dir(tmp.path().join("src")).unwrap();
        fs::write(tmp.path().join("src/a.rs"), "fn a() {}\n").unwrap();
        fs::write(tmp.path().join("src/b.rs"), "fn b() {}\n").unwrap();
        fs::write(tmp.path().join("src/c.rs"), "fn c() {}\n").unwrap();

        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let root = tree.root_id.unwrap();
        let src_id = tree.get(root).unwrap().children[0];
        tree.toggle_directory(src_id).unwrap();
        layout_tree(&mut tree, LayoutMode::Radial, true);

        let b_id = tree.get(src_id).unwrap().children[1];
        let b_pos_before = tree.get(b_id).unwrap().pos;

        tree.open_file_editor(b_id);
        layout_on_editor_toggle(&mut tree, b_id, LayoutMode::Radial);

        assert_eq!(tree.get(b_id).unwrap().pos, b_pos_before);
        assert_eq!(tree.get(b_id).unwrap().target_pos, b_pos_before);
        assert_strictly_disjoint(&tree, "anchored-file-open");

        for _ in 0..80 {
            if !tree.step_springs(1.0 / 60.0) {
                break;
            }
        }
        assert_eq!(tree.get(b_id).unwrap().pos, b_pos_before);
    }

    #[test]
    fn many_expanded_folders_and_editors_never_overlap() {
        let tmp = tempdir().unwrap();
        for d in 0..5 {
            let dir = tmp.path().join(format!("dir_{d}"));
            fs::create_dir(&dir).unwrap();
            for f in 0..4 {
                fs::write(
                    dir.join(format!("file_{d}_{f}.rs")),
                    format!("pub fn f_{d}_{f}() {{}}\n"),
                )
                .unwrap();
            }
        }

        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let root = tree.root_id.unwrap();
        tree.expand_all_dirs(root);
        let opened = tree.expand_all_visible_editors(12);
        assert_eq!(opened, 12);

        layout_tree(&mut tree, LayoutMode::Radial, true);
        assert_strictly_disjoint(&tree, "radial-12-open-editors");
        assert_no_radial_bubble_or_arrow_overlap(&tree, "radial-12-open-editors");

        layout_tree(&mut tree, LayoutMode::LeftToRight, true);
        assert_strictly_disjoint(&tree, "ltr-12-open-editors");
        assert_no_ltr_arrow_intersects_any_node(&tree, "ltr-12-open-editors");
    }

    #[test]
    fn conflicting_saved_pins_and_drops_repack_entire_branches() {
        let tmp = tempdir().unwrap();
        for name in ["a", "b", "c"] {
            let dir = tmp.path().join(name);
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("file.rs"), "").unwrap();
        }
        let mut tree = FileTree::open_directory(tmp.path().to_owned(), false).unwrap();
        let root = tree.root_id.unwrap();
        tree.expand_all_dirs(root);
        let ids = tree.get(root).unwrap().children.clone();
        for mode in [LayoutMode::Radial, LayoutMode::LeftToRight] {
            layout_tree(&mut tree, mode, true);
            let pin = tree.get(ids[1]).unwrap().pos;
            let child = tree.get(ids[0]).unwrap().children[0];
            for restoring in [true, false] {
                let node = tree.get_mut(child).unwrap();
                node.pinned = true;
                node.pos = pin;
                node.target_pos = pin;
                assert!(branches_clear(&tree, root, 0, mode).is_none());
                if restoring {
                    layout_tree(&mut tree, mode, false);
                } else {
                    resolve_overlaps_around(&mut tree, child, mode);
                    tree.snap_all_to_targets();
                    assert_eq!(tree.get(child).unwrap().pos, pin);
                }
                assert!(branches_clear(&tree, root, 0, mode).is_some());
                if mode == LayoutMode::Radial {
                    assert_no_radial_bubble_or_arrow_overlap(&tree, "pins");
                } else {
                    assert_no_ltr_arrow_intersects_any_node(&tree, "pins");
                }
            }
        }
    }

    #[test]
    fn pinned_and_resized_editors_still_never_overlap() {
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("alpha.rs"), "fn alpha() {}\n").unwrap();
        fs::write(tmp.path().join("beta.rs"), "fn beta() {}\n").unwrap();
        fs::write(tmp.path().join("gamma.rs"), "fn gamma() {}\n").unwrap();

        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let root = tree.root_id.unwrap();
        let children = tree.get(root).unwrap().children.clone();

        for &cid in &children {
            if let Some(n) = tree.get_mut(cid) {
                n.pos = Vec2::new(220.0, 0.0);
                n.target_pos = n.pos;
                n.pinned = true;
            }
        }
        for &cid in &children {
            tree.open_file_editor(cid);
            layout_on_editor_toggle(&mut tree, cid, LayoutMode::Radial);
            tree.snap_all_to_targets();
            assert_strictly_disjoint(&tree, "after-pinned-editor-open");
        }

        let alpha = children[0];
        let alpha_pos_before = tree.get(alpha).unwrap().target_pos;
        tree.get_mut(alpha).unwrap().editor_size = Vec2::new(820.0, 620.0);
        resolve_overlaps_around(&mut tree, alpha, LayoutMode::Radial);

        assert_eq!(
            tree.get(alpha).unwrap().target_pos,
            alpha_pos_before,
            "Resized anchor card must stay steady under the cursor"
        );
        assert_strictly_disjoint(&tree, "after-resize");
    }

    #[test]
    fn expand_all_expands_deep_nesting_and_packs_bubbles_cleanly() {
        let tmp = tempdir().unwrap();
        let deep = tmp.path().join("a/b/c/d/e/f");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("leaf.rs"), "pub const DEEP: bool = true;\n").unwrap();

        for top in 0..7 {
            let tdir = tmp.path().join(format!("crate_{top}"));
            fs::create_dir(&tdir).unwrap();
            for sub in 0..3 {
                let sdir = tdir.join(format!("mod_{sub}"));
                fs::create_dir(&sdir).unwrap();
                for f in 0..12 {
                    fs::write(
                        sdir.join(format!("file_{f:02}.rs")),
                        format!("pub const N: usize = {f};\n"),
                    )
                    .unwrap();
                }
            }
        }

        let mut tree = FileTree::open_directory(tmp.path().to_path_buf(), false).unwrap();
        let root = tree.root_id.unwrap();
        tree.expand_all_dirs(root);

        assert!(
            tree.visible_nodes()
                .iter()
                .any(|&id| tree.get(id).is_some_and(|n| n.name == "leaf.rs")),
            "expand_all_dirs must expand all nested levels completely"
        );

        layout_tree(&mut tree, LayoutMode::Radial, true);
        assert_strictly_disjoint(&tree, "radial-280-bubbles");
        assert_no_radial_bubble_or_arrow_overlap(&tree, "radial-280-bubbles");

        let colors = tree.directory_color_map();
        let bubbles = compute_directory_bubbles(&tree, LayoutMode::Radial, &colors);
        assert!(bubbles.len() >= 28);
        for b in &bubbles {
            if let Some(pid) = tree.get(b.dir_id).and_then(|n| n.parent)
                && let (Some(&c_self), Some(&c_par)) = (colors.get(&b.dir_id), colors.get(&pid))
            {
                assert_ne!(
                    c_self, c_par,
                    "Child subdirectory should have a different bubble color than its parent"
                );
            }
        }

        let bounds = compute_tree_bounds(&tree).unwrap();
        assert!(
            bounds.width() < 3600.0 && bounds.height() < 3600.0,
            "280-node bubble radial bounds too large: {:.0}x{:.0}",
            bounds.width(),
            bounds.height()
        );

        layout_tree(&mut tree, LayoutMode::LeftToRight, true);
        assert_strictly_disjoint(&tree, "ltr-280-bubbles");
        assert_no_ltr_arrow_intersects_any_node(&tree, "ltr-280-bubbles");
    }
}
