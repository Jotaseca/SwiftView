use egui::{Color32, CornerRadius, Stroke, Visuals};

/// Theme mode for SwiftView.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(&mut self) {
        *self = match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        };
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

/// Color palette for the infinite canvas, tree nodes, edges, editors, and chrome.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub canvas_bg: Color32,
    pub grid_dot: Color32,
    pub grid_dot_major: Color32,

    pub toolbar_bg: Color32,
    pub toolbar_border: Color32,
    pub status_bg: Color32,

    pub edge_normal: Color32,
    pub edge_active: Color32,
    pub edge_highlight: Color32,

    pub dir_bg: Color32,
    pub dir_bg_expanded: Color32,
    pub dir_border: Color32,
    pub dir_border_expanded: Color32,
    pub dir_icon: Color32,
    pub dir_text: Color32,

    pub file_bg: Color32,
    pub file_bg_open: Color32,
    pub file_border: Color32,
    pub file_border_open: Color32,
    pub file_text: Color32,

    pub node_selected_border: Color32,
    pub node_search_border: Color32,
    pub node_search_fill: Color32,

    pub editor_bg: Color32,
    pub editor_header_bg: Color32,
    pub editor_footer_bg: Color32,
    pub editor_border: Color32,
    pub editor_border_focused: Color32,
    pub editor_gutter_bg: Color32,
    pub editor_gutter_text: Color32,
    pub editor_text: Color32,

    pub badge_bg: Color32,
    pub badge_text: Color32,
    pub dirty_accent: Color32,
    pub save_accent: Color32,
    pub danger_accent: Color32,
    pub muted_text: Color32,
    pub accent: Color32,

    pub minimap_bg: Color32,
    pub minimap_border: Color32,
    pub minimap_viewport_fill: Color32,
    pub minimap_viewport_stroke: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    pub fn dark() -> Self {
        Self {
            // Deep charcoal dotted canvas inspired by the sketch
            canvas_bg: Color32::from_rgb(24, 25, 29),
            grid_dot: Color32::from_rgb(50, 53, 61),
            grid_dot_major: Color32::from_rgb(66, 70, 80),

            toolbar_bg: Color32::from_rgb(31, 33, 39),
            toolbar_border: Color32::from_rgb(52, 56, 66),
            status_bg: Color32::from_rgb(28, 30, 35),

            edge_normal: Color32::from_rgb(168, 174, 188),
            edge_active: Color32::from_rgb(122, 180, 255),
            edge_highlight: Color32::from_rgb(255, 200, 92),

            dir_bg: Color32::from_rgb(36, 39, 47),
            dir_bg_expanded: Color32::from_rgb(41, 47, 60),
            dir_border: Color32::from_rgb(78, 85, 102),
            dir_border_expanded: Color32::from_rgb(104, 152, 232),
            dir_icon: Color32::from_rgb(118, 178, 255),
            dir_text: Color32::from_rgb(236, 240, 248),

            file_bg: Color32::from_rgb(33, 35, 42),
            file_bg_open: Color32::from_rgb(39, 44, 56),
            file_border: Color32::from_rgb(68, 73, 86),
            file_border_open: Color32::from_rgb(218, 224, 236),
            file_text: Color32::from_rgb(225, 229, 238),

            node_selected_border: Color32::from_rgb(108, 172, 255),
            node_search_border: Color32::from_rgb(250, 198, 78),
            node_search_fill: Color32::from_rgba_unmultiplied(250, 198, 78, 34),

            editor_bg: Color32::from_rgb(20, 22, 27),
            editor_header_bg: Color32::from_rgb(33, 36, 44),
            editor_footer_bg: Color32::from_rgb(27, 29, 36),
            editor_border: Color32::from_rgb(214, 220, 232),
            editor_border_focused: Color32::from_rgb(110, 176, 255),
            editor_gutter_bg: Color32::from_rgb(24, 26, 32),
            editor_gutter_text: Color32::from_rgb(98, 106, 122),
            editor_text: Color32::from_rgb(224, 228, 236),

            badge_bg: Color32::from_rgb(52, 57, 70),
            badge_text: Color32::from_rgb(186, 194, 212),
            dirty_accent: Color32::from_rgb(246, 178, 66),
            save_accent: Color32::from_rgb(76, 196, 134),
            danger_accent: Color32::from_rgb(236, 98, 98),
            muted_text: Color32::from_rgb(138, 146, 164),
            accent: Color32::from_rgb(108, 172, 255),

            minimap_bg: Color32::from_rgba_unmultiplied(22, 24, 29, 235),
            minimap_border: Color32::from_rgb(66, 72, 86),
            minimap_viewport_fill: Color32::from_rgba_unmultiplied(108, 172, 255, 36),
            minimap_viewport_stroke: Color32::from_rgb(120, 180, 255),
        }
    }

    pub fn light() -> Self {
        Self {
            canvas_bg: Color32::from_rgb(244, 246, 250),
            grid_dot: Color32::from_rgb(203, 209, 220),
            grid_dot_major: Color32::from_rgb(176, 185, 200),

            toolbar_bg: Color32::from_rgb(252, 253, 255),
            toolbar_border: Color32::from_rgb(218, 223, 232),
            status_bg: Color32::from_rgb(248, 249, 252),

            edge_normal: Color32::from_rgb(112, 122, 140),
            edge_active: Color32::from_rgb(44, 114, 224),
            edge_highlight: Color32::from_rgb(214, 132, 16),

            dir_bg: Color32::from_rgb(255, 255, 255),
            dir_bg_expanded: Color32::from_rgb(238, 245, 255),
            dir_border: Color32::from_rgb(186, 195, 210),
            dir_border_expanded: Color32::from_rgb(68, 128, 228),
            dir_icon: Color32::from_rgb(48, 114, 218),
            dir_text: Color32::from_rgb(28, 34, 46),

            file_bg: Color32::from_rgb(255, 255, 255),
            file_bg_open: Color32::from_rgb(244, 248, 255),
            file_border: Color32::from_rgb(194, 202, 216),
            file_border_open: Color32::from_rgb(56, 70, 96),
            file_text: Color32::from_rgb(36, 42, 54),

            node_selected_border: Color32::from_rgb(44, 114, 224),
            node_search_border: Color32::from_rgb(218, 134, 12),
            node_search_fill: Color32::from_rgba_unmultiplied(245, 184, 52, 56),

            editor_bg: Color32::from_rgb(255, 255, 255),
            editor_header_bg: Color32::from_rgb(242, 245, 250),
            editor_footer_bg: Color32::from_rgb(246, 248, 252),
            editor_border: Color32::from_rgb(70, 82, 106),
            editor_border_focused: Color32::from_rgb(44, 114, 224),
            editor_gutter_bg: Color32::from_rgb(246, 248, 252),
            editor_gutter_text: Color32::from_rgb(142, 152, 170),
            editor_text: Color32::from_rgb(32, 38, 48),

            badge_bg: Color32::from_rgb(230, 235, 244),
            badge_text: Color32::from_rgb(80, 90, 110),
            dirty_accent: Color32::from_rgb(216, 128, 14),
            save_accent: Color32::from_rgb(24, 152, 92),
            danger_accent: Color32::from_rgb(206, 56, 56),
            muted_text: Color32::from_rgb(108, 118, 136),
            accent: Color32::from_rgb(44, 114, 224),

            minimap_bg: Color32::from_rgba_unmultiplied(252, 253, 255, 238),
            minimap_border: Color32::from_rgb(196, 204, 218),
            minimap_viewport_fill: Color32::from_rgba_unmultiplied(44, 114, 224, 34),
            minimap_viewport_stroke: Color32::from_rgb(44, 114, 224),
        }
    }

    /// Subtle accent color dot per file extension to make scanning files effortless.
    pub fn file_extension_color(&self, filename: &str) -> Color32 {
        let ext = filename
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "rs" => Color32::from_rgb(236, 132, 82),
            "py" => Color32::from_rgb(92, 176, 236),
            "js" | "mjs" | "cjs" => Color32::from_rgb(236, 204, 78),
            "ts" | "tsx" => Color32::from_rgb(76, 152, 238),
            "md" | "txt" | "org" => Color32::from_rgb(144, 204, 154),
            "toml" | "yaml" | "yml" | "json" => Color32::from_rgb(196, 148, 240),
            "c" | "h" | "cpp" | "hpp" | "cc" => Color32::from_rgb(112, 162, 238),
            "go" => Color32::from_rgb(76, 204, 216),
            "html" | "css" | "scss" => Color32::from_rgb(238, 122, 156),
            "sh" | "zsh" | "bash" => Color32::from_rgb(122, 212, 142),
            _ => self.muted_text,
        }
    }
}

