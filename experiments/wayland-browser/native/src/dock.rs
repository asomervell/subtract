//! AppKit workspace window switching.

mod panel;

pub(crate) use panel::{Dock, DockWindow};

use anyhow::{Context, Result, bail, ensure};
use objc2::{rc::Retained, sel};
use objc2_app_kit::{
    NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem, NSView, NSWindow,
    NSWindowTitleVisibility,
};
use objc2_foundation::{MainThreadMarker, ns_string};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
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
    }
    Ok(())
}

pub(crate) struct WindowMenuEntry {
    window: Retained<NSWindow>,
}

impl WindowMenuEntry {
    pub(crate) fn new(window: &Window) -> Result<Self> {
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
        Ok(Self { window })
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

    pub(crate) fn show_title(&self, show: bool) {
        self.window.setTitleVisibility(if show {
            NSWindowTitleVisibility::NSWindowTitleVisible
        } else {
            NSWindowTitleVisibility::NSWindowTitleHidden
        });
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
