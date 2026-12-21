//! Main-thread AppKit application menus. The menu outlives windows, just like
//! the link and tray; reopening replaces only its repaint callback. The
//! traffic lights are placed by WindowChrome. The Messages theme's
//! translucent sidebar is AppKit's own sidebar material, behind the window.

pub mod call_controls;
pub mod chat_list;
pub mod chat_search;
pub mod chrome;
pub mod composer;
pub mod emoji_panel;
pub mod header;
pub mod history;
pub mod history_rows;
pub mod info_column;
pub mod label_manager;
pub mod labels;
pub(crate) mod markup;
mod movie;
pub mod new_chat;
pub mod photo_viewer;
pub mod rail;
pub mod settings;
pub mod sheet;
pub(crate) mod sparkle;
pub mod split;

/// Present a single local file. AppKit owns the URL after this call.
pub(crate) fn preview(path: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn fs_whats_preview(path: *const std::ffi::c_char) -> bool;
    }
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: The NUL-terminated path lives through the synchronous URL copy.
    unsafe { fs_whats_preview(path.as_ptr()) }
}

pub(crate) fn preview_active(dismiss: bool) -> bool {
    unsafe extern "C" {
        fn fs_preview_active(dismiss: bool) -> bool;
    }
    // SAFETY: AppKit checks the main thread and owns the weak sheet reference.
    unsafe { fs_preview_active(dismiss) }
}

use std::cell::RefCell;
use std::sync::{Arc, LazyLock, Mutex};

use objc2_app_kit::{NSApplication, NSText};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem as Native, Submenu};

use crate::model::{Action, Dialog, Page};

/// An AppKit view borrowed from the window for this update. A headless
/// frame or a call off the main thread has no view. NonNull also keeps
/// the host on the thread where it was obtained.
#[derive(Clone, Copy)]
pub struct WindowHost<'a> {
    view: Option<std::ptr::NonNull<std::ffi::c_void>>,
    _borrow: std::marker::PhantomData<&'a objc2_app_kit::NSView>,
}

impl<'a> WindowHost<'a> {
    pub fn new(frame: &'a impl raw_window_handle::HasWindowHandle) -> Self {
        let view = objc2::MainThreadMarker::new().and_then(|_| {
            match frame.window_handle().ok()?.as_raw() {
                raw_window_handle::RawWindowHandle::AppKit(handle) => Some(handle.ns_view),
                _ => None,
            }
        });
        Self {
            view,
            _borrow: std::marker::PhantomData,
        }
    }

    pub(crate) fn view(self) -> Option<*mut std::ffi::c_void> {
        self.view.map(std::ptr::NonNull::as_ptr)
    }

    /// # Safety
    /// The caller must keep the supplied NSView attached to this window
    /// and alive for the entire borrow of the parent host.
    pub(crate) unsafe fn child(self, view: *mut std::ffi::c_void) -> Self {
        Self {
            view: self.view.and(std::ptr::NonNull::new(view)),
            ..self
        }
    }
}

thread_local! {
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
}
static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static EDIT_EVENTS: LazyLock<Arc<Mutex<Vec<egui::Event>>>> =
    LazyLock::new(|| Arc::new(Mutex::new(Vec::new())));
static REPAINT: Mutex<Option<egui::Context>> = Mutex::new(None);

// A single source for the process, without a polling timer or a strong
// reference to the previous window's renderer.
static PRESSURE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn take_memory_warning() -> bool {
    PRESSURE.swap(false, std::sync::atomic::Ordering::AcqRel)
}

extern "C" fn memory_warning(_: *mut std::ffi::c_void) {
    PRESSURE.store(true, std::sync::atomic::Ordering::Release);
    let ctx = REPAINT.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some(ctx) = ctx {
        ctx.request_repaint();
    }
}

fn monitor_memory() -> dispatch2::DispatchRetained<dispatch2::DispatchSource> {
    use dispatch2::{
        DispatchObject, DispatchSource, dispatch_source_memorypressure_flags_t as Flags,
    };
    let mask = Flags::DISPATCH_MEMORYPRESSURE_WARN.0 | Flags::DISPATCH_MEMORYPRESSURE_CRITICAL.0;
    // SAFETY: a libdispatch memory pressure source requires a zero handle
    // and a mask of pressure events. The callback ignores the context.
    let source = unsafe {
        DispatchSource::new(
            (&raw const dispatch2::_dispatch_source_type_memorypressure).cast_mut(),
            0,
            mask as usize,
            None,
        )
    };
    source.set_event_handler_f(memory_warning);
    source.activate();
    source
}

