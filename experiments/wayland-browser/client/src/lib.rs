//! Browser shell for a persistent remote Wayland session.

mod input;
mod protocol;
mod scene;
mod session;
mod switcher;
mod windows;

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use wasm_bindgen::prelude::*;
use web_sys::{Document, HtmlElement, Storage, WebSocket, Window};

use crate::{
    input::Interaction,
    protocol::{Input, Update, WindowState},
    session::Connection,
    switcher::WindowSwitcher,
    windows::{AppWindow, Point, load_position},
};

struct Desktop {
    browser: Window,
    document: Document,
    root: HtmlElement,
    status: HtmlElement,
    switcher: WindowSwitcher,
    storage: Option<Storage>,
    windows: BTreeMap<u32, AppWindow>,
    connection: Option<Connection>,
    awaiting_snapshot: bool,
    z_order: u32,
    interaction: Interaction,
}

impl Desktop {
    fn apply(&mut self, update: Update) -> Result<(), JsValue> {
        match update {
            Update::State { windows } => self.apply_snapshot(windows),
            Update::Frame(frame) => {
                if let Some(window) = self.windows.get_mut(&frame.id) {
                    window.show_frame(frame)?;
                }
                Ok(())
            }
            Update::Scene(frame) => {
                if let Some(window) = self.windows.get_mut(&frame.id) {
                    window.show_scene(frame, self.browser.device_pixel_ratio())?;
                }
                Ok(())
            }
            Update::RemoveSurface { id, surface } => {
                if let Some(window) = self.windows.get_mut(&id) {
                    window.remove_surface(surface);
                }
                Ok(())
            }
        }
    }

    fn apply_snapshot(&mut self, windows: Vec<WindowState>) -> Result<(), JsValue> {
        if self.awaiting_snapshot {
            for window in self.windows.values_mut() {
                window.clear_surfaces();
            }
        }

        self.windows.retain(|id, window| {
            let exists = windows.iter().any(|state| state.id == *id);
            if !exists {
                window.element.remove();
            }
            exists
        });

        for (index, state) in windows.iter().enumerate() {
            if let Some(window) = self.windows.get_mut(&state.id) {
                window.update(state)?;
                continue;
            }

            let position = load_position(self.storage.as_ref(), state.id)
                .unwrap_or_else(|| self.default_position(&windows, index));
            let window = AppWindow::new(&self.document, &self.root, state, position)?;
            self.windows.insert(state.id, window);
        }

        self.switcher.sync(&self.document, &windows)?;
        self.awaiting_snapshot = false;
        self.set_status("connected", "Connected")
    }

    fn default_position(&self, windows: &[WindowState], index: usize) -> Point {
        let row_width = windows[..=index]
            .iter()
            .map(|state| state.width)
            .sum::<u32>() as i32
            + 24 * (index as i32 + 2);
        if row_width <= self.root.client_width() {
            return Point {
                x: row_width - windows[index].width as i32 - 24,
                y: 30 + 10 * index as i32,
            };
        }

        Point {
            x: 16 + 20 * index as i32,
            y: if index == 0 {
                22
            } else {
                22 + 90 * index as i32
            },
        }
    }

    fn set_status(&self, state: &str, label: &str) -> Result<(), JsValue> {
        self.status.set_attribute("data-state", state)?;
        self.status.set_text_content(Some(label));
        Ok(())
    }

    fn mark_disconnected(&mut self) {
        self.awaiting_snapshot = true;
        self.switcher.hide();
        report_error(self.reset_input());
        report_error(self.set_status("disconnected", "Reconnecting"));
    }

    fn send(&self, input: &Input<'_>) -> Result<(), JsValue> {
        let Some(socket) = self
            .connection
            .as_ref()
            .map(|connection| &connection.socket)
        else {
            return Ok(());
        };
        if socket.ready_state() == WebSocket::OPEN && !self.awaiting_snapshot {
            let payload = serde_json::to_string(input).map_err(|error| {
                JsValue::from_str(&format!("Could not encode session input: {error}"))
            })?;
            socket.send_with_str(&payload)?;
        }
        Ok(())
    }

    fn raise(&mut self, id: u32) -> Result<(), JsValue> {
        if let Some(window) = self.windows.get(&id) {
            self.z_order += 1;
            window
                .element
                .style()
                .set_property("z-index", &self.z_order.to_string())?;
            window.element.focus()?;
            self.switcher.select(id)?;
        }
        Ok(())
    }
}

fn report_error(result: Result<(), JsValue>) {
    if let Err(error) = result {
        web_sys::console::error_1(&error);
    }
}

/// Starts the desktop and attaches to the same-origin session.
///
/// Returns a JavaScript error if the page is missing its required elements or
/// the browser cannot initialize the connection.
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let browser =
        web_sys::window().ok_or_else(|| JsValue::from_str("Browser window unavailable"))?;
    let document = browser
        .document()
        .ok_or_else(|| JsValue::from_str("Browser document unavailable"))?;
    let root = page_element(&document, "desktop")?;
    let status = page_element(&document, "connection-status")?;
    let switcher = WindowSwitcher::new(page_element(&document, "window-switcher")?);
    let storage = browser.session_storage().ok().flatten();
    let desktop = Rc::new(RefCell::new(Desktop {
        browser,
        document,
        root,
        status,
        switcher,
        storage,
        windows: BTreeMap::new(),
        connection: None,
        awaiting_snapshot: true,
        z_order: 0,
        interaction: Interaction::default(),
    }));

    input::bind(&desktop)?;
    session::connect(&desktop)
}

fn page_element(document: &Document, id: &str) -> Result<HtmlElement, JsValue> {
    document
        .get_element_by_id(id)
        .ok_or_else(|| JsValue::from_str(&format!("Missing page element {id}")))?
        .dyn_into()
        .map_err(Into::into)
}
