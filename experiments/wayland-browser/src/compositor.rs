mod chrome;
mod clipboard;
pub(crate) use clipboard::MAX_CLIPBOARD_BYTES;
mod encode;
mod render;
mod scene;

pub(crate) use encode::unpremultiply;

use std::{
    collections::{BTreeMap, HashSet},
    env, io,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use smithay::{
    backend::renderer::{pixman::PixmanRenderer, utils::on_commit_buffer_handler},
    delegate_compositor, delegate_fractional_scale, delegate_output, delegate_seat, delegate_shm,
    delegate_viewporter, delegate_xdg_decoration, delegate_xdg_shell,
    desktop::{
        WindowSurfaceType,
        utils::{bbox_from_surface_tree, under_from_surface_tree},
    },
    input::{Seat, SeatHandler, SeatState, pointer::CursorImageStatus},
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
        wayland_server::{
            Client, Display, DisplayHandle, ListeningSocket, Resource,
            backend::{ClientData, ObjectId},
            protocol::{wl_buffer::WlBuffer, wl_seat::WlSeat, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Point, Rectangle, Serial, Transform},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent,
            send_surface_state, with_states,
        },
        fractional_scale::{
            FractionalScaleHandler, FractionalScaleManagerState, with_fractional_scale,
        },
        output::OutputHandler,
        shell::xdg::{
            PopupSurface, PositionerState, SurfaceCachedState, ToplevelSurface,
            XdgPopupSurfaceData, XdgShellHandler, XdgShellState, XdgToplevelSurfaceData,
            decoration::{XdgDecorationHandler, XdgDecorationState},
        },
        shm::{ShmHandler, ShmState},
        viewporter::ViewporterState,
    },
};
use subtract_scene::MAX_SURFACE_SIZE;
use tokio::sync::{oneshot, watch};

use crate::{
    apps::{self, AppLauncher, RemoteApp},
    controls::ControlReceiver,
    input::BrowserSeat,
    session::{ClipboardText, Snapshot, WindowMove},
    trace,
};

const FRAME_CALLBACK_INTERVAL: Duration = Duration::from_millis(8);

pub(crate) struct Desktop {
    compositor: CompositorState,
    shm: ShmState,
    shell: XdgShellState,
    seats: SeatState<Self>,
    output: Output,
    _viewporter: ViewporterState,
    _fractional_scale: FractionalScaleManagerState,
    _decorations: XdgDecorationState,
    clipboard: clipboard::Clipboard,
    native_controller: Option<u64>,
    pending_move: Option<WindowMove>,
    app_launcher: Option<AppLauncher>,
    pub(crate) seat: Seat<Self>,
    windows: BTreeMap<u32, ToplevelSurface>,
    popups: BTreeMap<u32, PopupSurface>,
    dirty: HashSet<ObjectId>,
    trace: trace::Wayland,
    layout_changed: bool,
    scene_only: bool,
    raster_scale: u8,
    server_decorations: bool,
    chrome: chrome::Chrome,
    next_id: u32,
}

#[derive(Default)]
struct AppClient(CompositorClientState);

impl ClientData for AppClient {}
impl OutputHandler for Desktop {}
impl BufferHandler for Desktop {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}

impl ShmHandler for Desktop {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

impl FractionalScaleHandler for Desktop {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        // Firefox uses a viewport for its content subsurface even at an integer scale.
        with_states(&surface, |states| {
            with_fractional_scale(states, |state| {
                state.set_preferred_scale(f64::from(self.raster_scale));
            });
        });
    }
}

impl CompositorHandler for Desktop {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client
            .get_data::<AppClient>()
            .expect("every client has compositor state")
            .0
    }

    fn commit(&mut self, surface: &WlSurface) {
        let received = trace::active().then(Instant::now);
        on_commit_buffer_handler::<Self>(surface);
        scene::commit(surface);
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        self.output.enter(surface);
        if self.raster_scale == 2 {
            with_states(surface, |states| {
                send_surface_state(surface, states, 2, Transform::Normal);
            });
        }
        let root = root.id();
        if let Some(received) = received {
            self.trace.committed(root.clone(), received);
        }
        self.dirty.insert(root);
    }
}

impl SeatHandler for Desktop {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }
    fn focus_changed(&mut self, seat: &Seat<Self>, surface: Option<&WlSurface>) {
        self.clipboard.focus(seat, surface);
    }
    fn cursor_image(&mut self, _: &Seat<Self>, _: CursorImageStatus) {}
}

