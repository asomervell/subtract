mod render;

use std::{
    collections::{BTreeMap, HashSet},
    env, io,
    process::{Child, Command},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use smithay::{
    backend::renderer::{pixman::PixmanRenderer, utils::on_commit_buffer_handler},
    delegate_compositor, delegate_output, delegate_seat, delegate_shm, delegate_xdg_shell,
    desktop::{
        WindowSurfaceType,
        utils::{bbox_from_surface_tree, under_from_surface_tree},
    },
    input::{Seat, SeatHandler, SeatState, pointer::CursorImageStatus},
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::wayland_server::{
        Client, Display, DisplayHandle, ListeningSocket, Resource,
        backend::{ClientData, ObjectId},
        protocol::{wl_buffer::WlBuffer, wl_seat::WlSeat, wl_surface::WlSurface},
    },
    utils::{Logical, Point, Serial},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent, with_states,
        },
        output::OutputHandler,
        shell::xdg::{
            PopupSurface, PositionerState, SurfaceCachedState, ToplevelSurface,
            XdgPopupSurfaceData, XdgShellHandler, XdgShellState, XdgToplevelSurfaceData,
        },
        shm::{ShmHandler, ShmState},
    },
};
use tokio::sync::{mpsc, oneshot, watch};

use crate::{
    input::BrowserSeat,
    session::{Control, Snapshot},
};

pub(crate) struct Desktop {
    compositor: CompositorState,
    shm: ShmState,
    shell: XdgShellState,
    seats: SeatState<Self>,
    output: Output,
    pub(crate) seat: Seat<Self>,
    windows: BTreeMap<u32, ToplevelSurface>,
    popups: BTreeMap<u32, PopupSurface>,
    dirty: HashSet<ObjectId>,
    layout_changed: bool,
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
        on_commit_buffer_handler::<Self>(surface);
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        self.output.enter(surface);
        self.dirty.insert(root.id());
    }
}

impl SeatHandler for Desktop {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }
    fn focus_changed(&mut self, _: &Seat<Self>, _: Option<&WlSurface>) {}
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
        popup.with_pending_state(|pending| pending.geometry = positioner.get_geometry());
        if popup.send_configure().is_ok() {
            let id = self.allocate_id();
            self.popups.insert(id, popup);
            self.layout_changed = true;
        }
    }

    fn grab(&mut self, _: PopupSurface, _: WlSeat, _: Serial) {
        // Button routing and click-outside dismissal are handled by the browser seat.
    }

    fn reposition_request(&mut self, popup: PopupSurface, positioner: PositionerState, token: u32) {
        popup.with_pending_state(|pending| pending.geometry = positioner.get_geometry());
        popup.send_repositioned(token);
    }

    fn title_changed(&mut self, _: ToplevelSurface) {
        self.layout_changed = true;
    }

    fn toplevel_destroyed(&mut self, toplevel: ToplevelSurface) {
        self.windows
            .retain(|_, item| item.wl_surface() != toplevel.wl_surface());
        self.layout_changed = true;
    }

    fn popup_destroyed(&mut self, popup: PopupSurface) {
        self.popups
            .retain(|_, item| item.wl_surface() != popup.wl_surface());
        self.layout_changed = true;
    }
}

delegate_compositor!(Desktop);
delegate_output!(Desktop);
delegate_seat!(Desktop);
delegate_shm!(Desktop);
delegate_xdg_shell!(Desktop);

#[derive(Clone)]
struct Layer {
    window: u32,
    id: u32,
    surface: WlSurface,
    origin: Point<i32, Logical>,
    popup: bool,
}

impl Desktop {
    fn new(display: &DisplayHandle) -> Result<Self> {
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
            size: (1280, 800).into(),
            refresh: 60_000,
        };
        output.create_global::<Self>(display);
        output.change_current_state(Some(mode), None, None, Some((0, 0).into()));
        output.set_preferred(mode);

