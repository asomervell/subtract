use std::{error::Error, io};

use subtract_scene::{
    MAX_SCENE_BYTES, MAX_SCENE_CHUNK_BYTES, Scene,
    wayland::client::{subtract_scene_manager_v1, subtract_scene_v1},
};
use wayland_client::{
    QueueHandle, delegate_noop,
    globals::GlobalList,
    protocol::{wl_shm, wl_surface},
};

use crate::{Demo, editor::Editor, pixels};

pub(crate) struct EditorSurface {
    pub editor: Editor,
    pub configured: bool,
    scene: Option<subtract_scene_v1::SubtractSceneV1>,
    scene_only: bool,
    blank_size: Option<(i32, i32)>,
}

impl EditorSurface {
    pub(crate) fn new(
        globals: &GlobalList,
        qh: &QueueHandle<Demo>,
        surface: &wl_surface::WlSurface,
    ) -> Result<Self, Box<dyn Error>> {
        let scene_only = std::env::var_os("WAYLAND_BROWSER_SCENE_ONLY").is_some_and(|v| v == "1");
        let scene = match globals.bind::<subtract_scene_manager_v1::SubtractSceneManagerV1, _, _>(
            qh,
            1..=1,
            (),
        ) {
            Ok(manager) => Some(manager.get_scene(surface, qh, ())),
            Err(error) if scene_only => return Err(error.into()),
            Err(_) => None,
        };
        Ok(Self {
            editor: Editor::default(),
            configured: false,
            scene,
            scene_only,
            blank_size: None,
        })
    }

    pub(crate) fn redraw(
        &mut self,
        shm: &wl_shm::WlShm,
        surface: &wl_surface::WlSurface,
        qh: &QueueHandle<Demo>,
    ) -> io::Result<()> {
        if !self.configured {
            return Ok(());
        }
        let scene = self.editor.scene();
        scene.validate().map_err(io::Error::other)?;
        if let Some(proxy) = &self.scene {
            submit(proxy, &scene)?;
        }
        if !self.scene_only {
            return pixels::Pixels::from_scene(&scene).commit(shm, surface, qh);
        }
        let size = self.editor.size();
        if self.blank_size == Some(size) {
            // Publish the committed commands without repainting the Wayland backing.
            surface.commit();
        } else {
            pixels::commit_blank(size, shm, surface, qh)?;
            self.blank_size = Some(size);
        }
        Ok(())
    }
}

fn submit(proxy: &subtract_scene_v1::SubtractSceneV1, scene: &Scene) -> io::Result<()> {
    let json = serde_json::to_string(scene)?;
    if json.len() > MAX_SCENE_BYTES {
        return Err(io::Error::other("editor scene exceeds the Wayland limit"));
    }
    let mut remaining = json.as_str();
    while remaining.len() > MAX_SCENE_CHUNK_BYTES {
        let end = remaining.floor_char_boundary(MAX_SCENE_CHUNK_BYTES);
        let (chunk, tail) = remaining.split_at(end);
        proxy.append(chunk.to_owned());
        remaining = tail;
    }
    proxy.submit(remaining.to_owned());
    Ok(())
}

delegate_noop!(Demo: ignore subtract_scene_manager_v1::SubtractSceneManagerV1);
delegate_noop!(Demo: ignore subtract_scene_v1::SubtractSceneV1);
