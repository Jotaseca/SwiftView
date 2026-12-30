use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Margin, RichText, ScrollArea,
    Stroke, TextEdit, Vec2,
};

use crate::theme::{Palette, ThemeMode};

const MAX_INDEXED_ENTRIES: usize = 15_000;

const IGNORED_INDEX_DIRS: &[&str] = &[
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

#[derive(Debug, Clone)]
pub struct IndexedEntry {
    pub file_name: String,
    pub rel_path: String,
    pub full_path: PathBuf,
    pub is_dir: bool,
}

/// Spotlight-style Quick-Jump fuzzy command palette (`Cmd/Ctrl+K` or `Cmd/Ctrl+P`).
/// Indexes the whole workspace (including collapsed folders) so any file can be opened in 2 keystrokes.
#[derive(Default)]
pub struct QuickJumpPalette {
    pub open: bool,
    pub query: String,
    pub selected: usize,
    just_opened: bool,
    index: Vec<IndexedEntry>,
    index_root: Option<PathBuf>,
    index_show_hidden: bool,
}

impl QuickJumpPalette {
    pub fn open_for_workspace(&mut self, root: Option<&Path>, show_hidden: bool) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
        self.just_opened = true;
        if let Some(r) = root {
            self.ensure_indexed(r, show_hidden);
        }
    }

    pub fn invalidate_index(&mut self) {
        self.index.clear();
        self.index_root = None;
    }

    pub fn ensure_indexed(&mut self, root: &Path, show_hidden: bool) {
        if self.index_root.as_deref() == Some(root)
            && self.index_show_hidden == show_hidden
            && !self.index.is_empty()
        {
            return;
        }

        self.index.clear();
        self.index_root = Some(root.to_path_buf());
        self.index_show_hidden = show_hidden;

        let mut stack = vec![root.to_path_buf()];
        let mut visited_symlinks: HashSet<PathBuf> = HashSet::new();

        while let Some(dir) = stack.pop() {
            if self.index.len() >= MAX_INDEXED_ENTRIES {
                break;
            }
            let Ok(read_dir) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in read_dir.flatten() {
                if self.index.len() >= MAX_INDEXED_ENTRIES {
                    break;
                }
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                let is_symlink = ft.is_symlink();
                let is_dir = if is_symlink {
                    fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false)
                } else {
                    ft.is_dir()
                };

                if !show_hidden
                    && (name.starts_with('.')
                        || (is_dir && IGNORED_INDEX_DIRS.contains(&name.as_str())))
                {
                    continue;
                }

                let rel_path = path
                    .strip_prefix(root)
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| name.clone());

                self.index.push(IndexedEntry {
                    file_name: name,
                    rel_path,
                    full_path: path.clone(),
                    is_dir,
                });

                if is_dir {
                    if is_symlink {
                        let canon = fs::canonicalize(&path).unwrap_or(path.clone());
                        if !visited_symlinks.insert(canon) {
                            continue;
                        }
                    }
                    stack.push(path);
                }
            }
        }

        // Prefer files first when query is empty, then alphabetical by relative path
        self.index.sort_by(|a, b| {
            a.is_dir.cmp(&b.is_dir).then_with(|| {
                a.rel_path
                    .to_ascii_lowercase()
                    .cmp(&b.rel_path.to_ascii_lowercase())
            })
        });
    }

    /// Render the Quick-Jump overlay and return the chosen `PathBuf` when confirmed.
    pub fn show(&mut self, ctx: &egui::Context, theme_mode: ThemeMode) -> Option<PathBuf> {
        if !self.open {
            return None;
        }

        let pal = Palette::for_mode(theme_mode);
        let mut chosen: Option<PathBuf> = None;

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.open = false;
            return None;
        }

        // Compute top fuzzy matches
        let q = self.query.trim();
        let scored: Vec<(i32, usize)> = if q.is_empty() {
            self.index
                .iter()
                .enumerate()
                .take(40)
                .map(|(i, _)| (0, i))
                .collect()
        } else {
            let mut hits: Vec<(i32, usize)> = self
                .index
                .iter()
                .enumerate()
                .filter_map(|(i, e)| {
                    fuzzy_score(q, &e.file_name, &e.rel_path, e.is_dir).map(|s| (s, i))
                })
                .collect();
            hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            hits.truncate(40);
            hits
        };

        if scored.is_empty() {
            self.selected = 0;
        } else if self.selected >= scored.len() {
            self.selected = scored.len() - 1;
        }

        let (down, up, enter) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::Enter),
            )
        });
        if down && !scored.is_empty() {
            self.selected = (self.selected + 1) % scored.len();
        }
        if up && !scored.is_empty() {
            self.selected = (self.selected + scored.len() - 1) % scored.len();
        }
        if enter && let Some(&(_, idx)) = scored.get(self.selected) {
            chosen = Some(self.index[idx].full_path.clone());
            self.open = false;
        }

        let frame = egui::Frame::NONE
            .fill(pal.toolbar_bg)
            .stroke(Stroke::new(1.4, pal.accent))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(12))
            .shadow(egui::Shadow {
                offset: [0, 8],
                blur: 24,
                spread: 2,
                color: Color32::from_rgba_unmultiplied(
                    0,
                    0,
                    0,
                    if theme_mode.is_dark() { 150 } else { 50 },
                ),
            });

        egui::Window::new("quick_jump_palette")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 82.0))
            .fixed_size(Vec2::new(540.0, 390.0))
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Quick Jump")
                            .size(12.5)
                            .strong()
                            .color(pal.accent),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{} items • Esc to close", self.index.len()))
                                .size(11.0)
                                .color(pal.muted_text),
                        );
                    });
                });

                ui.add_space(6.0);
                let input_resp = ui.add(
                    TextEdit::singleline(&mut self.query)
                        .id(Id::unique("swiftview_quick_jump_input"))
                        .hint_text(
                            "Type any file or folder name (fuzzy match, even collapsed folders)...",
                        )
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(14.0)),
                );
                if self.just_opened {
                    input_resp.request_focus();
                    self.just_opened = false;
                }
                if input_resp.changed() {
                    self.selected = 0;
                }

                ui.add_space(6.0);
                ui.separator();

                if scored.is_empty() {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("No matching files or folders")
                                .size(13.0)
                                .color(pal.muted_text),
                        );
                    });
                    return;
                }

                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_height(300.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        for (row_idx, &(_, idx)) in scored.iter().enumerate() {
                            let entry = &self.index[idx];
                            let is_sel = row_idx == self.selected;

                            let row_bg = if is_sel {
                                Color32::from_rgba_unmultiplied(
                                    pal.accent.r(),
                                    pal.accent.g(),
                                    pal.accent.b(),
                                    if theme_mode.is_dark() { 55 } else { 38 },
                                )
                            } else {
                                Color32::TRANSPARENT
                            };

                            let row_resp = egui::Frame::NONE
                                .fill(row_bg)
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let (dot_r, _) = ui.allocate_exact_size(
                                            Vec2::splat(10.0),
                                            egui::Sense::hover(),
                                        );
                                        let col = if entry.is_dir {
                                            pal.dir_icon
                                        } else {
                                            pal.file_extension_color(&entry.file_name)
                                        };
                                        ui.painter().circle_filled(dot_r.center(), 3.8, col);

                                        let tag = if entry.is_dir { "[DIR] " } else { "" };
                                        ui.label(
                                            RichText::new(format!("{tag}{}", entry.file_name))
                                                .size(13.0)
                                                .strong()
                                                .color(pal.dir_text),
                                        );

                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(&entry.rel_path)
                                                        .size(11.0)
                                                        .color(pal.muted_text),
                                                );
                                            },
                                        );
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());

                            if row_resp.hovered() {
                                self.selected = row_idx;
                            }
                            if row_resp.clicked() {
                                chosen = Some(entry.full_path.clone());
                                self.open = false;
                            }
                        }
                    });
            });

        chosen
    }
}

