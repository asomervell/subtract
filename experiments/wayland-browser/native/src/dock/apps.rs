//! AppKit menu for opening applications advertised by the remote session.

use anyhow::{Context, Result};
use objc2::{rc::Retained, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::{MainThreadMarker, NSString, ns_string};

use super::panel::DockTarget;
use crate::protocol::LaunchableApp;

pub(super) struct AppsMenu {
    entry: Retained<NSMenuItem>,
    commands: [Retained<NSMenuItem>; LaunchableApp::KNOWN.len()],
}

impl AppsMenu {
    pub(super) fn install(main: MainThreadMarker, target: &DockTarget) -> Result<Self> {
        let application = NSApplication::sharedApplication(main);
        // SAFETY: The menu and its retained Dock target live on the AppKit main thread.
        unsafe {
            let bar = application
                .mainMenu()
                .context("find the application menu bar")?;
            let title = ns_string!("Apps");
            let menu = NSMenu::initWithTitle(main.alloc(), title);
            menu.setAutoenablesItems(false);
            let mut index: isize = 0;
            let commands = LaunchableApp::KNOWN.map(|app| {
                let item = menu.addItemWithTitle_action_keyEquivalent(
                    label(app),
                    Some(sel!(subtractOpenApp:)),
                    ns_string!(""),
                );
                item.setTag(index);
                item.setTarget(Some(target));
                index += 1;
                item
            });
            let entry = NSMenuItem::initWithTitle_action_keyEquivalent(
                main.alloc(),
                title,
                None,
                ns_string!(""),
            );
            entry.setSubmenu(Some(&menu));
            let apps = Self { entry, commands };
            apps.update(&[]);
            bar.insertItem_atIndex(&apps.entry, 1);
            Ok(apps)
        }
    }

    pub(super) fn update(&self, available: &[LaunchableApp]) {
        // SAFETY: All commands belong to the current AppKit menu on its main thread.
        unsafe {
            for (item, app) in self.commands.iter().zip(LaunchableApp::KNOWN) {
                let enabled = available.contains(&app);
                item.setEnabled(enabled);
                item.setHidden(!enabled);
            }
            self.entry.setHidden(available.is_empty());
        }
    }

    pub(super) fn contains(&self, app: LaunchableApp) -> bool {
        LaunchableApp::KNOWN
            .iter()
            .position(|known| *known == app)
            .is_some_and(|index| {
                // SAFETY: This AppKit menu item is retained on the main thread.
                unsafe { self.commands[index].isEnabled() }
            })
    }
}

fn label(app: LaunchableApp) -> &'static NSString {
    match app {
        LaunchableApp::Editor => ns_string!("COSMIC Text Editor"),
        LaunchableApp::Files => ns_string!("COSMIC Files"),
        LaunchableApp::Terminal => ns_string!("COSMIC Terminal"),
        LaunchableApp::GrokBot => ns_string!("Grok Bot"),
        LaunchableApp::OhMyPi => ns_string!("Oh My Pi"),
        LaunchableApp::Firefox => ns_string!("Firefox"),
        LaunchableApp::Unknown => unreachable!("only known applications have menu items"),
    }
}
