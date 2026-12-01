use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use objc2::{ClassType, DeclaredClass, declare_class, msg_send_id, mutability, rc::Retained, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSBackingStoreType, NSButton, NSCellImagePosition, NSColor,
    NSImage, NSMenuItem, NSPanel, NSScreen, NSScrollView, NSScrollerStyle, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSPoint, NSRect, NSSize, NSString, ns_string};
use winit::event_loop::EventLoopProxy;

use crate::session::Event;

const ICON_SIZE: f64 = 22.0;
const BUTTON_SIZE: f64 = 46.0;
const ICON_GAP: f64 = 4.0;
const DOCK_HEIGHT: f64 = 58.0;
const HORIZONTAL_PADDING: f64 = 8.0;
const SCREEN_INSET: f64 = 12.0;

pub(crate) struct DockWindow<'a> {
    pub(crate) id: u32,
    pub(crate) title: &'a str,
    pub(crate) app_id: Option<&'a str>,
}

pub(crate) struct Dock {
    panel: Retained<NSPanel>,
    scroll: Retained<NSScrollView>,
    document: Retained<NSView>,
    buttons: BTreeMap<u32, DockButton>,
    target: Retained<DockTarget>,
    focused: Option<u32>,
}

struct DockButton {
    button: Retained<NSButton>,
    title: String,
    symbol: &'static str,
}

declare_class!(
    pub(super) struct DockTarget;

    // SAFETY: NSObject has no additional invariants, and AppKit dispatches target actions
    // on the main thread.
    unsafe impl ClassType for DockTarget {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "SubtractWorkspaceDockTarget";
    }

    impl DeclaredClass for DockTarget {
        type Ivars = EventLoopProxy<Event>;
    }

    // SAFETY: The Dock buttons and application menu specify the matching selector and sender.
    unsafe impl DockTarget {
        #[method(subtractActivateWindow:)]
        fn activate(&self, sender: &NSButton) {
            // SAFETY: The sender is a live NSButton on the AppKit thread.
            let id = unsafe { sender.tag() };
            if let Ok(id) = u32::try_from(id) {
                let _ = self.ivars().send_event(Event::ActivateWindow(id));
            }
        }

        #[method(subtractCloseFocusedWindow:)]
        fn close_focused_window(&self, _sender: &NSMenuItem) {
            let _ = self.ivars().send_event(Event::CloseFocusedWindow);
        }
    }
);

impl Dock {
    pub(crate) fn new(proxy: EventLoopProxy<Event>) -> Result<Self> {
        let main = MainThreadMarker::new().context("create the Dock on the AppKit thread")?;
        let bounds = rect(0.0, 0.0, DOCK_HEIGHT, DOCK_HEIGHT);
        let target = main.alloc::<DockTarget>().set_ivars(proxy);
        // SAFETY: All objects are initialized and configured on the AppKit thread.
        let (panel, effect, scroll, document, target) = unsafe {
            let target: Retained<DockTarget> = msg_send_id![super(target), init];
            let panel = make_panel(main, bounds);
            let effect = NSVisualEffectView::initWithFrame(main.alloc(), bounds);
            effect.setMaterial(NSVisualEffectMaterial::Popover);
            effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
            effect.setState(NSVisualEffectState::Active);
            let scroll = NSScrollView::initWithFrame(main.alloc(), bounds);
            scroll.setDrawsBackground(false);
            scroll.setScrollerStyle(NSScrollerStyle::Overlay);
            scroll.setAutohidesScrollers(true);
            let document = NSView::initWithFrame(main.alloc(), bounds);
            scroll.setDocumentView(Some(&document));
            effect.addSubview(&scroll);
            (panel, effect, scroll, document, target)
        };
        panel.setContentView(Some(&effect));
        effect.setWantsLayer(true);
        // SAFETY: The view is layer-backed and the optional layer is retained on the AppKit thread.
        if let Some(layer) = unsafe { effect.layer() } {
            layer.setCornerRadius(DOCK_HEIGHT / 2.0);
            layer.setMasksToBounds(true);
        }
        super::install(&target)?;
        Ok(Self {
            panel,
            scroll,
            document,
            buttons: BTreeMap::new(),
            target,
            focused: None,
        })
    }

