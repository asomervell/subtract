//! Window positions remembered on the Mac between client launches.

use std::{collections::BTreeMap, env, fs, io, path::PathBuf};

use anyhow::{Context, Result};
use winit::{dpi::PhysicalPosition, event_loop::ActiveEventLoop, window::Window};

use crate::protocol::Window as RemoteWindow;

pub(crate) struct Layout {
    path: Option<PathBuf>,
    positions: BTreeMap<u32, (i32, i32)>,
}

impl Layout {
    pub(crate) fn load() -> Self {
        let path = env::var_os("SUBTRACT_WAYLAND_LAYOUT")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("HOME").map(|home| {
                    PathBuf::from(home)
                        .join("Library/Application Support/Subtract Workspace/layout.json")
                })
            });
        let positions = path
            .as_deref()
            .map_or_else(BTreeMap::new, |path| match fs::read(path) {
                Ok(data) => serde_json::from_slice(&data).unwrap_or_else(|error| {
                    eprintln!("Read saved window layout: {error}");
                    BTreeMap::new()
                }),
                Err(error) => {
                    if error.kind() != io::ErrorKind::NotFound {
                        eprintln!("Read saved window layout: {error}");
                    }
                    BTreeMap::new()
                }
            });
        Self { path, positions }
    }

    pub(crate) fn position(
        &self,
        event_loop: &ActiveEventLoop,
        window: &RemoteWindow,
        index: usize,
    ) -> Option<PhysicalPosition<i32>> {
        if let Some(&(x, y)) = self.positions.get(&window.id)
            && event_loop.available_monitors().any(|monitor| {
                let origin = monitor.position();
                let size = monitor.size().cast::<i32>();
                (origin.x..origin.x.saturating_add(size.width)).contains(&x)
                    && (origin.y..origin.y.saturating_add(size.height)).contains(&y)
            })
        {
            return Some(PhysicalPosition::new(x, y));
        }
        let monitor = event_loop
            .primary_monitor()
            .or_else(|| event_loop.available_monitors().next());
        let origin = monitor
            .as_ref()
            .map_or_else(PhysicalPosition::default, |monitor| monitor.position());
        let scale = monitor
            .as_ref()
            .map_or(1.0, |monitor| monitor.scale_factor());
        let padding = (48.0 * scale) as i32;
        let width = monitor
            .as_ref()
            .map_or(1200, |monitor| monitor.size().width);
        let stride = (f64::from(window.width + 32) * scale) as i32;
        let columns = (width as i32 / stride.max(1)).max(1);
        let index = index as i32;
        let column = index % columns;
        let row = index / columns;
        Some(PhysicalPosition::new(
            origin.x + padding + column * stride + row * padding,
            origin.y + (104.0 * scale) as i32 + row * padding,
        ))
    }

    pub(crate) fn remember(&mut self, id: u32, window: &Window) {
        if let Ok(position) = window.outer_position() {
            self.positions.insert(id, (position.x, position.y));
        }
    }

    pub(crate) fn save(&self) -> Result<()> {
        let Some(path) = self.path.as_ref().filter(|_| !self.positions.is_empty()) else {
            return Ok(());
        };
        if let Some(parent) = path.parent().filter(|path| !path.as_os_str().is_empty()) {
            fs::create_dir_all(parent).context("create the window layout directory")?;
        }
        let pending = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&pending, serde_json::to_vec(&self.positions)?)
            .context("write the window layout")?;
        if let Err(error) = fs::rename(&pending, path) {
            let _ = fs::remove_file(&pending);
            return Err(error).context("replace the window layout");
        }
        Ok(())
    }
}
