use std::collections::HashMap;
use std::path::Path;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId};
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Style, Theme, ThemeSet};
use syntect::parsing::{SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

use crate::theme::ThemeMode;
use crate::tree::NodeId;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    node_id: NodeId,
    revision: u64,
    is_dark: bool,
    syntax_enabled: bool,
    font_size_tenths: u16,
    find_query: String,
    filename: String,
}

/// Syntax highlighter backed by `syntect` with per-file revision caching.
pub struct SyntaxHighlighter {
    syntax_set: SyntaxSet,
    theme_set: ThemeSet,
    cache: HashMap<CacheKey, LayoutJob>,
}

impl Default for SyntaxHighlighter {
    fn default() -> Self {
        Self::new()
    }
}

impl SyntaxHighlighter {
    pub fn new() -> Self {
        Self {
            syntax_set: SyntaxSet::load_defaults_newlines(),
            theme_set: ThemeSet::load_defaults(),
            cache: HashMap::new(),
        }
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    fn resolve_syntax<'a>(&'a self, filename: &str) -> &'a SyntaxReference {
        // Handle well-known filenames without extensions or custom mappings
        let lower = filename.to_ascii_lowercase();
        if let Some(ext) = Path::new(filename).extension().and_then(|e| e.to_str()) {
            let ext_lower = ext.to_ascii_lowercase();
            let mapped = match ext_lower.as_str() {
                "tsx" | "jsx" => "js",
                "ts" | "mts" | "cts" => "js",
                "mjs" | "cjs" => "js",
                "toml" => "yaml",
                "h" => "c",
                "hpp" | "hxx" | "cc" | "cxx" => "cpp",
                "zsh" => "sh",
                other => other,
            };
            if let Some(syn) = self.syntax_set.find_syntax_by_extension(ext) {
                return syn;
            }
            if let Some(syn) = self.syntax_set.find_syntax_by_extension(mapped) {
                return syn;
            }
        }

        if (lower == "makefile" || lower == "gnumakefile")
            && let Some(syn) = self.syntax_set.find_syntax_by_name("Makefile")
        {
            return syn;
        }
        if lower == "dockerfile"
            && let Some(syn) = self
                .syntax_set
                .find_syntax_by_name("Bourne Again Shell (bash)")
        {
            return syn;
        }

        self.syntax_set.find_syntax_plain_text()
    }

    /// Friendly display name for the file's detected language.
    pub fn language_label(&self, filename: &str) -> String {
        if let Some(ext) = Path::new(filename).extension().and_then(|e| e.to_str()) {
            match ext.to_ascii_lowercase().as_str() {
                "rs" => return "Rust".to_owned(),
                "toml" => return "TOML".to_owned(),
                "ts" | "tsx" => return "TypeScript".to_owned(),
                "js" | "jsx" | "mjs" | "cjs" => return "JavaScript".to_owned(),
                "py" => return "Python".to_owned(),
                "md" | "markdown" => return "Markdown".to_owned(),
                "json" => return "JSON".to_owned(),
                "yaml" | "yml" => return "YAML".to_owned(),
                "go" => return "Go".to_owned(),
                "c" | "h" => return "C".to_owned(),
                "cpp" | "cc" | "hpp" => return "C++".to_owned(),
                "sh" | "bash" | "zsh" => return "Shell".to_owned(),
                "html" | "htm" => return "HTML".to_owned(),
                "css" | "scss" => return "CSS".to_owned(),
                "txt" => return "Plain Text".to_owned(),
                _ => {}
            }
        }
        self.resolve_syntax(filename).name.clone()
    }

    fn theme_for_mode(&self, mode: ThemeMode) -> &Theme {
        let preferred = if mode.is_dark() {
            "base16-eighties.dark"
        } else {
            "InspiredGitHub"
        };
        self.theme_set
            .themes
            .get(preferred)
            .or_else(|| self.theme_set.themes.values().next())
            .expect("syntect default ThemeSet always contains themes")
    }

    /// Build or fetch a cached `LayoutJob` for a file editor.
    #[allow(clippy::too_many_arguments)]
    pub fn highlight_job(
        &mut self,
        node_id: NodeId,
        filename: &str,
        text: &str,
        revision: u64,
        mode: ThemeMode,
        syntax_enabled: bool,
        font_size: f32,
        find_query: &str,
        default_text_color: Color32,
    ) -> LayoutJob {
        let key = CacheKey {
            node_id,
            revision,
            is_dark: mode.is_dark(),
            syntax_enabled,
            font_size_tenths: (font_size * 10.0).round().clamp(40.0, 600.0) as u16,
            find_query: find_query.to_ascii_lowercase(),
            filename: filename.to_owned(),
        };

        if let Some(cached) = self.cache.get(&key)
            && cached.text == text
        {
            return cached.clone();
        }

        if self.cache.len() > 160 {
            self.cache.clear();
        }

        let job = self.build_layout_job(
            filename,
            text,
            mode,
            syntax_enabled,
            font_size,
            &key.find_query,
            default_text_color,
        );
        self.cache.insert(key, job.clone());
        job
    }

    #[allow(clippy::too_many_arguments)]
    fn build_layout_job(
        &self,
        filename: &str,
        text: &str,
        mode: ThemeMode,
        syntax_enabled: bool,
        font_size: f32,
        find_query_lower: &str,
        default_text_color: Color32,
    ) -> LayoutJob {
        let mut job = LayoutJob::default();
        // Keep horizontal scrolling instead of soft-wrapping so line numbers stay 1:1 aligned.
        job.wrap.max_width = f32::INFINITY;

        let font_id = FontId::monospace(font_size);
        let match_bg = if mode.is_dark() {
            Color32::from_rgba_unmultiplied(245, 190, 58, 108)
        } else {
            Color32::from_rgba_unmultiplied(255, 212, 72, 148)
        };

        if text.is_empty() {
            return job;
        }

        if !syntax_enabled {
            let base_fmt = TextFormat {
                font_id,
                color: default_text_color,
                ..Default::default()
            };
            append_with_find_highlight(&mut job, text, &base_fmt, find_query_lower, match_bg);
            return job;
        }

        let syntax = self.resolve_syntax(filename);
        let theme = self.theme_for_mode(mode);
        let mut highlighter = HighlightLines::new(syntax, theme);

        for line in LinesWithEndings::from(text) {
            match highlighter.highlight_line(line, &self.syntax_set) {
                Ok(ranges) => {
                    for (style, slice) in ranges {
                        let fmt = syntect_style_to_format(style, font_id.clone(), mode);
                        append_with_find_highlight(
                            &mut job,
                            slice,
                            &fmt,
                            find_query_lower,
                            match_bg,
                        );
                    }
                }
                Err(_) => {
                    let fmt = TextFormat {
                        font_id: font_id.clone(),
                        color: default_text_color,
                        ..Default::default()
                    };
                    append_with_find_highlight(&mut job, line, &fmt, find_query_lower, match_bg);
                }
            }
        }

        job
    }
}