    pub(crate) fn sync<'a>(&mut self, windows: impl Iterator<Item = DockWindow<'a>>) {
        let mut live = BTreeSet::new();
        let main = MainThreadMarker::from(&*self.panel);
        for window in windows {
            live.insert(window.id);
            let symbol = symbol_for(window.app_id, window.title);
            if self
                .buttons
                .get(&window.id)
                .is_some_and(|button| button.title == window.title && button.symbol == symbol)
            {
                continue;
            }
            let button = DockButton::new(main, &self.target, &window, symbol);
            button.set_focused(self.focused == Some(window.id));
            // SAFETY: Both objects are live views on the AppKit thread.
            unsafe { self.document.addSubview(&button.button) };
            self.buttons.insert(window.id, button);
        }
        self.buttons.retain(|id, _| live.contains(id));
        self.layout();
    }

    pub(crate) fn focus(&mut self, id: u32) {
        if self.focused == Some(id) {
            return;
        }
        if let Some(previous) = self
            .focused
            .and_then(|previous| self.buttons.get(&previous))
        {
            previous.set_focused(false);
        }
        self.focused = Some(id);
        if let Some(button) = self.buttons.get(&id) {
            button.set_focused(true);
        }
        self.layout();
    }

    fn layout(&self) {
        let main = MainThreadMarker::from(&*self.panel);
        let Some(screen) = NSScreen::mainScreen(main).filter(|_| !self.buttons.is_empty()) else {
            self.panel.orderOut(None);
            return;
        };
        let visible = screen.visibleFrame();
        let (window, document) = frames(visible, self.buttons.len());
        self.panel.setFrame_display(window, false);
        // SAFETY: All views and the containing panel are retained on the AppKit thread.
        unsafe {
            self.scroll
                .setFrame(rect(0.0, 0.0, window.size.width, window.size.height));
            self.scroll
                .setHasHorizontalScroller(window.size.width < document.size.width);
            self.document.setFrameSize(document.size);
            for (index, button) in self.buttons.values().enumerate() {
                button.button.setFrame(rect(
                    HORIZONTAL_PADDING + index as f64 * (BUTTON_SIZE + ICON_GAP),
                    (DOCK_HEIGHT - BUTTON_SIZE) / 2.0,
                    BUTTON_SIZE,
                    BUTTON_SIZE,
                ));
            }
            if !self.panel.isVisible() && NSApplication::sharedApplication(main).isActive() {
                self.panel.orderFront(None);
            }
        }
    }
}

impl DockButton {
    fn new(
        main: MainThreadMarker,
        target: &DockTarget,
        window: &DockWindow<'_>,
        symbol: &'static str,
    ) -> Self {
        let title = NSString::from_str(window.title);
        // SAFETY: The button target outlives all buttons and the action accepts NSButton.
        let button = unsafe {
            let button = NSButton::buttonWithTitle_target_action(
                &title,
                Some(target),
                Some(sel!(subtractActivateWindow:)),
                main,
            );
            if let Some(icon) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str(symbol),
                Some(&title),
            ) {
                icon.setSize(NSSize::new(ICON_SIZE, ICON_SIZE));
                icon.setTemplate(true);
                button.setImage(Some(&icon));
                button.setImagePosition(NSCellImagePosition::NSImageOnly);
            }
            button.setBordered(false);
            button.setTag(window.id as isize);
            button.setToolTip(Some(&title));
            button.setAccessibilityLabel(Some(&title));
            button
        };
        Self {
            button,
            title: window.title.to_owned(),
            symbol,
        }
    }

    fn set_focused(&self, focused: bool) {
        // SAFETY: The button and its dynamic system colors are used on the AppKit thread.
        unsafe {
            let tint = if focused {
                NSColor::controlAccentColor()
            } else {
                NSColor::labelColor()
            };
            self.button.setContentTintColor(Some(&tint));
        }
    }
}

