use std::{collections::BTreeSet, time::Instant};

use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, KeyState},
    input::{
        keyboard::{FilterResult, Keycode},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    utils::{Logical, Point, SERIAL_COUNTER},
};
use wayland_browser::appearance;

use crate::{
    compositor::Desktop,
    session::{Control, Input},
};

#[derive(Default)]
pub(crate) struct BrowserSeat {
    controller: Option<u64>,
    window: Option<u32>,
    pointer: Option<u32>,
    buttons: BTreeSet<u32>,
    keys: BTreeSet<u32>,
}

enum ClipboardShortcut {
    Copy,
    Paste(Option<String>),
}

impl BrowserSeat {
    pub(crate) fn handle(&mut self, desktop: &mut Desktop, control: Control, time: u32) {
        match control {
            Control::Attach { id, native }
                if self.controller.is_none_or(|current| id > current) =>
            {
                desktop.set_native_controller(native.then_some(id));
                self.release(desktop, time);
                self.controller = Some(id);
            }
            Control::Detach(id) if self.controller == Some(id) => {
                desktop.set_native_controller(None);
                self.release(desktop, time);
                self.controller = None;
            }
            Control::Input(connection, input, received) if self.controller == Some(connection) => {
                self.input(desktop, input, time, received.map(|at| (connection, at)))
            }
            _ => {}
        }
    }

    fn input(
        &mut self,
        desktop: &mut Desktop,
        input: Input,
        time: u32,
        trace: Option<(u64, Instant)>,
    ) {
        match input {
            Input::DismissPopups => desktop.close_popups(),
            Input::CloseWindow { id } => desktop.close_window(id),
            Input::LaunchApp { app } => {
                if let Some(id) = desktop.launch_app(app) {
                    self.focus(desktop, id, time);
                }
            }
            Input::ClipboardCopy { id } => {
                self.clipboard_shortcut(desktop, id, ClipboardShortcut::Copy, time)
            }
            Input::ClipboardPaste { id, text } => {
                self.clipboard_shortcut(desktop, id, ClipboardShortcut::Paste(text), time)
            }
            Input::ColorScheme { scheme } => {
                if let Err(error) = appearance::apply(scheme) {
                    eprintln!("Set Linux appearance: {error}");
                }
            }
            Input::Focus { id } if desktop.window_surface(id).is_some() => {
                self.focus(desktop, id, time)
            }
            Input::PointerMove { id, x, y } => self.motion(desktop, id, (x, y).into(), time),
            Input::PointerLeave { id } if self.pointer == Some(id) => self.leave(desktop, time),
            Input::PointerButton {
                id,
                x,
                y,
                button,
                pressed,
            } => {
                let Some(button) = [0x110, 0x112, 0x111].get(usize::from(button)).copied() else {
                    return;
                };
                let location = (x, y).into();
                if pressed {
                    if desktop.hit(id, location).is_none() {
                        return;
                    }
                    desktop.dismiss_popups(id, location);
                    self.focus(desktop, id, time);
                }
                self.motion(desktop, id, location, time);
                if update_pressed(&mut self.buttons, button, pressed) {
                    button_event(desktop, button, pressed, time);
                }
            }
            Input::Key { id, code, pressed } => self.key(desktop, id, &code, pressed, time),
            Input::Scroll {
                id,
                x,
                y,
                delta_y,
                trace_id,
            } => {
                if self.scroll(desktop, id, (x, y).into(), delta_y, time)
                    && let Some(((connection, received), input)) = trace.zip(trace_id)
                {
                    desktop.trace_scroll(id, connection, input, received, delta_y);
                }
            }
            Input::Resize { id, width, height } => desktop.resize_window(id, width, height),
            _ => {}
        }
    }