fn syntect_style_to_format(style: Style, font_id: FontId, mode: ThemeMode) -> TextFormat {
    let fg = style.foreground;
    let color = Color32::from_rgba_unmultiplied(fg.r, fg.g, fg.b, fg.a);
    let mut fmt = TextFormat {
        font_id,
        color,
        ..Default::default()
    };
    if style.font_style.contains(FontStyle::ITALIC) {
        fmt.italics = true;
    }
    if style.font_style.contains(FontStyle::UNDERLINE) {
        fmt.underline = egui::Stroke::new(1.0, color);
    }
    // Keep foreground contrast crisp against our custom dark editor surface
    if mode.is_dark() && fg.r < 72 && fg.g < 72 && fg.b < 72 {
        fmt.color = Color32::from_rgb(122, 130, 146);
    }
    fmt
}

fn append_with_find_highlight(
    job: &mut LayoutJob,
    slice: &str,
    base_fmt: &TextFormat,
    query_lower: &str,
    match_bg: Color32,
) {
    if query_lower.is_empty() || slice.is_empty() {
        job.append(slice, 0.0, base_fmt.clone());
        return;
    }

    // Safe UTF-8 case-insensitive substring highlighting via ASCII lowercase when lengths match,
    // otherwise simple fallback to direct append without risking invalid char boundaries.
    let lower = slice.to_ascii_lowercase();
    if lower.len() != slice.len() {
        job.append(slice, 0.0, base_fmt.clone());
        return;
    }

    let mut pos = 0usize;
    while let Some(rel_idx) = lower[pos..].find(query_lower) {
        let start = pos + rel_idx;
        let end = start + query_lower.len();
        if !slice.is_char_boundary(start) || !slice.is_char_boundary(end) {
            break;
        }
        if start > pos {
            job.append(&slice[pos..start], 0.0, base_fmt.clone());
        }
        let mut hit_fmt = base_fmt.clone();
        hit_fmt.background = match_bg;
        job.append(&slice[start..end], 0.0, hit_fmt);
        pos = end;
    }
    if pos < slice.len() {
        job.append(&slice[pos..], 0.0, base_fmt.clone());
    }
}

/// Count case-insensitive matches of `query` in `text`.
pub fn count_matches(text: &str, query: &str) -> usize {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return 0;
    }
    text.to_ascii_lowercase().matches(&q).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlighted_layout_job_preserves_exact_text() {
        let mut hl = SyntaxHighlighter::new();
        let src = "fn main() {\n    let x = 42;\n    println!(\"{x}\");\n}";
        let job = hl.highlight_job(
            0,
            "Sim.rs",
            src,
            1,
            ThemeMode::Dark,
            true,
            13.0,
            "let",
            Color32::WHITE,
        );
        assert_eq!(job.text, src);
        assert!(job.sections.len() > 3);
    }

    #[test]
    fn count_matches_case_insensitive() {
        assert_eq!(count_matches("Hello hello HELLO", "hello"), 3);
        assert_eq!(count_matches("abc", ""), 0);
    }
}
