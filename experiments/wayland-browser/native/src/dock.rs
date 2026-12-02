//! AppKit workspace window switching.

mod apps;
mod panel;

use std::env;

pub(crate) use panel::{Dock, DockWindow};

use anyhow::{Context, Result, bail, ensure};
use objc2::{rc::Retained, sel};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags, NSMenu,
    NSMenuItem, NSTitlebarSeparatorStyle, NSView, NSWindow, NSWindowStyleMask,
    NSWindowTitleVisibility,
};
use objc2_foundation::{MainThreadMarker, ns_string};
use winit::{
    platform::macos::WindowAttributesExtMacOS,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowAttributes},
};

use crate::{
    clipboard::Clipboard,
    protocol::{LaunchableApp, Window as RemoteWindow},
};

fn install(target: &panel::DockTarget) -> Result<()> {
    let main = MainThreadMarker::new().context("install the Window menu on the AppKit thread")?;
    let application = NSApplication::sharedApplication(main);
    // SAFETY: We retain the installed menu on AppKit's main thread.
    let menu_bar = unsafe { application.mainMenu() }.context("find the application menu bar")?;
    configure_quit_items(&menu_bar, target, main)?;
    // SAFETY: This runs on AppKit's main thread after winit installs its main menu.
    // AppKit owns the menu hierarchy and dispatches these standard responder actions.
    unsafe {
        if application.windowsMenu().is_some() {
            return Ok(());
        }
        let title = ns_string!("Window");
        let windows = NSMenu::initWithTitle(main.alloc(), title);
        windows.addItemWithTitle_action_keyEquivalent(
            ns_string!("Minimize"),
            Some(sel!(performMiniaturize:)),
            ns_string!("m"),
        );
        windows.addItemWithTitle_action_keyEquivalent(
            ns_string!("Zoom"),
            Some(sel!(performZoom:)),
            ns_string!(""),
        );
        windows.addItem(&NSMenuItem::separatorItem(main));
        windows.addItemWithTitle_action_keyEquivalent(
            ns_string!("Bring All to Front"),
            Some(sel!(arrangeInFront:)),
            ns_string!(""),
        );
        let switcher = NSMenuItem::initWithTitle_action_keyEquivalent(
            main.alloc(),
            title,
            None,
            ns_string!(""),
        );
        switcher.setSubmenu(Some(&windows));
        menu_bar.addItem(&switcher);

        // Register before creating the workspace windows so AppKit handles item activation.
        application.setWindowsMenu(Some(&windows));
    }
    Ok(())
}

