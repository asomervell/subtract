//! Rasterize validated portable drawing commands into the local browser canvas.

use subtract_scene::Scene;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d, Document, HtmlCanvasElement};

const MAX_CANVAS_EDGE: f64 = 4_096.0;

pub(crate) struct SceneCanvas {
    pub(crate) element: HtmlCanvasElement,
    context: CanvasRenderingContext2d,
}

impl SceneCanvas {
    pub(crate) fn new(document: &Document) -> Result<Self, JsValue> {
        let element: HtmlCanvasElement = document.create_element("canvas")?.dyn_into()?;
        let context = element
            .get_context("2d")?
            .ok_or_else(|| JsValue::from_str("Could not open the scene canvas"))?
            .dyn_into()?;
        Ok(Self { element, context })
    }

    pub(crate) fn draw(&self, scene: &Scene, device_scale: f64) -> Result<(), JsValue> {
        scene.validate().map_err(JsValue::from_str)?;
        let width = f64::from(scene.width);
        let height = f64::from(scene.height);
        let scale = device_scale
            .max(1.0)
            .min(MAX_CANVAS_EDGE / width.max(height));
        let pixel_width = (width * scale).round() as u32;
        let pixel_height = (height * scale).round() as u32;
        if (self.element.width(), self.element.height()) != (pixel_width, pixel_height) {
            self.element.set_width(pixel_width);
            self.element.set_height(pixel_height);
        }
        let style = self.element.style();
        style.set_property("width", &format!("{}px", scene.width))?;
        style.set_property("height", &format!("{}px", scene.height))?;
        self.context.set_transform(
            f64::from(pixel_width) / width,
            0.0,
            0.0,
            f64::from(pixel_height) / height,
            0.0,
            0.0,
        )?;
        self.context.clear_rect(0.0, 0.0, width, height);
        self.fill_scene(scene);
        Ok(())
    }

    fn fill_scene(&self, scene: &Scene) {
        let mut color = None;
        for rectangle in scene.rectangles() {
            if color != Some(rectangle.color) {
                color = Some(rectangle.color);
                self.context
                    .set_fill_style_str(&format!("#{:06x}", rectangle.color));
            }
            self.context.fill_rect(
                f64::from(rectangle.x),
                f64::from(rectangle.y),
                f64::from(rectangle.width),
                f64::from(rectangle.height),
            );
        }
    }
}
