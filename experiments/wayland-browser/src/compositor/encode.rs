use std::{
    collections::BTreeMap,
    env,
    sync::{Arc, OnceLock},
    thread,
    time::Instant,
};

use anyhow::{Context, Result};
use tokio::sync::watch;

use crate::{
    session::{ClipboardText, Frame, FrameTrace, SceneFrame, Snapshot, Tile, Window, WindowMove},
    trace,
};

const TILE_SIDE: usize = 128;
const RGBA_BYTES: usize = 4;

pub(super) fn trace_start() -> Option<Instant> {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    ENABLED
        .get_or_init(|| env::var_os("SUBTRACT_LATENCY_TRACE").is_some_and(|value| value == "1"))
        .then(Instant::now)
}

#[derive(Clone, Default)]
pub(super) struct RawSnapshot {
    pub windows: Vec<Window>,
    pub frames: BTreeMap<u32, Arc<RawFrame>>,
    pub scenes: BTreeMap<u32, Arc<SceneFrame>>,
    pub clipboard: Option<Arc<ClipboardText>>,
    pub move_window: Option<Arc<WindowMove>>,
}

#[derive(Clone)]
pub(super) struct RawFrame {
    pub id: u32,
    pub surface: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: u8,
    pub popup: bool,
    pub trace: Option<trace::Capture>,
    pub pixels: Arc<Vec<u8>>,
}

pub(super) fn start(updates: watch::Sender<Snapshot>) -> Result<watch::Sender<RawSnapshot>> {
    let (captures, mut capture_stream) = watch::channel(RawSnapshot::default());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .context("initialize PNG worker runtime")?;
    thread::Builder::new()
        .name("wayland-png".into())
        .spawn(move || {
            let mut published = Snapshot::default();
            let mut encoded_captures = BTreeMap::new();
            runtime.block_on(async {
                while capture_stream.changed().await.is_ok() && !updates.is_closed() {
                    // Keep the watch lock out of the encoder so Wayland can publish while it works.
                    let captured = capture_stream.borrow_and_update().clone();
                    if update_snapshot(captured, &mut published, &mut encoded_captures) {
                        updates.send_replace(published.clone());
                    }
                }
            });
        })
        .context("spawn Wayland PNG worker")?;
    Ok(captures)
}

fn update_snapshot(
    captured: RawSnapshot,
    published: &mut Snapshot,
    encoded_captures: &mut BTreeMap<u32, Arc<RawFrame>>,
) -> bool {
    let mut changed = published.windows != captured.windows;
    published.windows = captured.windows;
    changed |= captured.scenes.keys().ne(published.scenes.keys())
        || captured
            .scenes
            .iter()
            .any(|(id, frame)| !Arc::ptr_eq(frame, &published.scenes[id]));
    published.scenes = captured.scenes;
    let previous_count = published.frames.len();
    published
        .frames
        .retain(|id, _| captured.frames.contains_key(id));
    encoded_captures.retain(|id, _| captured.frames.contains_key(id));
    changed |= previous_count != published.frames.len();

    for (id, capture) in captured.frames {
        if encoded_captures
            .get(&id)
            .is_some_and(|old| Arc::ptr_eq(old, &capture))
        {
            continue;
        }
        let old = published.frames.get(&id);
        let started = trace_start();
        match encode_frame(&capture, old) {
            Ok(next) => {
                if let Some(started) = started {
                    trace_frame_encoding(&next, old.map(Arc::as_ref), started);
                }
                if old.is_none_or(|old| !Arc::ptr_eq(old, &next)) {
                    published.frames.insert(id, next);
                    changed = true;
                }
                encoded_captures.insert(id, capture);
            }
            Err(error) => eprintln!("encode Wayland layer {id}: {error:#}"),
        }
    }
    changed |= published.clipboard.as_ref().map(Arc::as_ptr)
        != captured.clipboard.as_ref().map(Arc::as_ptr);
    changed |= published.move_window.as_ref().map(Arc::as_ptr)
        != captured.move_window.as_ref().map(Arc::as_ptr);
    published.clipboard = captured.clipboard;
    published.move_window = captured.move_window;
    changed
}

fn trace_frame_encoding(frame: &Frame, old: Option<&Frame>, started: Instant) {
    let elapsed = started.elapsed();
    let (regions, bytes) = frame
        .tiles
        .iter()
        .enumerate()
        .filter(|(index, tile)| {
            old.and_then(|previous| previous.tiles.get(*index))
                .is_none_or(|previous| !Arc::ptr_eq(previous, tile))
        })
        .fold((0, 0), |(regions, bytes), (_, tile)| {
            (regions + 1, bytes + tile.png.len())
        });
    eprintln!(
        "wayland_encode window={} surface={} popup={} scale={} regions={regions} encoded_bytes={bytes} diff_encode_ms={:.2}",
        frame.id,
        frame.surface,
        frame.popup,
        frame.scale,
        elapsed.as_secs_f64() * 1_000.0,
    );
}

