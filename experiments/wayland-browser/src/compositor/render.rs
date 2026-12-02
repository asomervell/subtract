use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Instant,
};

use anyhow::{Context, Result, ensure};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Color32F, Frame as RenderFrame, Offscreen, Renderer,
            element::{
                Kind,
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            },
            pixman::PixmanRenderer,
            utils::draw_render_elements,
        },
    },
    reexports::{
        pixman::Image,
        wayland_server::{Resource, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Rectangle, Transform},
    wayland::compositor::{SurfaceAttributes, TraversalAction, with_surface_tree_downward},
};

use super::{
    Desktop, Layer, chrome,
    encode::{RawFrame, RawSnapshot, trace_start},
    scene, window_identity, with_app_id,
};
use crate::{
    session::{SceneFrame, Window},
    trace,
};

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
    let trace_active = trace::active();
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
                    trace: None,
                    ..old.as_ref().clone()
                })
            }
            _ => {
                let started = trace_start();
                let capture_started = trace_active.then(Instant::now);
                let mut frame = paint(
                    renderer,
                    &layer,
                    bounds,
                    &desktop.chrome,
                    desktop.raster_scale,
                );
                if let (Ok(frame), Some(capture_started)) = (&mut frame, capture_started) {
                    let commit = desktop.trace.take_commit(&layer.surface.id());
                    trace_capture(frame, capture_started, commit.as_ref());
                }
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
    desktop.trace.clear_commits();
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
    {
        let mut target = renderer.bind(&mut image)?;
        let damage = [Rectangle::from_size(raster_size)];
        let mut frame = renderer.render(&mut target, dimensions.into(), Transform::Normal)?;
        frame.clear(Color32F::TRANSPARENT, &damage)?;
        draw_render_elements(&mut frame, f64::from(scale), &elements, &damage)?;
        let _ = frame.finish()?;
    }

    // SAFETY: Pixman created this owned ABGR8888 image, and drawing finished above.
    let mut pixels = unsafe { read_pixels(&image) }?;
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
        trace: None,
        pixels: Arc::new(pixels),
    })
}

fn trace_capture(frame: &mut RawFrame, started: Instant, commit: Option<&trace::Commit>) {
    let capture = trace::Capture::complete();
    frame.trace = Some(capture);
    let latest_commit = trace::optional_ms(commit.map(|commit| commit.latest));
    eprintln!(
        "wayland_trace_capture frame={} window={} surface={} width={} height={} scale={} popup={} latest_commit_ms={latest_commit} paint_start_ms={:.2} captured_ms={:.2} paint_ms={:.2}",
        capture.id,
        frame.id,
        frame.surface,
        frame.width,
        frame.height,
        frame.scale,
        frame.popup,
        trace::ms(started),
        trace::ms(capture.at),
        trace::duration_ms(capture.at - started),
    );
    if let Some(commit) = commit {
        commit.log_candidate(capture);
    }
}

/// # Safety
/// `image` must own an ABGR8888 buffer with every visible pixel initialized.
unsafe fn read_pixels(image: &Image<'static, 'static>) -> Result<Vec<u8>> {
    let row_bytes = image.width() * 4;
    let stride = image.stride();
    let height = image.height();
    ensure!(
        row_bytes > 0 && height > 0 && stride >= row_bytes,
        "invalid Pixman row stride"
    );
    let length = stride
        .checked_mul(height)
        .filter(|&length| length <= isize::MAX as usize)
        .context("Pixman pixel buffer is too large")?;

    // SAFETY: The owned buffer stays borrowed until all visible pixels are copied.
    let data = unsafe { image.data().cast::<u8>() };
    ensure!(!data.is_null(), "missing Pixman pixels");
    if stride == row_bytes {
        // SAFETY: The entire checked length is occupied by initialized visible pixels.
        let bytes = unsafe { std::slice::from_raw_parts(data, length) };
        return Ok(bytes.to_vec());
    }
    let mut pixels = Vec::with_capacity(row_bytes * height);
    for row in 0..height {
        // SAFETY: The row starts within the checked buffer and only visible pixels are read.
        let bytes = unsafe { std::slice::from_raw_parts(data.add(row * stride), row_bytes) };
        pixels.extend_from_slice(bytes);
    }
    Ok(pixels)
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

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::backend::renderer::ExportMem;

    #[test]
    fn direct_readback_matches_pixman_export_with_alpha_and_odd_width() -> Result<()> {
        let mut renderer = PixmanRenderer::new()?;
        let size = (7, 4);
        let format = Fourcc::Abgr8888;
        let mut image = renderer.create_buffer(format, size.into())?;
        let expected = {
            let mut target = renderer.bind(&mut image)?;
            let mut frame = renderer.render(&mut target, size.into(), Transform::Normal)?;
            frame.clear(Color32F::TRANSPARENT, &[Rectangle::from_size(size.into())])?;
            frame.clear(
                Color32F::new(0.2, 0.4, 0.1, 0.5),
                &[Rectangle::new((1, 1).into(), (3, 2).into())],
            )?;
            let _ = frame.finish()?;
            let mapping =
                renderer.copy_framebuffer(&target, Rectangle::from_size(size.into()), format)?;
            renderer.map_texture(&mapping)?.to_vec()
        };

        // SAFETY: The renderer allocated this ABGR8888 image and filled it above.
        let pixels = unsafe { read_pixels(&image) }?;
        assert_eq!(pixels.len(), 7 * 4 * 4);
        assert_eq!(pixels, expected);
        assert_eq!(pixels[3], 0);
        assert_eq!(pixels[(7 + 1) * 4 + 3], 128);
        Ok(())
    }
}
