use std::{error::Error, io, path::PathBuf};

use subtract_scene::{
    MAX_SCENE_BYTES, MAX_SCENE_CHUNK_BYTES, Scene,
    wayland::client::{subtract_scene_manager_v1, subtract_scene_v1},
};
use wayland_client::{
    QueueHandle, delegate_noop,
    globals::GlobalList,
    protocol::{wl_shm, wl_surface},
};
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;

use crate::{Demo, editor::Editor, editor_file::EditorFile, pixels};

const TITLE: &str = "Editor";

pub(crate) struct RasterFrame;

#[derive(Default)]
enum RasterRedraw {
    #[default]
    Idle,
    Waiting,
    Queued,
}

impl RasterRedraw {
    fn request(&mut self) -> bool {
        match self {
            Self::Idle => {
                *self = Self::Waiting;
                true
            }
            _ => {
                *self = Self::Queued;
                false
            }
        }
    }

    fn frame_done(&mut self) -> bool {
        matches!(std::mem::take(self), Self::Queued)
    }
}

pub(crate) struct EditorSurface {
    pub editor: Editor,
    pub configured: bool,
    scene: Option<subtract_scene_v1::SubtractSceneV1>,
    scene_only: bool,
    blank_size: Option<(i32, i32)>,
    toplevel: XdgToplevel,
    document: Option<EditorFile>,
    last_save_error: Option<String>,
    raster: RasterRedraw,
}

impl EditorSurface {
    pub(crate) fn new(
        globals: &GlobalList,
        qh: &QueueHandle<Demo>,
        surface: &wl_surface::WlSurface,
        toplevel: XdgToplevel,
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
        let (editor, document) = open_document(&toplevel);
        Ok(Self {
            editor,
            configured: false,
            scene,
            scene_only,
            blank_size: None,
            toplevel,
            document,
            last_save_error: None,
            raster: RasterRedraw::default(),
        })
    }

    pub(crate) fn key(&mut self, key: u32, pressed: bool) -> bool {
        let redraw = self.editor.key(key, pressed);
        if redraw && let Some(document) = &mut self.document {
            match document.save(self.editor.document()) {
                Ok(()) => {
                    if self.last_save_error.take().is_some() {
                        self.toplevel.set_title(TITLE.into());
                    }
                }
                Err(error) => {
                    let detail = error.to_string();
                    if self.last_save_error.as_ref() != Some(&detail) {
                        eprintln!("editor: save {}: {detail}", document.path().display());
                        self.toplevel.set_title("Editor (save failed)".into());
                        self.last_save_error = Some(detail);
                    }
                }
            }
        }
        redraw
    }

    pub(crate) fn redraw(
        &mut self,
        shm: &wl_shm::WlShm,
        surface: &wl_surface::WlSurface,
        qh: &QueueHandle<Demo>,
    ) -> io::Result<()> {
        if !self.configured || (!self.scene_only && !self.raster.request()) {
            return Ok(());
        }
        let scene = self.editor.scene();
        scene.validate().map_err(io::Error::other)?;
        if let Some(proxy) = &self.scene {
            submit(proxy, &scene)?;
        }
        if !self.scene_only {
            // Wait for the compositor to consume this shared-memory pool before
            // sending another descriptor. New edits only replace the queued redraw.
            surface.frame(qh, RasterFrame);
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

    pub(crate) fn frame_done(&mut self) -> bool {
        self.raster.frame_done()
    }
}

fn open_document(toplevel: &XdgToplevel) -> (Editor, Option<EditorFile>) {
    let Some(path) = std::env::var_os("SUBTRACT_EDITOR_FILE").map(PathBuf::from) else {
        return (Editor::default(), None);
    };
    match EditorFile::open(&path) {
        Ok((document, editor)) => (editor, Some(document)),
        Err(error) => {
            eprintln!("editor: open {}: {error}", path.display());
            toplevel.set_title("Editor (file unavailable)".into());
            (Editor::default(), None)
        }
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

#[cfg(test)]
mod tests {
    use super::RasterRedraw;

    #[test]
    fn burst_requests_coalesce_until_each_raster_frame_completes() {
        let mut raster = RasterRedraw::default();
        assert!(raster.request());
        for _ in 0..100 {
            assert!(!raster.request());
        }
        assert!(raster.frame_done());
        assert!(raster.request());
        assert!(!raster.frame_done());
        assert!(raster.request());
    }
}