/// Visual colors for an individual subdirectory's grouping bubble and header pill.
#[derive(Debug, Clone, Copy)]
pub struct SubdirColors {
    pub accent: Color32,
    pub bubble_fill: Color32,
    pub bubble_border: Color32,
    pub header_band_fill: Color32,
    pub pill_fill: Color32,
}

/// Curated 12-hue palette for distinct subdirectory bubbles (high contrast in both Dark & Light).
const SUBDIR_HUES: [(u8, u8, u8); 12] = [
    (86, 168, 255),  // Sky Blue
    (62, 204, 146),  // Emerald
    (168, 128, 255), // Violet
    (246, 178, 68),  // Amber
    (244, 114, 154), // Rose
    (56, 204, 224),  // Cyan
    (244, 134, 90),  // Coral
    (148, 212, 86),  // Lime
    (124, 146, 255), // Indigo
    (226, 116, 224), // Fuchsia
    (58, 194, 174),  // Teal
    (232, 202, 74),  // Gold
];

impl SubdirColors {
    pub fn for_index(color_idx: usize, depth: usize, mode: ThemeMode) -> Self {
        let (r, g, b) = SUBDIR_HUES[color_idx % SUBDIR_HUES.len()];
        // Clear visual hierarchy: Root (0) & Major Top-Level (1) have crisp, prominent borders
        // and header bands; deeper nested subdirectories step down subtly in contrast.
        let (fill_alpha, border_alpha, header_alpha, pill_tint) = match depth {
            0 => (30u8, 240u8, 56u8, 42u16),
            1 => (22u8, 205u8, 38u8, 28u16),
            2 => (16u8, 145u8, 22u8, 18u16),
            _ => (12u8, 102u8, 14u8, 12u16),
        };
        match mode {
            ThemeMode::Dark => {
                let accent = Color32::from_rgb(r, g, b);
                let pill_fill = Color32::from_rgb(
                    (28 + (r as u16 * pill_tint / 255)) as u8,
                    (31 + (g as u16 * pill_tint / 255)) as u8,
                    (38 + (b as u16 * pill_tint / 255)) as u8,
                );
                Self {
                    accent,
                    bubble_fill: Color32::from_rgba_unmultiplied(r, g, b, fill_alpha),
                    bubble_border: Color32::from_rgba_unmultiplied(r, g, b, border_alpha),
                    header_band_fill: Color32::from_rgba_unmultiplied(r, g, b, header_alpha),
                    pill_fill,
                }
            }
            ThemeMode::Light => {
                // Slightly deeper hues on light paper for crisp legibility
                let dr = (r as f32 * 0.78) as u8;
                let dg = (g as f32 * 0.78) as u8;
                let db = (b as f32 * 0.78) as u8;
                let accent = Color32::from_rgb(dr, dg, db);
                let light_tint = (pill_tint / 3).max(4);
                let pill_fill = Color32::from_rgb(
                    (248u16.saturating_sub((255 - r) as u16 * light_tint / 100)) as u8,
                    (250u16.saturating_sub((255 - g) as u16 * light_tint / 100)) as u8,
                    (254u16.saturating_sub((255 - b) as u16 * light_tint / 100)) as u8,
                );
                Self {
                    accent,
                    bubble_fill: Color32::from_rgba_unmultiplied(r, g, b, fill_alpha + 4),
                    bubble_border: Color32::from_rgba_unmultiplied(
                        dr,
                        dg,
                        db,
                        border_alpha.saturating_add(10),
                    ),
                    header_band_fill: Color32::from_rgba_unmultiplied(r, g, b, header_alpha),
                    pill_fill,
                }
            }
        }
    }
}