fn encode_frame(raw: &RawFrame, old: Option<&Arc<Frame>>) -> Result<Arc<Frame>> {
    let started = raw.trace.map(|_| Instant::now());
    let previous =
        old.filter(|old| (old.width, old.height, old.scale) == (raw.width, raw.height, raw.scale));
    let scale = usize::from(raw.scale);
    let (width, height) = (raw.width as usize * scale, raw.height as usize * scale);
    let (tiles, pixels_changed) = encode_tiles(raw, previous.map(Arc::as_ref), width, height)?;
    let unchanged = previous
        .filter(|old| !pixels_changed && (old.x, old.y, old.popup) == (raw.x, raw.y, raw.popup));
    let trace = raw
        .trace
        .zip(started)
        .map(|(captured, started)| trace_encoding(raw, captured, started, unchanged.is_none()));
    if let Some(old) = unchanged {
        return Ok(Arc::clone(old));
    }
    Ok(Arc::new(Frame {
        id: raw.id,
        surface: raw.surface,
        x: raw.x,
        y: raw.y,
        width: raw.width,
        height: raw.height,
        scale: raw.scale,
        popup: raw.popup,
        trace,
        tiles,
        pixels: Arc::clone(&raw.pixels),
    }))
}

fn trace_encoding(
    frame: &RawFrame,
    captured: trace::Capture,
    started: Instant,
    changed: bool,
) -> FrameTrace {
    let encoded_at = Instant::now();
    eprintln!(
        "wayland_trace_encode frame={} window={} surface={} encode_start_ms={:.2} encoded_ms={:.2} queue_ms={:.2} encode_ms={:.2} changed={changed}",
        captured.id,
        frame.id,
        frame.surface,
        trace::ms(started),
        trace::ms(encoded_at),
        trace::duration_ms(started - captured.at),
        trace::duration_ms(encoded_at - started),
    );
    FrameTrace {
        id: captured.id,
        encoded_at,
    }
}

fn encode_tiles(
    raw: &RawFrame,
    previous: Option<&Frame>,
    width: usize,
    height: usize,
) -> Result<(Vec<Arc<Tile>>, bool)> {
    if let Some(old) = previous
        && Arc::ptr_eq(&raw.pixels, &old.pixels)
    {
        return Ok((old.tiles.clone(), false));
    }
    let stride = width * RGBA_BYTES;
    let mut changed = false;
    let mut tiles = Vec::with_capacity(width.div_ceil(TILE_SIDE) * height.div_ceil(TILE_SIDE));
    for y in (0..height).step_by(TILE_SIDE) {
        for x in (0..width).step_by(TILE_SIDE) {
            let tile = TileBounds {
                x,
                y,
                width: TILE_SIDE.min(width - x),
                height: TILE_SIDE.min(height - y),
            };
            let rows = tile.rows(&raw.pixels, stride);
            if let Some(previous) = previous
                && rows.clone().eq(tile.rows(&previous.pixels, stride))
            {
                tiles.push(Arc::clone(&previous.tiles[tiles.len()]));
                continue;
            }
            tiles.push(Arc::new(tile.encode(rows)?));
            changed = true;
        }
    }
    Ok((tiles, changed))
}

#[derive(Clone, Copy)]
struct TileBounds {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

impl TileBounds {
    fn rows(self, pixels: &[u8], stride: usize) -> impl Iterator<Item = &[u8]> + Clone {
        pixels[self.y * stride..][..self.height * stride]
            .chunks_exact(stride)
            .map(move |row| &row[self.x * RGBA_BYTES..][..self.width * RGBA_BYTES])
    }

    fn encode<'a>(self, rows: impl Iterator<Item = &'a [u8]>) -> Result<Tile> {
        let mut pixels = Vec::with_capacity(self.width * self.height * RGBA_BYTES);
        for row in rows {
            pixels.extend_from_slice(row);
        }
        unpremultiply(&mut pixels);
        let (width, height) = (self.width as u32, self.height as u32);
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_compression(png::Compression::Fast);
        encoder.write_header()?.write_image_data(&pixels)?;
        Ok(Tile {
            x: self.x as u32,
            y: self.y as u32,
            width,
            height,
            png,
        })
    }
}

