//! Native representations of the Smithay browser session messages.

use std::{io::Cursor, num::NonZeroU64};

use anyhow::{Context, Result, anyhow, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use subtract_scene::{MAX_SCENE_BYTES, Scene};

const MAX_SURFACE_SIZE: u32 = 2048;
const MAX_RASTER_SCALE: u32 = 2;
const MAX_RASTER_SIZE: u32 = MAX_SURFACE_SIZE * MAX_RASTER_SCALE;
// Allow an incompressible Retina frame, PNG overhead, and the legacy Base64 envelope.
const MAX_PNG_BYTES: usize = (MAX_RASTER_SIZE as usize).pow(2) * 4 + 2 * 1024 * 1024;
pub(crate) const MAX_FRAME_MESSAGE_BYTES: usize = MAX_PNG_BYTES.div_ceil(3) * 4 + 4096;
const MAX_WINDOWS: usize = 128;
const MAX_CLIPBOARD_BYTES: usize = 1024 * 1024;
const SCENE_ENVELOPE_BYTES: usize = 128;
const REGION_SIZE: u32 = 128;
const MAX_REGIONS: usize = (MAX_RASTER_SIZE / REGION_SIZE).pow(2) as usize;

#[derive(Debug)]
pub(crate) enum Update {
    State {
        windows: Vec<Window>,
        native_close: bool,
        #[cfg(target_os = "macos")]
        native_clipboard: bool,
        #[cfg(target_os = "macos")]
        launchable_apps: Vec<LaunchableApp>,
    },
    Frame(Frame),
    Scene(SceneUpdate),
    RemoveSurface {
        id: u32,
        surface: u32,
    },
    ClipboardText {
        text: String,
    },
    MoveWindow {
        id: u32,
    },
}

#[derive(Debug, Deserialize)]
pub(crate) struct Window {
    pub(crate) id: u32,
    pub(crate) title: String,
    #[cfg(any(target_os = "macos", test))]
    #[serde(default)]
    pub(crate) app_id: Option<String>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    #[serde(default)]
    pub(crate) client_decorated: bool,
    #[cfg(any(target_os = "macos", test))]
    #[serde(default)]
    pub(crate) integrated_header: bool,
    #[serde(default)]
    pub(crate) resizable: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SceneUpdate {
    pub(crate) id: u32,
    pub(crate) surface: u32,
    #[serde(flatten)]
    pub(crate) scene: Scene,
}

#[derive(Debug)]
pub(crate) struct Frame {
    pub(crate) id: u32,
    pub(crate) surface: u32,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) scale: u32,
    pub(crate) popup: bool,
    pub(crate) reset: bool,
    pub(crate) trace_id: Option<NonZeroU64>,
    pub(crate) regions: Vec<Region>,
}

impl Frame {
    pub(crate) fn raster_size(&self) -> (u32, u32) {
        (self.width * self.scale, self.height * self.scale)
    }
}

#[derive(Debug)]
pub(crate) struct Region {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Input {
    DismissPopups,
    CloseWindow {
        id: u32,
    },
    #[cfg(target_os = "macos")]
    ClipboardCopy {
        id: u32,
    },
    #[cfg(target_os = "macos")]
    ClipboardPaste {
        id: u32,
        text: Option<String>,
    },
    #[cfg(any(target_os = "macos", test))]
    ColorScheme {
        scheme: ColorScheme,
    },
    #[cfg(target_os = "macos")]
    Focus {
        id: u32,
    },
    #[cfg(target_os = "macos")]
    LaunchApp {
        app: LaunchableApp,
    },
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
    Scroll {
        id: u32,
        x: f64,
        y: f64,
        delta_y: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        trace_id: Option<u64>,
    },
    Resize {
        id: u32,
        width: u32,
        height: u32,
    },
    Key {
        id: u32,
        code: String,
        pressed: bool,
    },
}

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LaunchableApp {
    Editor,
    Files,
    Terminal,
    GrokBot,
    OhMyPi,
    Firefox,
    #[serde(other)]
    Unknown,
}

#[cfg(target_os = "macos")]
impl LaunchableApp {
    pub(crate) const KNOWN: [Self; 6] = [
        Self::Editor,
        Self::Files,
        Self::Terminal,
        Self::GrokBot,
        Self::OhMyPi,
        Self::Firefox,
    ];

    pub(crate) fn matches(self, app_id: &str) -> bool {
        match self {
            Self::Editor => app_id == "com.system76.CosmicEdit",
            Self::Files => app_id == "com.system76.CosmicFiles",
            Self::Terminal => app_id == "com.system76.CosmicTerm",
            Self::GrokBot => matches!(app_id, "grok-bot" | "grokbot"),
            Self::OhMyPi => app_id == "com.subtractos.OhMyPi",
            Self::Firefox => matches!(app_id, "firefox" | "firefox-esr" | "org.mozilla.firefox"),
            Self::Unknown => false,
        }
    }
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ColorScheme {
    Light,
    Dark,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WireUpdate {
    State {
        windows: Vec<Window>,
        #[serde(default)]
        native_close: bool,
        #[cfg(target_os = "macos")]
        #[serde(default)]
        native_clipboard: bool,
        #[cfg(target_os = "macos")]
        #[serde(default)]
        launchable_apps: Vec<LaunchableApp>,
    },
    Frame(WireFrame),
    Scene(SceneUpdate),
    RemoveSurface {
        id: u32,
        surface: u32,
    },
    ClipboardText {
        text: String,
    },
    MoveWindow {
        id: u32,
    },
}

#[derive(Deserialize)]
struct WireFrame {
    id: u32,
    surface: u32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    #[serde(default = "unit_scale")]
    scale: u32,
    popup: bool,
    png: String,
}

const fn unit_scale() -> u32 {
    1
}

pub(crate) fn decode_update(message: &str) -> Result<Update> {
    match serde_json::from_str(message).context("parse Smithay session update")? {
        WireUpdate::State {
            windows,
            native_close,
            #[cfg(target_os = "macos")]
            native_clipboard,
            #[cfg(target_os = "macos")]
            launchable_apps,
        } => {
            ensure!(windows.len() <= MAX_WINDOWS, "too many remote windows");
            for window in &windows {
                validate_size(window.width, window.height)?;
            }
            Ok(Update::State {
                windows,
                native_close,
                #[cfg(target_os = "macos")]
                native_clipboard,
                #[cfg(target_os = "macos")]
                launchable_apps: LaunchableApp::KNOWN
                    .into_iter()
                    .filter(|app| launchable_apps.contains(app))
                    .collect(),
            })
        }
        WireUpdate::Frame(frame) => Ok(Update::Frame(decode_legacy_frame(frame)?)),
        WireUpdate::Scene(update) => {
            ensure!(
                message.len() <= MAX_SCENE_BYTES + SCENE_ENVELOPE_BYTES,
                "remote display list exceeds the size limit"
            );
            update
                .scene
                .validate()
                .map_err(|error| anyhow!("validate display list: {error}"))?;
            Ok(Update::Scene(update))
        }
        WireUpdate::RemoveSurface { id, surface } => Ok(Update::RemoveSurface { id, surface }),
        WireUpdate::ClipboardText { text } => {
            ensure!(
                text.len() <= MAX_CLIPBOARD_BYTES,
                "remote clipboard text exceeds the size limit"
            );
            Ok(Update::ClipboardText { text })
        }
        WireUpdate::MoveWindow { id } => Ok(Update::MoveWindow { id }),
    }
}

fn decode_legacy_frame(frame: WireFrame) -> Result<Frame> {
    let (width, height) = raster_size(frame.width, frame.height, frame.scale)?;
    ensure!(
        frame.png.len() <= MAX_PNG_BYTES.div_ceil(3) * 4,
        "encoded PNG exceeds the frame limit"
    );
    let bytes = STANDARD.decode(&frame.png).context("decode frame Base64")?;
    Ok(Frame {
        id: frame.id,
        surface: frame.surface,
        x: frame.x,
        y: frame.y,
        width: frame.width,
        height: frame.height,
        scale: frame.scale,
        popup: frame.popup,
        reset: true,
        trace_id: None,
        regions: vec![Region {
            x: 0,
            y: 0,
            width,
            height,
            rgba: decode_png(&bytes, width, height)
                .with_context(|| format!("decode remote surface {}", frame.surface))?,
        }],
    })
}

pub(crate) fn decode_regions(message: &[u8]) -> Result<Update> {
    let (magic, payload) = message
        .split_first_chunk::<4>()
        .context("truncated binary surface header")?;
    let (wire_scale, scale, traced) = match magic {
        b"SRG1" => (0, 1, false),
        b"SRG2" => (2, 2, false),
        b"SRT1" => (0, 1, true),
        b"SRT2" => (2, 2, true),
        _ => return Err(anyhow!("unsupported binary surface update")),
    };
    let (mut payload, trace_id) = if traced {
        let (payload, trace) = payload
            .split_last_chunk::<8>()
            .context("truncated binary surface trace identifier")?;
        let trace_id = NonZeroU64::new(u64::from_be_bytes(*trace))
            .context("invalid binary surface trace identifier")?;
        (payload, Some(trace_id))
    } else {
        (payload, None)
    };
    let id = read_u32(&mut payload)?;
    let surface = read_u32(&mut payload)?;
    let x = read_u32(&mut payload)? as i32;
    let y = read_u32(&mut payload)? as i32;
    let width = read_u32(&mut payload)?;
    let height = read_u32(&mut payload)?;
    let (raster_width, raster_height) = raster_size(width, height, scale)?;
    let (&[flags, scale_tag, count_hi, count_lo], mut payload) =
        payload
            .split_first_chunk::<4>()
            .context("truncated surface flags and region count")?;
    ensure!(
        flags & !0b11 == 0 && scale_tag == wire_scale,
        "invalid surface flags or scale tag"
    );
    let reset = flags & 0b10 != 0;
    let popup = flags & 0b01 != 0;
    let count = usize::from(u16::from_be_bytes([count_hi, count_lo]));
    let regions = read_regions(&mut payload, raster_width, raster_height, count, reset)?;
    ensure!(payload.is_empty(), "unexpected bytes after surface regions");
    Ok(Update::Frame(Frame {
        id,
        surface,
        x,
        y,
        width,
        height,
        scale,
        popup,
        reset,
        trace_id,
        regions,
    }))
}

fn read_regions(
    payload: &mut &[u8],
    width: u32,
    height: u32,
    count: usize,
    reset: bool,
) -> Result<Vec<Region>> {
    let columns = width.div_ceil(REGION_SIZE);
    let available = (columns * height.div_ceil(REGION_SIZE)) as usize;
    ensure!(count <= available, "surface region count exceeds its grid");
    ensure!(!reset || count == available, "incomplete surface reset");
    let mut changed = [false; MAX_REGIONS];
    let mut regions = Vec::with_capacity(count);
    for _ in 0..count {
        let x = read_u32(payload)?;
        let y = read_u32(payload)?;
        let region_width = read_u32(payload)?;
        let region_height = read_u32(payload)?;
        let len = read_u32(payload)? as usize;
        ensure!(
            x < width
                && y < height
                && x % REGION_SIZE == 0
                && y % REGION_SIZE == 0
                && region_width == (width - x).min(REGION_SIZE)
                && region_height == (height - y).min(REGION_SIZE),
            "invalid region geometry for its surface grid"
        );
        let index = (y / REGION_SIZE * columns + x / REGION_SIZE) as usize;
        ensure!(!changed[index], "duplicate surface region");
        changed[index] = true;
        let (png, rest) = payload
            .split_at_checked(len)
            .context("truncated region PNG")?;
        *payload = rest;
        regions.push(Region {
            x,
            y,
            width: region_width,
            height: region_height,
            rgba: decode_png(png, region_width, region_height).context("decode surface region")?,
        });
    }
    Ok(regions)
}

fn read_u32(payload: &mut &[u8]) -> Result<u32> {
    let (bytes, rest) = payload
        .split_first_chunk::<4>()
        .context("truncated surface update")?;
    *payload = rest;
    Ok(u32::from_be_bytes(*bytes))
}

fn validate_size(width: u32, height: u32) -> Result<()> {
    ensure!(
        (1..=MAX_SURFACE_SIZE).contains(&width) && (1..=MAX_SURFACE_SIZE).contains(&height),
        "invalid Wayland surface size {width}×{height}"
    );
    Ok(())
}

fn raster_size(width: u32, height: u32, scale: u32) -> Result<(u32, u32)> {
    validate_size(width, height)?;
    ensure!(
        (1..=MAX_RASTER_SCALE).contains(&scale),
        "unsupported Wayland raster scale {scale}"
    );
    Ok((width * scale, height * scale))
}

fn decode_png(bytes: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    ensure!(bytes.len() <= MAX_PNG_BYTES, "PNG exceeds the frame limit");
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

    fn test_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .expect("encode sample PNG header")
            .write_image_data(rgba)
            .expect("encode sample PNG pixels");
        png
    }

    fn test_frame() -> serde_json::Value {
        json!({
            "type": "frame",
            "id": 2,
            "surface": 4,
            "x": -12,
            "y": 65,
            "width": 2,
            "height": 1,
            "popup": true,
            "png": STANDARD.encode(test_png(2, 1, &[255, 0, 0, 128, 0, 128, 0, 255]))
        })
    }

    fn region_header(flags: u8, count: u16) -> Vec<u8> {
        let mut message = b"SRG1".to_vec();
        for value in [2_u32, 4, (-12_i32) as u32, 65, 129, 1] {
            message.extend_from_slice(&value.to_be_bytes());
        }
        message.extend_from_slice(&[flags, 0]);
        message.extend_from_slice(&count.to_be_bytes());
        message
    }

    fn push_region(message: &mut Vec<u8>, x: u32, width: u32, rgba: &[u8]) {
        push_tile(message, [x, 0, width, 1], rgba);
    }

    fn push_tile(message: &mut Vec<u8>, rectangle: [u32; 4], rgba: &[u8]) {
        let [_, _, width, height] = rectangle;
        let png = test_png(width, height, rgba);
        for value in rectangle.into_iter().chain([png.len() as u32]) {
            message.extend_from_slice(&value.to_be_bytes());
        }
        message.extend_from_slice(&png);
    }

    #[test]
    fn retina_reset_uses_physical_tiles_and_logical_popup_bounds() {
        let mut message = region_header(0b11, 2);
        message[..4].copy_from_slice(b"SRG2");
        message[20..24].copy_from_slice(&65_u32.to_be_bytes());
        message[29] = 2;
        push_tile(&mut message, [0, 0, 128, 2], &[0; 128 * 2 * 4]);
        let edge = [255, 40, 9, 128].repeat(4);
        push_tile(&mut message, [128, 0, 2, 2], &edge);
        let Update::Frame(frame) = decode_regions(&message).expect("decode a Retina popup") else {
            panic!("expected binary popup frame");
        };
        assert_eq!(
            (frame.x, frame.y, frame.width, frame.height),
            (-12, 65, 65, 1)
        );
        assert_eq!(frame.scale, 2);
        assert_eq!(frame.raster_size(), (130, 2));
        assert_eq!(frame.regions[1].x, 128);
        assert_eq!(frame.regions[1].rgba, edge);
        assert!(frame.trace_id.is_none());

        message[..4].copy_from_slice(b"SRT2");
        message.extend_from_slice(&73_u64.to_be_bytes());
        let Update::Frame(traced) = decode_regions(&message).expect("decode a traced Retina popup")
        else {
            panic!("expected traced binary popup frame");
        };
        assert_eq!(traced.trace_id, NonZeroU64::new(73));
        assert_eq!(traced.raster_size(), frame.raster_size());
        assert_eq!(traced.regions[1].rgba, frame.regions[1].rgba);

        message[29] = 0;
        assert!(
            decode_regions(&message).is_err(),
            "SRT2 must identify 2× pixels"
        );
        assert_eq!(
            raster_size(2048, 2048, 2).expect("max Retina extent"),
            (4096, 4096)
        );
    }

    #[test]
    fn retina_json_retains_legacy_logical_geometry_and_straight_alpha() {
        let mut message = test_frame();
        let pixels = [90, 127, 220, 64].repeat(8);
        message["scale"] = 2.into();
        message["png"] = STANDARD.encode(test_png(4, 2, &pixels)).into();
        let Update::Frame(frame) = decode_update(&message.to_string()).expect("decode Retina PNG")
        else {
            panic!("expected JSON popup frame");
        };
        assert_eq!(
            (frame.x, frame.y, frame.width, frame.height),
            (-12, 65, 2, 1)
        );
        assert_eq!(frame.raster_size(), (4, 2));
        assert_eq!((frame.regions[0].width, frame.regions[0].height), (4, 2));
        assert_eq!(frame.regions[0].rgba, pixels);
        for invalid_scale in [0, 1, 3] {
            message["scale"] = invalid_scale.into();
            assert!(decode_update(&message.to_string()).is_err());
        }
    }

    #[test]
    fn decodes_a_partial_edge_region_and_a_geometry_only_update() {
        let mut message = region_header(0b01, 1);
        push_region(&mut message, 128, 1, &[18, 180, 10, 255]);
        let Update::Frame(frame) = decode_regions(&message).expect("decode popup edge update")
        else {
            panic!("expected binary popup frame");
        };
        assert_eq!((frame.id, frame.surface, frame.x, frame.y), (2, 4, -12, 65));
        assert!(frame.popup && !frame.reset);
        assert_eq!((frame.width, frame.height), (129, 1));
        assert_eq!(frame.scale, 1);
        let region = &frame.regions[0];
        assert_eq!(
            (region.x, region.y, region.width, region.height),
            (128, 0, 1, 1)
        );
        assert_eq!(region.rgba, [18, 180, 10, 255]);
        let Update::Frame(motion) =
            decode_regions(&region_header(0b01, 0)).expect("decode popup motion")
        else {
            panic!("expected binary popup frame");
        };
        assert!(motion.regions.is_empty());
    }

    #[test]
    fn a_traced_frame_requires_exactly_one_nonzero_identifier() {
        let mut message = region_header(0, 1);
        push_region(&mut message, 128, 1, &[18, 180, 10, 255]);
        message[..4].copy_from_slice(b"SRT1");
        let footer = message.len();
        message.extend_from_slice(&0_u64.to_be_bytes());
        assert!(decode_regions(&message).is_err(), "zero is reserved");

        message[footer..].copy_from_slice(&812_u64.to_be_bytes());
        let Update::Frame(traced) = decode_regions(&message).expect("decode traced region") else {
            panic!("expected traced binary frame");
        };
        assert_eq!(traced.trace_id, NonZeroU64::new(812));
        assert_eq!(traced.regions[0].rgba, [18, 180, 10, 255]);
        assert!(decode_regions(&message[..message.len() - 1]).is_err());
        message.push(1);
        assert!(decode_regions(&message).is_err());
    }

    #[test]
    fn a_reset_must_cover_each_tile_once_and_consume_the_message() {
        let mut incomplete = region_header(0b10, 1);
        push_region(&mut incomplete, 128, 1, &[0; 4]);
        assert!(decode_regions(&incomplete).is_err());

        let mut duplicate = region_header(0b10, 2);
        push_region(&mut duplicate, 128, 1, &[0; 4]);
        push_region(&mut duplicate, 128, 1, &[0; 4]);
        assert!(decode_regions(&duplicate).is_err());

        let mut complete = region_header(0b10, 2);
        push_region(&mut complete, 128, 1, &[0; 4]);
        push_region(&mut complete, 0, 128, &[0; 128 * 4]);
        assert!(decode_regions(&complete).is_ok());
        assert!(decode_regions(&complete[..complete.len() - 1]).is_err());
        complete.push(0);
        assert!(decode_regions(&complete).is_err());
    }

    #[test]
    fn rejects_unaligned_or_cropped_tiles_and_unknown_flags() {
        let mut unaligned = region_header(0, 1);
        push_region(&mut unaligned, 127, 1, &[0; 4]);
        assert!(decode_regions(&unaligned).is_err());

        let mut cropped = region_header(0, 1);
        push_region(&mut cropped, 0, 1, &[0; 4]);
        assert!(decode_regions(&cropped).is_err());
        assert!(decode_regions(&region_header(0b100, 0)).is_err());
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
        assert_eq!(frame.scale, 1);
        assert!(frame.popup);
        assert!(frame.reset);
        assert_eq!(frame.regions.len(), 1);
        assert_eq!(frame.regions[0].rgba, [255, 0, 0, 128, 0, 128, 0, 255]);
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

    #[test]
    fn serializes_a_scroll_identifier_only_for_traced_input() {
        let scroll = |trace_id| {
            serde_json::to_value(Input::Scroll {
                id: 2,
                x: 16.0,
                y: 24.0,
                delta_y: 12.0,
                trace_id,
            })
            .expect("serialize native scroll input")
        };
        let mut expected =
            json!({"type": "scroll", "id": 2, "x": 16.0, "y": 24.0, "delta_y": 12.0});
        assert_eq!(scroll(None), expected);
        expected["trace_id"] = 123.into();
        assert_eq!(scroll(Some(123)), expected);
    }

    #[test]
    fn accepts_existing_window_snapshots_without_decoration_metadata() {
        let update = decode_update(
            r#"{"type":"state","windows":[{"id":1,"title":"Notes","width":360,"height":220}]}"#,
        )
        .expect("accept a snapshot from an older server");
        let Update::State {
            windows,
            native_close,
            #[cfg(target_os = "macos")]
            native_clipboard,
            #[cfg(target_os = "macos")]
            launchable_apps,
        } = update
        else {
            panic!("expected a window snapshot, got {update:?}");
        };
        assert!(!windows[0].client_decorated);
        assert!(!windows[0].integrated_header);
        assert!(!windows[0].resizable);
        assert_eq!(windows[0].app_id, None);
        assert!(!native_close);
        #[cfg(target_os = "macos")]
        {
            assert!(!native_clipboard);
            assert!(launchable_apps.is_empty());
        }
    }

    #[test]
    fn decodes_native_close_and_prepared_window_header() {
        let update = decode_update(
            r#"{"type":"state","native_close":true,"native_clipboard":true,"windows":[{"id":3,"title":"New terminal","app_id":"com.system76.CosmicTerm","width":760,"height":492,"integrated_header":true}]}"#,
        ).expect("accept window identity from a current server");
        let Update::State {
            windows,
            native_close,
            #[cfg(target_os = "macos")]
            native_clipboard,
            ..
        } = update
        else {
            panic!("expected a window snapshot, got {update:?}");
        };
        assert_eq!(
            windows[0].app_id.as_deref(),
            Some("com.system76.CosmicTerm")
        );
        assert!(windows[0].integrated_header);
        assert!(native_close);
        #[cfg(target_os = "macos")]
        assert!(native_clipboard);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn decodes_app_launchers_with_zero_windows_and_ignores_unknown_ids() {
        use super::LaunchableApp;

        let update = decode_update(
            r#"{"type":"state","windows":[],"launchable_apps":["future_app","grok_bot","grok_bot","oh_my_pi"]}"#,
        )
        .expect("decode an app catalog without windows");
        let Update::State {
            windows,
            launchable_apps,
            ..
        } = update
        else {
            panic!("expected a state update, got {update:?}");
        };
        assert!(windows.is_empty());
        assert_eq!(
            launchable_apps,
            [LaunchableApp::GrokBot, LaunchableApp::OhMyPi]
        );
        assert_eq!(
            serde_json::to_value(Input::LaunchApp {
                app: LaunchableApp::GrokBot
            })
            .unwrap(),
            json!({ "type": "launch_app", "app": "grok_bot" })
        );
    }

    #[test]
    fn serializes_macos_appearance_and_window_close() {
        for (scheme, expected) in [(ColorScheme::Light, "light"), (ColorScheme::Dark, "dark")] {
            assert_eq!(
                serde_json::to_value(Input::ColorScheme { scheme }).expect("serialize appearance"),
                json!({ "type": "color_scheme", "scheme": expected })
            );
        }
        assert_eq!(
            serde_json::to_value(Input::CloseWindow { id: 7 }).expect("serialize close"),
            json!({ "type": "close_window", "id": 7 })
        );
    }

    #[test]
    fn decodes_text_and_rectangles_as_a_bounded_scene() {
        let mut message = json!({
            "type": "scene", "id": 1, "surface": 2, "width": 320, "height": 200,
            "commands": [
                { "op": "rect", "x": 0, "y": 0, "width": 320, "height": 200, "color": 0xffffff },
                { "op": "text", "x": 16, "y": 16, "scale": 2, "color": 0, "text": "A" }
            ]
        });
        let Update::Scene(update) =
            decode_update(&message.to_string()).expect("decode display list")
        else {
            panic!("expected a scene update");
        };
        assert_eq!((update.id, update.surface), (1, 2));
        assert_eq!(update.scene.commands.len(), 2);
        assert!(update.scene.rectangles().len() > 2);

        message["commands"][1]["scale"] = 0.into();
        assert!(decode_update(&message.to_string()).is_err());
    }

    #[test]
    fn preserves_copied_link_text() {
        let link = "https://example.com/search?q=café&lang=fr";
        let message = json!({ "type": "clipboard_text", "text": link });
        let update = decode_update(&message.to_string()).expect("accept a copied link");
        let Update::ClipboardText { text } = update else {
            panic!("expected clipboard text, got {update:?}");
        };
        assert_eq!(text, link);
    }
}
