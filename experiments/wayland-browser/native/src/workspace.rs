//! Native window lifecycle and the latest state received from the compositor.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use anyhow::{Context, Result};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoopProxy},
    platform::macos::{ActiveEventLoopExtMacOS, WindowAttributesExtMacOS},
    window::{Window, WindowId},
};

use crate::{
    input::WindowInput,
    layout::Layout,
    metal::{Layer, Metal, WindowSurface},
    protocol::{Frame, Update, Window as RemoteWindow},
    session::{Connection, Event},
};

pub(crate) struct Workspace {
    endpoint: String,
    proxy: EventLoopProxy<Event>,
    connection: Option<Connection>,
    metal: Option<Metal>,
    windows: BTreeMap<u32, AppWindow>,
    closed: BTreeSet<u32>,
    layout: Layout,
    awaiting_state: bool,
    failure: Option<anyhow::Error>,
}

struct AppWindow {
    window: Arc<Window>,
    surface: WindowSurface,
    input: WindowInput,
    title: String,
    size: (u32, u32),
    content: Option<(u32, Layer)>,
    popups: BTreeMap<u32, Layer>,
}

impl Workspace {
    pub(crate) fn new(endpoint: String, proxy: EventLoopProxy<Event>) -> Self {
        Self {
            endpoint,
            proxy,
            connection: None,
            metal: None,
            windows: BTreeMap::new(),
            closed: BTreeSet::new(),
            layout: Layout::load(),
            awaiting_state: true,
            failure: None,
        }
    }

    pub(crate) fn finish(self) -> Result<()> {
        self.failure.map_or(Ok(()), Err)
    }

    fn start(&mut self) -> Result<()> {
        self.metal = Some(Metal::new().context("initialize Metal")?);
        self.connection = Some(Connection::start(&self.endpoint, self.proxy.clone())?);
        Ok(())
    }

