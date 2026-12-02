//! Native window lifecycle and the latest state received from the compositor.

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    sync::Arc,
    time::Instant,
};

use anyhow::{Context, Result};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::{Window, WindowId},
};

#[cfg(target_os = "linux")]
use winit::platform::wayland::WindowAttributesExtWayland;
#[cfg(target_os = "macos")]
use winit::{platform::macos::ActiveEventLoopExtMacOS, window::Theme};

use crate::{
    clipboard::Clipboard,
    input::{ForwardedInput, WindowInput},
    latency::Latency,
    layout::Layout,
    protocol::{Frame, Input, SceneUpdate, Update, Window as RemoteWindow},
    renderer::{Layer, Renderer, WindowSurface},
    scene::SceneLayer,
    session::{Connection, Event, UpdateTiming},
};

#[cfg(target_os = "macos")]
use crate::{
    dock::{Dock, DockWindow, WindowChrome, WindowMenuEntry},
    file_transfer::TransferMenu,
    protocol::{ColorScheme, LaunchableApp},
};

const MIN_EDITOR_SIZE: LogicalSize<u32> = LogicalSize::new(320, 200);

pub(crate) struct Workspace {
    endpoint: String,
    proxy: EventLoopProxy<Event>,
    connection: Option<Connection>,
    renderer: Option<Renderer>,
    clipboard: Option<Clipboard>,
    #[cfg(target_os = "macos")]
    dock: Option<Dock>,
    #[cfg(target_os = "macos")]
    transfer: Option<TransferMenu>,
    #[cfg(target_os = "macos")]
    color_scheme: Option<Theme>,
    windows: BTreeMap<u32, AppWindow>,
    closed: BTreeSet<u32>,
    native_close: bool,
    #[cfg(target_os = "macos")]
    native_clipboard: bool,
    layout: Layout,
    awaiting_state: bool,
    trace_latency: bool,
    failure: Option<anyhow::Error>,
}

struct AppWindow {
    #[cfg(target_os = "macos")]
    menu_entry: WindowMenuEntry,
    #[cfg(target_os = "macos")]
    chrome: WindowChrome,
    window: Arc<Window>,
    surface: WindowSurface,
    input: WindowInput,
    title: String,
    #[cfg(target_os = "macos")]
    app_id: Option<String>,
    client_decorated: bool,
    size: (u32, u32),
    resizable: bool,
    revealed: bool,
    last_resize_sent: Option<LogicalSize<u32>>,
    content: Option<(u32, Layer)>,
    scene: Option<(u32, SceneLayer)>,
    scene_presentation: Option<ScenePresentation>,
    popups: BTreeMap<u32, Layer>,
    latency: Latency,
}

struct ScenePresentation {
    timing: UpdateTiming,
    commands: usize,
    rectangles: u32,
}

impl Workspace {
    pub(crate) fn new(endpoint: String, proxy: EventLoopProxy<Event>) -> Self {
        Self {
            endpoint,
            proxy,
            connection: None,
            renderer: None,
            clipboard: None,
            #[cfg(target_os = "macos")]
            dock: None,
            #[cfg(target_os = "macos")]
            transfer: None,
            #[cfg(target_os = "macos")]
            color_scheme: None,
            windows: BTreeMap::new(),
            closed: BTreeSet::new(),
            native_close: false,
            #[cfg(target_os = "macos")]
            native_clipboard: false,
            layout: Layout::load(),
            awaiting_state: true,
            trace_latency: env::var_os("SUBTRACT_LATENCY_TRACE").is_some_and(|value| value == "1"),
            failure: None,
        }
    }

    pub(crate) fn finish(self) -> Result<()> {
        self.failure.map_or(Ok(()), Err)
    }