pub(crate) fn detach() {
    REPAINT.lock().unwrap_or_else(|p| p.into_inner()).take();
}

/// Menu edits must reach the input before egui processes focus and selection.
struct MenuInput(Arc<Mutex<Vec<egui::Event>>>);

impl egui::plugin::Plugin for MenuInput {
    fn debug_name(&self) -> &'static str {
        "fs-whats-macos-menu"
    }

    fn input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        input
            .events
            .extend(self.0.lock().unwrap_or_else(|p| p.into_inner()).drain(..));
    }
}

fn item(id: &str, text: &str, shortcut: Option<&str>) -> MenuItem {
    MenuItem::with_id(
        id,
        text,
        true,
        shortcut.map(|key| key.parse().expect("menu shortcut")),
    )
}

/// Makes the menu in the interface's language. It is made once, at start,
/// and outlives the window, so a language chosen later reaches it at the
/// next start. AppKit's own items, which it localizes itself, stay as they are.
fn build_menu(locale: crate::i18n::Locale) -> tray_icon::menu::Result<Menu> {
    use crate::i18n::{gettext, pgettext};
    let menu = Menu::new();
    let app = Submenu::new("FS Whats", true);
    app.append(&item(
        "about",
        gettext(locale, "About FS Whats").as_ref(),
        None,
    ))?;
    if sparkle::available() {
        let label = if matches!(locale, crate::i18n::Locale::Spanish) {
            "Buscar actualizaciones…"
        } else {
            "Check for Updates…"
        };
        app.append(&item("sparkle-check", label, None))?;
    }
    app.append_items(&[
        &Native::separator(),
        &item(
            "settings",
            gettext(locale, "Settings…").as_ref(),
            Some("Super+Comma"),
        ),
        &Native::separator(),
        &Native::services(None),
        &Native::separator(),
        &Native::hide(Some(gettext(locale, "Hide FS Whats").as_ref())),
        &Native::hide_others(None),
        &Native::show_all(None),
        &Native::separator(),
        &item(
            "quit",
            gettext(locale, "Quit FS Whats").as_ref(),
            Some("Super+KeyQ"),
        ),
    ])?;
    let file = Submenu::new(gettext(locale, "File").as_ref(), true);
    file.append_items(&[
        &item(
            "new",
            gettext(locale, "New Chat…").as_ref(),
            Some("Super+KeyN"),
        ),
        &Native::separator(),
        &item(
            "close",
            gettext(locale, "Close Window").as_ref(),
            Some("Super+KeyW"),
        ),
    ])?;
    // "Edit" names the menu here, while the message menu uses the word as
    // its action: each has a message of its own, as "About" does (#352).
    let edit = Submenu::new(pgettext(locale, "application menu", "Edit").as_ref(), true);
    // Winit's view is not an NSTextView: AppKit's copy:/undo: selectors
    // cannot edit egui text. Send the same events as its keyboard shortcuts.
    edit.append_items(&[
        &item("undo", gettext(locale, "Undo").as_ref(), Some("Super+KeyZ")),
        &item(
            "redo",
            gettext(locale, "Redo").as_ref(),
            Some("Super+Shift+KeyZ"),
        ),
        &Native::separator(),
        &item("cut", gettext(locale, "Cut").as_ref(), Some("Super+KeyX")),
        &item("copy", gettext(locale, "Copy").as_ref(), Some("Super+KeyC")),
        &item(
            "paste",
            gettext(locale, "Paste").as_ref(),
            Some("Super+KeyV"),
        ),
        &item(
            "select-all",
            gettext(locale, "Select All").as_ref(),
            Some("Super+KeyA"),
        ),
        &Native::separator(),
        &item(
            "search",
            gettext(locale, "Find…").as_ref(),
            Some("Super+KeyF"),
        ),
        &item(
            "search-chats",
            gettext(locale, "Search chats").as_ref(),
            Some("Super+Shift+KeyF"),
        ),
    ])?;
    let view = Submenu::new(gettext(locale, "View").as_ref(), true);
    view.append_items(&[
        &item(
            "zoom-in",
            gettext(locale, "Zoom In").as_ref(),
            Some("Super+Equal"),
        ),
        &item(
            "zoom-out",
            gettext(locale, "Zoom Out").as_ref(),
            Some("Super+Minus"),
        ),
        &item(
            "zoom-reset",
            gettext(locale, "Actual Size").as_ref(),
            Some("Super+Digit0"),
        ),
        &Native::separator(),
        &Native::fullscreen(None),
    ])?;
    let window = Submenu::new(gettext(locale, "Window").as_ref(), true);
    window.append_items(&[
        &Native::minimize(None),
        // The window's zoom, not the setting.
        &Native::maximize(Some(pgettext(locale, "application menu", "Zoom").as_ref())),
        &Native::separator(),
        &item(
            "show-window",
            gettext(locale, "Show FS Whats").as_ref(),
            None,
        ),
    ])?;
    let help = Submenu::new(gettext(locale, "Help").as_ref(), true);
    help.append_items(&[
        &item(
            "shortcuts",
            gettext(locale, "Keyboard Shortcuts").as_ref(),
            Some("Super+Slash"),
        ),
        &item("help", gettext(locale, "FS Whats Help").as_ref(), None),
    ])?;
    menu.append_items(&[&app, &file, &edit, &view, &window, &help])?;
    window.set_as_windows_menu_for_nsapp();
    help.set_as_help_menu_for_nsapp();
    Ok(menu)
}

