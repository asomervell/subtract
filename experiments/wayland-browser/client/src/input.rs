//! Browser-side window dragging and forwarding input to the focused Wayland app.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{Event, EventTarget, KeyboardEvent, MouseEvent, PointerEvent, WheelEvent};

use crate::{
    Desktop,
    protocol::Input,
    report_error,
    windows::{Point, save_position},
};

#[derive(Default)]
pub(crate) struct Interaction {
    gesture: Option<Gesture>,
    hovered: Option<u32>,
    keys: BTreeMap<String, u32>,
}

#[derive(Clone, Copy)]
enum Gesture {
    Drag {
        id: u32,
        pointer: i32,
        initial_cursor: Point,
        initial_window: Point,
    },
    Button {
        id: u32,
        pointer: i32,
        button: i16,
        last_point: Point,
    },
}

impl Desktop {
    fn pointer_down(&mut self, event: &PointerEvent) -> Result<(), JsValue> {
        if self.interaction.gesture.is_some() {
            return Ok(());
        }
        let Some(id) = event_window(event) else {
            if closest(event, "[data-switch-window]").is_some() {
                return Ok(());
            }
            return self.send(&Input::DismissPopups);
        };
        let Some(window) = self.windows.get(&id) else {
            return Ok(());
        };
        if closest(event, ".window-titlebar").is_some() && event.button() == 0 {
            window.titlebar.set_pointer_capture(event.pointer_id())?;
            window.element.set_attribute("data-dragging", "")?;
            self.interaction.gesture = Some(Gesture::Drag {
                id,
                pointer: event.pointer_id(),
                initial_cursor: cursor(event),
                initial_window: window.position,
            });
            self.set_hovered(None)?;
            self.send(&Input::DismissPopups)?;
        } else if closest(event, ".window-content").is_some() {
            let point = relative_point(&window.content, event);
            window.content.set_pointer_capture(event.pointer_id())?;
            self.interaction.gesture = Some(Gesture::Button {
                id,
                pointer: event.pointer_id(),
                button: event.button(),
                last_point: point,
            });
            self.set_hovered(Some(id))?;
            self.send_button(id, point, event.button(), true)?;
        } else {
            return Ok(());
        }

        event.prevent_default();
        self.raise(id)
    }

    fn pointer_move(&mut self, event: &PointerEvent) -> Result<(), JsValue> {
        match self.interaction.gesture {
            Some(Gesture::Drag {
                id,
                pointer,
                initial_cursor,
                initial_window,
            }) if pointer == event.pointer_id() => {
                let point = cursor(event);
                let position = Point {
                    x: (initial_window.x + point.x - initial_cursor.x)
                        .clamp(0, (self.root.client_width() - 48).max(0)),
                    y: (initial_window.y + point.y - initial_cursor.y)
                        .clamp(0, (self.root.client_height() - 32).max(0)),
                };
                if let Some(window) = self.windows.get_mut(&id) {
                    window.move_to(position)?;
                }
                return Ok(());
            }
            Some(Gesture::Button { id, pointer, .. }) if pointer == event.pointer_id() => {
                if let Some(window) = self.windows.get(&id) {
                    let point = relative_point(&window.content, event);
                    if let Some(Gesture::Button { last_point, .. }) = &mut self.interaction.gesture
                    {
                        *last_point = point;
                    }
                    self.send_point(id, point)?;
                }
                return Ok(());
            }
            Some(_) => return Ok(()),
            None => {}
        }

        let hovered = closest(event, ".window-content").and_then(|_| event_window(event));
        self.set_hovered(hovered)?;
        if let Some(id) = hovered
            && let Some(window) = self.windows.get(&id)
        {
            self.send_point(id, relative_point(&window.content, event))?;
        }
        Ok(())
    }

    fn pointer_end(&mut self, event: &PointerEvent) -> Result<(), JsValue> {
        match self.interaction.gesture {
            Some(Gesture::Drag { pointer, .. }) if pointer == event.pointer_id() => {
                self.release_gesture()
            }
            Some(Gesture::Button { id, pointer, .. }) if pointer == event.pointer_id() => {
                if event.type_() == "pointerup"
                    && let Some(window) = self.windows.get(&id)
                    && let Some(Gesture::Button { last_point, .. }) = &mut self.interaction.gesture
                {
                    *last_point = relative_point(&window.content, event);
                }
                self.release_gesture()
            }
            _ => Ok(()),
        }
    }

