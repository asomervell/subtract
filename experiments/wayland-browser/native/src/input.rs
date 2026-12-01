//! Convert native input and backing pixels to the remote Wayland coordinates.

use std::collections::BTreeSet;

use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{KeyCode, PhysicalKey},
    window::Window,
};

#[cfg(target_os = "macos")]
use winit::{
    dpi::LogicalPosition,
    event::Modifiers,
    keyboard::{ModifiersKeyState, ModifiersState},
};

use crate::{protocol::Input, session::Connection};

#[cfg(target_os = "macos")]
use crate::clipboard::Clipboard;

#[derive(Default)]
pub(crate) struct WindowInput {
    point: Option<(f64, f64)>,
    #[cfg(target_os = "macos")]
    cursor: Option<LogicalPosition<f64>>,
    #[cfg(target_os = "macos")]
    primary_press: Option<LogicalPosition<f64>>,
    #[cfg(target_os = "macos")]
    drag_anchor: Option<LogicalPosition<f64>>,
    buttons: BTreeSet<u8>,
    keys: BTreeSet<String>,
    #[cfg(target_os = "macos")]
    modifiers: ModifiersState,
}

pub(crate) enum ForwardedInput {
    Press(u8),
    Scroll { queued: bool },
}

impl WindowInput {
    pub(crate) fn handle(
        &mut self,
        id: u32,
        connection: &Connection,
        window: &Window,
        size: (u32, u32),
        event: WindowEvent,
        #[cfg(target_os = "macos")] native_clipboard: bool,
    ) -> Option<ForwardedInput> {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                #[cfg(target_os = "macos")]
                if self.move_during_drag(window, position) {
                    return None;
                }
                self.point = logical_position(position, window.inner_size(), size);
                if let Some((x, y)) = self.point {
                    connection.send(Input::PointerMove { id, x, y });
                }
            }
            WindowEvent::CursorLeft { .. } => {
                connection.send(Input::PointerLeave { id });
            }
            WindowEvent::MouseInput { state, button, .. } => {
                return self
                    .button(id, connection, button, state)
                    .map(ForwardedInput::Press);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some((x, y)) = self.point {
                    let delta_y = scroll_distance(delta, window.scale_factor());
                    if delta_y.is_finite() && delta_y != 0.0 {
                        let queued = connection.send(Input::Scroll { id, x, y, delta_y });
                        return Some(ForwardedInput::Scroll { queued });
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(
                id,
                connection,
                &event,
                #[cfg(target_os = "macos")]
                native_clipboard,
            ),
            #[cfg(target_os = "macos")]
            WindowEvent::ModifiersChanged(modifiers) => {
                for (code, pressed) in self.sync_modifiers(modifiers) {
                    connection.send(Input::Key { id, code, pressed });
                }
            }
            WindowEvent::Focused(false) => self.blur(id, connection),
            _ => {}
        }
        None
    }

    #[cfg(target_os = "macos")]
    fn sync_modifiers(&mut self, modifiers: Modifiers) -> Vec<(String, bool)> {
        let pressed = ModifiersKeyState::Pressed;
        self.modifiers = modifiers.state();
        let mut updates = Vec::new();
        for (held, left, right, prefer_right) in [
            (
                self.modifiers.shift_key(),
                "ShiftLeft",
                "ShiftRight",
                modifiers.rshift_state() == pressed && modifiers.lshift_state() != pressed,
            ),
            (
                self.modifiers.control_key(),
                "ControlLeft",
                "ControlRight",
                modifiers.rcontrol_state() == pressed && modifiers.lcontrol_state() != pressed,
            ),
            (
                self.modifiers.alt_key(),
                "AltLeft",
                "AltRight",
                modifiers.ralt_state() == pressed && modifiers.lalt_state() != pressed,
            ),
            (
                self.modifiers.super_key(),
                "MetaLeft",
                "MetaRight",
                modifiers.rsuper_state() == pressed && modifiers.lsuper_state() != pressed,
            ),
        ] {
            if held {
                // AppKit can report the aggregate flag without a physical key event.
                // Preserve either physical side when Winit already delivered it.
                if !self.keys.contains(left) && !self.keys.contains(right) {
                    let code = (if prefer_right { right } else { left }).to_owned();
                    self.keys.insert(code.clone());
                    updates.push((code, true));
                }
            } else {
                for code in [left, right] {
                    if self.keys.remove(code) {
                        updates.push((code.to_owned(), false));
                    }
                }
            }
        }
        updates
    }

    pub(crate) fn blur(&mut self, id: u32, connection: &Connection) {
        #[cfg(target_os = "macos")]
        {
            self.cursor = None;
            self.primary_press = None;
            self.drag_anchor = None;
            self.modifiers = ModifiersState::empty();
        }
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
        connection.send(Input::PointerLeave { id });
        connection.send(Input::DismissPopups);
    }

    pub(crate) fn begin_window_drag(&mut self, window: &Window) {
        #[cfg(target_os = "macos")]
        if self.drag_anchor.is_none()
            && let (Some(anchor), Some(cursor)) = (self.primary_press, self.cursor)
        {
            self.drag_anchor = Some(anchor);
            move_native_window(window, anchor, cursor);
        }
        #[cfg(target_os = "linux")]
        if self.buttons.contains(&0)
            && let Err(error) = window.drag_window()
        {
            eprintln!("Start native Wayland window drag: {error}");
        }
    }

    #[cfg(target_os = "macos")]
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

    #[cfg(target_os = "macos")]
    fn move_during_drag(&mut self, window: &Window, position: PhysicalPosition<f64>) -> bool {
        let cursor = position.to_logical(window.scale_factor());
        self.cursor = Some(cursor);
        if let Some(anchor) = self.drag_anchor {
            move_native_window(window, anchor, cursor);
            return true;
        }
        false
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
        #[cfg(target_os = "macos")]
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

    fn key(
        &mut self,
        id: u32,
        connection: &Connection,
        event: &KeyEvent,
        #[cfg(target_os = "macos")] native_clipboard: bool,
    ) {
        let PhysicalKey::Code(code) = event.physical_key else {
            return;
        };
        if event.repeat {
            return;
        }
        #[cfg(target_os = "macos")]
        if self.modifiers.super_key() && matches!(code, KeyCode::KeyQ | KeyCode::KeyW) {
            return;
        }
        let pressed = event.state == ElementState::Pressed;
        #[cfg(target_os = "macos")]
        if native_clipboard
            && self.modifiers == ModifiersState::SUPER
            && self.clipboard_shortcut(id, connection, code, pressed)
        {
            return;
        }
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

    #[cfg(target_os = "macos")]
    fn clipboard_shortcut(
        &self,
        id: u32,
        connection: &Connection,
        key: KeyCode,
        pressed: bool,
    ) -> bool {
        let (code, copy) = match key {
            KeyCode::KeyC => ("KeyC", true),
            KeyCode::KeyV => ("KeyV", false),
            _ => return false,
        };
        if self.keys.contains(code) {
            return false;
        }
        if pressed && copy {
            connection.send(Input::ClipboardCopy { id });
        } else if pressed {
            match Clipboard::pasteboard_text() {
                Ok(text) => {
                    connection.send(Input::ClipboardPaste { id, text });
                }
                Err(error) => eprintln!("Paste into remote Wayland: {error:#}"),
            }
        }
        true
    }
}

fn scroll_distance(delta: MouseScrollDelta, backing_scale: f64) -> f64 {
    const POINTS_PER_WHEEL_LINE: f64 = 40.0;
    match delta {
        MouseScrollDelta::LineDelta(_, up) => -f64::from(up) * POINTS_PER_WHEEL_LINE,
        MouseScrollDelta::PixelDelta(position) => -position.y / backing_scale,
    }
}

#[cfg(target_os = "macos")]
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

    #[cfg(target_os = "macos")]
    #[test]
    fn forwards_flag_only_macos_modifiers_and_releases_them_once() {
        let mut input = WindowInput::default();
        assert_eq!(
            input.sync_modifiers(ModifiersState::CONTROL.into()),
            vec![("ControlLeft".into(), true)]
        );
        assert!(
            input
                .sync_modifiers(ModifiersState::CONTROL.into())
                .is_empty()
        );
        assert_eq!(
            input.sync_modifiers(Modifiers::default()),
            vec![("ControlLeft".into(), false)]
        );
        assert!(input.keys.is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn keeps_a_physical_right_modifier_without_inventing_the_left_side() {
        let mut input = WindowInput::default();
        input.keys.insert("ControlRight".into());
        assert!(
            input
                .sync_modifiers(ModifiersState::CONTROL.into())
                .is_empty()
        );
        assert_eq!(
            input.sync_modifiers(Modifiers::default()),
            vec![("ControlRight".into(), false)]
        );
    }
}
