#![cfg(target_os = "macos")]

use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAboutPanelOptionApplicationIcon, NSAboutPanelOptionApplicationName,
    NSAboutPanelOptionApplicationVersion, NSAboutPanelOptionCredits, NSAboutPanelOptionKey,
    NSAboutPanelOptionVersion, NSApplication, NSEventModifierFlags, NSImage, NSMenu, NSMenuItem,
};
use objc2_foundation::{NSAttributedString, NSData, NSDictionary, NSInteger, NSString};

use crate::canvas::CanvasTool;
use crate::layout::LayoutMode;
use crate::toolbar::ToolbarAction;

/// High-res 1024x1024 PNG app icon embedded for macOS Dock & About panel.
const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

/// Commands dispatched from the native macOS top menu bar into `SwiftViewApp`.
#[derive(Debug, Clone)]
pub enum MacMenuCommand {
    Toolbar(ToolbarAction),
    SaveFocusedFile,
    FocusSearch,
    UndoFocusedEditor,
    RedoFocusedEditor,
}

static PENDING_COMMANDS: OnceLock<Mutex<Vec<MacMenuCommand>>> = OnceLock::new();
static EGUI_CTX: OnceLock<Mutex<Option<egui::Context>>> = OnceLock::new();
static HANDLER_KEEPALIVE: OnceLock<usize> = OnceLock::new();

fn queue() -> &'static Mutex<Vec<MacMenuCommand>> {
    PENDING_COMMANDS.get_or_init(|| Mutex::new(Vec::new()))
}

fn push_command(cmd: MacMenuCommand) {
    if let Ok(mut q) = queue().lock() {
        q.push(cmd);
    }
    if let Some(lock) = EGUI_CTX.get()
        && let Ok(guard) = lock.lock()
        && let Some(ctx) = guard.as_ref()
    {
        ctx.request_repaint();
    }
}

/// Drain all queued menu commands triggered since the previous frame.
pub fn drain_commands() -> Vec<MacMenuCommand> {
    if let Ok(mut q) = queue().lock() {
        std::mem::take(&mut *q)
    } else {
        Vec::new()
    }
}