    fn apply(&mut self, event_loop: &ActiveEventLoop, update: Update) -> Result<()> {
        let metal = self.metal.as_ref().context("Metal has not started")?;
        match update {
            Update::State { windows } => self.apply_state(event_loop, windows),
            Update::ClipboardText { text } if !self.awaiting_state => {
                if let Err(error) = crate::clipboard::set_text(&text) {
                    eprintln!("Copy from Wayland to the Mac clipboard: {error:#}");
                }
                Ok(())
            }
            Update::MoveWindow { id } if !self.awaiting_state => {
                if let Some(window) = self.windows.get_mut(&id)
                    && !window.window.is_decorated()
                {
                    window.input.begin_window_drag(&window.window);
                }
                Ok(())
            }
            Update::Frame(frame) if !self.awaiting_state => {
                if let Some(window) = self.windows.get_mut(&frame.id) {
                    window.apply_frame(metal, frame)?;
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
        let metal = self.metal.as_ref().context("Metal has not started")?;
        let ids: BTreeSet<_> = state.iter().map(|window| window.id).collect();
        self.windows.retain(|id, _| ids.contains(id));
        self.closed.retain(|id| ids.contains(id));

        for (index, snapshot) in state.into_iter().enumerate() {
            if self.closed.contains(&snapshot.id) {
                continue;
            }
            if let Some(window) = self.windows.get_mut(&snapshot.id) {
                window.update(&snapshot);
            } else {
                let id = snapshot.id;
                let position = self.layout.position(event_loop, &snapshot, index);
                let window = AppWindow::new(event_loop, metal, snapshot, position)?;
                self.windows.insert(id, window);
            }
        }

        self.awaiting_state = false;
        Ok(())
    }

    fn disconnected(&mut self, reason: &str) {
        self.awaiting_state = true;
        for window in self.windows.values_mut() {
            window.input = WindowInput::default();
            window.popups.clear();
            window
                .window
                .set_title(&format!("{} · Reconnecting", window.title));
            window.window.request_redraw();
        }
        eprintln!("Wayland session disconnected: {reason}");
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
        let event = if window.input.closes_window(&event) {
            WindowEvent::CloseRequested
        } else {
            event
        };
        match event {
            WindowEvent::CloseRequested => {
                if let Some(connection) = &self.connection {
                    window.input.blur(id, connection);
                }
                self.layout.remember(id, &window.window);
                self.windows.remove(&id);
                self.closed.insert(id);
                if self.windows.is_empty() {
                    event_loop.exit();
                }
            }
            WindowEvent::Moved(_) => self.layout.remember(id, &window.window),
            WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Occluded(false) => {
                window.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let metal = self.metal.as_ref().context("Metal has not started")?;
                let content = window.content.iter().map(|(_, layer)| layer);
                window
                    .surface
                    .draw(metal, window.size, content.chain(window.popups.values()))?;
            }
            event if !self.awaiting_state => {
                if let Some(connection) = &self.connection {
                    window
                        .input
                        .handle(id, connection, &window.window, window.size, event);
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
        event_loop.set_allows_automatic_window_tabbing(false);
        if let Err(error) = self.start() {
            self.stop_with(event_loop, error);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        match event {
            Event::Update(update) => {
                if let Err(error) = self.apply(event_loop, update) {
                    self.stop_with(event_loop, error);
                }
            }
            Event::Disconnected(reason) => self.disconnected(&reason),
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

impl AppWindow {
    fn new(
        event_loop: &ActiveEventLoop,
        metal: &Metal,
        snapshot: RemoteWindow,
        position: winit::dpi::PhysicalPosition<i32>,
    ) -> Result<Self> {
        let size = (snapshot.width, snapshot.height);
        let attributes = Window::default_attributes()
            .with_title(&snapshot.title)
            .with_inner_size(LogicalSize::new(size.0, size.1))
            .with_position(position)
            .with_resizable(false)
            .with_decorations(!snapshot.client_decorated)
            .with_accepts_first_mouse(true)
            .with_visible(false);
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .context("create AppKit window")?,
        );
        // AppKit's constructor positions the content rect. Restore the saved frame origin.
        window.set_outer_position(position);
        let surface = metal.window(Arc::clone(&window))?;
        Ok(Self {
            window,
            surface,
            input: WindowInput::default(),
            title: snapshot.title,
            size,
            content: None,
            popups: BTreeMap::new(),
        })
    }

    fn update(&mut self, snapshot: &RemoteWindow) {
        self.title.clone_from(&snapshot.title);
        self.window.set_title(&self.title);
        let decorated = !snapshot.client_decorated;
        let decorations_changed = self.window.is_decorated() != decorated;
        let restore_position = if decorations_changed {
            let position = self.window.outer_position().ok();
            self.window.set_decorations(decorated);
            position
        } else {
            None
        };
        let size = (snapshot.width, snapshot.height);
        if self.size != size || decorations_changed {
            self.size = size;
            let _ = self
                .window
                .request_inner_size(LogicalSize::new(size.0, size.1));
        }
        if let Some(position) = restore_position {
            self.window.set_outer_position(position);
        }
    }

    fn apply_frame(&mut self, metal: &Metal, frame: Frame) -> Result<()> {
        let layer = metal.upload(frame.x, frame.y, frame.width, frame.height, &frame.rgba)?;
        if frame.popup {
            self.popups.insert(frame.surface, layer);
        } else {
            self.content = Some((frame.surface, layer));
            if self.window.is_visible() != Some(true) {
                self.window.set_visible(true);
            }
        }
        self.window.request_redraw();
        Ok(())
    }

    fn remove_surface(&mut self, id: u32) {
        if self
            .content
            .as_ref()
            .is_some_and(|(surface, _)| *surface == id)
        {
            self.content = None;
        }
        self.popups.remove(&id);
        self.window.request_redraw();
    }
}