    fn release_gesture(&mut self) -> Result<(), JsValue> {
        match self.interaction.gesture.take() {
            Some(Gesture::Drag { id, pointer, .. }) => {
                if let Some(window) = self.windows.get(&id) {
                    window.element.remove_attribute("data-dragging")?;
                    release_capture(&window.titlebar, pointer)?;
                    save_position(self.storage.as_ref(), id, window.position);
                }
            }
            Some(Gesture::Button {
                id,
                pointer,
                button,
                last_point,
            }) => {
                if let Some(window) = self.windows.get(&id) {
                    release_capture(&window.content, pointer)?;
                }
                self.send_button(id, last_point, button, false)?;
            }
            None => {}
        }
        Ok(())
    }

    fn key_down(&mut self, event: &KeyboardEvent) -> Result<(), JsValue> {
        if event.code() == "F6"
            && event.shift_key()
            && !event.ctrl_key()
            && !event.alt_key()
            && !event.meta_key()
            && self.switcher.visible()
        {
            event.prevent_default();
            self.reset_input()?;
            return self.switcher.focus();
        }
        if browser_shortcut(event) {
            return Ok(());
        }
        if let Some(id) = event_window(event) {
            event.prevent_default();
            if !event.repeat() {
                let code = event.code();
                self.send(&Input::Key {
                    id,
                    code: &code,
                    pressed: true,
                })?;
                self.interaction.keys.insert(code, id);
            }
        }
        Ok(())
    }

    fn switch_window(&mut self, event: &Event) -> Result<(), JsValue> {
        let Some(id) = closest(event, "[data-switch-window]")
            .and_then(|button| button.get_attribute("data-switch-window"))
            .and_then(|id| id.parse::<u32>().ok())
        else {
            return Ok(());
        };
        if self.awaiting_snapshot || !self.windows.contains_key(&id) {
            return Ok(());
        }
        self.raise(id)?;
        self.reset_input()?;
        self.send(&Input::DismissPopups)?;
        self.send(&Input::Focus { id })
    }

    fn wheel(&mut self, event: &WheelEvent) -> Result<(), JsValue> {
        if event.ctrl_key() || closest(event, ".window-content").is_none() {
            return Ok(());
        }
        let Some(id) = event_window(event) else {
            return Ok(());
        };
        let Some(window) = self.windows.get(&id).filter(|window| window.resizable) else {
            return Ok(());
        };
        let scale = match event.delta_mode() {
            WheelEvent::DOM_DELTA_LINE => 16.0,
            WheelEvent::DOM_DELTA_PAGE => f64::from(window.content.client_height()),
            _ => 1.0,
        };
        let delta_y = scale * event.delta_y();
        if !delta_y.is_finite() || delta_y == 0.0 {
            return Ok(());
        }
        let point = relative_point(&window.content, event);
        event.prevent_default();
        self.send(&Input::Scroll {
            id,
            x: point.x,
            y: point.y,
            delta_y,
        })
    }

    fn key_up(&mut self, event: &KeyboardEvent) -> Result<(), JsValue> {
        let code = event.code();
        if let Some(id) = self.interaction.keys.remove(&code) {
            event.prevent_default();
            self.send(&Input::Key {
                id,
                code: &code,
                pressed: false,
            })?;
        }
        Ok(())
    }

    pub(crate) fn reset_input(&mut self) -> Result<(), JsValue> {
        self.release_gesture()?;
        for (code, id) in std::mem::take(&mut self.interaction.keys) {
            self.send(&Input::Key {
                id,
                code: &code,
                pressed: false,
            })?;
        }
        self.set_hovered(None)
    }

    fn set_hovered(&mut self, next: Option<u32>) -> Result<(), JsValue> {
        if next != self.interaction.hovered {
            let previous = std::mem::replace(&mut self.interaction.hovered, next);
            if let Some(id) = previous {
                self.send(&Input::PointerLeave { id })?;
            }
        }
        Ok(())
    }