pub fn attach(ctx: &egui::Context, locale: crate::i18n::Locale) {
    ctx.add_plugin(MenuInput(Arc::clone(&EDIT_EVENTS)));
    // Layout tests use headless contexts on test threads, without an NSApp.
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    thread_local! {
        static MONITOR: dispatch2::DispatchRetained<dispatch2::DispatchSource> = monitor_memory();
    }
    MONITOR.with(|_| {});
    *REPAINT.lock().unwrap_or_else(|p| p.into_inner()) = Some(ctx.clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        // The tray's menu shares muda's one handler; its ids are its own.
        if fastframe_tray::claim_menu_event(&event.id.0) {
            return;
        }
        if event.id.0 == "sparkle-check" {
            sparkle::check();
            return;
        }
        if native_edit(&event.id.0) {
            return;
        }
        if let Some(edit) = edit_event(&event.id.0) {
            EDIT_EVENTS
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(edit);
        } else {
            EVENTS
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(event.id.0);
        }
        if let Some(ctx) = &*REPAINT.lock().unwrap_or_else(|p| p.into_inner()) {
            ctx.request_repaint();
        }
    })));
    MENU.with_borrow_mut(|menu| {
        if menu.is_none() {
            match build_menu(locale) {
                Ok(created) => *menu = Some(created),
                Err(error) => log::warn!("could not create the application menu: {error}"),
            }
        }
        if let Some(menu) = menu {
            menu.init_for_nsapp();
        }
    });
    // Demo windows have no tray to activate the app. This also brings a newly
    // recreated window forward after a menu command while running headless.
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}

/// A native file dialog runs a modal loop, so its text fields must receive
/// editing commands immediately instead of leaving them queued for egui.
fn native_edit(id: &str) -> bool {
    use objc2::sel;
    let selector = match id {
        "copy" => sel!(copy:),
        "cut" => sel!(cut:),
        "paste" => sel!(paste:),
        "undo" => sel!(undo:),
        "redo" => sel!(redo:),
        "select-all" => sel!(selectAll:),
        _ => return false,
    };
    let Some(main) = objc2::MainThreadMarker::new() else {
        return false;
    };
    let app = NSApplication::sharedApplication(main);
    let Some(responder) = app.keyWindow().and_then(|window| window.firstResponder()) else {
        return false;
    };
    // Only native text editors (including a file dialog's field editor) can
    // handle these selectors. GL views and AccessKit's dynamically subclassed
    // WinitView must use egui, regardless of their Objective-C class name.
    if responder.downcast_ref::<NSText>().is_none() {
        return false;
    }
    // SAFETY: standard AppKit editing selectors; nil target walks the native
    // responder chain, and these actions accept a nil sender.
    unsafe { app.sendAction_to_from(selector, None, None) }
}

