//! Convert AppKit input and backing pixels to the session's Wayland coordinates.

use std::collections::BTreeSet;

use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, KeyEvent, MouseButton, WindowEvent},
    keyboard::{KeyCode, ModifiersState, PhysicalKey},
    window::Window,
};

use crate::{protocol::Input, session::Connection};

#[derive(Default)]
pub(crate) struct WindowInput {
    point: Option<(f64, f64)>,
    buttons: BTreeSet<u8>,
    keys: BTreeSet<String>,
    modifiers: ModifiersState,
}

impl WindowInput {
    pub(crate) fn handle(
        &mut self,
        id: u32,
        connection: &Connection,
        window: &Window,
        size: (u32, u32),
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.point = logical_position(position, window.inner_size(), size);
                if let Some((x, y)) = self.point {
                    connection.send(Input::PointerMove { id, x, y });
                }
            }
            WindowEvent::CursorLeft { .. } => connection.send(Input::PointerLeave { id }),
            WindowEvent::MouseInput { state, button, .. } => {
                self.button(id, connection, button, state)
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(id, connection, &event),
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::Focused(false) => self.blur(id, connection),
            _ => {}
        }
    }

    pub(crate) fn blur(&mut self, id: u32, connection: &Connection) {
        for code in std::mem::take(&mut self.keys) {
            connection.send(Input::Key {
                id,
                code,
                pressed: false,
            });
        }
        if let Some((x, y)) = self.point.take() {
            for button in std::mem::take(&mut self.buttons) {
                connection.send(Input::PointerButton {
                    id,
                    x,
                    y,
                    button,
                    pressed: false,
                });
            }
        }
        self.modifiers = ModifiersState::empty();
        connection.send(Input::PointerLeave { id });
        connection.send(Input::DismissPopups);
    }

    fn button(
        &mut self,
        id: u32,
        connection: &Connection,
        button: MouseButton,
        state: ElementState,
    ) {
        let button = match button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            _ => return,
        };
        let Some((x, y)) = self.point else { return };
        let pressed = state == ElementState::Pressed;
        let changed = if pressed {
            self.buttons.insert(button)
        } else {
            self.buttons.remove(&button)
        };
        if changed {
            connection.send(Input::PointerButton {
                id,
                x,
                y,
                button,
                pressed,
            });
        }
    }

    fn key(&mut self, id: u32, connection: &Connection, event: &KeyEvent) {
        let PhysicalKey::Code(code) = event.physical_key else {
            return;
        };
        if event.repeat
            || (self.modifiers.super_key() && matches!(code, KeyCode::KeyQ | KeyCode::KeyW))
        {
            return;
        }
        let pressed = event.state == ElementState::Pressed;
        if code == KeyCode::Escape && pressed {
            connection.send(Input::DismissPopups);
        }
        let code = match code {
            KeyCode::SuperLeft => "MetaLeft".into(),
            KeyCode::SuperRight => "MetaRight".into(),
            // Winit's physical key names follow the UI Events code values used by the browser.
            code => format!("{code:?}"),
        };
        let changed = if pressed {
            self.keys.insert(code.clone())
        } else {
            self.keys.remove(&code)
        };
        if changed {
            connection.send(Input::Key { id, code, pressed });
        }
    }
}

fn logical_position(
    position: PhysicalPosition<f64>,
    drawable: PhysicalSize<u32>,
    size: (u32, u32),
) -> Option<(f64, f64)> {
    if drawable.width == 0 || drawable.height == 0 {
        return None;
    }
    Some((
        position.x * f64::from(size.0) / f64::from(drawable.width),
        position.y * f64::from(size.1) / f64::from(drawable.height),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_retina_mouse_coordinates_into_wayland_points() {
        assert_eq!(
            logical_position(
                PhysicalPosition::new(572.0, 80.0),
                PhysicalSize::new(720, 440),
                (360, 220)
            ),
            Some((286.0, 40.0)),
        );
    }
}
