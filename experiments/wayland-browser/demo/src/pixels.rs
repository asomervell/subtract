use std::{io::Write, os::fd::AsFd};

use font8x8::{BASIC_FONTS, UnicodeFonts};
use subtract_scene::Scene;
use wayland_client::{
    Dispatch, QueueHandle,
    protocol::{wl_buffer, wl_shm, wl_shm_pool, wl_surface},
};

pub const WINDOW_SIZE: (i32, i32) = (360, 220);
pub const POPUP_SIZE: (i32, i32) = (156, 54);
pub const ADD_BUTTON: Rect = Rect(28, 146, 124, 43);
pub const MENU_BUTTON: Rect = Rect(252, 22, 84, 42);

const PAPER: u32 = 0xfcfcfa;
const INK: u32 = 0x181817;
const MUTED: u32 = 0x595855;
const HAIRLINE: u32 = 0xe5e4de;
const CONTROLS: u32 = 0xf0efe9;

#[derive(Clone, Copy, PartialEq)]
pub enum WindowKind {
    Notes,
    Reference,
}

impl WindowKind {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Notes => "Notes",
            Self::Reference => "Reference",
        }
    }

    pub const fn app_id(self) -> &'static str {
        match self {
            Self::Notes => "org.subtract.demo.notes",
            Self::Reference => "org.subtract.demo.reference",
        }
    }
}

pub struct Rect(i32, i32, i32, i32);

impl Rect {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        let Self(left, top, width, height) = *self;
        x >= f64::from(left)
            && x < f64::from(left + width)
            && y >= f64::from(top)
            && y < f64::from(top + height)
    }
}

pub struct Pixels {
    width: i32,
    height: i32,
    bytes: Vec<u8>,
}

impl Pixels {
    fn new((width, height): (i32, i32), color: u32) -> Self {
        let bytes = color.to_ne_bytes().repeat((width * height) as usize);
        Self {
            width,
            height,
            bytes,
        }
    }

    pub(crate) fn from_scene(scene: &Scene) -> Self {
        let mut pixels = Self::new((scene.width as i32, scene.height as i32), 0);
        for color_rect in scene.rectangles() {
            pixels.fill(
                Rect(
                    color_rect.x as i32,
                    color_rect.y as i32,
                    color_rect.width as i32,
                    color_rect.height as i32,
                ),
                color_rect.color,
            );
        }
        pixels
    }

    fn fill(&mut self, Rect(x, y, width, height): Rect, color: u32) {
        let pixel = color.to_ne_bytes();
        let columns = x.max(0)..(x + width).min(self.width);
        for row in y.max(0)..(y + height).min(self.height) {
            for column in columns.clone() {
                let offset = ((row * self.width + column) * 4) as usize;
                self.bytes[offset..offset + 4].copy_from_slice(&pixel);
            }
        }
    }

    fn text(&mut self, x: i32, y: i32, scale: i32, color: u32, label: &str) {
        for (character, x) in label.chars().zip((x..).step_by((8 * scale) as usize)) {
            let Some(glyph) = BASIC_FONTS.get(character) else {
                continue;
            };
            for (mask, y) in glyph.into_iter().zip((y..).step_by(scale as usize)) {
                for column in 0..8 {
                    if mask & (1 << column) != 0 {
                        self.fill(Rect(x + column * scale, y, scale, scale), color);
                    }
                }
            }
        }
    }

    pub fn commit<D>(
        self,
        shm: &wl_shm::WlShm,
        surface: &wl_surface::WlSurface,
        qh: &QueueHandle<D>,
    ) -> std::io::Result<()>
    where
        D: Dispatch<wl_shm_pool::WlShmPool, ()> + Dispatch<wl_buffer::WlBuffer, ()> + 'static,
    {
        let mut file = tempfile::tempfile()?;
        file.write_all(&self.bytes)?;
        commit_buffer(
            &file,
            (self.width, self.height),
            wl_shm::Format::Xrgb8888,
            shm,
            surface,
            qh,
        );
        Ok(())
    }
}

pub(crate) fn commit_blank<D>(
    (width, height): (i32, i32),
    shm: &wl_shm::WlShm,
    surface: &wl_surface::WlSurface,
    qh: &QueueHandle<D>,
) -> std::io::Result<()>
where
    D: Dispatch<wl_shm_pool::WlShmPool, ()> + Dispatch<wl_buffer::WlBuffer, ()> + 'static,
{
    let file = tempfile::tempfile()?;
    file.set_len(u64::from((width * height * 4) as u32))?;
    commit_buffer(
        &file,
        (width, height),
        wl_shm::Format::Argb8888,
        shm,
        surface,
        qh,
    );
    Ok(())
}

fn commit_buffer<D>(
    file: &impl AsFd,
    (width, height): (i32, i32),
    format: wl_shm::Format,
    shm: &wl_shm::WlShm,
    surface: &wl_surface::WlSurface,
    qh: &QueueHandle<D>,
) where
    D: Dispatch<wl_shm_pool::WlShmPool, ()> + Dispatch<wl_buffer::WlBuffer, ()> + 'static,
{
    let stride = width * 4;
    let pool = shm.create_pool(file.as_fd(), height * stride, qh, ());
    let buffer = pool.create_buffer(0, width, height, stride, format, qh, ());
    pool.destroy();
    surface.attach(Some(&buffer), 0, 0);
    surface.damage(0, 0, width, height);
    surface.commit();
}

pub fn window(kind: WindowKind, count: u32) -> Pixels {
    let mut pixels = Pixels::new(WINDOW_SIZE, PAPER);
    let label = match kind {
        WindowKind::Notes => "Changes",
        WindowKind::Reference => "References",
    };
    pixels.text(28, 31, 2, MUTED, label);
    pixels.text(28, 68, 5, INK, &count.to_string());
    pixels.fill(Rect(28, 126, 308, 1), HAIRLINE);
    pixels.fill(ADD_BUTTON, INK);
    pixels.text(63, 160, 2, PAPER, "Add");
    if kind == WindowKind::Notes {
        pixels.fill(MENU_BUTTON, CONTROLS);
        pixels.text(263, 34, 2, INK, "Menu");
    }
    pixels
}

pub fn popup() -> Pixels {
    let mut pixels = Pixels::new(POPUP_SIZE, HAIRLINE);
    pixels.fill(Rect(1, 1, POPUP_SIZE.0 - 2, POPUP_SIZE.1 - 2), INK);
    pixels.text(14, 21, 2, PAPER, "Add one");
    pixels
}
