use std::{collections::BTreeMap, sync::Arc, time::Instant};

use serde::{Deserialize, Serialize};
use subtract_scene::Scene;
use wayland_browser::appearance::ColorScheme;

use crate::apps::RemoteApp;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Window {
    pub id: u32,
    pub title: String,
    pub app_id: Option<String>,
    pub width: i32,
    pub height: i32,
    pub client_decorated: bool,
    pub integrated_header: bool,
    pub resizable: bool,
}

#[derive(Debug)]
pub(crate) struct SceneFrame {
    pub id: u32,
    pub surface: u32,
    pub scene: Arc<Scene>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Frame {
    pub id: u32,
    pub surface: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: u8,
    pub popup: bool,
    #[serde(skip)]
    pub(crate) trace: Option<FrameTrace>,
    #[serde(skip)]
    pub tiles: Vec<Arc<Tile>>,
    #[serde(skip)]
    pub pixels: Arc<Vec<u8>>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct FrameTrace {
    pub(crate) id: u64,
    pub(crate) encoded_at: Instant,
}

impl Frame {
    pub fn raster_size(&self) -> (u32, u32) {
        let scale = u32::from(self.scale);
        (self.width as u32 * scale, self.height as u32 * scale)
    }
}

#[derive(Debug)]
pub(crate) struct Tile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Snapshot {
    pub windows: Vec<Window>,
    pub frames: BTreeMap<u32, Arc<Frame>>,
    pub scenes: BTreeMap<u32, Arc<SceneFrame>>,
    pub clipboard: Option<Arc<ClipboardText>>,
    pub move_window: Option<Arc<WindowMove>>,
}

#[derive(Debug)]
pub(crate) struct ClipboardText {
    pub controller: u64,
    pub text: String,
}

#[derive(Debug)]
pub(crate) struct WindowMove {
    pub controller: u64,
    pub id: u32,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Update<'a> {
    State {
        windows: &'a [Window],
        native_close: bool,
        native_clipboard: bool,
        #[serde(skip_serializing_if = "<[RemoteApp]>::is_empty")]
        launchable_apps: &'a [RemoteApp],
    },
    Frame {
        #[serde(flatten)]
        frame: &'a Frame,
        png: &'a str,
    },
    Scene {
        id: u32,
        surface: u32,
        #[serde(flatten)]
        scene: &'a Scene,
    },
    RemoveSurface {
        id: u32,
        surface: u32,
    },
    ClipboardText {
        text: &'a str,
    },
    MoveWindow {
        id: u32,
    },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Input {
    DismissPopups,
    CloseWindow {
        id: u32,
    },
    LaunchApp {
        app: RemoteApp,
    },
    ClipboardCopy {
        id: u32,
    },
    ClipboardPaste {
        id: u32,
        text: Option<String>,
    },
    ColorScheme {
        scheme: ColorScheme,
    },
    Focus {
        id: u32,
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
        #[serde(default)]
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

#[derive(Debug)]
pub(crate) enum Control {
    Attach { id: u64, native: bool },
    Input(u64, Input, Option<Instant>),
    Detach(u64),
}
