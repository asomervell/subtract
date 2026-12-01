//! Convert AppKit input and backing pixels to the session's Wayland coordinates.

use std::collections::BTreeSet;

use winit::{
    dpi::{LogicalPosition, PhysicalPosition, PhysicalSize},
    event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{KeyCode, ModifiersState, PhysicalKey},
    window::Window,
};

use crate::{protocol::Input, session::Connection};

#[derive(Default)]
pub(crate) struct WindowInput {
    point: Option<(f64, f64)>,
    cursor: Option<LogicalPosition<f64>>,
    primary_press: Option<LogicalPosition<f64>>,
    drag_anchor: Option<LogicalPosition<f64>>,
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
    ) -> Option<u8> {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let cursor = position.to_logical(window.scale_factor());
                self.cursor = Some(cursor);
                if let Some(anchor) = self.drag_anchor {
                    move_native_window(window, anchor, cursor);
                } else {
                    self.point = logical_position(position, window.inner_size(), size);
                    if let Some((x, y)) = self.point {
                        connection.send(Input::PointerMove { id, x, y });
                    }
                }
            }
            WindowEvent::CursorLeft { .. } => {
                connection.send(Input::PointerLeave { id });
            }
            WindowEvent::MouseInput { state, button, .. } => {
                return self.button(id, connection, button, state);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some((x, y)) = self.point {
                    let delta_y = scroll_distance(delta, window.scale_factor());
                    if delta_y.is_finite() && delta_y != 0.0 {
                        connection.send(Input::Scroll { id, x, y, delta_y });
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(id, connection, &event),
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::Focused(false) => self.blur(id, connection),
            _ => {}
        }
        None
    }

    pub(crate) fn blur(&mut self, id: u32, connection: &Connection) {
        self.cursor = None;
        self.primary_press = None;
        self.drag_anchor = None;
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

    pub(crate) fn begin_window_drag(&mut self, window: &Window) {
        if self.drag_anchor.is_none()
            && let (Some(anchor), Some(cursor)) = (self.primary_press, self.cursor)
        {
            self.drag_anchor = Some(anchor);
            move_native_window(window, anchor, cursor);
        }
    }

    pub(crate) fn closes_window(&self, event: &WindowEvent) -> bool {
        self.modifiers.super_key()
            && matches!(
                event,
                WindowEvent::KeyboardInput { event, .. }
                    if event.physical_key == PhysicalKey::Code(KeyCode::KeyW)
                        && event.state == ElementState::Pressed
                        && !event.repeat
            )
    }

    fn button(
        &mut self,
        id: u32,
        connection: &Connection,
        button: MouseButton,
        state: ElementState,
    ) -> Option<u8> {
        let button = match button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            _ => return None,
        };
        let (x, y) = self.point?;
        let pressed = state == ElementState::Pressed;
        let changed = if pressed {
            self.buttons.insert(button)
        } else {
            self.buttons.remove(&button)
        };
        if !changed {
            return None;
        }
        if button == 0 {
            self.primary_press = if pressed { self.cursor } else { None };
            self.drag_anchor = None;
        }
        let forwarded = connection.send(Input::PointerButton {
            id,
            x,
            y,
            button,
            pressed,
        });
        (forwarded && pressed && button != 1).then_some(button)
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

fn scroll_distance(delta: MouseScrollDelta, backing_scale: f64) -> f64 {
    const POINTS_PER_WHEEL_LINE: f64 = 40.0;
    match delta {
        MouseScrollDelta::LineDelta(_, up) => -f64::from(up) * POINTS_PER_WHEEL_LINE,
        MouseScrollDelta::PixelDelta(position) => -position.y / backing_scale,
    }
}

fn move_native_window(window: &Window, anchor: LogicalPosition<f64>, cursor: LogicalPosition<f64>) {
    let Ok(origin) = window.outer_position() else {
        return;
    };
    let scale = window.scale_factor();
    let delta_x = ((cursor.x - anchor.x) * scale).round() as i32;
    let delta_y = ((cursor.y - anchor.y) * scale).round() as i32;
    if delta_x != 0 || delta_y != 0 {
        window.set_outer_position(PhysicalPosition::new(
            origin.x.saturating_add(delta_x),
            origin.y.saturating_add(delta_y),
        ));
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

    #[test]
    fn normalizes_scroll_to_logical_points_in_the_downward_direction() {
        assert_eq!(
            scroll_distance(MouseScrollDelta::LineDelta(0.0, -1.0), 2.0),
            40.0
        );
        assert_eq!(
            scroll_distance(
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 80.0)),
                2.0
            ),
            -40.0
        );
    }
}
