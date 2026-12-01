//! The local controls that select an open workspace window.

use std::collections::BTreeMap;

use wasm_bindgen::JsValue;
use web_sys::{Document, HtmlElement};

use crate::{protocol::WindowState, windows::html_element};

pub(crate) struct WindowSwitcher {
    element: HtmlElement,
    buttons: BTreeMap<u32, HtmlElement>,
    selected: Option<u32>,
}

impl WindowSwitcher {
    pub(crate) fn new(element: HtmlElement) -> Self {
        Self {
            element,
            buttons: BTreeMap::new(),
            selected: None,
        }
    }

    pub(crate) fn sync(
        &mut self,
        document: &Document,
        windows: &[WindowState],
    ) -> Result<(), JsValue> {
        self.buttons.retain(|id, button| {
            let live = windows.iter().any(|window| window.id == *id);
            if !live {
                button.remove();
            }
            live
        });
        self.selected = self.selected.filter(|id| self.buttons.contains_key(id));

        for window in windows {
            let button = match self.buttons.entry(window.id) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let button = html_element(document, "button", "window-switch")?;
                    button.set_attribute("type", "button")?;
                    button.set_attribute("data-switch-window", &window.id.to_string())?;
                    button.set_attribute("aria-controls", &format!("app-window-{}", window.id))?;
                    self.element.append_child(&button)?;
                    entry.insert(button)
                }
            };
            if button.text_content().as_deref() != Some(&window.title) {
                button.set_text_content(Some(&window.title));
                button.set_title(&window.title);
            }
        }
        self.element.set_hidden(self.buttons.len() < 2);
        Ok(())
    }

    pub(crate) fn select(&mut self, id: u32) -> Result<(), JsValue> {
        if let Some(previous) = self
            .selected
            .and_then(|previous| self.buttons.get(&previous))
        {
            previous.remove_attribute("aria-current")?;
        }
        if let Some(button) = self.buttons.get(&id) {
            button.set_attribute("aria-current", "true")?;
            self.selected = Some(id);
        }
        Ok(())
    }

    pub(crate) fn hide(&self) {
        self.element.set_hidden(true);
    }

    pub(crate) fn visible(&self) -> bool {
        !self.element.hidden()
    }

    pub(crate) fn focus(&self) -> Result<(), JsValue> {
        if let Some(button) = self
            .selected
            .and_then(|id| self.buttons.get(&id))
            .or_else(|| self.buttons.values().next())
        {
            button.focus()?;
        }
        Ok(())
    }
}