fn edit_event(id: &str) -> Option<egui::Event> {
    match id {
        "copy" => return Some(egui::Event::Copy),
        "cut" => return Some(egui::Event::Cut),
        "paste" => {
            return Some(egui::Event::Paste(
                arboard::Clipboard::new()
                    .ok()
                    .and_then(|mut clipboard| clipboard.get_text().ok())
                    .unwrap_or_default(),
            ));
        }
        _ => {}
    }
    let (key, shift) = match id {
        "undo" => (egui::Key::Z, false),
        "redo" => (egui::Key::Z, true),
        "select-all" => (egui::Key::A, false),
        // Let the same context-sensitive shortcut handler as physical keys
        // decide between the open conversation, Settings and the chat list.
        "search" => (egui::Key::F, false),
        "search-chats" => (egui::Key::F, true),
        _ => return None,
    };
    Some(egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            command: true,
            mac_cmd: true,
            shift,
            ..Default::default()
        },
    })
}

fn action(id: &str) -> Option<Action> {
    Some(match id {
        "about" => Action::ShowDialog(Dialog::About),
        "settings" => Action::Open(Page::Settings),
        "new" => Action::ShowDialog(Dialog::NewChat),
        "close" => Action::CloseWindow,
        "quit" => Action::Quit,
        "zoom-in" => Action::ZoomBy(0.1),
        "zoom-out" => Action::ZoomBy(-0.1),
        "zoom-reset" => Action::ResetZoom,
        "shortcuts" => Action::ShowDialog(Dialog::Shortcuts),
        "help" => Action::OpenUrl("https://github.com/gitlares/fs-whatsapp#readme".into()),
        "show-window" => Action::ShowWindow,
        _ => return None,
    })
}

pub fn drain(hidden: bool) -> Vec<Action> {
    if hidden {
        EDIT_EVENTS
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }
    let events = std::mem::take(&mut *EVENTS.lock().unwrap_or_else(|p| p.into_inner()));
    let mut actions = Vec::new();
    for id in events {
        if let Some(action) = action(&id) {
            if hidden
                && matches!(
                    action,
                    Action::ShowDialog(_) | Action::Open(_) | Action::FocusSearch
                )
            {
                actions.push(Action::ShowWindow);
            }
            actions.push(action);
        }
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_edits_reach_the_focused_text_field_before_the_pass() {
        let ctx = egui::Context::default();
        let events = Arc::new(Mutex::new(Vec::new()));
        ctx.add_plugin(MenuInput(Arc::clone(&events)));
        let id = egui::Id::unique("menu-edit-fixture");
        let mut text = String::from("draft");
        let mut frame = |event: Option<egui::Event>| {
            events.lock().unwrap().extend(event);
            ctx.memory_mut(|memory| memory.request_focus(id));
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.add(egui::TextEdit::singleline(&mut text).id(id));
            });
            output.textures_delta.clear();
            output
        };
        let _ = frame(None);
        let _ = frame(edit_event("select-all"));
        let output = frame(edit_event("cut"));
        assert!(output.platform_output.commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::CopyText(value) if value == "draft")
        }));
        let _ = frame(Some(egui::Event::Paste("replacement".into())));
        let _ = frame(edit_event("select-all"));
        let output = frame(edit_event("copy"));
        assert!(output.platform_output.commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::CopyText(value) if value == "replacement")
        }));
        assert_eq!(text, "replacement");
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn menu_uses_the_apps_close_quit_and_edit_paths() {
        assert!(matches!(action("close"), Some(Action::CloseWindow)));
        assert!(matches!(action("quit"), Some(Action::Quit)));
        assert!(matches!(action("show-window"), Some(Action::ShowWindow)));
        assert!(matches!(edit_event("copy"), Some(egui::Event::Copy)));
        assert!(
            matches!(edit_event("redo"), Some(egui::Event::Key { key: egui::Key::Z, modifiers, .. }) if modifiers.command && modifiers.shift)
        );
        for (id, shift) in [("search", false), ("search-chats", true)] {
            assert!(
                matches!(edit_event(id), Some(egui::Event::Key {key: egui::Key::F, modifiers, ..})
                if modifiers.command && modifiers.mac_cmd && modifiers.shift == shift)
            );
        }
        for shortcut in [
            "Super+Shift+KeyF",
            "Super+KeyN",
            "Super+Comma",
            "Super+Equal",
            "Super+Digit0",
            "Super+Shift+KeyZ",
        ] {
            shortcut
                .parse::<tray_icon::menu::accelerator::Accelerator>()
                .unwrap();
        }
    }
}

