mod editor;
mod editor_file;
mod editor_surface;
mod pixels;

use std::error::Error;

use editor_surface::{EditorSurface, RasterFrame};
use pixels::{ADD_BUTTON, MENU_BUTTON, POPUP_SIZE, WINDOW_SIZE, WindowKind};
use subtract_scene::{MAX_SURFACE_SIZE, SCENE_EDITOR_APP_ID};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat,
        wl_shm, wl_shm_pool, wl_surface,
    },
};
use wayland_protocols::xdg::shell::client::{
    xdg_popup, xdg_positioner, xdg_surface, xdg_toplevel, xdg_wm_base,
};

#[derive(Clone, Copy)]
enum SurfaceRole {
    Main,
    Menu,
}

struct Popup {
    surface: wl_surface::WlSurface,
    shell_surface: xdg_surface::XdgSurface,
    role: xdg_popup::XdgPopup,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Add,
    ToggleMenu,
    AddFromMenu,
}

enum App {
    Sample { kind: WindowKind, count: u32 },
    Editor(Box<EditorSurface>),
}

struct Demo {
    app: App,
    compositor: wl_compositor::WlCompositor,
    shm: wl_shm::WlShm,
    shell: xdg_wm_base::XdgWmBase,
    surface: wl_surface::WlSurface,
    shell_surface: xdg_surface::XdgSurface,
    popup: Option<Popup>,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer_surface: Option<wl_surface::WlSurface>,
    pointer_position: (f64, f64),
    pressed_action: Option<Action>,
    running: bool,
    render_error: Option<std::io::Error>,
}

fn main() -> Result<(), Box<dyn Error>> {
    let sample = match std::env::args().nth(1).as_deref() {
        Some("notes") => Some(WindowKind::Notes),
        Some("reference") => Some(WindowKind::Reference),
        Some("scene-editor") => None,
        _ => return Err("usage: wayland-demo notes|reference|scene-editor".into()),
    };
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Demo>(&connection)?;
    let qh = queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(&qh, 1..=4, ())?;
    let shm = globals.bind(&qh, 1..=1, ())?;
    let shell: xdg_wm_base::XdgWmBase = globals.bind(&qh, 1..=1, ())?;
    let _seat: wl_seat::WlSeat = globals.bind(&qh, 1..=7, ())?;
    let surface = compositor.create_surface(&qh, ());
    let shell_surface = shell.get_xdg_surface(&surface, &qh, SurfaceRole::Main);
    let toplevel = shell_surface.get_toplevel(&qh, ());
    let app = if let Some(kind) = sample {
        let (width, height) = WINDOW_SIZE;
        toplevel.set_title(kind.title().into());
        toplevel.set_app_id(kind.app_id().into());
        toplevel.set_min_size(width, height);
        toplevel.set_max_size(width, height);
        App::Sample { kind, count: 0 }
    } else {
        toplevel.set_title("Editor".into());
        toplevel.set_app_id(SCENE_EDITOR_APP_ID.into());
        toplevel.set_min_size(editor::MIN_SIZE.0, editor::MIN_SIZE.1);
        let max_size = MAX_SURFACE_SIZE as i32;
        toplevel.set_max_size(max_size, max_size);
        App::Editor(Box::new(EditorSurface::new(
            &globals, &qh, &surface, toplevel,
        )?))
    };
    surface.commit();

    let mut demo = Demo {
        app,
        compositor,
        shm,
        shell,
        surface,
        shell_surface,
        popup: None,
        pointer: None,
        keyboard: None,
        pointer_surface: None,
        pointer_position: (0.0, 0.0),
        pressed_action: None,
        running: true,
        render_error: None,
    };
    while demo.running {
        queue.blocking_dispatch(&mut demo)?;
    }
    match demo.render_error {
        Some(error) => Err(error.into()),
        None => Ok(()),
    }
}

impl Demo {
    fn redraw(&mut self, role: SurfaceRole, qh: &QueueHandle<Self>) {
        let result = match role {
            SurfaceRole::Main => match &mut self.app {
                App::Sample { kind, count } => {
                    pixels::window(*kind, *count).commit(&self.shm, &self.surface, qh)
                }
                App::Editor(editor) => editor.redraw(&self.shm, &self.surface, qh),
            },
            SurfaceRole::Menu => match &self.popup {
                Some(popup) => pixels::popup().commit(&self.shm, &popup.surface, qh),
                None => return,
            },
        };
        if let Err(error) = result {
            self.render_error = Some(error);
            self.running = false;
        }
    }

    fn open_menu(&mut self, qh: &QueueHandle<Self>) {
        let (width, height) = POPUP_SIZE;
        let positioner = self.shell.create_positioner(qh, ());
        positioner.set_size(width, height);
        positioner.set_anchor_rect(216, 30, 120, 35);
        positioner.set_anchor(xdg_positioner::Anchor::BottomRight);
        positioner.set_gravity(xdg_positioner::Gravity::BottomLeft);

        let surface = self.compositor.create_surface(qh, ());
        let shell_surface = self.shell.get_xdg_surface(&surface, qh, SurfaceRole::Menu);
        let role = shell_surface.get_popup(Some(&self.shell_surface), &positioner, qh, ());
        positioner.destroy();
        surface.commit();
        self.popup = Some(Popup {
            surface,
            shell_surface,
            role,
        });
    }

    fn close_menu(&mut self) {
        if let Some(popup) = self.popup.take() {
            popup.role.destroy();
            popup.shell_surface.destroy();
            popup.surface.destroy();
        }
    }