/// Smart case-insensitive fuzzy subsequence scorer favoring filename prefix, exact substring,
/// consecutive matches, and word boundaries.
pub fn fuzzy_score(query: &str, file_name: &str, rel_path: &str, is_dir: bool) -> Option<i32> {
    let q: Vec<char> = query.to_ascii_lowercase().chars().collect();
    if q.is_empty() {
        return Some(0);
    }

    let name_lower = file_name.to_ascii_lowercase();
    let path_lower = rel_path.to_ascii_lowercase();

    // Check subsequence match against either file_name (higher weight) or full rel_path
    let score_against = |hay: &str, base_bonus: i32| -> Option<i32> {
        let chars: Vec<char> = hay.chars().collect();
        let mut qi = 0usize;
        let mut score = base_bonus;
        let mut prev_match: Option<usize> = None;

        for (ci, &ch) in chars.iter().enumerate() {
            if qi < q.len() && ch == q[qi] {
                score += 10;
                if prev_match == Some(ci.saturating_sub(1)) {
                    score += 14; // strong bonus for consecutive characters
                }
                if ci == 0 || matches!(chars[ci - 1], '/' | '\\' | '_' | '-' | '.' | ' ') {
                    score += 12; // word-boundary bonus
                }
                prev_match = Some(ci);
                qi += 1;
            }
        }
        if qi == q.len() {
            // Prefer shorter, more exact matches
            score -= (chars.len() as i32).min(80) / 3;
            Some(score)
        } else {
            None
        }
    };

    let mut best = score_against(&name_lower, 120);
    if let Some(p_score) = score_against(&path_lower, 20) {
        best = Some(best.map_or(p_score, |b| b.max(p_score)));
    }

    let mut final_score = best?;
    if name_lower.starts_with(&query.to_ascii_lowercase()) {
        final_score += 80;
    } else if name_lower.contains(&query.to_ascii_lowercase()) {
        final_score += 40;
    }
    if !is_dir {
        final_score += 6;
    }
    Some(final_score)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_matcher_ranks_filename_matches_above_distant_paths() {
        let exact = fuzzy_score("sim", "Sim.rs", "crates/sim/Sim.rs", false).unwrap();
        let subseq =
            fuzzy_score("sim", "system_info_mgr.rs", "src/system_info_mgr.rs", false).unwrap();
        assert!(exact > subseq);
        assert!(fuzzy_score("zzz", "Sim.rs", "src/Sim.rs", false).is_none());
    }
}