// Numeric NSMenuItem tags mapped to SwiftView actions
const TAG_ABOUT: isize = 1;
const TAG_OPEN_FOLDER: isize = 10;
const TAG_NEW_FILE: isize = 11;
const TAG_NEW_FOLDER: isize = 12;
const TAG_SAVE_FILE: isize = 13;
const TAG_SAVE_ALL: isize = 14;
const TAG_REFRESH: isize = 15;
const TAG_FIND: isize = 20;
const TAG_QUICK_JUMP: isize = 21;
const TAG_UNDO: isize = 22;
const TAG_REDO: isize = 23;
const TAG_LAYOUT_RADIAL: isize = 30;
const TAG_LAYOUT_TREE: isize = 31;
const TAG_PACK_LAYOUT: isize = 32;
const TAG_FIT_VIEW: isize = 33;
const TAG_ZOOM_IN: isize = 34;
const TAG_ZOOM_OUT: isize = 35;
const TAG_ZOOM_RESET: isize = 36;
const TAG_TOOL_SELECT: isize = 37;
const TAG_TOOL_PAN: isize = 38;
const TAG_TOGGLE_GRID: isize = 39;
const TAG_TOGGLE_MINIMAP: isize = 40;
const TAG_TOGGLE_SYNTAX: isize = 41;
const TAG_TOGGLE_LINES: isize = 42;
const TAG_FONT_INC: isize = 43;
const TAG_FONT_DEC: isize = 44;
const TAG_TOGGLE_HIDDEN: isize = 45;
const TAG_TOGGLE_THEME: isize = 46;
const TAG_EXPAND_ALL_FOLDERS: isize = 50;
const TAG_COLLAPSE_ALL_FOLDERS: isize = 51;
const TAG_EXPAND_ALL_EDITORS: isize = 52;
const TAG_COLLAPSE_ALL_EDITORS: isize = 53;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SwiftViewMenuHandler"]
    struct MenuHandler;

    impl MenuHandler {
        #[unsafe(method(handleMenuAction:))]
        fn handle_menu_action(&self, sender: &NSMenuItem) {
            let tag = sender.tag();
            match tag {
                TAG_ABOUT => {
                    if let Some(mtm) = MainThreadMarker::new() {
                        show_about_panel(mtm);
                    }
                }
                TAG_OPEN_FOLDER => push_command(MacMenuCommand::Toolbar(ToolbarAction::OpenFolder)),
                TAG_NEW_FILE => push_command(MacMenuCommand::Toolbar(ToolbarAction::RequestNewFile)),
                TAG_NEW_FOLDER => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::RequestNewFolder))
                }
                TAG_SAVE_FILE => push_command(MacMenuCommand::SaveFocusedFile),
                TAG_SAVE_ALL => push_command(MacMenuCommand::Toolbar(ToolbarAction::SaveAll)),
                TAG_REFRESH => push_command(MacMenuCommand::Toolbar(ToolbarAction::Refresh)),
                TAG_FIND => push_command(MacMenuCommand::FocusSearch),
                TAG_QUICK_JUMP => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::OpenQuickJump))
                }
                TAG_UNDO => push_command(MacMenuCommand::UndoFocusedEditor),
                TAG_REDO => push_command(MacMenuCommand::RedoFocusedEditor),
                TAG_LAYOUT_RADIAL => push_command(MacMenuCommand::Toolbar(
                    ToolbarAction::SetLayout(LayoutMode::Radial),
                )),
                TAG_LAYOUT_TREE => push_command(MacMenuCommand::Toolbar(
                    ToolbarAction::SetLayout(LayoutMode::LeftToRight),
                )),
                TAG_PACK_LAYOUT => push_command(MacMenuCommand::Toolbar(ToolbarAction::AutoLayout)),
                TAG_FIT_VIEW => push_command(MacMenuCommand::Toolbar(ToolbarAction::FitView)),
                TAG_ZOOM_IN => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::ZoomStep(1.18)))
                }
                TAG_ZOOM_OUT => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::ZoomStep(1.0 / 1.18)))
                }
                TAG_ZOOM_RESET => push_command(MacMenuCommand::Toolbar(ToolbarAction::ResetZoom)),
                TAG_TOOL_SELECT => push_command(MacMenuCommand::Toolbar(ToolbarAction::SetTool(
                    CanvasTool::Select,
                ))),
                TAG_TOOL_PAN => push_command(MacMenuCommand::Toolbar(ToolbarAction::SetTool(
                    CanvasTool::Pan,
                ))),
                TAG_TOGGLE_GRID => push_command(MacMenuCommand::Toolbar(ToolbarAction::ToggleGrid)),
                TAG_TOGGLE_MINIMAP => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::ToggleMinimap))
                }
                TAG_TOGGLE_SYNTAX => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::ToggleSyntax))
                }
                TAG_TOGGLE_LINES => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::ToggleLineNumbers))
                }
                TAG_FONT_INC => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::AdjustFontSize(1.0)))
                }
                TAG_FONT_DEC => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::AdjustFontSize(-1.0)))
                }
                TAG_TOGGLE_HIDDEN => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::ToggleShowHidden))
                }
                TAG_TOGGLE_THEME => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::ToggleTheme))
                }
                TAG_EXPAND_ALL_FOLDERS => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::ExpandAllFolders))
                }
                TAG_COLLAPSE_ALL_FOLDERS => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::CollapseAllFolders))
                }
                TAG_EXPAND_ALL_EDITORS => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::ExpandAllEditors))
                }
                TAG_COLLAPSE_ALL_EDITORS => {
                    push_command(MacMenuCommand::Toolbar(ToolbarAction::CollapseAllEditors))
                }
                _ => {}
            }
        }
    }
);