    fn hovered_action(&self) -> Option<Action> {
        let App::Sample { kind, .. } = self.app else {
            return None;
        };
        let surface = self.pointer_surface.as_ref()?;
        if self
            .popup
            .as_ref()
            .is_some_and(|popup| &popup.surface == surface)
        {
            return Some(Action::AddFromMenu);
        }
        if surface != &self.surface {
            return None;
        }
        let (x, y) = self.pointer_position;
        if kind == WindowKind::Notes && MENU_BUTTON.contains(x, y) {
            Some(Action::ToggleMenu)
        } else if ADD_BUTTON.contains(x, y) {
            Some(Action::Add)
        } else {
            None
        }
    }

    fn activate(&mut self, action: Action, qh: &QueueHandle<Self>) {
        match action {
            Action::ToggleMenu if self.popup.is_none() => self.open_menu(qh),
            Action::ToggleMenu => self.close_menu(),
            Action::Add | Action::AddFromMenu => {
                self.close_menu();
                if let App::Sample { count, .. } = &mut self.app {
                    *count = count.saturating_add(1);
                    self.redraw(SurfaceRole::Main, qh);
                }
            }
        }
    }

    fn edit(&mut self, qh: &QueueHandle<Self>, edit: impl FnOnce(&mut editor::Editor) -> bool) {
        if let App::Editor(editor) = &mut self.app
            && edit(&mut editor.editor)
        {
            self.redraw(SurfaceRole::Main, qh);
        }
    }
}

delegate_noop!(Demo: ignore wl_compositor::WlCompositor);
delegate_noop!(Demo: ignore wl_shm::WlShm);
delegate_noop!(Demo: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Demo: ignore wl_surface::WlSurface);
delegate_noop!(Demo: ignore xdg_positioner::XdgPositioner);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Demo {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for Demo {
    fn event(
        _: &mut Self,
        buffer: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            buffer.destroy();
        }
    }
}

impl Dispatch<wl_callback::WlCallback, RasterFrame> for Demo {
    fn event(
        demo: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &RasterFrame,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_callback::Event::Done { .. })
            && let App::Editor(editor) = &mut demo.app
            && editor.frame_done()
        {
            demo.redraw(SurfaceRole::Main, qh);
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Demo {
    fn event(
        _: &mut Self,
        shell: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            shell.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, SurfaceRole> for Demo {
    fn event(
        demo: &mut Self,
        surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        role: &SurfaceRole,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            surface.ack_configure(serial);
            let (width, height) = match (role, &mut demo.app) {
                (SurfaceRole::Main, App::Editor(editor)) => {
                    editor.configured = true;
                    editor.editor.size()
                }
                (SurfaceRole::Main, App::Sample { .. }) => WINDOW_SIZE,
                (SurfaceRole::Menu, _) => POPUP_SIZE,
            };
            surface.set_window_geometry(0, 0, width, height);
            demo.redraw(*role, qh);
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Demo {
    fn event(
        demo: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Close => demo.running = false,
            xdg_toplevel::Event::Configure { width, height, .. } => {
                if let App::Editor(editor) = &mut demo.app {
                    editor.editor.resize(width, height);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<xdg_popup::XdgPopup, ()> for Demo {
    fn event(
        demo: &mut Self,
        _: &xdg_popup::XdgPopup,
        event: xdg_popup::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_popup::Event::PopupDone = event {
            demo.close_menu();
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Demo {
    fn event(
        demo: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        {
            if capabilities.contains(wl_seat::Capability::Pointer) && demo.pointer.is_none() {
                demo.pointer = Some(seat.get_pointer(qh, ()));
            }
            if capabilities.contains(wl_seat::Capability::Keyboard) && demo.keyboard.is_none() {
                demo.keyboard = Some(seat.get_keyboard(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Demo {
    fn event(
        demo: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                demo.pointer_surface = Some(surface);
                demo.pointer_position = (surface_x, surface_y);
            }
            wl_pointer::Event::Leave { .. } => demo.pointer_surface = None,
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                demo.pointer_position = (surface_x, surface_y);
            }
            wl_pointer::Event::Button {
                button: 0x110,
                state: WEnum::Value(state),
                ..
            } => match state {
                wl_pointer::ButtonState::Pressed => {
                    demo.pressed_action = demo.hovered_action();
                    if demo.pointer_surface.as_ref() == Some(&demo.surface) {
                        let (x, y) = demo.pointer_position;
                        demo.edit(qh, |editor| editor.click(x, y));
                    }
                }
                wl_pointer::ButtonState::Released => {
                    if let Some(action) = demo.pressed_action.take()
                        && demo.hovered_action() == Some(action)
                    {
                        demo.activate(action, qh);
                    }
                }
                _ => (),
            },
            wl_pointer::Event::Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } if demo.pointer_surface.as_ref() == Some(&demo.surface) => {
                demo.edit(qh, |editor| editor.scroll(value));
            }
            _ => (),
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Demo {
    fn event(
        demo: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter { surface, .. } if surface == demo.surface => {
                demo.edit(qh, |editor| editor.focus(true));
            }
            wl_keyboard::Event::Leave { surface, .. } if surface == demo.surface => {
                demo.edit(qh, |editor| editor.focus(false));
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(state),
                ..
            } => {
                let pressed = state == wl_keyboard::KeyState::Pressed;
                if let App::Editor(editor) = &mut demo.app {
                    if editor.key(key, pressed) {
                        demo.redraw(SurfaceRole::Main, qh);
                    }
                } else if pressed {
                    match key {
                        1 => demo.close_menu(),
                        28 | 57 => demo.activate(Action::Add, qh),
                        _ => (),
                    }
                }
            }
            _ => (),
        }
    }
}
