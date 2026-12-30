use std::path::{Component, Path};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

const DEBOUNCE_WINDOW: Duration = Duration::from_millis(260);

const IGNORED_WATCH_DIRS: &[&str] = &[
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

/// Live recursive filesystem watcher with debouncing and self-save suppression.
pub struct WorkspaceWatcher {
    _watcher: RecommendedWatcher,
    last_event: Arc<Mutex<Option<Instant>>>,
    suppress_until: Arc<Mutex<Instant>>,
    show_hidden: Arc<AtomicBool>,
}

impl WorkspaceWatcher {
    pub fn start(root: &Path, show_hidden: bool, ctx: egui::Context) -> Result<Self, String> {
        let last_event: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
        let suppress_until = Arc::new(Mutex::new(Instant::now()));
        let hidden_flag = Arc::new(AtomicBool::new(show_hidden));
        let root_owned = root.to_path_buf();

        let last_event_cb = Arc::clone(&last_event);
        let suppress_cb = Arc::clone(&suppress_until);
        let hidden_cb = Arc::clone(&hidden_flag);

        let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            let Ok(event) = res else {
                return;
            };
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            if let Ok(until) = suppress_cb.lock()
                && Instant::now() < *until
            {
                return;
            }

            let show_hid = hidden_cb.load(Ordering::Relaxed);
            let relevant = event.paths.is_empty()
                || event
                    .paths
                    .iter()
                    .any(|p| is_relevant_path(&root_owned, p, show_hid));
            if !relevant {
                return;
            }

            if let Ok(mut guard) = last_event_cb.lock() {
                *guard = Some(Instant::now());
            }
            ctx.request_repaint_after(DEBOUNCE_WINDOW + Duration::from_millis(30));
        })
        .map_err(|e| format!("Could not start filesystem watcher: {e}"))?;

        watcher
            .watch(root, RecursiveMode::Recursive)
            .map_err(|e| format!("Could not watch {}: {e}", root.display()))?;

        Ok(Self {
            _watcher: watcher,
            last_event,
            suppress_until,
            show_hidden: hidden_flag,
        })
    }

    pub fn set_show_hidden(&self, show_hidden: bool) {
        self.show_hidden.store(show_hidden, Ordering::Relaxed);
    }

    /// Briefly suppress watcher notifications triggered by SwiftView's own writes/renames/moves.
    pub fn suppress_briefly(&self) {
        if let Ok(mut guard) = self.suppress_until.lock() {
            *guard = Instant::now() + Duration::from_millis(450);
        }
        if let Ok(mut ev) = self.last_event.lock() {
            *ev = None;
        }
    }

    /// Returns `true` once a debounced external change burst is ready to refresh.
    pub fn poll_ready(&self) -> bool {
        let Ok(mut guard) = self.last_event.lock() else {
            return false;
        };
        if let Some(ts) = *guard
            && ts.elapsed() >= DEBOUNCE_WINDOW
        {
            *guard = None;
            return true;
        }
        false
    }
}

fn is_relevant_path(root: &Path, path: &Path, show_hidden: bool) -> bool {
    if show_hidden {
        return true;
    }
    let rel = path.strip_prefix(root).unwrap_or(path);
    for comp in rel.components() {
        if let Component::Normal(os_str) = comp {
            let name = os_str.to_string_lossy();
            if name.starts_with('.') || IGNORED_WATCH_DIRS.contains(&name.as_ref()) {
                return false;
            }
        }
    }
    true
}