    fn send_point(&self, id: u32, point: Point) -> Result<(), JsValue> {
        self.send(&Input::PointerMove {
            id,
            x: point.x,
            y: point.y,
        })
    }

    fn send_button(
        &self,
        id: u32,
        point: Point,
        button: i16,
        pressed: bool,
    ) -> Result<(), JsValue> {
        self.send(&Input::PointerButton {
            id,
            x: point.x,
            y: point.y,
            button,
            pressed,
        })
    }
}

fn cursor(event: &PointerEvent) -> Point {
    Point {
        x: event.client_x(),
        y: event.client_y(),
    }
}

fn relative_point(element: &web_sys::HtmlElement, event: &MouseEvent) -> Point {
    let rect = element.get_bounding_client_rect();
    Point {
        x: (f64::from(event.client_x()) - rect.left()).floor() as i32,
        y: (f64::from(event.client_y()) - rect.top()).floor() as i32,
    }
}

fn release_capture(element: &web_sys::HtmlElement, pointer: i32) -> Result<(), JsValue> {
    if element.has_pointer_capture(pointer) {
        element.release_pointer_capture(pointer)?;
    }
    Ok(())
}

fn closest(event: &Event, selector: &str) -> Option<web_sys::Element> {
    event
        .target()?
        .dyn_into::<web_sys::Element>()
        .ok()?
        .closest(selector)
        .ok()?
}

fn event_window(event: &Event) -> Option<u32> {
    closest(event, "[data-window-id]")?
        .get_attribute("data-window-id")?
        .parse()
        .ok()
}

fn browser_shortcut(event: &KeyboardEvent) -> bool {
    let code = event.code();
    code == "F5"
        || code == "F6"
        || (event.meta_key() && matches!(code.as_str(), "KeyL" | "KeyR" | "KeyT" | "KeyW"))
        || (event.ctrl_key() && event.shift_key() && code == "KeyR")
}

pub(crate) fn bind(desktop: &Rc<RefCell<Desktop>>) -> Result<(), JsValue> {
    bind_event(desktop, "pointerdown", Desktop::pointer_down)?;
    bind_event(desktop, "pointermove", Desktop::pointer_move)?;
    bind_event(desktop, "pointerup", Desktop::pointer_end)?;
    bind_event(desktop, "pointercancel", Desktop::pointer_end)?;
    bind_event(desktop, "keydown", Desktop::key_down)?;
    bind_event(desktop, "keyup", Desktop::key_up)?;
    bind_event(desktop, "click", Desktop::switch_window)?;

    let root: EventTarget = desktop.borrow().root.clone().into();
    let wheel = Rc::clone(desktop);
    listen(&root, "wheel", move |event: WheelEvent| {
        report_error(wheel.borrow_mut().wheel(&event));
    })?;

    let document: EventTarget = desktop.borrow().document.clone().into();
    listen(&document, "contextmenu", |event: Event| {
        if closest(&event, ".window-content").is_some() {
            event.prevent_default();
        }
    })?;

    let browser: EventTarget = desktop.borrow().browser.clone().into();
    let blur = Rc::clone(desktop);
    listen(&browser, "blur", move |_: Event| {
        report_error(blur.borrow_mut().reset_input());
    })
}

fn bind_event<T>(
    desktop: &Rc<RefCell<Desktop>>,
    name: &str,
    handle: fn(&mut Desktop, &T) -> Result<(), JsValue>,
) -> Result<(), JsValue>
where
    T: wasm_bindgen::convert::FromWasmAbi + 'static,
{
    let document: EventTarget = desktop.borrow().document.clone().into();
    let desktop = Rc::clone(desktop);
    listen(&document, name, move |event: T| {
        report_error(handle(&mut desktop.borrow_mut(), &event));
    })
}

fn listen<T>(
    target: &EventTarget,
    name: &str,
    handle: impl FnMut(T) + 'static,
) -> Result<(), JsValue>
where
    T: wasm_bindgen::convert::FromWasmAbi + 'static,
{
    let callback = Closure::<dyn FnMut(T)>::new(handle);
    target.add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())?;
    // Page-level event handlers remain installed for the lifetime of this document.
    callback.forget();
    Ok(())
}
