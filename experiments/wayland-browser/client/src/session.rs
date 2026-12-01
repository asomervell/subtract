//! The browser's same-origin WebSocket and reconnect timer.

use std::{cell::RefCell, rc::Rc};

use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{Event, MessageEvent, WebSocket, Window};

use crate::{Desktop, protocol::Update, report_error};

pub(crate) struct Connection {
    pub(crate) socket: WebSocket,
    // These callbacks live for exactly as long as this connection.
    _message: Closure<dyn FnMut(MessageEvent)>,
    _close: Closure<dyn FnMut(Event)>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.socket.set_onmessage(None);
        self.socket.set_onclose(None);
    }
}

pub(crate) fn connect(desktop: &Rc<RefCell<Desktop>>) -> Result<(), JsValue> {
    let browser = desktop.borrow().browser.clone();
    let location = browser.location();
    let scheme = if location.protocol()? == "https:" {
        "wss"
    } else {
        "ws"
    };
    let socket = WebSocket::new(&format!("{scheme}://{}/session?scenes=1", location.host()?))?;
    let on_message = Rc::downgrade(desktop);
    let message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let Some(desktop) = on_message.upgrade() else {
            return;
        };
        if let Some(data) = event.data().as_string() {
            match serde_json::from_str::<Update>(&data) {
                Ok(update) => report_error(desktop.borrow_mut().apply(update)),
                Err(error) => report_error(Err(JsValue::from_str(&format!(
                    "Invalid session update: {error}"
                )))),
            }
        }
    });
    let on_close = Rc::downgrade(desktop);
    let close = Closure::<dyn FnMut(Event)>::new(move |_: Event| {
        let Some(desktop) = on_close.upgrade() else {
            return;
        };
        desktop.borrow_mut().mark_disconnected();
        report_error(retry(&desktop));
    });
    socket.set_onmessage(Some(message.as_ref().unchecked_ref()));
    socket.set_onclose(Some(close.as_ref().unchecked_ref()));
    desktop.borrow_mut().connection = Some(Connection {
        socket,
        _message: message,
        _close: close,
    });
    Ok(())
}

fn retry(desktop: &Rc<RefCell<Desktop>>) -> Result<(), JsValue> {
    let browser: Window = desktop.borrow().browser.clone();
    let desktop = Rc::downgrade(desktop);
    let resume = Closure::once_into_js(move || {
        if let Some(desktop) = desktop.upgrade()
            && let Err(error) = connect(&desktop)
        {
            report_error(Err(error));
            report_error(retry(&desktop));
        }
    });
    browser.set_timeout_with_callback_and_timeout_and_arguments_0(resume.unchecked_ref(), 750)?;
    Ok(())
}