impl XdgShellHandler for Desktop {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.shell
    }

    fn new_toplevel(&mut self, toplevel: ToplevelSurface) {
        toplevel.send_configure();
        let id = self.allocate_id();
        self.windows.insert(id, toplevel);
        self.layout_changed = true;
    }

    fn new_popup(&mut self, popup: PopupSurface, positioner: PositionerState) {
        let geometry = self.popup_geometry(&popup, positioner);
        popup.with_pending_state(|pending| pending.geometry = geometry);
        if popup.send_configure().is_ok() {
            let id = self.allocate_id();
            self.popups.insert(id, popup);
            self.layout_changed = true;
        }
    }

    fn move_request(&mut self, toplevel: ToplevelSurface, seat: WlSeat, serial: Serial) {
        let Some(controller) = self.native_controller else {
            return;
        };
        if Seat::<Self>::from_resource(&seat).as_ref() != Some(&self.seat)
            || !self
                .seat
                .get_pointer()
                .is_some_and(|pointer| pointer.has_grab(serial))
        {
            return;
        }
        if let Some((&id, _)) = self.windows.iter().find(|(_, window)| **window == toplevel) {
            self.pending_move = Some(WindowMove { controller, id });
        }
    }

    fn grab(&mut self, _: PopupSurface, _: WlSeat, _: Serial) {
        // Button routing and click-outside dismissal are handled by the browser seat.
    }

    fn reposition_request(&mut self, popup: PopupSurface, positioner: PositionerState, token: u32) {
        let geometry = self.popup_geometry(&popup, positioner);
        popup.with_pending_state(|pending| pending.geometry = geometry);
        popup.send_repositioned(token);
    }

    fn title_changed(&mut self, _: ToplevelSurface) {
        self.layout_changed = true;
    }

    fn app_id_changed(&mut self, toplevel: ToplevelSurface) {
        self.layout_changed = true;
        self.dirty.insert(toplevel.wl_surface().id());
    }

    fn toplevel_destroyed(&mut self, toplevel: ToplevelSurface) {
        self.trace.forget(&toplevel.wl_surface().id());
        self.windows
            .retain(|_, item| item.wl_surface() != toplevel.wl_surface());
        self.layout_changed = true;
    }

    fn popup_destroyed(&mut self, popup: PopupSurface) {
        self.trace.forget(&popup.wl_surface().id());
        self.popups
            .retain(|_, item| item.wl_surface() != popup.wl_surface());
        self.layout_changed = true;
    }
}

impl XdgDecorationHandler for Desktop {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        configure_decoration(toplevel, DecorationMode::ServerSide);
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, mode: DecorationMode) {
        let mode = if self.server_decorations {
            DecorationMode::ServerSide
        } else {
            mode
        };
        configure_decoration(toplevel, mode);
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        configure_decoration(toplevel, DecorationMode::ServerSide);
    }
}

fn configure_decoration(toplevel: ToplevelSurface, mode: DecorationMode) {
    toplevel.with_pending_state(|state| state.decoration_mode = Some(mode));
    toplevel.send_pending_configure();
}

delegate_compositor!(Desktop);
delegate_fractional_scale!(Desktop);
delegate_output!(Desktop);
delegate_seat!(Desktop);
delegate_shm!(Desktop);
delegate_viewporter!(Desktop);
delegate_xdg_shell!(Desktop);
delegate_xdg_decoration!(Desktop);

#[derive(Clone)]
struct Layer {
    window: u32,
    id: u32,
    surface: WlSurface,
    origin: Point<i32, Logical>,
    popup: bool,
    client_decorated: bool,
}

impl Layer {
    fn bounds(&self) -> Option<Rectangle<i32, Logical>> {
        let bounds = bbox_from_surface_tree(&self.surface, self.origin);
        if let Some(mut geometry) = window_geometry(&self.surface) {
            geometry.loc += self.origin;
            bounds.intersection(geometry)
        } else {
            Some(bounds)
        }
    }
}

impl Desktop {
    fn new(
        display: &DisplayHandle,
        scene_only: bool,
        runtime: &Path,
        socket: &Path,
    ) -> Result<Self> {
        let raster_scale = if env::var_os("SUBTRACT_RASTER_SCALE").is_some_and(|value| value == "2")
        {
            2
        } else {
            1
        };
        let scale = i32::from(raster_scale);
        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(display, "browser");
        seat.add_keyboard(Default::default(), 200, 25)
            .context("initialize Wayland keyboard")?;
        seat.add_pointer();

        let output = Output::new(
            "Browser".into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Subtract".into(),
                model: "Wayland browser".into(),
            },
        );
        let mode = Mode {
            size: (1280 * scale, 800 * scale).into(),
            refresh: 60_000,
        };
        output.create_global::<Self>(display);
        output.change_current_state(
            Some(mode),
            None,
            Some(Scale::Integer(scale)),
            Some((0, 0).into()),
        );
        output.set_preferred(mode);
        scene::register(display);

