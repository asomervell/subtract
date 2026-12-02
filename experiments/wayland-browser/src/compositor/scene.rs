use std::sync::{Arc, Mutex};

use smithay::{
    reexports::wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
        backend::{ClientId, ObjectId},
        protocol::wl_surface::WlSurface,
    },
    wayland::compositor::with_states,
};
use subtract_scene::{
    MAX_SCENE_BYTES, MAX_SCENE_CHUNK_BYTES, Scene,
    wayland::server::{
        subtract_scene_manager_v1::{self as manager, SubtractSceneManagerV1},
        subtract_scene_v1::{self as scene, SubtractSceneV1},
    },
};

use super::Desktop;

type SurfaceState = Mutex<Option<SceneState>>;

struct SceneState {
    owner: ObjectId,
    assembly: String,
    pending: Option<Arc<Scene>>,
    current: Option<Arc<Scene>>,
}

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<Desktop, SubtractSceneManagerV1, _>(1, ());
}

pub(super) fn current(surface: &WlSurface) -> Option<Arc<Scene>> {
    with_state(surface, |state| state.as_ref()?.current.clone())?
}

pub(super) fn commit(surface: &WlSurface) {
    with_state(surface, |state| {
        let Some(state) = state else { return };
        state.assembly.clear();
        if let Some(pending) = state.pending.take()
            && state.current.as_deref() != Some(pending.as_ref())
        {
            state.current = Some(pending);
        }
    });
}

fn with_state<T>(surface: &WlSurface, f: impl FnOnce(&mut Option<SceneState>) -> T) -> Option<T> {
    with_states(surface, |states| {
        let mut state = states.data_map.get::<SurfaceState>()?.lock().ok()?;
        Some(f(&mut state))
    })
}

impl GlobalDispatch<SubtractSceneManagerV1, ()> for Desktop {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        resource: New<SubtractSceneManagerV1>,
        _: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, ());
    }
}

impl Dispatch<SubtractSceneManagerV1, ()> for Desktop {
    fn request(
        state: &mut Self,
        _: &Client,
        manager: &SubtractSceneManagerV1,
        request: manager::Request,
        _: &(),
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        let manager::Request::GetScene { id, surface } = request else {
            return;
        };
        let object = data_init.init(id, surface.clone());
        if !state
            .windows
            .values()
            .any(|top| top.wl_surface() == &surface)
        {
            manager.post_error(manager::Error::InvalidSurface, "expected an xdg toplevel");
            return;
        }

        with_states(&surface, |states| {
            states
                .data_map
                .insert_if_missing_threadsafe(SurfaceState::default);
        });
        let attached = with_state(&surface, |scene| {
            if scene.is_some() {
                return false;
            }
            *scene = Some(SceneState {
                owner: object.id(),
                assembly: String::new(),
                pending: None,
                current: None,
            });
            true
        });
        if attached != Some(true) {
            manager.post_error(
                manager::Error::AlreadyAttached,
                "the toplevel already has a scene",
            );
        }
    }
}

impl Dispatch<SubtractSceneV1, WlSurface> for Desktop {
    fn request(
        _: &mut Self,
        _: &Client,
        resource: &SubtractSceneV1,
        request: scene::Request,
        surface: &WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let result = with_state(surface, |slot| {
            let Some(state) = slot.as_mut().filter(|state| state.owner == resource.id()) else {
                return Ok(());
            };
            match request {
                scene::Request::Append { chunk } => append_chunk(&mut state.assembly, &chunk),
                scene::Request::Submit { scene } => {
                    append_chunk(&mut state.assembly, &scene)?;
                    let complete = std::mem::take(&mut state.assembly);
                    state.pending = Some(Arc::new(decode(&complete)?));
                    Ok(())
                }
                _ => Ok(()),
            }
        });
        if let Some(Err(error)) = result {
            resource.post_error(scene::Error::InvalidScene, error);
        }
    }

    fn destroyed(state: &mut Self, _: ClientId, resource: &SubtractSceneV1, surface: &WlSurface) {
        if !surface.is_alive() {
            return;
        }
        with_state(surface, |slot| {
            if slot
                .as_ref()
                .is_some_and(|state| state.owner == resource.id())
            {
                slot.take();
                state.dirty.insert(surface.id());
            }
        });
    }
}

fn append_chunk(assembly: &mut String, chunk: &str) -> Result<(), &'static str> {
    if chunk.len() > MAX_SCENE_CHUNK_BYTES || assembly.len() + chunk.len() > MAX_SCENE_BYTES {
        assembly.clear();
        return Err("scene exceeds its chunk or total byte limit");
    }
    assembly.push_str(chunk);
    Ok(())
}

fn decode(data: &str) -> Result<Scene, &'static str> {
    if data.len() > MAX_SCENE_BYTES {
        return Err("scene exceeds the byte limit");
    }
    let scene: Scene = serde_json::from_str(data).map_err(|_| "invalid scene JSON")?;
    scene.validate()?;
    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::{append_chunk, decode};
    use subtract_scene::{Command, MAX_SCENE_BYTES, MAX_SCENE_CHUNK_BYTES, Scene};

    #[test]
    fn rejects_malformed_and_excessive_scene_requests() {
        assert!(decode("{}").is_err());
        assert!(decode(&" ".repeat(MAX_SCENE_BYTES + 1)).is_err());
        assert!(decode(r#"{"width":2049,"height":640,"commands":[]}"#).is_err());
    }

    #[test]
    fn reassembles_a_scene_larger_than_a_wayland_socket_read() {
        let scene = Scene {
            width: 1216,
            height: 736,
            commands: vec![
                Command::Rect {
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                    color: 0
                };
                80
            ],
        };
        let json = serde_json::to_string(&scene).expect("serialize a display list");
        assert!(json.len() > 4096);
        let mut assembly = String::new();
        for part in json.as_bytes().chunks(MAX_SCENE_CHUNK_BYTES) {
            let part = std::str::from_utf8(part).expect("scene JSON uses ASCII");
            append_chunk(&mut assembly, part).expect("append a chunk within the byte limit");
        }
        assert_eq!(decode(&assembly), Ok(scene));
    }

    #[test]
    fn excessive_chunks_clear_the_assembly() {
        let mut assembly = String::from("{");
        assert!(append_chunk(&mut assembly, &" ".repeat(MAX_SCENE_CHUNK_BYTES + 1)).is_err());
        assert!(assembly.is_empty());

        let chunk = " ".repeat(MAX_SCENE_CHUNK_BYTES);
        while assembly.len() + chunk.len() <= MAX_SCENE_BYTES {
            append_chunk(&mut assembly, &chunk).expect("append up to the total limit");
        }
        assert!(append_chunk(&mut assembly, &chunk).is_err());
        assert!(assembly.is_empty());
    }
}