impl Drop for DockButton {
    fn drop(&mut self) {
        // SAFETY: Unregister the view while its AppKit target is still retained.
        unsafe { self.button.removeFromSuperview() };
    }
}

fn make_panel(main: MainThreadMarker, bounds: NSRect) -> Retained<NSPanel> {
    // SAFETY: This is a non-key, transparent utility panel owned by Dock.
    unsafe {
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            main.alloc(),
            bounds,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::NSBackingStoreBuffered,
            false,
        );
        panel.setReleasedWhenClosed(false);
        panel.setTitle(ns_string!("Workspace Dock"));
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setMovable(false);
        panel.setFloatingPanel(true);
        panel.setHidesOnDeactivate(true);
        panel.setExcludedFromWindowsMenu(true);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::MoveToActiveSpace
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        panel
    }
}

fn symbol_for(app_id: Option<&str>, title: &str) -> &'static str {
    match app_id.unwrap_or_default().to_ascii_lowercase().as_str() {
        "com.system76.cosmicedit" | "com.subtractos.sceneeditor" => return "doc.text",
        "com.system76.cosmicfiles" => return "folder",
        "com.system76.cosmicterm" => return "terminal",
        "com.subtractos.ohmypi" => return "chevron.left.forwardslash.chevron.right",
        "grok-bot" | "grokbot" => return "sparkles",
        _ => {}
    }
    if title.contains("COSMIC Text Editor") || title.starts_with("Workspace Notes") {
        "doc.text"
    } else if title.contains("COSMIC Files") {
        "folder"
    } else if title.contains("COSMIC Terminal") {
        "terminal"
    } else if title.contains("Oh My Pi") {
        "chevron.left.forwardslash.chevron.right"
    } else if title.contains("Grok Bot") || title.contains("GrokBot") {
        "sparkles"
    } else {
        "macwindow"
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn frames(visible: NSRect, count: usize) -> (NSRect, NSRect) {
    let document_width = 2.0 * HORIZONTAL_PADDING
        + count as f64 * BUTTON_SIZE
        + count.saturating_sub(1) as f64 * ICON_GAP;
    let width = document_width.min((visible.size.width - 2.0 * SCREEN_INSET).max(1.0));
    (
        rect(
            visible.origin.x + (visible.size.width - width) / 2.0,
            visible.origin.y + SCREEN_INSET,
            width,
            DOCK_HEIGHT,
        ),
        rect(0.0, 0.0, document_width, DOCK_HEIGHT),
    )
}

#[cfg(test)]
mod tests {
    use super::{frames, rect, symbol_for};

    #[test]
    fn icons_prefer_app_identity_and_support_older_servers() {
        assert_eq!(
            symbol_for(Some("com.system76.CosmicTerm"), "Shell"),
            "terminal"
        );
        assert_eq!(symbol_for(None, "Home — COSMIC Files"), "folder");
        assert_eq!(symbol_for(Some("grok-bot"), "Settings"), "sparkles");
        assert_eq!(
            symbol_for(Some("com.subtractos.OhMyPi"), "Session"),
            "chevron.left.forwardslash.chevron.right"
        );
        assert_eq!(symbol_for(None, "Unknown app"), "macwindow");
    }

    #[test]
    fn dock_centers_on_display_and_keeps_overflow_in_the_scroll_view() {
        let visible = rect(-800.0, 23.0, 800.0, 640.0);
        let (dock, document) = frames(visible, 3);
        assert_eq!(dock.origin.x + dock.size.width / 2.0, -400.0);
        assert!(dock.origin.y > visible.origin.y);
        assert_eq!(dock.size.width, document.size.width);
        let (dock, document) = frames(visible, 128);
        assert!(dock.origin.x > visible.origin.x);
        assert!(dock.origin.x + dock.size.width < visible.origin.x + visible.size.width);
        assert!(document.size.width > dock.size.width);
    }
}
