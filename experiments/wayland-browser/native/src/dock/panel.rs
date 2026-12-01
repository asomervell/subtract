use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use objc2::{ClassType, DeclaredClass, declare_class, msg_send_id, mutability, rc::Retained, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSApplication, NSBackingStoreType, NSButton,
    NSCellImagePosition, NSColor, NSImage, NSMenuItem, NSPanel, NSScreen, NSScrollView,
    NSScrollerStyle, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSPoint, NSRect, NSSize, NSString, ns_string};
use winit::{event_loop::EventLoopProxy, window::Theme};

use super::apps::AppsMenu;
use crate::{protocol::LaunchableApp, session::Event};

const APP_ICON_SIZE: f64 = 36.0;
const FALLBACK_ICON_SIZE: f64 = 22.0;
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
    apps_menu: AppsMenu,
    panel: Retained<NSPanel>,
    scroll: Retained<NSScrollView>,
    document: Retained<NSView>,
    buttons: BTreeMap<u32, DockButton>,
    icons: BTreeMap<AppIcon, IconImages>,
    target: Retained<DockTarget>,
    focused: Option<u32>,
    theme: Theme,
}

struct DockButton {
    button: Retained<NSButton>,
    title: String,
    icon: AppIcon,
    fallback: Option<Retained<NSImage>>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum AppIcon {
    Editor,
    Files,
    Terminal,
    Grok,
    OhMyPi,
    Generic,
}

#[derive(Default)]
struct IconImages {
    light: Option<Retained<NSImage>>,
    dark: Option<Retained<NSImage>>,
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

        #[method(subtractOpenApp:)]
        fn open_app(&self, sender: &NSMenuItem) {
            // SAFETY: The sender is a live NSMenuItem on AppKit's main thread.
            let tag = unsafe { sender.tag() };
            if let Ok(index) = usize::try_from(tag)
                && let Some(&app) = LaunchableApp::KNOWN.get(index)
            {
                let _ = self.ivars().send_event(Event::OpenApp(app));
            }
        }

        #[method(subtractToggleClipboard:)]
        fn toggle_clipboard(&self, sender: &NSMenuItem) {
            use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn};

            let enabled = crate::clipboard::Clipboard::toggle_sync();
            // SAFETY: AppKit invokes this action with its live main-thread menu item.
            unsafe { sender.setState(if enabled { NSControlStateValueOn } else { NSControlStateValueOff }) };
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
        let apps_menu = AppsMenu::install(main, &target)?;
        Ok(Self {
            apps_menu,
            panel,
            scroll,
            document,
            buttons: BTreeMap::new(),
            icons: load_icons(main),
            target,
            focused: None,
            theme: Theme::Light,
        })
    }

    pub(crate) fn update_launchers(&self, available: &[LaunchableApp]) {
        self.apps_menu.update(available);
    }

    pub(crate) fn can_open(&self, app: LaunchableApp) -> bool {
        self.apps_menu.contains(app)
    }