/// Convert Pixman's premultiplied RGBA pixels to the straight alpha stored in PNG.
pub(crate) fn unpremultiply(pixels: &mut [u8]) {
    for color in pixels.as_chunks_mut::<RGBA_BYTES>().0 {
        let alpha = u16::from(color[3]);
        if alpha != 0 && alpha != 255 {
            for channel in &mut color[..3] {
                *channel = (u16::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{io::Cursor, sync::Arc};

    use super::{RawFrame, TILE_SIDE, encode_frame};
    use crate::trace::Capture;

    #[test]
    fn a_pixel_change_replaces_only_the_affected_tile() {
        let mut frame = sample_frame(TILE_SIDE + 1, 1);
        let initial = encode_frame(&frame, None).expect("encode initial surface");
        let offset = TILE_SIDE * 4;
        Arc::make_mut(&mut frame.pixels)[offset..][..4].copy_from_slice(&[64, 32, 16, 128]);

        let latest = encode_frame(&frame, Some(&initial)).expect("encode changed surface");
        assert!(Arc::ptr_eq(&initial.tiles[0], &latest.tiles[0]));
        assert!(!Arc::ptr_eq(&initial.tiles[1], &latest.tiles[1]));
        let tile = &latest.tiles[1];
        assert_eq!((tile.x, tile.y, tile.width, tile.height), (128, 0, 1, 1));
        let mut png = png::Decoder::new(Cursor::new(&tile.png))
            .read_info()
            .expect("read changed tile header");
        let mut decoded = [0; 4];
        png.next_frame(&mut decoded).expect("decode changed tile");
        assert_eq!(decoded, [127, 63, 31, 128]);
    }

    #[test]
    fn movement_reuses_tiles_and_resizes_reset_them() {
        let mut frame = sample_frame(TILE_SIDE + 1, 1);
        let initial = encode_frame(&frame, None).expect("encode initial surface");
        frame.x = 20;
        let moved = encode_frame(&frame, Some(&initial)).expect("encode moved surface");
        assert_eq!(moved.x, 20);
        assert!(Arc::ptr_eq(&initial.tiles[0], &moved.tiles[0]));
        assert!(Arc::ptr_eq(&initial.tiles[1], &moved.tiles[1]));

        let smaller = sample_frame(TILE_SIDE, 1);
        let resized = encode_frame(&smaller, Some(&moved)).expect("encode resized surface");
        assert_eq!(resized.tiles.len(), 1);
        assert!(!Arc::ptr_eq(&moved.tiles[0], &resized.tiles[0]));
    }

    #[test]
    fn identical_pixels_keep_the_published_frame() {
        let initial = sample_frame(TILE_SIDE + 1, 5);
        let same = sample_frame(TILE_SIDE + 1, 5);
        assert!(!Arc::ptr_eq(&initial.pixels, &same.pixels));
        let initial = encode_frame(&initial, None).expect("encode initial surface");
        let latest = encode_frame(&same, Some(&initial)).expect("encode identical surface");
        assert!(Arc::ptr_eq(&initial, &latest));
    }

    #[test]
    fn encoded_frames_carry_the_capture_id_for_their_pixels() {
        let mut raw = sample_frame(1, 1);
        let capture = Capture::complete();
        raw.trace = Some(capture);
        let first = encode_frame(&raw, None).expect("encode traced surface");
        let timing = first.trace.expect("carry the capture timing");
        assert_eq!(timing.id, capture.id);
        assert!(timing.encoded_at >= capture.at);

        raw.trace = Some(Capture::complete());
        let unchanged = encode_frame(&raw, Some(&first)).expect("compare unchanged pixels");
        assert!(Arc::ptr_eq(&first, &unchanged));

        let capture = Capture::complete();
        raw.trace = Some(capture);
        Arc::make_mut(&mut raw.pixels)[3] = 255;
        let changed = encode_frame(&raw, Some(&first)).expect("encode changed pixels");
        assert_eq!(
            changed.trace.expect("carry the new capture timing").id,
            capture.id
        );
    }

    #[test]
    fn scale_changes_rebuild_tiles_at_physical_size() {
        let mut frame = sample_frame(65, 3);
        let initial = encode_frame(&frame, None).expect("encode 1× surface");
        frame.scale = 2;
        frame.pixels = Arc::new(vec![0; 130 * 6 * 4]);
        let latest = encode_frame(&frame, Some(&initial)).expect("encode 2× surface");
        assert_eq!((latest.width, latest.height), (65, 3));
        assert_eq!(latest.raster_size(), (130, 6));
        assert_eq!(latest.tiles.len(), 2);
        let edge = &latest.tiles[1];
        assert_eq!((edge.x, edge.y, edge.width, edge.height), (128, 0, 2, 6));
        assert!(!Arc::ptr_eq(&initial.tiles[0], &latest.tiles[0]));
    }

    fn sample_frame(width: usize, height: usize) -> RawFrame {
        RawFrame {
            id: 1,
            surface: 2,
            x: 0,
            y: 0,
            width: width as i32,
            height: height as i32,
            scale: 1,
            popup: true,
            trace: None,
            pixels: Arc::new(vec![0; width * height * 4]),
        }
    }
}
