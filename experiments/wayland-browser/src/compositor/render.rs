use std::{collections::BTreeSet, sync::Arc};

use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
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

use super::{Desktop, Layer, title};
use crate::session::{Frame, Snapshot, Window};

pub(super) fn refresh(
    desktop: &mut Desktop,
    renderer: &mut PixmanRenderer,
    snapshot: &mut Snapshot,
) -> bool {
    if desktop.dirty.is_empty() && !desktop.layout_changed {
        return false;
    }
    let mut changed = false;
    let mut active = BTreeSet::new();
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
        if !layer.popup {
            windows.push(Window {
                id: layer.window,
                title: title(&layer.surface),
                width: bounds.size.w,
                height: bounds.size.h,
                client_decorated: layer.client_decorated,
            });
        }
        let previous = snapshot.frames.get(&layer.id);
        let dirty = desktop.dirty.contains(&layer.surface.id());
        if !dirty
            && previous.is_some_and(|old| {
                old.x == bounds.loc.x
                    && old.y == bounds.loc.y
                    && old.width == bounds.size.w
                    && old.height == bounds.size.h
            })
        {
            continue;
        }
        match paint(renderer, &layer, bounds) {
            Ok(frame) => {
                if previous
                    .is_none_or(|old| old.png != frame.png || old.x != frame.x || old.y != frame.y)
                {
                    snapshot.frames.insert(layer.id, Arc::new(frame));
                    changed = true;
                }
            }
            Err(error) => eprintln!("render Wayland layer {}: {error:#}", layer.id),
        }
    }
    let old_count = snapshot.frames.len();
    snapshot.frames.retain(|id, _| active.contains(id));
    changed |= snapshot.frames.len() != old_count;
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
) -> Result<Frame> {
    let (width, height) = (bounds.size.w, bounds.size.h);
    ensure!(
        width <= 2048 && height <= 2048,
        "surface exceeds prototype size limit"
    );
    let offset = layer.origin - bounds.loc;
    let elements: Vec<WaylandSurfaceRenderElement<PixmanRenderer>> =
        render_elements_from_surface_tree(
            renderer,
            &layer.surface,
            (offset.x, offset.y),
            1.0,
            1.0,
            Kind::Unspecified,
        );

    // ABGR8888 is RGBA byte order on the little-endian Linux targets.
    let format = Fourcc::Abgr8888;
    let mut image = renderer.create_buffer(format, (width, height).into())?;
    let mut target = renderer.bind(&mut image)?;
    let damage = [Rectangle::from_size((width, height).into())];
    let mut frame = renderer.render(&mut target, (width, height).into(), Transform::Normal)?;
    frame.clear(Color32F::TRANSPARENT, &damage)?;
    draw_render_elements(&mut frame, 1.0, &elements, &damage)?;
    let _ = frame.finish()?;

    let mapping = renderer.copy_framebuffer(
        &target,
        Rectangle::from_size((width, height).into()),
        format,
    )?;
    let mut pixels = renderer.map_texture(&mapping)?.to_vec();
    for color in pixels.as_chunks_mut::<4>().0 {
        let alpha = u16::from(color[3]);
        if alpha != 0 && alpha != 255 {
            for channel in &mut color[..3] {
                *channel = (u16::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(Frame {
        id: layer.window,
        surface: layer.id,
        x: bounds.loc.x,
        y: bounds.loc.y,
        width,
        height,
        popup: layer.popup,
        png: STANDARD.encode(png),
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
