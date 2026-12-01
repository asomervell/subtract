//! Portable drawing commands for an experimental Linux application surface.

use font8x8::{BASIC_FONTS, UnicodeFonts};
use serde::{Deserialize, Serialize};

#[cfg(any(feature = "wayland-client", feature = "wayland-server"))]
pub mod wayland;

/// The Wayland app ID of the experimental editor.
pub const SCENE_EDITOR_APP_ID: &str = "com.subtractos.SceneEditor";
/// Largest accepted serialized drawing list across all Wayland requests.
pub const MAX_SCENE_BYTES: usize = 48 * 1024;
/// Largest string payload that fits comfortably in the default Wayland socket buffer.
pub const MAX_SCENE_CHUNK_BYTES: usize = 3 * 1024;
/// Largest supported surface edge, in logical pixels.
pub const MAX_SURFACE_SIZE: u32 = 2048;
const MAX_COMMANDS: usize = 256;
const MAX_TEXT_BYTES: usize = 16 * 1024;

/// A fresh drawing list for one complete logical surface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene {
    pub width: u32,
    pub height: u32,
    pub commands: Vec<Command>,
}

/// One opaque fill or fixed-cell ASCII glyph run in painter's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Command {
    Rect {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        color: u32,
    },
    Text {
        x: u32,
        y: u32,
        scale: u32,
        color: u32,
        text: String,
    },
}

/// A solid rectangle clipped to the surface extent, with an sRGB `0xRRGGBB` color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rectangle {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub color: u32,
}

impl Scene {
    /// Bounds dimensions, command count, colors and generated glyph geometry.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1..=MAX_SURFACE_SIZE).contains(&self.width)
            || !(1..=MAX_SURFACE_SIZE).contains(&self.height)
        {
            return Err("invalid scene dimensions");
        }
        if self.commands.len() > MAX_COMMANDS {
            return Err("too many scene commands");
        }
        let mut text_bytes = 0;
        for command in &self.commands {
            match command {
                Command::Rect {
                    x,
                    y,
                    width,
                    height,
                    color,
                } => {
                    if [x, y, width, height]
                        .into_iter()
                        .any(|n| *n > MAX_SURFACE_SIZE)
                        || *color > 0xff_ffff
                    {
                        return Err("invalid scene rectangle");
                    }
                }
                Command::Text {
                    x,
                    y,
                    scale,
                    color,
                    text,
                } => {
                    text_bytes += text.len();
                    if text_bytes > MAX_TEXT_BYTES
                        || *x > MAX_SURFACE_SIZE
                        || *y > MAX_SURFACE_SIZE
                        || !(1..=4).contains(scale)
                        || *color > 0xff_ffff
                        || !text.bytes().all(|byte| (b' '..=b'~').contains(&byte))
                    {
                        return Err("invalid scene text run");
                    }
                }
            }
        }
        Ok(())
    }

    /// Expands fills and glyphs into clipped geometry for a validated framebuffer or GPU target.
    pub fn rectangles(&self) -> Vec<Rectangle> {
        let mut output = Vec::new();
        let mut push = |x: u32, y: u32, width: u32, height: u32, color| {
            let width = width.min(self.width.saturating_sub(x));
            let height = height.min(self.height.saturating_sub(y));
            if width > 0 && height > 0 {
                output.push(Rectangle {
                    x,
                    y,
                    width,
                    height,
                    color,
                });
            }
        };
        for command in &self.commands {
            match command {
                Command::Rect {
                    x,
                    y,
                    width,
                    height,
                    color,
                } => push(*x, *y, *width, *height, *color),
                Command::Text {
                    x,
                    y,
                    scale,
                    color,
                    text,
                } => {
                    glyph_runs(*x, *y, *scale, text, self.width, |x, y, width, height| {
                        push(x, y, width, height, *color);
                    });
                }
            }
        }
        output
    }
}

fn glyph_runs(
    x: u32,
    y: u32,
    scale: u32,
    text: &str,
    right: u32,
    mut push: impl FnMut(u32, u32, u32, u32),
) {
    for (column, glyph) in text.chars().enumerate() {
        let x = x + column as u32 * 8 * scale;
        if x >= right {
            break;
        }
        let Some(bitmap) = BASIC_FONTS.get(glyph) else {
            continue;
        };
        for (row, bits) in bitmap.into_iter().enumerate() {
            let mut bits = u16::from(bits);
            let mut start = 0;
            while bits != 0 {
                let skip = bits.trailing_zeros();
                let run = (bits >> skip).trailing_ones();
                start += skip;
                push(
                    x + start * scale,
                    y + row as u32 * scale,
                    run * scale,
                    scale,
                );
                start += run;
                bits >>= skip + run;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_clips_painter_order() {
        let scene = Scene {
            width: 14,
            height: 8,
            commands: vec![
                Command::Rect {
                    x: 0,
                    y: 0,
                    width: 14,
                    height: 8,
                    color: 0xff_ffff,
                },
                Command::Text {
                    x: 0,
                    y: 0,
                    scale: 1,
                    color: 0,
                    text: "AB".into(),
                },
                Command::Rect {
                    x: 13,
                    y: 7,
                    width: 9,
                    height: 9,
                    color: 1,
                },
            ],
        };
        assert_eq!(scene.validate(), Ok(()));
        let output = scene.rectangles();
        assert!(
            output[1..output.len() - 1]
                .iter()
                .all(|rect| rect.color == 0 && rect.x + rect.width <= 14)
        );
        assert!(output.len() > 2);
        assert_eq!(
            output.last(),
            Some(&Rectangle {
                x: 13,
                y: 7,
                width: 1,
                height: 1,
                color: 1
            })
        );
    }

    #[test]
    fn rejects_unbounded_or_non_ascii_commands() {
        let scene = Scene {
            width: 14,
            height: 8,
            commands: vec![Command::Text {
                x: 0,
                y: 0,
                scale: 1,
                color: 0,
                text: "Ω".into(),
            }],
        };
        assert!(scene.validate().is_err());
    }
}
