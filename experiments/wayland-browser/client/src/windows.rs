//! Placement and presentation of remote surfaces in the desktop.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, HtmlElement, HtmlImageElement, Storage};

use crate::protocol::{Frame, WindowState};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(crate) struct Point {
    pub(crate) x: i32,
    pub(crate) y: i32,
}

pub(crate) struct AppWindow {
    pub(crate) element: HtmlElement,
    pub(crate) titlebar: HtmlElement,
    pub(crate) content: HtmlElement,
    pub(crate) position: Point,
    title: HtmlElement,
    surfaces: BTreeMap<u32, HtmlImageElement>,
}

impl AppWindow {
    pub(crate) fn new(
        document: &Document,
        desktop: &HtmlElement,
        state: &WindowState,
        position: Point,
    ) -> Result<Self, JsValue> {
        let element = html_element(document, "article", "app-window")?;
        element.set_attribute("data-window-id", &state.id.to_string())?;
        element.set_tab_index(0);
        let titlebar = html_element(document, "header", "window-titlebar")?;
        let title = html_element(document, "h2", "window-title")?;
        title.set_id(&format!("app-title-{}", state.id));
        element.set_attribute("aria-labelledby", &title.id())?;
        let content = html_element(document, "div", "window-content")?;

        titlebar.append_child(&title)?;
        element.append_child(&titlebar)?;
        element.append_child(&content)?;

        let window = Self {
            element,
            titlebar,
            content,
            position,
            title,
            surfaces: BTreeMap::new(),
        };
        window.update(state)?;
        place(&window.element, position)?;
        desktop.append_child(&window.element)?;
        Ok(window)
    }

    pub(crate) fn update(&self, state: &WindowState) -> Result<(), JsValue> {
        self.title.set_text_content(Some(&state.title));
        self.content
            .style()
            .set_property("width", &format!("{}px", state.width))?;
        self.content
            .style()
            .set_property("height", &format!("{}px", state.height))
    }

    pub(crate) fn show_frame(&mut self, frame: Frame) -> Result<(), JsValue> {
        let image = match self.surfaces.entry(frame.surface) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let image = HtmlImageElement::new()?;
                image.set_alt("");
                image.set_draggable(false);
                image.set_attribute("data-surface-id", &frame.surface.to_string())?;
                self.content.append_child(&image)?;
                entry.insert(image)
            }
        };

        image.set_attribute("data-popup", if frame.popup { "true" } else { "false" })?;
        image.set_width(frame.width);
        image.set_height(frame.height);
        place(
            image.unchecked_ref(),
            Point {
                x: frame.x,
                y: frame.y,
            },
        )?;
        image.set_src(&format!("data:image/png;base64,{}", frame.png));
        Ok(())
    }

    pub(crate) fn remove_surface(&mut self, id: u32) {
        if let Some(image) = self.surfaces.remove(&id) {
            image.remove();
        }
    }

    pub(crate) fn clear_surfaces(&mut self) {
        for image in std::mem::take(&mut self.surfaces).into_values() {
            image.remove();
        }
    }

    pub(crate) fn move_to(&mut self, position: Point) -> Result<(), JsValue> {
        place(&self.element, position)?;
        self.position = position;
        Ok(())
    }
}

pub(crate) fn html_element(
    document: &Document,
    tag: &str,
    class: &str,
) -> Result<HtmlElement, JsValue> {
    let element: HtmlElement = document.create_element(tag)?.dyn_into()?;
    element.set_class_name(class);
    Ok(element)
}

fn place(element: &HtmlElement, point: Point) -> Result<(), JsValue> {
    element
        .style()
        .set_property("left", &format!("{}px", point.x))?;
    element
        .style()
        .set_property("top", &format!("{}px", point.y))
}

pub(crate) fn load_position(storage: Option<&Storage>, id: u32) -> Option<Point> {
    let content = storage?.get_item(&format!("window-position-{id}")).ok()??;
    serde_json::from_str(&content).ok()
}

pub(crate) fn save_position(storage: Option<&Storage>, id: u32, position: Point) {
    if let Some(storage) = storage
        && let Ok(content) = serde_json::to_string(&position)
    {
        let _ = storage.set_item(&format!("window-position-{id}"), &content);
    }
}