    fn scroll(
        &mut self,
        desktop: &mut Desktop,
        id: u32,
        location: Point<f64, Logical>,
        delta_y: f64,
        time: u32,
    ) -> bool {
        if !delta_y.is_finite() || delta_y == 0.0 || desktop.hit(id, location).is_none() {
            return false;
        }
        self.motion(desktop, id, location, time);
        let Some(pointer) = desktop.seat.get_pointer() else {
            return false;
        };
        pointer.axis(
            desktop,
            AxisFrame::new(time)
                .source(AxisSource::Continuous)
                .value(Axis::Vertical, delta_y.clamp(-2048.0, 2048.0)),
        );
        pointer.frame(desktop);
        true
    }

    fn key(&mut self, desktop: &mut Desktop, id: u32, code: &str, pressed: bool, time: u32) {
        let Some(code) = evdev_code(code) else { return };
        if pressed && self.window != Some(id) && desktop.window_surface(id).is_some() {
            self.focus(desktop, id, time);
        }
        if self.window == Some(id) && update_pressed(&mut self.keys, code, pressed) {
            key_event(desktop, code, pressed, time);
        }
    }

    fn clipboard_shortcut(
        &mut self,
        desktop: &mut Desktop,
        id: u32,
        shortcut: ClipboardShortcut,
        time: u32,
    ) {
        let Some(shift) = desktop.clipboard_uses_shift(id) else {
            return;
        };
        self.focus(desktop, id, time);
        let code = match shortcut {
            ClipboardShortcut::Copy => 46, // KEY_C
            ClipboardShortcut::Paste(text) => {
                if let Some(text) = text {
                    desktop.install_clipboard(text);
                }
                47 // KEY_V
            }
        };
        for (code, pressed) in clipboard_chord(&self.keys, code, shift) {
            key_event(desktop, code, pressed, time);
        }
    }

