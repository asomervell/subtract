use std::{collections::BTreeMap, sync::Arc};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Window {
    pub id: u32,
    pub title: String,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Serialize)]
pub(crate) struct Frame {
    pub id: u32,
    pub surface: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub popup: bool,
    pub png: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Snapshot {
    pub windows: Vec<Window>,
    pub frames: BTreeMap<u32, Arc<Frame>>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Update<'a> {
    State {
        windows: &'a [Window],
    },
    Frame {
        #[serde(flatten)]
        frame: &'a Frame,
    },
    RemoveSurface {
        id: u32,
        surface: u32,
    },
}

#[derive(Debug, Deserialize)]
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

#[derive(Debug)]
pub(crate) enum Control {
    Attach(u64),
    Input(u64, Input),
    Detach(u64),
}
