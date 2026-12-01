//! Messages carried by the browser session.

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Update {
    State { windows: Vec<WindowState> },
    Frame(Frame),
    RemoveSurface { id: u32, surface: u32 },
}

#[derive(Debug, Deserialize)]
pub(crate) struct WindowState {
    pub(crate) id: u32,
    pub(crate) title: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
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
}