    fn start(&mut self) -> Result<()> {
        #[cfg(target_os = "macos")]
        {
            self.dock = Some(Dock::new(self.proxy.clone())?);
            self.transfer = Some(TransferMenu::install(
                self.endpoint.clone(),
                self.proxy.clone(),
            )?);
        }
        self.renderer = Some(Renderer::new().context("initialize the GPU renderer")?);
        self.clipboard = Some(Clipboard::start()?);
        self.connection = Some(Connection::start(
            &self.endpoint,
            self.proxy.clone(),
            self.trace_latency,
        )?);
        Ok(())
    }

    fn apply(
        &mut self,
        event_loop: &ActiveEventLoop,
        update: Update,
        timing: Option<UpdateTiming>,
    ) -> Result<()> {
        let renderer = self.renderer.as_ref().context("renderer has not started")?;
        match update {
            Update::State {
                windows,
                native_close,
                #[cfg(target_os = "macos")]
                native_clipboard,
                #[cfg(target_os = "macos")]
                launchable_apps,
            } => {
                self.native_close = native_close;
                #[cfg(target_os = "macos")]
                {
                    self.native_clipboard = native_clipboard;
                    if let Some(dock) = &mut self.dock {
                        dock.update_launchers(&launchable_apps);
                    }
                }
                self.apply_state(event_loop, windows)
            }
            Update::ClipboardText { text } if !self.awaiting_state => {
                if let Some(clipboard) = &self.clipboard
                    && let Err(error) = clipboard.set_text(text)
                {
                    eprintln!("Copy from remote Wayland to the local clipboard: {error:#}");
                }
                Ok(())
            }
            Update::MoveWindow { id } if !self.awaiting_state => {
                if let Some(window) = self.windows.get_mut(&id)
                    && window.handles_client_drag()
                {
                    window.input.begin_window_drag(&window.window);
                }
                Ok(())
            }
            Update::Frame(frame) if !self.awaiting_state => {
                if let Some(window) = self.windows.get_mut(&frame.id) {
                    let upload_started = timing.as_ref().map(|_| Instant::now());
                    let revealed = window.apply_frame(renderer, &frame)?;
                    if let Some((timing, started)) = timing.zip(upload_started) {
                        window.latency.updated(&frame, timing, started.elapsed());
                    }
                    if revealed {
                        self.update_window_switcher();
                    }
                }
                Ok(())
            }
            Update::Scene(scene) if !self.awaiting_state => {
                if let Some(window) = self.windows.get_mut(&scene.id)
                    && window.apply_scene(renderer, &scene, timing)
                {
                    self.update_window_switcher();
                }
                Ok(())
            }
            Update::RemoveSurface { id, surface } if !self.awaiting_state => {
                if let Some(window) = self.windows.get_mut(&id) {
                    window.remove_surface(surface);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn apply_state(
        &mut self,
        event_loop: &ActiveEventLoop,
        state: Vec<RemoteWindow>,
    ) -> Result<()> {
        #[cfg(target_os = "macos")]
        if self.awaiting_state
            && let Some(theme) = event_loop.system_theme()
        {
            self.update_color_scheme(theme, true);
        }
        let renderer = self.renderer.as_ref().context("renderer has not started")?;
        let ids: BTreeSet<_> = state.iter().map(|window| window.id).collect();
        self.windows.retain(|id, _| ids.contains(id));
        self.closed.retain(|id| ids.contains(id));

        for (index, snapshot) in state.into_iter().enumerate() {
            if self.closed.contains(&snapshot.id) {
                continue;
            }
            if let Some(window) = self.windows.get_mut(&snapshot.id) {
                window.update(&snapshot);
                if self.awaiting_state
                    && let Some(connection) = &self.connection
                {
                    window.forward_resize(snapshot.id, connection, window.window.inner_size());
                }
            } else {
                let id = snapshot.id;
                let position = self.layout.position(event_loop, &snapshot, index);
                let window = AppWindow::new(event_loop, renderer, snapshot, position)?;
                self.windows.insert(id, window);
            }
        }

        #[cfg(target_os = "macos")]
        if self.awaiting_state
            && let Some(connection) = &self.connection
            && let Some((&id, _)) = self
                .windows
                .iter()
                .find(|(_, window)| window.window.has_focus())
        {
            connection.send(Input::Focus { id });
        }
        self.update_window_switcher();
        self.awaiting_state = false;
        Ok(())
    }

    fn update_window_switcher(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(dock) = &mut self.dock {
            dock.sync(self.windows.iter().filter_map(|(&id, window)| {
                window.revealed.then_some(DockWindow {
                    id,
                    title: &window.title,
                    app_id: window.app_id.as_deref(),
                })
            }));
        }
    }

    #[cfg(target_os = "macos")]
    fn update_color_scheme(&mut self, theme: Theme, initial: bool) {
        if self.color_scheme.replace(theme) == Some(theme) && !initial {
            return;
        }
        if let Some(dock) = &mut self.dock {
            dock.set_theme(theme);
        }
        let scheme = match theme {
            Theme::Light => ColorScheme::Light,
            Theme::Dark => ColorScheme::Dark,
        };
        if let Some(connection) = &self.connection {
            connection.send(Input::ColorScheme { scheme });
        }
    }

    fn disconnected(&mut self, reason: &str) {
        self.awaiting_state = true;
        #[cfg(target_os = "macos")]
        if let Some(dock) = &mut self.dock {
            dock.update_launchers(&[]);
        }
        for window in self.windows.values_mut() {
            window.input = WindowInput::default();
            window.latency.reset();
            window.scene_presentation = None;
            window.last_resize_sent = None;
            window.popups.clear();
            window
                .window
                .set_title(&format!("{} · Reconnecting", window.title));
            window.window.request_redraw();
        }
        self.update_window_switcher();
        eprintln!("Wayland session disconnected: {reason}");
    }

    #[cfg(target_os = "macos")]
    fn open_app(&self, app: LaunchableApp) {
        if self.awaiting_state || !self.dock.as_ref().is_some_and(|dock| dock.can_open(app)) {
            return;
        }
        if let Some(window) = self.windows.values().find(|window| {
            window.revealed && window.app_id.as_deref().is_some_and(|id| app.matches(id))
        }) {
            window.menu_entry.activate();
        } else if let Some(connection) = &self.connection {
            connection.send(Input::LaunchApp { app });
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: u32,
        event: WindowEvent,
    ) -> Result<()> {
        let window = self
            .windows
            .get_mut(&id)
            .context("native window was removed")?;
        #[cfg(target_os = "macos")]
        let event = if window.input.closes_window(&event) {
            WindowEvent::CloseRequested
        } else {
            event
        };
        match event {
            WindowEvent::CloseRequested => {
                if let Some(connection) = &self.connection {
                    if self.native_close
                        && !self.awaiting_state
                        && connection.send(Input::CloseWindow { id })
                    {
                        // Save prompts stay in this window and keep the current keyboard
                        // and pointer focus until the Wayland app completes its close.
                        return Ok(());
                    }
                    window.input.blur(id, connection);
                }
                self.layout.remember(id, &window.window);
                self.windows.remove(&id);
                self.closed.insert(id);
                self.update_window_switcher();
                if cfg!(target_os = "linux") && self.windows.is_empty() {
                    event_loop.exit();
                }
            }
            #[cfg(target_os = "macos")]
            WindowEvent::Focused(true) => {
                if let Some(dock) = &mut self.dock {
                    dock.focus(id);
                }
                if !self.awaiting_state
                    && let Some(connection) = &self.connection
                {
                    connection.send(Input::Focus { id });
                }
            }
            WindowEvent::ThemeChanged(theme) => {
                window.surface.set_theme(theme);
                window.window.request_redraw();
                #[cfg(target_os = "macos")]
                self.update_color_scheme(theme, false);
            }
            WindowEvent::Moved(_) => self.layout.remember(id, &window.window),
            WindowEvent::Resized(size) => {
                if !self.awaiting_state
                    && let Some(connection) = &self.connection
                {
                    window.forward_resize(id, connection, size);
                }
                window.window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Occluded(false) => {
                window.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let renderer = self.renderer.as_ref().context("renderer has not started")?;
                let content = window.content.iter().map(|(_, layer)| layer);
                let draw_started = self.trace_latency.then(Instant::now);
                if window.surface.draw(
                    renderer,
                    window.size,
                    window.scene.as_ref().map(|(_, scene)| scene),
                    content.chain(window.popups.values()),
                )? {
                    if let Some(started) = draw_started {
                        window.latency.presented(id, started);
                    }
                    if let Some(presentation) = window.scene_presentation.take() {
                        presentation.presented(id);
                    }
                }
            }
            event if !self.awaiting_state => {
                if let Some(connection) = &self.connection {
                    let event_time = self.trace_latency.then(Instant::now);
                    let forwarded = window.input.handle(
                        id,
                        connection,
                        &window.window,
                        window.size,
                        event,
                        #[cfg(target_os = "macos")]
                        self.native_clipboard,
                    );
                    match forwarded {
                        Some(ForwardedInput::Press(button)) => {
                            if let Some(time) = event_time {
                                window.latency.pressed(button, time);
                            }
                        }
                        Some(ForwardedInput::Scroll { x, y, delta_y }) => {
                            let trace_id = event_time.map(|_| window.latency.next_scroll_id());
                            let queued = connection.send(Input::Scroll {
                                id,
                                x,
                                y,
                                delta_y,
                                trace_id,
                            });
                            if let Some(time) = event_time {
                                window.latency.scrolled(id, queued, time);
                            }
                        }
                        None => {}
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn stop_with(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        self.failure = Some(error);
        event_loop.exit();
    }
}

impl ApplicationHandler<Event> for Workspace {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.connection.is_some() {
            return;
        }
        #[cfg(target_os = "macos")]
        event_loop.set_allows_automatic_window_tabbing(false);
        if let Err(error) = self.start() {
            self.stop_with(event_loop, error);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        match event {
            #[cfg(all(target_os = "macos", feature = "macos-pilot"))]
            Event::PilotConnected(_) => {}
            Event::Update {
                update,
                timing,
                applied,
            } => {
                if let Err(error) = self.apply(event_loop, update, timing) {
                    self.stop_with(event_loop, error);
                }
                let _ = applied.send(());
            }
            Event::Disconnected(reason) => self.disconnected(&reason),
            #[cfg(target_os = "macos")]
            Event::FileTransfer(event) => {
                if let Some(transfer) = &self.transfer {
                    transfer.handle(event);
                }
            }
            #[cfg(target_os = "macos")]
            Event::ActivateWindow(id) => {
                if let Some(window) = self.windows.get(&id).filter(|window| window.revealed) {
                    window.menu_entry.activate();
                }
            }
            #[cfg(target_os = "macos")]
            Event::OpenApp(app) => self.open_app(app),
            #[cfg(target_os = "macos")]
            Event::CloseFocusedWindow => {
                if let Some((&id, _)) = self
                    .windows
                    .iter()
                    .find(|(_, window)| window.window.has_focus())
                    && let Err(error) =
                        self.window_event(event_loop, id, WindowEvent::CloseRequested)
                {
                    self.stop_with(event_loop, error);
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        native_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(id) = self
            .windows
            .iter()
            .find_map(|(&id, window)| (window.window.id() == native_id).then_some(id))
        else {
            return;
        };
        if let Err(error) = self.window_event(event_loop, id, event) {
            self.stop_with(event_loop, error);
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        for (&id, window) in &self.windows {
            self.layout.remember(id, &window.window);
        }
        if let Err(error) = self.layout.save() {
            eprintln!("Save window layout: {error:#}");
        }
        self.connection.take();
    }
}

impl ScenePresentation {
    fn presented(self, window: u32) {
        eprintln!(
            "wayland_scene window={window} receive_to_present_ms={:.2} decode_ms={:.2} commands={} rectangles={} encoded_bytes={}",
            self.timing.received.elapsed().as_secs_f64() * 1_000.0,
            self.timing.decoded_in.as_secs_f64() * 1_000.0,
            self.commands,
            self.rectangles,
            self.timing.encoded_bytes,
        );
    }
}

impl AppWindow {
    fn handles_client_drag(&self) -> bool {
        let client_drag = self.client_decorated;
        #[cfg(target_os = "macos")]
        let client_drag = client_drag || self.chrome.integrated();
        client_drag
    }

    fn new(
        event_loop: &ActiveEventLoop,
        renderer: &Renderer,
        snapshot: RemoteWindow,
        position: Option<winit::dpi::PhysicalPosition<i32>>,
    ) -> Result<Self> {
        let size = (snapshot.width, snapshot.height);
        let mut attributes = Window::default_attributes()
            .with_title(&snapshot.title)
            .with_inner_size(LogicalSize::new(size.0, size.1))
            .with_resizable(snapshot.resizable)
            .with_visible(false);
        #[cfg(target_os = "macos")]
        let chrome = WindowChrome::from(&snapshot);
        #[cfg(target_os = "macos")]
        {
            attributes = chrome.apply(attributes);
        }
        #[cfg(target_os = "linux")]
        {
            attributes = attributes
                .with_decorations(!snapshot.client_decorated)
                .with_name("com.subtractos.workspace", "subtract-workspace");
        }
        if let Some(position) = position {
            attributes = attributes.with_position(position);
        }
        if snapshot.resizable {
            attributes = attributes
                .with_min_inner_size(MIN_EDITOR_SIZE)
                .with_max_inner_size(LogicalSize::new(
                    subtract_scene::MAX_SURFACE_SIZE,
                    subtract_scene::MAX_SURFACE_SIZE,
                ));
        }
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .context("create native window")?,
        );
        if let Some(position) = position {
            // AppKit's constructor positions the content rect. Restore the saved frame origin.
            window.set_outer_position(position);
        }
        let surface = renderer.window(Arc::clone(&window))?;
        #[cfg(target_os = "macos")]
        let menu_entry = WindowMenuEntry::new(&window, chrome)?;
        Ok(Self {
            #[cfg(target_os = "macos")]
            menu_entry,
            #[cfg(target_os = "macos")]
            chrome,
            window,
            surface,
            input: WindowInput::default(),
            title: snapshot.title,
            #[cfg(target_os = "macos")]
            app_id: snapshot.app_id,
            client_decorated: snapshot.client_decorated,
            size,
            resizable: snapshot.resizable,
            revealed: false,
            last_resize_sent: Some(LogicalSize::new(size.0, size.1)),
            content: None,
            scene: None,
            scene_presentation: None,
            popups: BTreeMap::new(),
            latency: Latency::default(),
        })
    }

    fn update(&mut self, snapshot: &RemoteWindow) {
        self.title.clone_from(&snapshot.title);
        let title_changed = self.window.title() != self.title;
        if title_changed {
            self.window.set_title(&self.title);
        }
        if self.resizable != snapshot.resizable {
            self.resizable = snapshot.resizable;
            self.window.set_resizable(self.resizable);
        }
        let decorations_changed = self.client_decorated != snapshot.client_decorated;
        self.client_decorated = snapshot.client_decorated;
        #[cfg(target_os = "macos")]
        let chrome_changed = {
            self.app_id.clone_from(&snapshot.app_id);
            self.update_chrome(WindowChrome::from(snapshot))
        };
        #[cfg(target_os = "linux")]
        if decorations_changed {
            self.window.set_decorations(!self.client_decorated);
        }
        let size = (snapshot.width, snapshot.height);
        if !self.resizable && (self.size != size || decorations_changed) {
            self.size = size;
            let _ = self
                .window
                .request_inner_size(LogicalSize::new(size.0, size.1));
        }
        #[cfg(target_os = "macos")]
        if self.revealed && (title_changed || chrome_changed) {
            self.menu_entry.sync();
        }
    }

    #[cfg(target_os = "macos")]
    fn update_chrome(&mut self, chrome: WindowChrome) -> bool {
        if self.chrome == chrome {
            return false;
        }
        let preserve_geometry = self.chrome.integrated() != chrome.integrated();
        let current =
            preserve_geometry.then(|| (self.window.inner_size(), self.window.outer_position()));
        self.chrome = chrome;
        self.menu_entry.set_chrome(chrome);
        if let Some((size, position)) = current {
            let _ = self.window.request_inner_size(size);
            if let Ok(position) = position {
                self.window.set_outer_position(position);
            }
        }
        true
    }

    fn forward_resize(&mut self, id: u32, connection: &Connection, size: PhysicalSize<u32>) {
        if !self.resizable || size.width == 0 || size.height == 0 {
            return;
        }
        let size = size.to_logical::<u32>(self.window.scale_factor());
        if self.last_resize_sent != Some(size)
            && connection.send(Input::Resize {
                id,
                width: size.width,
                height: size.height,
            })
        {
            self.last_resize_sent = Some(size);
        }
    }

    fn apply_frame(&mut self, renderer: &Renderer, frame: &Frame) -> Result<bool> {
        if !frame.popup {
            self.scene = None;
            self.scene_presentation = None;
            self.size = (frame.width, frame.height);
        }
        let existing = if frame.popup {
            self.popups.get_mut(&frame.surface)
        } else {
            self.content
                .as_mut()
                .filter(|(id, _)| *id == frame.surface)
                .map(|(_, layer)| layer)
        };
        if let Some(layer) = existing.filter(|layer| layer.fits(frame)) {
            layer.update(renderer, frame);
        } else {
            let layer = renderer.layer(frame)?;
            if frame.popup {
                self.popups.insert(frame.surface, layer);
            } else {
                self.content = Some((frame.surface, layer));
            }
        }
        Ok(self.redraw(!frame.popup))
    }

    fn apply_scene(
        &mut self,
        renderer: &Renderer,
        update: &SceneUpdate,
        timing: Option<UpdateTiming>,
    ) -> bool {
        let scene = &update.scene;
        self.size = (scene.width, scene.height);
        self.content = None;
        if self
            .scene
            .as_ref()
            .is_none_or(|(surface, _)| *surface != update.surface)
        {
            self.scene = Some((update.surface, SceneLayer::default()));
        }
        if let Some((_, layer)) = &mut self.scene {
            renderer.update_scene(layer, scene);
            self.scene_presentation = timing.map(|timing| ScenePresentation {
                timing,
                commands: scene.commands.len(),
                rectangles: layer.count(),
            });
        }
        self.redraw(true)
    }

    fn redraw(&mut self, show_window: bool) -> bool {
        let revealed = show_window && !self.revealed;
        if revealed {
            self.revealed = true;
            self.window.set_visible(true);
            #[cfg(target_os = "macos")]
            self.menu_entry.sync();
        }
        self.window.request_redraw();
        revealed
    }

    fn remove_surface(&mut self, id: u32) {
        if self
            .content
            .as_ref()
            .is_some_and(|(surface, _)| *surface == id)
        {
            self.content = None;
        }
        if self
            .scene
            .as_ref()
            .is_some_and(|(surface, _)| *surface == id)
        {
            self.scene = None;
            self.scene_presentation = None;
        }
        self.popups.remove(&id);
        self.window.request_redraw();
    }
}