        Ok(Self {
            compositor: if raster_scale == 2 {
                CompositorState::new_v6::<Self>(display)
            } else {
                CompositorState::new::<Self>(display)
            },
            shm: ShmState::new::<Self>(display, vec![]),
            shell: XdgShellState::new::<Self>(display),
            _viewporter: ViewporterState::new::<Self>(display),
            _fractional_scale: FractionalScaleManagerState::new::<Self>(display),
            _decorations: XdgDecorationState::new::<Self>(display),
            clipboard: clipboard::Clipboard::new(display),
            native_controller: None,
            pending_move: None,
            app_launcher: AppLauncher::new(runtime, socket),
            seats,
            output,
            seat,
            windows: BTreeMap::new(),
            popups: BTreeMap::new(),
            dirty: HashSet::new(),
            trace: trace::Wayland::default(),
            layout_changed: false,
            scene_only,
            raster_scale,
            server_decorations: env::var_os("SUBTRACT_SERVER_DECORATIONS")
                .is_some_and(|value| value == "1"),
            chrome: chrome::Chrome::load()?,
            next_id: 1,
        })
    }

    pub(crate) fn close_window(&self, id: u32) {
        if let Some(window) = self.windows.get(&id) {
            window.send_close();
        }
    }

    pub(crate) fn launch_app(&mut self, app: RemoteApp) -> Option<u32> {
        self.native_controller?;
        let launcher = self.app_launcher.as_mut()?;
        let existing = self.windows.iter().find_map(|(&id, toplevel)| {
            (toplevel.alive()
                && with_app_id(toplevel.wl_surface(), |app_id| {
                    app_id.is_some_and(|app_id| app.matches(app_id))
                }))
            .then_some(id)
        });
        if existing.is_none()
            && let Err(error) = launcher.launch(app)
        {
            eprintln!("Launch remote app {app:?}: {error:#}");
        }
        existing
    }

    pub(crate) fn set_native_controller(&mut self, controller: Option<u64>) {
        self.native_controller = controller;
        self.pending_move = None;
        self.trace.reset();
        self.clipboard.controller(&self.seat, controller);
    }

    pub(crate) fn trace_scroll(
        &mut self,
        window: u32,
        connection: u64,
        input: u64,
        at: Instant,
        delta_y: f64,
    ) {
        if trace::active()
            && let Some(toplevel) = self.windows.get(&window)
        {
            self.trace.scroll(
                toplevel.wl_surface().id(),
                connection,
                window,
                input,
                at,
                delta_y,
            );
        }
    }

    pub(crate) fn clipboard_uses_shift(&self, id: u32) -> Option<bool> {
        self.native_controller?;
        let surface = self.window_surface(id)?;
        Some(with_app_id(&surface, |app_id| {
            matches!(
                app_id,
                Some("com.system76.CosmicTerm" | "com.subtractos.OhMyPi" | "foot")
            )
        }))
    }

    pub(crate) fn install_clipboard(&mut self, text: String) {
        self.clipboard.install_host_text(&self.seat, text);
    }

    fn allocate_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn layers(&self) -> Vec<Layer> {
        let mut layers = Vec::with_capacity(self.windows.len() + self.popups.len());
        for (&id, window) in &self.windows {
            if window.alive() {
                layers.push(Layer {
                    window: id,
                    id,
                    surface: window.wl_surface().clone(),
                    origin: Point::from((0, 0)) - window_geometry_offset(window.wl_surface()),
                    popup: false,
                    client_decorated: client_decorated(window),
                });
            }
        }
        // A popup can only be parented to a toplevel or a previously created popup.
        for (&id, popup) in &self.popups {
            if !popup.alive() {
                continue;
            }
            let Some(parent_surface) = popup.get_parent_surface() else {
                continue;
            };
            let Some(parent) = layers.iter().find(|item| item.surface == parent_surface) else {
                continue;
            };
            let surface = popup.wl_surface().clone();
            let position = with_states(&surface, |states| {
                states
                    .data_map
                    .get::<XdgPopupSurfaceData>()
                    .and_then(|data| data.lock().ok())
                    .map_or_else(|| (0, 0).into(), |data| data.current.geometry.loc)
            });
            let origin = parent.origin + window_geometry_offset(&parent.surface) + position
                - window_geometry_offset(&surface);
            layers.push(Layer {
                window: parent.window,
                id,
                surface,
                origin,
                popup: true,
                client_decorated: false,
            });
        }
        layers
    }

    fn popup_geometry(
        &self,
        popup: &PopupSurface,
        positioner: PositionerState,
    ) -> Rectangle<i32, Logical> {
        let Some(parent) = popup.get_parent_surface() else {
            return positioner.get_geometry();
        };
        let layers = self.layers();
        let Some(parent) = layers.iter().find(|layer| layer.surface == parent) else {
            return positioner.get_geometry();
        };
        let Some(mut viewport) = layers
            .iter()
            .find(|layer| layer.id == parent.window)
            .and_then(Layer::bounds)
        else {
            return positioner.get_geometry();
        };
        viewport.loc = viewport.loc - parent.origin - window_geometry_offset(&parent.surface);
        positioner.get_unconstrained_geometry(viewport)
    }

    pub(crate) fn hit(
        &self,
        id: u32,
        at: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.layers()
            .into_iter()
            .rev()
            .filter(|layer| layer.window == id)
            .find_map(|layer| {
                let bounds = layer.bounds()?;
                let pixel = at.to_i32_floor();
                if !bounds.contains(pixel)
                    || (!layer.popup
                        && with_app_id(&layer.surface, |app_id| {
                            self.chrome
                                .regions(app_id, bounds.size)
                                .any(|region| region.contains(pixel - bounds.loc))
                        }))
                {
                    return None;
                }
                under_from_surface_tree(&layer.surface, at, layer.origin, WindowSurfaceType::ALL)
                    .map(|(surface, loc)| (surface, loc.to_f64()))
            })
    }

    pub(crate) fn window_surface(&self, id: u32) -> Option<WlSurface> {
        self.windows
            .get(&id)
            .filter(|surface| surface.alive())
            .map(|top| top.wl_surface().clone())
    }

    pub(crate) fn resize_window(&self, id: u32, width: u32, height: u32) {
        if !(1..=MAX_SURFACE_SIZE).contains(&width) || !(1..=MAX_SURFACE_SIZE).contains(&height) {
            return;
        }
        let Some(toplevel) = self.windows.get(&id).filter(|top| top.alive()) else {
            return;
        };
        if let Some((horizontal, vertical)) = resize_limits(toplevel.wl_surface()) {
            let size = (
                (width as i32).clamp(horizontal.0, horizontal.1),
                (height as i32).clamp(vertical.0, vertical.1),
            );
            toplevel.with_pending_state(|state| state.size = Some(size.into()));
            toplevel.send_pending_configure();
        }
    }

    pub(crate) fn dismiss_popups(&self, id: u32, at: Point<f64, Logical>) {
        let layers = self.layers();
        let inside = layers.iter().any(|layer| {
            layer.popup
                && layer.window == id
                && under_from_surface_tree(&layer.surface, at, layer.origin, WindowSurfaceType::ALL)
                    .is_some()
        });
        if !inside {
            self.close_popups();
        }
    }

    pub(crate) fn close_popups(&self) {
        for popup in self.popups.values().rev().filter(|popup| popup.alive()) {
            popup.send_popup_done();
        }
    }
}