fn configure_quit_items(
    menu_bar: &NSMenu,
    target: &panel::DockTarget,
    main: MainThreadMarker,
) -> Result<()> {
    // SAFETY: Winit has installed the application as the first submenu on the AppKit thread.
    // The Dock retains the target, whose selector accepts an NSMenuItem.
    unsafe {
        let app_menu = menu_bar
            .itemAtIndex(0)
            .and_then(|item| item.submenu())
            .context("find the application menu")?;
        let terminate = app_menu.indexOfItemWithTarget_andAction(None, Some(sel!(terminate:)));
        ensure!(terminate >= 0, "find the workspace quit command");
        let quit_workspace = app_menu
            .itemAtIndex(terminate)
            .context("find the workspace quit command")?;
        let command = NSEventModifierFlags::NSEventModifierFlagCommand;
        let option = NSEventModifierFlags::NSEventModifierFlagOption;
        quit_workspace.setTitle(ns_string!("Quit Workspace"));
        quit_workspace.setKeyEquivalentModifierMask(command | option);

        let close_remote = NSMenuItem::initWithTitle_action_keyEquivalent(
            main.alloc(),
            ns_string!("Close Remote Window"),
            Some(sel!(subtractCloseFocusedWindow:)),
            ns_string!("q"),
        );
        close_remote.setTarget(Some(target));
        app_menu.insertItem_atIndex(&close_remote, terminate);

        let clipboard = NSMenuItem::initWithTitle_action_keyEquivalent(
            main.alloc(),
            ns_string!("Sync Clipboard"),
            Some(sel!(subtractToggleClipboard:)),
            ns_string!(""),
        );
        clipboard.setTarget(Some(target));
        clipboard.setState(if Clipboard::sync_enabled() {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        app_menu.insertItem_atIndex(&clipboard, terminate);
    }
    Ok(())
}

pub(crate) struct WindowMenuEntry {
    window: Retained<NSWindow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowChrome {
    Titled,
    Untitled,
    Integrated,
}

impl From<&RemoteWindow> for WindowChrome {
    fn from(window: &RemoteWindow) -> Self {
        let legacy_grok =
            env::var_os("SUBTRACT_LEGACY_GROK_HEADER").is_some_and(|value| value == "1");
        Self::select(window, legacy_grok)
    }
}

impl WindowChrome {
    fn select(window: &RemoteWindow, legacy_grok: bool) -> Self {
        if window.integrated_header || (legacy_grok && window.app_id.as_deref() == Some("grok-bot"))
        {
            Self::Integrated
        } else if window
            .app_id
            .as_deref()
            .is_some_and(|id| LaunchableApp::Firefox.matches(id))
        {
            Self::Titled
        } else if window.client_decorated {
            Self::Untitled
        } else {
            Self::Titled
        }
    }
    pub(crate) fn apply(self, attributes: WindowAttributes) -> WindowAttributes {
        attributes
            .with_accepts_first_mouse(true)
            .with_title_hidden(self != Self::Titled)
            .with_titlebar_transparent(self.integrated())
            .with_fullsize_content_view(self.integrated())
    }

    pub(crate) fn integrated(self) -> bool {
        self == Self::Integrated
    }
}

impl WindowMenuEntry {
    pub(crate) fn new(window: &Window, chrome: WindowChrome) -> Result<Self> {
        MainThreadMarker::new().context("register a window on the AppKit thread")?;
        let handle = window
            .window_handle()
            .context("get the AppKit window handle")?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            bail!("expected an AppKit window handle");
        };
        // SAFETY: Winit's borrowed AppKit handle contains a live NSView on this main thread.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let window = view.window().context("find the AppKit view's window")?;
        let entry = Self { window };
        entry.set_chrome(chrome);
        Ok(entry)
    }

    pub(crate) fn sync(&self) {
        let application = NSApplication::sharedApplication(MainThreadMarker::from(&*self.window));
        // SAFETY: This entry retains its main-thread NSWindow. changeWindowsItem updates
        // AppKit's existing row if present and adds a row for otherwise excluded windows.
        unsafe {
            self.window.setExcludedFromWindowsMenu(false);
            application.changeWindowsItem_title_filename(&self.window, &self.window.title(), false);
        }
    }

    pub(crate) fn set_chrome(&self, chrome: WindowChrome) {
        let current = self.window.styleMask();
        let mut style = current;
        style.set(NSWindowStyleMask::FullSizeContentView, chrome.integrated());
        if style != current {
            self.window.setStyleMask(style);
        }
        self.window
            .setTitleVisibility(if chrome == WindowChrome::Titled {
                NSWindowTitleVisibility::NSWindowTitleVisible
            } else {
                NSWindowTitleVisibility::NSWindowTitleHidden
            });
        self.window
            .setTitlebarAppearsTransparent(chrome.integrated());
        // SAFETY: The window is on AppKit’s main thread. The client targets macOS 11 or newer.
        unsafe {
            self.window
                .setTitlebarSeparatorStyle(if chrome.integrated() {
                    NSTitlebarSeparatorStyle::None
                } else {
                    NSTitlebarSeparatorStyle::Automatic
                });
        }
    }

    pub(crate) fn activate(&self) {
        // SAFETY: The retained NSWindow is live on the AppKit thread.
        unsafe {
            if self.window.isMiniaturized() {
                self.window.deminiaturize(None);
            }
        }
        self.window.makeKeyAndOrderFront(None);
    }
}

impl Drop for WindowMenuEntry {
    fn drop(&mut self) {
        let application = NSApplication::sharedApplication(MainThreadMarker::from(&*self.window));
        // SAFETY: The retained NSWindow is still valid on the AppKit thread during teardown.
        unsafe { application.removeWindowsItem(&self.window) };
    }
}

#[cfg(test)]
mod tests {
    use super::{RemoteWindow, WindowChrome};

    #[test]
    fn only_the_exact_legacy_grok_app_uses_the_explicit_override() {
        for (app_id, expected) in [
            ("grok-bot", WindowChrome::Integrated),
            ("Grok Bot", WindowChrome::Titled),
            ("com.system76.CosmicTerm", WindowChrome::Titled),
        ] {
            let window: RemoteWindow = serde_json::from_value(serde_json::json!({
                "id": 1, "title": "Test", "width": 640, "height": 420, "app_id": app_id
            }))
            .expect("decode a legacy window without header metadata");
            assert_eq!(WindowChrome::select(&window, false), WindowChrome::Titled);
            assert_eq!(WindowChrome::select(&window, true), expected);
        }
    }

    #[test]
    fn firefox_keeps_a_native_titlebar_above_its_tab_row() {
        let window: RemoteWindow = serde_json::from_value(serde_json::json!({
            "id": 2, "title": "Firefox", "width": 1204, "height": 772,
            "app_id": "firefox-esr", "client_decorated": true
        }))
        .expect("decode a Firefox window with a client-rendered tab row");
        assert_eq!(WindowChrome::select(&window, false), WindowChrome::Titled);
    }
}
