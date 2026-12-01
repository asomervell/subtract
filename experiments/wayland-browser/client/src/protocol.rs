//! Messages carried by the browser session.

use serde::{Deserialize, Serialize};
use subtract_scene::Scene;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Update {
    State { windows: Vec<WindowState> },
    Frame(Frame),
    Scene(SceneFrame),
    RemoveSurface { id: u32, surface: u32 },
}

#[derive(Debug, Deserialize)]
pub(crate) struct WindowState {
    pub(crate) id: u32,
    pub(crate) title: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    #[serde(default)]
    pub(crate) resizable: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SceneFrame {
    pub(crate) id: u32,
    pub(crate) surface: u32,
    #[serde(flatten)]
    pub(crate) scene: Scene,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Frame {
    pub(crate) id: u32,
    pub(crate) surface: u32,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) popup: bool,
    pub(crate) png: String,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Input<'a> {
    DismissPopups,
    Focus {
        id: u32,
    },
    PointerMove {
        id: u32,
        x: i32,
        y: i32,
    },
    PointerButton {
        id: u32,
        x: i32,
        y: i32,
        button: i16,
        pressed: bool,
    },
    PointerLeave {
        id: u32,
    },
    Scroll {
        id: u32,
        x: i32,
        y: i32,
        delta_y: f64,
    },
    Key {
        id: u32,
        code: &'a str,
        pressed: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::{Input, Update};
    use serde_json::{json, to_value};
    use subtract_scene::Rectangle;

    #[test]
    fn reads_popup_offset_from_flat_frame() {
        let message = json!({
            "type": "frame",
            "id": 2,
            "surface": 4,
            "x": -12,
            "y": 65,
            "width": 200,
            "height": 120,
            "popup": true,
            "png": "image data"
        });
        match serde_json::from_value::<Update>(message).expect("valid popup frame") {
            Update::Frame(frame) => {
                assert!(frame.popup);
                assert_eq!((frame.id, frame.surface), (2, 4));
                assert_eq!((frame.x, frame.y), (-12, 65));
            }
            other => panic!("expected a surface frame, received {other:?}"),
        }
    }

    #[test]
    fn sends_popup_coordinates_in_window_space() {
        let input = Input::PointerButton {
            id: 2,
            x: -8,
            y: 81,
            button: 0,
            pressed: true,
        };
        assert_eq!(
            to_value(input).expect("serializable pointer input"),
            json!({
                "type": "pointer_button",
                "id": 2,
                "x": -8,
                "y": 81,
                "button": 0,
                "pressed": true
            })
        );
    }

    #[test]
    fn reads_a_scene_with_window_and_surface_ids() {
        let message = json!({
            "type": "scene",
            "id": 2,
            "surface": 4,
            "width": 180,
            "height": 100,
            "commands": [{ "op": "rect", "x": 0, "y": 0, "width": 180,
                           "height": 100, "color": 0x123456 }]
        });
        let Update::Scene(frame) = serde_json::from_value(message).expect("valid scene") else {
            panic!("expected a scene update");
        };
        assert_eq!((frame.id, frame.surface), (2, 4));
        assert_eq!(
            frame.scene.rectangles(),
            [Rectangle {
                x: 0,
                y: 0,
                width: 180,
                height: 100,
                color: 0x12_34_56,
            }]
        );
    }
}