    fn motion(&mut self, desktop: &mut Desktop, id: u32, location: Point<f64, Logical>, time: u32) {
        if desktop.window_surface(id).is_none()
            || location.x.abs() > 4096.0
            || location.y.abs() > 4096.0
        {
            return;
        }
        let focus = desktop.hit(id, location);
        self.pointer = focus.as_ref().map(|_| id);
        if let Some(pointer) = desktop.seat.get_pointer() {
            pointer.motion(
                desktop,
                focus,
                &MotionEvent {
                    location,
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(desktop);
        }
    }

    fn leave(&mut self, desktop: &mut Desktop, time: u32) {
        self.pointer = None;
        if let Some(pointer) = desktop.seat.get_pointer() {
            pointer.motion(
                desktop,
                None,
                &MotionEvent {
                    location: pointer.current_location(),
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(desktop);
        }
    }

    fn focus(&mut self, desktop: &mut Desktop, id: u32, time: u32) {
        if self.window == Some(id) {
            return;
        }
        for code in std::mem::take(&mut self.keys) {
            key_event(desktop, code, false, time);
        }
        let focus = desktop.window_surface(id);
        self.window = focus.as_ref().map(|_| id);
        if let Some(keyboard) = desktop.seat.get_keyboard() {
            keyboard.set_focus(desktop, focus, SERIAL_COUNTER.next_serial());
        }
    }

    fn release(&mut self, desktop: &mut Desktop, time: u32) {
        for code in std::mem::take(&mut self.keys) {
            key_event(desktop, code, false, time);
        }
        for button in std::mem::take(&mut self.buttons) {
            button_event(desktop, button, false, time);
        }
        self.window = None;
        if let Some(keyboard) = desktop.seat.get_keyboard() {
            keyboard.set_focus(desktop, None, SERIAL_COUNTER.next_serial());
        }
        self.leave(desktop, time);
    }
}

fn clipboard_chord(keys: &BTreeSet<u32>, code: u32, shift: bool) -> Vec<(u32, bool)> {
    const LEFT_CONTROL: u32 = 29;
    const RIGHT_CONTROL: u32 = 97;
    const LEFT_SHIFT: u32 = 42;
    const RIGHT_SHIFT: u32 = 54;
    const META: [u32; 2] = [125, 126];

    let mut chord = Vec::with_capacity(12);
    let release = META
        .into_iter()
        .chain([code])
        .filter(|key| keys.contains(key));
    chord.extend(release.clone().map(|key| (key, false)));
    let press = [
        (!keys.contains(&LEFT_CONTROL) && !keys.contains(&RIGHT_CONTROL)).then_some(LEFT_CONTROL),
        (shift && !keys.contains(&LEFT_SHIFT) && !keys.contains(&RIGHT_SHIFT))
            .then_some(LEFT_SHIFT),
        Some(code),
    ];
    chord.extend(press.into_iter().flatten().map(|key| (key, true)));
    chord.extend(press.into_iter().rev().flatten().map(|key| (key, false)));
    chord.extend(release.map(|key| (key, true)));
    chord
}

fn update_pressed(held: &mut BTreeSet<u32>, code: u32, pressed: bool) -> bool {
    if pressed {
        held.insert(code)
    } else {
        held.remove(&code)
    }
}

fn button_event(desktop: &mut Desktop, button: u32, pressed: bool, time: u32) {
    if let Some(pointer) = desktop.seat.get_pointer() {
        pointer.button(
            desktop,
            &ButtonEvent {
                serial: SERIAL_COUNTER.next_serial(),
                time,
                button,
                state: if pressed {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                },
            },
        );
        pointer.frame(desktop);
    }
}

fn key_event(desktop: &mut Desktop, evdev: u32, pressed: bool, time: u32) {
    if let Some(keyboard) = desktop.seat.get_keyboard() {
        keyboard.input::<(), _>(
            desktop,
            Keycode::new(evdev + 8),
            if pressed {
                KeyState::Pressed
            } else {
                KeyState::Released
            },
            SERIAL_COUNTER.next_serial(),
            time,
            |_, _, _| FilterResult::Forward,
        );
    }
}

fn evdev_code(code: &str) -> Option<u32> {
    if let Some(letter) = code.strip_prefix("Key") {
        return [(16, "QWERTYUIOP"), (30, "ASDFGHJKL"), (44, "ZXCVBNM")]
            .into_iter()
            .find_map(|(base, row)| {
                (letter.len() == 1)
                    .then(|| row.find(letter))
                    .flatten()
                    .map(|index| base + index as u32)
            });
    }
    if let Some(digit) = code.strip_prefix("Digit") {
        return "1234567890"
            .find(digit)
            .filter(|_| digit.len() == 1)
            .map(|i| 2 + i as u32);
    }
    Some(match code {
        "Escape" => 1,
        "Minus" => 12,
        "Equal" => 13,
        "Backspace" => 14,
        "Tab" => 15,
        "BracketLeft" => 26,
        "BracketRight" => 27,
        "Enter" => 28,
        "ControlLeft" => 29,
        "Semicolon" => 39,
        "Quote" => 40,
        "Backquote" => 41,
        "ShiftLeft" => 42,
        "Backslash" => 43,
        "Comma" => 51,
        "Period" => 52,
        "Slash" => 53,
        "ShiftRight" => 54,
        "AltLeft" => 56,
        "Space" => 57,
        "CapsLock" => 58,
        "ControlRight" => 97,
        "AltRight" => 100,
        "Home" => 102,
        "ArrowUp" => 103,
        "PageUp" => 104,
        "ArrowLeft" => 105,
        "ArrowRight" => 106,
        "End" => 107,
        "ArrowDown" => 108,
        "PageDown" => 109,
        "Delete" => 111,
        "MetaLeft" => 125,
        "MetaRight" => 126,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatches_native_clipboard_shortcuts_with_terminal_modifiers() {
        assert_eq!(
            clipboard_chord(&BTreeSet::from([125]), 46, false),
            [
                (125, false),
                (29, true),
                (46, true),
                (46, false),
                (29, false),
                (125, true),
            ]
        );
        assert_eq!(
            clipboard_chord(&BTreeSet::from([97, 126]), 47, true),
            [
                (126, false),
                (42, true),
                (47, true),
                (47, false),
                (42, false),
                (126, true),
            ]
        );
    }
}