type AxisLimits = (i32, i32);

fn resize_limits(surface: &WlSurface) -> Option<(AxisLimits, AxisLimits)> {
    with_states(surface, |states| {
        let mut cached_state = states.cached_state.get::<SurfaceCachedState>();
        let state = cached_state.current();
        let horizontal = axis_limits(state.min_size.w, state.max_size.w)?;
        let vertical = axis_limits(state.min_size.h, state.max_size.h)?;
        (horizontal.0 != horizontal.1 || vertical.0 != vertical.1).then_some((horizontal, vertical))
    })
}

fn axis_limits(minimum: i32, maximum: i32) -> Option<AxisLimits> {
    let maximum_surface = MAX_SURFACE_SIZE as i32;
    let minimum = minimum.max(1);
    let maximum = if maximum == 0 {
        maximum_surface
    } else {
        maximum.min(maximum_surface)
    };
    (minimum <= maximum).then_some((minimum, maximum))
}

fn window_geometry_offset(surface: &WlSurface) -> Point<i32, Logical> {
    window_geometry(surface).map_or_else(|| (0, 0).into(), |geometry| geometry.loc)
}

fn window_geometry(surface: &WlSurface) -> Option<Rectangle<i32, Logical>> {
    with_states(surface, |states| {
        states
            .cached_state
            .get::<SurfaceCachedState>()
            .current()
            .geometry
    })
}