thread_local! {
    /// The vibrancy behind the current window, while the theme asks for it,
    /// and whether it is drawn dark.
    static VIBRANCY: RefCell<Option<(objc2::rc::Retained<objc2_app_kit::NSView>, bool)>> =
        const { RefCell::new(None) };
}

/// Puts AppKit's sidebar material behind the window's content while `on`,
/// light or dark as `palette` is, or takes it away. The window is
/// transparent; whatever egui leaves translucent, the sidebar in the
/// Messages theme, shows the blurred desktop as Messages does. Cheap to call
/// every frame: it changes the view only when the palette does or the
/// window was made anew.
pub fn vibrancy(host: WindowHost<'_>, palette: &crate::theme::Palette, on: bool) -> bool {
    use objc2_app_kit::{
        NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
        NSAutoresizingMaskOptions, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
        NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode, NSWindowStyleMask,
        NSWorkspace,
    };

    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return false;
    };
    let Some(view) = host.view() else {
        return false;
    };
    // SAFETY: the host borrows a live NSView on the main thread.
    let content = unsafe { &*view.cast::<NSView>() };
    // SAFETY: as above; the content view's parent is the window's frame view.
    let Some(frame_view) = (unsafe { content.superview() }) else {
        return false;
    };
    // The viewport flag can lag a native transition. Only tint the sidebar
    // over a live, windowed AppKit material, never over the black Space.
    let on = on
        && content
            .window()
            .is_some_and(|window| !window.styleMask().contains(NSWindowStyleMask::FullScreen))
        && !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency();
    VIBRANCY.with_borrow_mut(|slot| {
        // A closed window took its view with it.
        let current = slot.as_ref().is_some_and(|(view, _)| {
            // SAFETY: the view is ours and alive; read on the main thread.
            unsafe { view.superview() }.is_some_and(|parent| parent == frame_view)
        });
        if !current {
            *slot = None;
        }
        match (on, slot.is_some()) {
            (true, false) => {
                // Keep the material below winit so it never intercepts input.
                let view: objc2::rc::Retained<NSView> = if objc2::available!(macos = 26.0) {
                    let glass = objc2_app_kit::NSGlassEffectView::initWithFrame(
                        mtm.alloc(),
                        frame_view.bounds(),
                    );
                    glass.setCornerRadius(0.0);
                    glass.into_super()
                } else {
                    let blur = NSVisualEffectView::initWithFrame(mtm.alloc(), frame_view.bounds());
                    blur.setMaterial(NSVisualEffectMaterial::Sidebar);
                    blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
                    blur.setState(NSVisualEffectState::FollowsWindowActiveState);
                    blur.into_super()
                };
                view.setAutoresizingMask(
                    NSAutoresizingMaskOptions::ViewWidthSizable
                        | NSAutoresizingMaskOptions::ViewHeightSizable,
                );
                frame_view.addSubview_positioned_relativeTo(
                    &view,
                    NSWindowOrderingMode::Below,
                    Some(content),
                );
                // Flipped below to the palette's appearance.
                *slot = Some((view, !palette.dark));
            }
            (false, true) => {
                if let Some((view, _)) = slot.take() {
                    view.removeFromSuperview();
                }
            }
            _ => {}
        }
        // The material follows the palette rather than the system, which a
        // cached choice can lag behind for a frame.
        if let Some((view, dark)) = slot.as_mut()
            && *dark != palette.dark
        {
            // SAFETY: AppKit's constants, read on the main thread.
            let name = unsafe {
                if palette.dark {
                    NSAppearanceNameDarkAqua
                } else {
                    NSAppearanceNameAqua
                }
            };
            view.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
            *dark = palette.dark;
        }
        slot.is_some()
    })
}