    pub(crate) fn sync<'a>(&mut self, windows: impl Iterator<Item = DockWindow<'a>>) {
        let mut live = BTreeSet::new();
        let main = MainThreadMarker::from(&*self.panel);
        for window in windows {
            live.insert(window.id);
            let icon = icon_for(window.app_id, window.title);
            if self
                .buttons
                .get(&window.id)
                .is_some_and(|button| button.title == window.title && button.icon == icon)
            {
                continue;
            }
            let button = DockButton::new(main, &self.target, &window, icon);
            button.set_icon(
                self.icons
                    .get(&icon)
                    .and_then(|images| images.for_theme(self.theme)),
            );
            button.set_focused(self.focused == Some(window.id));
            // SAFETY: Both objects are live views on the AppKit thread.
            unsafe { self.document.addSubview(&button.button) };
            self.buttons.insert(window.id, button);
        }
        self.buttons.retain(|id, _| live.contains(id));
        self.layout();
    }

    pub(crate) fn set_theme(&mut self, theme: Theme) {
        if self.theme == theme {
            return;
        }
        self.theme = theme;
        for (&id, button) in &self.buttons {
            button.set_icon(
                self.icons
                    .get(&button.icon)
                    .and_then(|images| images.for_theme(theme)),
            );
            button.set_focused(self.focused == Some(id));
        }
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
        icon: AppIcon,
    ) -> Self {
        let title = NSString::from_str(window.title);
        // SAFETY: The button target outlives all buttons and the action accepts NSButton.
        let (button, fallback) = unsafe {
            let button = NSButton::buttonWithTitle_target_action(
                &title,
                Some(target),
                Some(sel!(subtractActivateWindow:)),
                main,
            );
            let fallback = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str(icon.symbol()),
                Some(&title),
            );
            if let Some(image) = &fallback {
                image.setSize(NSSize::new(FALLBACK_ICON_SIZE, FALLBACK_ICON_SIZE));
                image.setTemplate(true);
            }
            button.setBordered(false);
            button.setTag(window.id as isize);
            button.setToolTip(Some(&title));
            button.setAccessibilityRole(Some(NSAccessibilityButtonRole));
            button.setAccessibilityLabel(Some(&title));
            (button, fallback)
        };
        Self {
            button,
            title: window.title.to_owned(),
            icon,
            fallback,
        }
    }

    fn set_icon(&self, image: Option<&NSImage>) {
        let image = image.or(self.fallback.as_deref());
        // SAFETY: The image and button are retained and used on the AppKit thread.
        unsafe {
            self.button.setImage(image);
            self.button.setImagePosition(if image.is_some() {
                NSCellImagePosition::NSImageOnly
            } else {
                NSCellImagePosition::NSNoImage
            });
        }
    }

    fn set_focused(&self, focused: bool) {
        // SAFETY: The button and its dynamic system colors are used on the AppKit thread.
        unsafe {
            self.button.setAccessibilitySelected(focused);
            if self.button.image().is_some_and(|image| !image.isTemplate()) {
                self.button.setContentTintColor(None);
                self.button.setAlphaValue(if focused { 1.0 } else { 0.82 });
            } else {
                let tint = if focused {
                    NSColor::controlAccentColor()
                } else {
                    NSColor::labelColor()
                };
                self.button.setAlphaValue(1.0);
                self.button.setContentTintColor(Some(&tint));
            }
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

impl AppIcon {
    const BUNDLED: [Self; 5] = [
        Self::Editor,
        Self::Files,
        Self::Terminal,
        Self::Grok,
        Self::OhMyPi,
    ];

    fn symbol(self) -> &'static str {
        match self {
            Self::Editor => "doc.text",
            Self::Files => "folder",
            Self::Terminal => "terminal",
            Self::Grok => "sparkles",
            Self::OhMyPi => "chevron.left.forwardslash.chevron.right",
            Self::Generic => "macwindow",
        }
    }

    fn file(self, theme: Theme) -> Option<PathBuf> {
        let file = match self {
            Self::Editor => "com.system76.CosmicEdit.png",
            Self::Files => "com.system76.CosmicFiles.png",
            Self::Terminal => "com.system76.CosmicTerm.png",
            Self::Grok => return Some(PathBuf::from("grok-bot.png")),
            Self::OhMyPi => return Some(PathBuf::from("oh-my-pi.png")),
            Self::Generic => return None,
        };
        let scheme = match theme {
            Theme::Dark => "dark",
            Theme::Light => "light",
        };
        Some(Path::new(scheme).join(file))
    }
}

impl IconImages {
    fn for_theme(&self, theme: Theme) -> Option<&NSImage> {
        match theme {
            Theme::Light => self.light.as_deref().or(self.dark.as_deref()),
            Theme::Dark => self.dark.as_deref().or(self.light.as_deref()),
        }
    }
}

fn load_icons(main: MainThreadMarker) -> BTreeMap<AppIcon, IconImages> {
    let Some(directory) = env::current_exe()
        .ok()
        .and_then(|path| Some(path.parent()?.parent()?.join("Resources/DockIcons")))
    else {
        return BTreeMap::new();
    };
    AppIcon::BUNDLED
        .into_iter()
        .map(|icon| {
            let light_file = icon.file(Theme::Light);
            let dark_file = icon.file(Theme::Dark);
            let light = light_file
                .as_ref()
                .and_then(|file| load_icon(main, &directory.join(file)));
            let dark = if dark_file == light_file {
                light.clone()
            } else {
                dark_file
                    .as_ref()
                    .and_then(|file| load_icon(main, &directory.join(file)))
            };
            (icon, IconImages { light, dark })
        })
        .collect()
}

fn load_icon(main: MainThreadMarker, file: &Path) -> Option<Retained<NSImage>> {
    if !file.is_file() {
        return None;
    }
    let file = NSString::from_str(file.to_str()?);
    // SAFETY: The file name is valid and the image is initialized on the AppKit thread.
    unsafe {
        let image = NSImage::initWithContentsOfFile(main.alloc(), &file)?;
        image.setSize(NSSize::new(APP_ICON_SIZE, APP_ICON_SIZE));
        image.setTemplate(false);
        Some(image)
    }
}

fn icon_for(app_id: Option<&str>, title: &str) -> AppIcon {
    match app_id.unwrap_or_default().to_ascii_lowercase().as_str() {
        "com.system76.cosmicedit" | "com.subtractos.editor" | "com.subtractos.sceneeditor" => {
            return AppIcon::Editor;
        }
        "com.system76.cosmicfiles" => return AppIcon::Files,
        "com.system76.cosmicterm" | "com.subtractos.terminal" => return AppIcon::Terminal,
        "com.subtractos.ohmypi" => return AppIcon::OhMyPi,
        "grok-bot" | "grokbot" => return AppIcon::Grok,
        _ => {}
    }
    if title.contains("COSMIC Text Editor") || title.starts_with("Workspace Notes") {
        AppIcon::Editor
    } else if title.contains("COSMIC Files") {
        AppIcon::Files
    } else if title.contains("COSMIC Terminal") {
        AppIcon::Terminal
    } else if title.contains("Oh My Pi") {
        AppIcon::OhMyPi
    } else if title.contains("Grok Bot") || title.contains("GrokBot") {
        AppIcon::Grok
    } else {
        AppIcon::Generic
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
    use super::{AppIcon, Theme, frames, icon_for, rect};

    #[test]
    fn icons_prefer_app_identity_and_support_older_servers() {
        assert_eq!(
            icon_for(Some("com.system76.CosmicTerm"), "Shell"),
            AppIcon::Terminal
        );
        assert_eq!(icon_for(None, "Home — COSMIC Files"), AppIcon::Files);
        assert_eq!(icon_for(Some("grok-bot"), "Settings"), AppIcon::Grok);
        assert_eq!(
            icon_for(Some("com.subtractos.OhMyPi"), "Session"),
            AppIcon::OhMyPi
        );
        assert_eq!(icon_for(None, "Unknown app"), AppIcon::Generic);
        assert_ne!(
            AppIcon::Editor.file(Theme::Light),
            AppIcon::Editor.file(Theme::Dark)
        );
        assert_eq!(
            AppIcon::Grok.file(Theme::Light),
            AppIcon::Grok.file(Theme::Dark)
        );
        assert!(AppIcon::Generic.file(Theme::Light).is_none());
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