impl MenuHandler {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn load_app_ns_image() -> Option<Retained<NSImage>> {
    let data = NSData::with_bytes(APP_ICON_PNG);
    NSImage::initWithData(NSImage::alloc(), &data)
}

fn show_about_panel(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    let credits_str = NSString::from_str(
        "Spatial tree notepad and code editor built in pure Rust.\n\n\
         Explore folders as color-coded nested bubbles on an infinite dotted canvas, \
         and edit any file individually in scrollable syntax-highlighted editors.\n\n\
         Multiplatform Universal: macOS, Windows, and Linux (ARM & x86).",
    );
    let credits = NSAttributedString::initWithString(NSAttributedString::alloc(), &credits_str);
    let app_name = NSString::from_str("SwiftView");
    let short_ver = NSString::from_str(env!("CARGO_PKG_VERSION"));
    let build_ver = NSString::from_str("Universal Rust Native");
    let copyright_key = NSString::from_str("Copyright");
    let copyright_val = NSString::from_str("© 2026 SwiftView");

    let mut keys: Vec<&NSAboutPanelOptionKey> = Vec::new();
    let mut vals: Vec<&AnyObject> = Vec::new();

    unsafe {
        keys.push(NSAboutPanelOptionApplicationName);
        vals.push(&*app_name);
        keys.push(NSAboutPanelOptionApplicationVersion);
        vals.push(&*short_ver);
        keys.push(NSAboutPanelOptionVersion);
        vals.push(&*build_ver);
        keys.push(NSAboutPanelOptionCredits);
        vals.push(&*credits);
        keys.push(&*copyright_key);
        vals.push(&*copyright_val);

        let icon = load_app_ns_image();
        if let Some(img) = icon.as_deref() {
            keys.push(NSAboutPanelOptionApplicationIcon);
            vals.push(img);
        }

        let dict = NSDictionary::<NSAboutPanelOptionKey, AnyObject>::from_slices(&keys, &vals);
        app.orderFrontStandardAboutPanelWithOptions(&dict);
    }
}

/// Install SwiftView's high-res macOS Dock icon and complete native macOS Menu Bar.
/// Must be called on the main thread after `winit` creates the app window.
pub fn install(ctx: &egui::Context) {
    let lock = EGUI_CTX.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(ctx.clone());
    }

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };

    let app = NSApplication::sharedApplication(mtm);

    // Ensure crisp 1024x1024 Dock & switcher icon even when running unbundled
    if let Some(img) = load_app_ns_image() {
        unsafe {
            app.setApplicationIconImage(Some(&img));
        }
    }

    // Keep the menu target alive for the duration of the application
    let handler = MenuHandler::new(mtm);
    let raw_ptr = Retained::into_raw(handler);
    let _ = HANDLER_KEEPALIVE.set(raw_ptr as usize);
    let handler_ref: &AnyObject = unsafe { &*(raw_ptr as *const AnyObject) };

    let main_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("MainMenu"));

    let add_action = |menu: &NSMenu,
                      title: &str,
                      key: &str,
                      mods: Option<NSEventModifierFlags>,
                      tag: NSInteger| {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(sel!(handleMenuAction:)),
                &NSString::from_str(key),
            )
        };
        item.setTag(tag);
        if let Some(m) = mods {
            item.setKeyEquivalentModifierMask(m);
        }
        unsafe {
            item.setTarget(Some(handler_ref));
        }
        menu.addItem(&item);
    };

    let add_responder = |menu: &NSMenu,
                         title: &str,
                         action: objc2::runtime::Sel,
                         key: &str,
                         mods: Option<NSEventModifierFlags>| {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        };
        if let Some(m) = mods {
            item.setKeyEquivalentModifierMask(m);
        }
        menu.addItem(&item);
    };

    let add_submenu = |root: &NSMenu, title: &str, submenu: &NSMenu| {
        let container = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                None,
                &NSString::from_str(""),
            )
        };
        container.setSubmenu(Some(submenu));
        root.addItem(&container);
    };

    let cmd = NSEventModifierFlags::Command;
    let cmd_shift = NSEventModifierFlags::Command | NSEventModifierFlags::Shift;
    let cmd_opt = NSEventModifierFlags::Command | NSEventModifierFlags::Option;

    // 1. SwiftView Application Menu
    let app_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("SwiftView"));
    add_action(&app_menu, "About SwiftView", "", None, TAG_ABOUT);
    app_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_responder(&app_menu, "Hide SwiftView", sel!(hide:), "h", Some(cmd));
    add_responder(
        &app_menu,
        "Hide Others",
        sel!(hideOtherApplications:),
        "h",
        Some(cmd_opt),
    );
    add_responder(
        &app_menu,
        "Show All",
        sel!(unhideAllApplications:),
        "",
        None,
    );
    app_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_responder(
        &app_menu,
        "Quit SwiftView",
        sel!(terminate:),
        "q",
        Some(cmd),
    );
    add_submenu(&main_menu, "SwiftView", &app_menu);

    // 2. File Menu
    let file_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("File"));
    add_action(
        &file_menu,
        "Open Folder...",
        "o",
        Some(cmd),
        TAG_OPEN_FOLDER,
    );
    file_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_action(&file_menu, "New File...", "n", Some(cmd), TAG_NEW_FILE);
    add_action(
        &file_menu,
        "New Folder...",
        "n",
        Some(cmd_shift),
        TAG_NEW_FOLDER,
    );
    file_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_action(
        &file_menu,
        "Save Focused File",
        "s",
        Some(cmd),
        TAG_SAVE_FILE,
    );
    add_action(
        &file_menu,
        "Save All Modified Files",
        "s",
        Some(cmd_shift),
        TAG_SAVE_ALL,
    );
    file_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_action(&file_menu, "Refresh Workspace", "r", Some(cmd), TAG_REFRESH);
    add_submenu(&main_menu, "File", &file_menu);

    // 3. Edit Menu
    let edit_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Edit"));
    add_action(&edit_menu, "Undo", "z", Some(cmd), TAG_UNDO);
    add_action(&edit_menu, "Redo", "z", Some(cmd_shift), TAG_REDO);
    edit_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_responder(&edit_menu, "Cut", sel!(cut:), "x", Some(cmd));
    add_responder(&edit_menu, "Copy", sel!(copy:), "c", Some(cmd));
    add_responder(&edit_menu, "Paste", sel!(paste:), "v", Some(cmd));
    add_responder(&edit_menu, "Select All", sel!(selectAll:), "a", Some(cmd));
    edit_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_action(
        &edit_menu,
        "Quick Jump to File...",
        "k",
        Some(cmd),
        TAG_QUICK_JUMP,
    );
    add_action(
        &edit_menu,
        "Search Nodes & Files...",
        "f",
        Some(cmd),
        TAG_FIND,
    );
    add_submenu(&main_menu, "Edit", &edit_menu);

    // 4. View Menu (all canvas, layout, zoom, editor, and theme controls)
    let view_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("View"));
    add_action(
        &view_menu,
        "Radial Layout",
        "1",
        Some(cmd),
        TAG_LAYOUT_RADIAL,
    );
    add_action(&view_menu, "Tree Layout", "2", Some(cmd), TAG_LAYOUT_TREE);
    add_action(
        &view_menu,
        "Pack / Re-Layout",
        "l",
        Some(cmd),
        TAG_PACK_LAYOUT,
    );
    add_action(&view_menu, "Fit View", "0", Some(cmd), TAG_FIT_VIEW);
    view_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_action(&view_menu, "Zoom In", "=", Some(cmd), TAG_ZOOM_IN);
    add_action(&view_menu, "Zoom Out", "-", Some(cmd), TAG_ZOOM_OUT);
    add_action(
        &view_menu,
        "Actual Size (100%)",
        "0",
        Some(cmd_opt),
        TAG_ZOOM_RESET,
    );
    view_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_action(&view_menu, "Select Tool", "", None, TAG_TOOL_SELECT);
    add_action(&view_menu, "Pan Tool", "", None, TAG_TOOL_PAN);
    view_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_action(&view_menu, "Toggle Dotted Grid", "", None, TAG_TOGGLE_GRID);
    add_action(&view_menu, "Toggle Minimap", "", None, TAG_TOGGLE_MINIMAP);
    add_action(
        &view_menu,
        "Toggle Syntax Highlighting",
        "",
        None,
        TAG_TOGGLE_SYNTAX,
    );
    add_action(
        &view_menu,
        "Toggle Line Numbers",
        "",
        None,
        TAG_TOGGLE_LINES,
    );
    add_action(
        &view_menu,
        "Increase Editor Font Size",
        "",
        None,
        TAG_FONT_INC,
    );
    add_action(
        &view_menu,
        "Decrease Editor Font Size",
        "",
        None,
        TAG_FONT_DEC,
    );
    view_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_action(
        &view_menu,
        "Toggle Hidden Files",
        ".",
        Some(cmd_shift),
        TAG_TOGGLE_HIDDEN,
    );
    add_action(
        &view_menu,
        "Toggle Dark / Light Theme",
        "",
        None,
        TAG_TOGGLE_THEME,
    );
    add_submenu(&main_menu, "View", &view_menu);

    // 5. Nodes Menu
    let nodes_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Nodes"));
    add_action(
        &nodes_menu,
        "Expand All Folders",
        "",
        None,
        TAG_EXPAND_ALL_FOLDERS,
    );
    add_action(
        &nodes_menu,
        "Collapse All Folders",
        "",
        None,
        TAG_COLLAPSE_ALL_FOLDERS,
    );
    nodes_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_action(
        &nodes_menu,
        "Expand All Visible Editors",
        "",
        None,
        TAG_EXPAND_ALL_EDITORS,
    );
    add_action(
        &nodes_menu,
        "Collapse All Editors",
        "",
        None,
        TAG_COLLAPSE_ALL_EDITORS,
    );
    add_submenu(&main_menu, "Nodes", &nodes_menu);

    // 6. Window Menu
    let window_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Window"));
    add_responder(
        &window_menu,
        "Minimize",
        sel!(performMiniaturize:),
        "m",
        Some(cmd),
    );
    add_responder(&window_menu, "Zoom", sel!(performZoom:), "", None);
    window_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_responder(
        &window_menu,
        "Bring All to Front",
        sel!(arrangeInFront:),
        "",
        None,
    );
    add_submenu(&main_menu, "Window", &window_menu);

    app.setMainMenu(Some(&main_menu));
}