        Ok(Self {
            compositor: CompositorState::new::<Self>(display),
            shm: ShmState::new::<Self>(display, vec![]),
            shell: XdgShellState::new::<Self>(display),
            seats,
            output,
            seat,
            windows: BTreeMap::new(),
            popups: BTreeMap::new(),
            dirty: HashSet::new(),
            layout_changed: false,
            next_id: 1,
        })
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
                    origin: (0, 0).into(),
                    popup: false,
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
            });
        }
        layers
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

fn window_geometry_offset(surface: &WlSurface) -> Point<i32, Logical> {
    with_states(surface, |states| {
        states
            .cached_state
            .get::<SurfaceCachedState>()
            .current()
            .geometry
            .map_or_else(|| (0, 0).into(), |geometry| geometry.loc)
    })
}

fn title(surface: &WlSurface) -> String {
    with_states(surface, |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().ok())
            .and_then(|data| data.title.clone())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "Wayland app".into())
    })
}

pub(crate) fn run(
    updates: watch::Sender<Snapshot>,
    mut inputs: mpsc::Receiver<Control>,
    ready: oneshot::Sender<()>,
) -> Result<()> {
    let runtime = tempfile::tempdir().context("create private Wayland runtime directory")?;
    let socket = runtime.path().join("wayland-0");
    let listener = ListeningSocket::bind_absolute(socket.clone()).context("bind Wayland socket")?;
    let mut display = Display::<Desktop>::new().context("initialize Wayland display")?;
    let mut handle = display.handle();
    let mut desktop = Desktop::new(&handle)?;
    let mut renderer = PixmanRenderer::new().context("initialize Pixman renderer")?;
    let mut apps = launch_demos(runtime.path(), &socket)?;
    eprintln!("Wayland socket {}", socket.display());

    let _ = ready.send(());
    let started = Instant::now();
    let mut snapshot = Snapshot::default();
    let mut seat = BrowserSeat::default();
    while !inputs.is_closed() {
        accept_clients(&listener, &mut handle)?;
        display.dispatch_clients(&mut desktop)?;
        let time = started.elapsed().as_millis() as u32;
        for input in std::iter::from_fn(|| inputs.try_recv().ok()).take(256) {
            seat.handle(&mut desktop, input, time);
        }
        for app in &mut apps {
            if let Some(status) = app.0.try_wait().context("poll Wayland demo process")?
                && !status.success()
            {
                return Err(anyhow::anyhow!("Wayland demo exited with {status}"));
            }
        }
        if render::refresh(&mut desktop, &mut renderer, &mut snapshot) {
            updates.send_replace(snapshot.clone());
        }
        for layer in desktop.layers() {
            render::send_callbacks(&layer.surface, time);
        }
        display.flush_clients()?;
        thread::sleep(Duration::from_millis(8));
    }
    Ok(())
}

fn accept_clients(listener: &ListeningSocket, display: &mut DisplayHandle) -> io::Result<()> {
    while let Some(stream) = listener.accept()? {
        display.insert_client(stream, Arc::new(AppClient::default()))?;
    }
    Ok(())
}

struct DemoProcess(Child);

impl Drop for DemoProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn launch_demos(runtime: &std::path::Path, socket: &std::path::Path) -> Result<Vec<DemoProcess>> {
    let program = env::var_os("WAYLAND_BROWSER_DEMO").unwrap_or_else(|| "wayland-demo".into());
    ensure!(
        !program.is_empty(),
        "WAYLAND_BROWSER_DEMO must name an executable"
    );
    ["notes", "reference"]
        .into_iter()
        .map(|name| {
            let process = Command::new(&program)
                .arg(name)
                .env("XDG_RUNTIME_DIR", runtime)
                .env("WAYLAND_DISPLAY", socket)
                .env("XDG_SESSION_TYPE", "wayland")
                .env_remove("DISPLAY")
                .spawn()
                .with_context(|| format!("launch {name} Wayland demo"))?;
            Ok(DemoProcess(process))
        })
        .collect()
}
