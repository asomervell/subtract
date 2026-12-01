//! Native representations of the Smithay browser session messages.

use std::io::Cursor;

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

const MAX_SURFACE_SIZE: u32 = 2048;
const MAX_PNG_BYTES: usize = 20 * 1024 * 1024;
const MAX_WINDOWS: usize = 128;

#[derive(Debug)]
pub(crate) enum Update {
    State { windows: Vec<Window> },
    Frame(Frame),
    RemoveSurface { id: u32, surface: u32 },
}

#[derive(Debug, Deserialize)]
pub(crate) struct Window {
    pub(crate) id: u32,
    pub(crate) title: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

#[derive(Debug)]
pub(crate) struct Frame {
    pub(crate) id: u32,
    pub(crate) surface: u32,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) popup: bool,
    pub(crate) rgba: Vec<u8>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Input {
    DismissPopups,
    PointerMove {
        id: u32,
        x: f64,
        y: f64,
    },
    PointerButton {
        id: u32,
        x: f64,
        y: f64,
        button: u8,
        pressed: bool,
    },
    PointerLeave {
        id: u32,
    },
    Key {
        id: u32,
        code: String,
        pressed: bool,
    },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WireUpdate {
    State { windows: Vec<Window> },
    Frame(WireFrame),
    RemoveSurface { id: u32, surface: u32 },
}

#[derive(Deserialize)]
struct WireFrame {
    id: u32,
    surface: u32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    popup: bool,
    png: String,
}

pub(crate) fn decode_update(message: &str) -> Result<Update> {
    match serde_json::from_str(message).context("parse Smithay session update")? {
        WireUpdate::State { windows } => {
            ensure!(windows.len() <= MAX_WINDOWS, "too many remote windows");
            for window in &windows {
                validate_size(window.width, window.height)?;
            }
            Ok(Update::State { windows })
        }
        WireUpdate::Frame(frame) => Ok(Update::Frame(Frame {
            id: frame.id,
            surface: frame.surface,
            x: frame.x,
            y: frame.y,
            width: frame.width,
            height: frame.height,
            popup: frame.popup,
            rgba: decode_png(&frame.png, frame.width, frame.height)
                .with_context(|| format!("decode remote surface {}", frame.surface))?,
        })),
        WireUpdate::RemoveSurface { id, surface } => Ok(Update::RemoveSurface { id, surface }),
    }
}

fn validate_size(width: u32, height: u32) -> Result<()> {
    ensure!(
        (1..=MAX_SURFACE_SIZE).contains(&width) && (1..=MAX_SURFACE_SIZE).contains(&height),
        "invalid Wayland surface size {width}×{height}"
    );
    Ok(())
}

fn decode_png(encoded: &str, width: u32, height: u32) -> Result<Vec<u8>> {
    validate_size(width, height)?;
    ensure!(
        encoded.len() <= MAX_PNG_BYTES.div_ceil(3) * 4,
        "encoded PNG exceeds the frame limit"
    );
    let bytes = STANDARD.decode(encoded).context("decode frame Base64")?;
    let limits = png::Limits {
        bytes: MAX_PNG_BYTES,
    };
    let mut reader = png::Decoder::new_with_limits(Cursor::new(bytes), limits)
        .read_info()
        .context("read frame PNG header")?;
    let info = reader.info();
    ensure!(
        (info.width, info.height) == (width, height),
        "PNG size differs from the announced surface size"
    );
    ensure!(
        info.color_type == png::ColorType::Rgba
            && info.bit_depth == png::BitDepth::Eight
            && info.animation_control.is_none(),
        "expected a non-animated RGBA8 PNG"
    );
    let mut rgba = vec![0; (width * height * 4) as usize];
    reader
        .next_frame(&mut rgba)
        .context("read frame PNG pixels")?;
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn test_frame() -> serde_json::Value {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .expect("encode sample PNG header")
            .write_image_data(&[255, 0, 0, 128, 0, 128, 0, 255])
            .expect("encode sample PNG pixels");
        json!({
            "type": "frame",
            "id": 2,
            "surface": 4,
            "x": -12,
            "y": 65,
            "width": 2,
            "height": 1,
            "popup": true,
            "png": STANDARD.encode(png)
        })
    }

    #[test]
    fn decodes_popup_pixels_and_preserves_surface_location() {
        let update = decode_update(&test_frame().to_string()).expect("accept a native popup");
        let Update::Frame(frame) = update else {
            panic!("expected frame, got {update:?}");
        };
        assert_eq!((frame.id, frame.surface), (2, 4));
        assert_eq!((frame.x, frame.y), (-12, 65));
        assert_eq!((frame.width, frame.height), (2, 1));
        assert!(frame.popup);
        assert_eq!(frame.rgba, [255, 0, 0, 128, 0, 128, 0, 255]);
    }

    #[test]
    fn rejects_frames_with_inconsistent_or_out_of_range_dimensions() {
        for width in [0, 3, 2049] {
            let mut frame = test_frame();
            frame["width"] = width.into();
            assert!(decode_update(&frame.to_string()).is_err());
        }
    }

    #[test]
    fn serializes_input_in_the_existing_wire_format() {
        let button = Input::PointerButton {
            id: 2,
            x: -8.0,
            y: 81.0,
            button: 0,
            pressed: true,
        };
        assert_eq!(
            serde_json::to_value(button).expect("serialize native pointer input"),
            json!({
                "type": "pointer_button",
                "id": 2,
                "x": -8.0,
                "y": 81.0,
                "button": 0,
                "pressed": true
            })
        );
    }
}
