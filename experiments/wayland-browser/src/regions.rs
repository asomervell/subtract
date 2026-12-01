use std::sync::Arc;

use crate::session::Frame;

const HEADER_BYTES: usize = 32;
const TILE_HEADER_BYTES: usize = 20;

/// Encodes one surface update against the most recent frame sent to this client.
pub(crate) fn encode(frame: &Frame, previous: Option<&Frame>, trace_id: Option<u64>) -> Vec<u8> {
    let base = previous.filter(|old| {
        (old.width, old.height, old.scale) == (frame.width, frame.height, frame.scale)
    });
    let tiles: Vec<_> = frame
        .tiles
        .iter()
        .enumerate()
        .filter(|(index, tile)| {
            base.and_then(|old| old.tiles.get(*index))
                .is_none_or(|old| !Arc::ptr_eq(old, tile))
        })
        .map(|(_, tile)| tile)
        .collect();
    let size = HEADER_BYTES
        + trace_id.map_or(0, |_| size_of::<u64>())
        + tiles
            .iter()
            .map(|tile| TILE_HEADER_BYTES + tile.png.len())
            .sum::<usize>();
    let mut message = Vec::with_capacity(size);
    let (magic, scale) = match (frame.scale, trace_id.is_some()) {
        (2, false) => (b"SRG2", 2),
        (2, true) => (b"SRT2", 2),
        (_, false) => (b"SRG1", 0),
        (_, true) => (b"SRT1", 0),
    };
    message.extend_from_slice(magic);
    message.extend_from_slice(&frame.id.to_be_bytes());
    message.extend_from_slice(&frame.surface.to_be_bytes());
    message.extend_from_slice(&frame.x.to_be_bytes());
    message.extend_from_slice(&frame.y.to_be_bytes());
    message.extend_from_slice(&frame.width.to_be_bytes());
    message.extend_from_slice(&frame.height.to_be_bytes());
    message.push(u8::from(frame.popup) | (u8::from(base.is_none()) << 1));
    message.push(scale);
    message.extend_from_slice(&(tiles.len() as u16).to_be_bytes());
    for tile in tiles {
        message.extend_from_slice(&tile.x.to_be_bytes());
        message.extend_from_slice(&tile.y.to_be_bytes());
        message.extend_from_slice(&tile.width.to_be_bytes());
        message.extend_from_slice(&tile.height.to_be_bytes());
        message.extend_from_slice(&(tile.png.len() as u32).to_be_bytes());
        message.extend_from_slice(&tile.png);
    }
    if let Some(trace_id) = trace_id {
        message.extend_from_slice(&trace_id.to_be_bytes());
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Tile;

    fn tile(x: u32, marker: u8) -> Arc<Tile> {
        Arc::new(Tile {
            x,
            y: 0,
            width: 128,
            height: 128,
            png: vec![marker],
        })
    }

    fn frame(tiles: Vec<Arc<Tile>>) -> Frame {
        Frame {
            id: 1,
            surface: 2,
            x: -3,
            y: 4,
            width: 256,
            height: 128,
            scale: 1,
            popup: true,
            trace: None,
            tiles,
            pixels: Arc::default(),
        }
    }

    #[test]
    fn sends_complete_reset_and_only_regions_missing_from_the_client_base() {
        let left = tile(0, 1);
        let right = tile(128, 2);
        let old = frame(vec![left.clone(), right]);
        let changed = frame(vec![left, tile(128, 3)]);
        let first = encode(&changed, None, None);
        assert_eq!(&first[..4], b"SRG1");
        assert_eq!(&first[12..16], &(-3_i32).to_be_bytes());
        assert_eq!(&first[28..32], &[3, 0, 0, 2]);
        assert_eq!(first.len(), HEADER_BYTES + 2 * (TILE_HEADER_BYTES + 1));
        let partial = encode(&changed, Some(&old), None);
        assert_eq!(&partial[28..32], &[1, 0, 0, 1]);
        assert_eq!(&partial[32..36], &128_u32.to_be_bytes());
        assert_eq!(&partial[52..], &[3]);
        assert_eq!(encode(&changed, Some(&changed), None).len(), HEADER_BYTES);
    }

    #[test]
    fn sends_logical_popup_bounds_and_physical_tile_offsets_at_2x() {
        let old = frame(vec![tile(0, 1)]);
        let mut scaled = frame(vec![tile(384, 2)]);
        scaled.scale = 2;
        let message = encode(&scaled, Some(&old), None);
        assert_eq!(&message[..4], b"SRG2");
        assert_eq!(&message[12..16], &(-3_i32).to_be_bytes());
        assert_eq!(&message[16..20], &4_i32.to_be_bytes());
        assert_eq!(&message[20..24], &256_i32.to_be_bytes());
        assert_eq!(&message[24..28], &128_i32.to_be_bytes());
        assert_eq!(&message[28..32], &[3, 2, 0, 1]);
        assert_eq!(&message[32..36], &384_u32.to_be_bytes());
        assert_eq!(&encode(&scaled, Some(&scaled), None)[28..32], &[1, 2, 0, 0]);
    }

    #[test]
    fn trace_id_uses_a_versioned_magic_and_keeps_the_tile_payload_identical() {
        let mut traced = frame(vec![tile(0, 1)]);
        for (scale, magic) in [(1, b"SRT1"), (2, b"SRT2")] {
            traced.scale = scale;
            let regular = encode(&traced, None, None);
            let instrumented = encode(&traced, None, Some(83));
            assert_eq!(&instrumented[..4], magic);
            assert_eq!(&instrumented[4..regular.len()], &regular[4..]);
            assert_eq!(&instrumented[regular.len()..], &83_u64.to_be_bytes());
        }
    }
}