fn client_decorated(window: &ToplevelSurface) -> bool {
    let surface = window.wl_surface();
    match window.current_state().decoration_mode {
        Some(DecorationMode::ClientSide) => true,
        Some(_) => false,
        None => window_geometry(surface)
            .is_some_and(|geometry| geometry != bbox_from_surface_tree(surface, (0, 0))),
    }
}

fn window_identity(surface: &WlSurface) -> (String, Option<String>) {
    with_states(surface, |states| {
        let data = states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().ok());
        let title = data
            .as_ref()
            .and_then(|data| data.title.clone())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "Wayland app".into());
        let app_id = data
            .and_then(|data| data.app_id.clone())
            .filter(|id| !id.is_empty() && id.len() <= 256);
        (title, app_id)
    })
}

fn with_app_id<R>(surface: &WlSurface, read: impl FnOnce(Option<&str>) -> R) -> R {
    with_states(surface, |states| {
        let data = states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().ok());
        read(data.as_ref().and_then(|data| data.app_id.as_deref()))
    })
}

pub(crate) fn run(
    updates: watch::Sender<Snapshot>,
    mut inputs: ControlReceiver,
    ready: oneshot::Sender<()>,
) -> Result<()> {
    let runtime = tempfile::tempdir().context("create private Wayland runtime directory")?;
    let socket = runtime.path().join("wayland-0");
    let listener = ListeningSocket::bind_absolute(socket.clone()).context("bind Wayland socket")?;
    let mut display = Display::<Desktop>::new().context("initialize Wayland display")?;
    let mut handle = display.handle();
    let scene_only = env_flag("WAYLAND_BROWSER_SCENE_ONLY");
    let mut desktop = Desktop::new(&handle, scene_only, runtime.path(), &socket)?;
    let mut renderer = PixmanRenderer::new().context("initialize Pixman renderer")?;
    let mut apps = apps::launch(
        runtime.path(),
        &socket,
        scene_only || env_flag("WAYLAND_BROWSER_SCENE"),
    )?;
    let captures = encode::start(updates)?;
    eprintln!("Wayland socket {}", socket.display());

    let _ = ready.send(());
    let started = Instant::now();
    let mut next_frame_callback = started;
    let mut snapshot = encode::RawSnapshot::default();
    let mut seat = BrowserSeat::default();
    while !inputs.queue.is_closed() && !captures.is_closed() {
        // Drain the wake pipe before the queue so concurrently arriving input can wake the next poll.
        inputs.clear_wake().context("drain compositor wake pipe")?;
        accept_clients(&listener, &mut handle)?;
        display.dispatch_clients(&mut desktop)?;
        let time = started.elapsed().as_millis() as u32;
        for input in std::iter::from_fn(|| inputs.queue.try_recv().ok()).take(256) {
            seat.handle(&mut desktop, input, time);
        }
        display.flush_clients()?;
        desktop.trace.flushed();
        for app in &mut apps {
            app.poll()?;
        }
        let mut changed = render::refresh(&mut desktop, &mut renderer, &mut snapshot);
        if let Some(launcher) = &mut desktop.app_launcher {
            if changed {
                for app_id in snapshot
                    .windows
                    .iter()
                    .filter_map(|app| app.app_id.as_deref())
                {
                    launcher.mapped(app_id);
                }
            }
            launcher.poll();
        }
        if let Some((controller, text)) = desktop.clipboard.take() {
            snapshot.clipboard = Some(Arc::new(ClipboardText { controller, text }));
            changed = true;
        }
        if let Some(movement) = desktop.pending_move.take() {
            snapshot.move_window = Some(Arc::new(movement));
            changed = true;
        }
        if changed {
            captures.send_replace(snapshot.clone());
        }
        let now = Instant::now();
        if now >= next_frame_callback {
            for layer in desktop.layers() {
                render::send_callbacks(&layer.surface, time);
            }
            next_frame_callback = now + FRAME_CALLBACK_INTERVAL;
        }
        display.flush_clients()?;
        inputs
            .wait(
                &display,
                &listener,
                next_frame_callback.saturating_duration_since(Instant::now()),
            )
            .context("wait for Wayland or client input")?;
    }
    Ok(())
}

fn accept_clients(listener: &ListeningSocket, display: &mut DisplayHandle) -> io::Result<()> {
    while let Some(stream) = listener.accept()? {
        display.insert_client(stream, Arc::new(AppClient::default()))?;
    }
    Ok(())
}

fn env_flag(name: &str) -> bool {
    env::var_os(name).is_some_and(|value| value == "1")
}
