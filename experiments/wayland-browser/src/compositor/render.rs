use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use anyhow::{Result, ensure};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Color32F, ExportMem, Frame as RenderFrame, Offscreen, Renderer,
            element::{
                Kind,
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            },
            pixman::PixmanRenderer,
            utils::draw_render_elements,
        },
    },
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    utils::{Logical, Rectangle, Transform},
    wayland::compositor::{SurfaceAttributes, TraversalAction, with_surface_tree_downward},
};

use super::{
    Desktop, Layer, chrome,
    encode::{RawFrame, RawSnapshot, trace_start},
    scene, window_identity, with_app_id,
};
use crate::session::{SceneFrame, Window};

pub(super) fn refresh(
    desktop: &mut Desktop,
    renderer: &mut PixmanRenderer,
    snapshot: &mut RawSnapshot,
) -> bool {
    if desktop.dirty.is_empty() && !desktop.layout_changed {
        return false;
    }
    let mut changed = false;
    let mut active = BTreeSet::new();
    let mut scenes = BTreeMap::new();
    let mut windows = Vec::new();
    for layer in desktop.layers() {
        let Some(bounds) = layer.bounds() else {
            continue;
        };
        if bounds.size.w <= 0
            || bounds.size.h <= 0
            || (layer.popup && !active.contains(&layer.window))
        {
            continue;
        }
        active.insert(layer.id);
        let scene = if layer.popup {
            None
        } else {
            scene::current(&layer.surface).filter(|scene| {
                scene.width == bounds.size.w as u32 && scene.height == bounds.size.h as u32
            })
        };
        if !layer.popup {
            let (title, app_id) = window_identity(&layer.surface);
            let integrated_header = desktop.chrome.has_integrated_header(app_id.as_deref());
            windows.push(Window {
                id: layer.window,
                title,
                app_id,
                width: bounds.size.w,
                height: bounds.size.h,
                client_decorated: layer.client_decorated,
                integrated_header,
                resizable: super::resize_limits(&layer.surface).is_some(),
            });
        }
        if let Some(scene) = scene {
            let frame = snapshot
                .scenes
                .get(&layer.id)
                .filter(|previous| Arc::ptr_eq(&previous.scene, &scene))
                .cloned()
                .unwrap_or_else(|| {
                    Arc::new(SceneFrame {
                        id: layer.window,
                        surface: layer.id,
                        scene,
                    })
                });
            scenes.insert(layer.id, frame);
            if desktop.scene_only {
                changed |= snapshot.frames.remove(&layer.id).is_some();
                continue;
            }
        }
        let previous = snapshot.frames.get(&layer.id);
        let dirty = desktop.dirty.contains(&layer.surface.id());
        let capture = match previous {
            Some(old) if !dirty && old.width == bounds.size.w && old.height == bounds.size.h => {
                if old.x == bounds.loc.x && old.y == bounds.loc.y {
                    continue;
                }
                Ok(RawFrame {
                    x: bounds.loc.x,
                    y: bounds.loc.y,
                    ..old.as_ref().clone()
                })
            }
            _ => {
                let started = trace_start();
                let frame = paint(
                    renderer,
                    &layer,
                    bounds,
                    &desktop.chrome,
                    desktop.raster_scale,
                );
                if let (Ok(frame), Some(started)) = (&frame, started) {
                    eprintln!(
                        "wayland_paint window={} surface={} popup={} scale={} width={} height={} paint_copy_ms={:.2}",
                        frame.id,
                        frame.surface,
                        frame.popup,
                        frame.scale,
                        frame.width,
                        frame.height,
                        started.elapsed().as_secs_f64() * 1_000.0,
                    );
                }
                frame
            }
        };
        match capture {
            Ok(frame) => {
                snapshot.frames.insert(layer.id, Arc::new(frame));
                changed = true;
            }
            Err(error) => eprintln!("render Wayland layer {}: {error:#}", layer.id),
        }
    }
    let old_count = snapshot.frames.len();
    snapshot.frames.retain(|id, _| active.contains(id));
    changed |= snapshot.frames.len() != old_count;
    changed |= scenes.keys().ne(snapshot.scenes.keys())
        || scenes
            .iter()
            .any(|(id, frame)| !Arc::ptr_eq(frame, &snapshot.scenes[id]));
    snapshot.scenes = scenes;
    if snapshot.windows != windows {
        snapshot.windows = windows;
        changed = true;
    }
    desktop.dirty.clear();
    desktop.layout_changed = false;
    changed
}

fn paint(
    renderer: &mut PixmanRenderer,
    layer: &Layer,
    bounds: Rectangle<i32, Logical>,
    chrome: &chrome::Chrome,
    scale: u8,
) -> Result<RawFrame> {
    let raster_scale = i32::from(scale);
    let raster_size = bounds.size.to_physical(raster_scale);
    ensure!(
        bounds.size.w <= subtract_scene::MAX_SURFACE_SIZE as i32
            && bounds.size.h <= subtract_scene::MAX_SURFACE_SIZE as i32
            && raster_size.w <= 4096
            && raster_size.h <= 4096,
        "surface exceeds prototype size limit"
    );
    let offset = (layer.origin - bounds.loc).to_physical(raster_scale);
    let elements: Vec<WaylandSurfaceRenderElement<PixmanRenderer>> =
        render_elements_from_surface_tree(
            renderer,
            &layer.surface,
            offset,
            f64::from(scale),
            1.0,
            Kind::Unspecified,
        );

    // ABGR8888 is RGBA byte order on the little-endian Linux targets.
    let format = Fourcc::Abgr8888;
    let dimensions = (raster_size.w, raster_size.h);
    let mut image = renderer.create_buffer(format, dimensions.into())?;
    let mut target = renderer.bind(&mut image)?;
    let damage = [Rectangle::from_size(raster_size)];
    let mut frame = renderer.render(&mut target, dimensions.into(), Transform::Normal)?;
    frame.clear(Color32F::TRANSPARENT, &damage)?;
    draw_render_elements(&mut frame, f64::from(scale), &elements, &damage)?;
    let _ = frame.finish()?;

    let mapping =
        renderer.copy_framebuffer(&target, Rectangle::from_size(dimensions.into()), format)?;
    let mut pixels = renderer.map_texture(&mapping)?.to_vec();
    if !layer.popup {
        with_app_id(&layer.surface, |app_id| {
            for region in chrome.regions(app_id, bounds.size) {
                chrome::paint_background(
                    &mut pixels,
                    raster_size.w as usize * 4,
                    region.to_physical(raster_scale),
                );
            }
        });
    }
    Ok(RawFrame {
        id: layer.window,
        surface: layer.id,
        x: bounds.loc.x,
        y: bounds.loc.y,
        width: bounds.size.w,
        height: bounds.size.h,
        scale,
        popup: layer.popup,
        pixels: Arc::new(pixels),
    })
}

pub(super) fn send_callbacks(surface: &WlSurface, time: u32) {
    with_surface_tree_downward(
        surface,
        (),
        |_, _, &()| TraversalAction::DoChildren(()),
        |_, states, &()| {
            for callback in states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .frame_callbacks
                .drain(..)
            {
                callback.done(time);
            }
        },
        |_, _, &()| true,
    );
}