/// Font family name registered for bold directory headers when a system bold font is loaded.
pub const DIR_BOLD_FONT_FAMILY: &str = "dir_bold";

/// Register a crisp system bold font family (`dir_bold`) across macOS, Windows, and Linux
/// so directory labels are genuinely bold and unmistakable from regular monospace file names.
/// Returns `true` if a native bold TTF was installed.
pub fn install_bold_font(ctx: &egui::Context) -> bool {
    let candidates: &[&str] = &[
        // macOS
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/System/Library/Fonts/Supplemental/Verdana Bold.ttf",
        "/Library/Fonts/Arial Bold.ttf",
        // Windows
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
        // Linux
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
    ];

    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                DIR_BOLD_FONT_FAMILY.to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts.families.insert(
                egui::FontFamily::Name(DIR_BOLD_FONT_FAMILY.into()),
                vec![DIR_BOLD_FONT_FAMILY.to_owned()],
            );
            ctx.set_fonts(fonts);
            return true;
        }
    }
    false
}

/// Apply cohesive SwiftView visuals onto the egui context.
pub fn apply_egui_theme(ctx: &egui::Context, mode: ThemeMode) {
    let pal = Palette::for_mode(mode);
    let mut visuals = if mode.is_dark() {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = pal.toolbar_bg;
    visuals.window_fill = pal.toolbar_bg;
    visuals.window_stroke = Stroke::new(1.0, pal.toolbar_border);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.extreme_bg_color = pal.editor_bg;
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(
        pal.accent.r(),
        pal.accent.g(),
        pal.accent.b(),
        if mode.is_dark() { 82 } else { 58 },
    );
    visuals.selection.stroke = Stroke::new(1.0, pal.accent);

    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    ctx.set_visuals(visuals);
}
