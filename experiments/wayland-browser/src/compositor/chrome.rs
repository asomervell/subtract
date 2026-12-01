//! Compatibility regions for app-drawn window buttons in a seamless session.

use std::{collections::BTreeMap, env, fs};

use anyhow::{Context, Result};
use serde::Deserialize;
use smithay::utils::{Logical, Physical, Point, Rectangle, Size};

#[derive(Clone, Copy, Deserialize)]
struct Control {
    right: u16,
    top: u16,
    width: u16,
    height: u16,
}

#[derive(Default)]
pub(super) struct Chrome {
    controls: BTreeMap<String, Vec<Control>>,
    integrated_headers: BTreeMap<String, bool>,
}

impl Chrome {
    pub(super) fn load() -> Result<Self> {
        let mut chrome = Self::default();
        if let Some(path) = env::var_os("SUBTRACT_WINDOW_CONTROLS_FILE") {
            let source = fs::read(path).context("read window-controls policy")?;
            chrome.controls =
                serde_json::from_slice(&source).context("parse window-controls policy")?;
        }
        if let Some(path) = env::var_os("SUBTRACT_INTEGRATED_HEADERS_FILE") {
            let source = fs::read(path).context("read integrated header policy")?;
            chrome.integrated_headers =
                serde_json::from_slice(&source).context("parse integrated header policy")?;
        }
        Ok(chrome)
    }

    pub(super) fn has_integrated_header(&self, app_id: Option<&str>) -> bool {
        app_id.and_then(|id| self.integrated_headers.get(id)) == Some(&true)
    }

    pub(super) fn regions(
        &self,
        app_id: Option<&str>,
        size: Size<i32, Logical>,
    ) -> impl Iterator<Item = Rectangle<i32, Logical>> {
        app_id
            .and_then(|id| self.controls.get(id))
            .into_iter()
            .flatten()
            .filter_map(move |control| control.rectangle(size))
    }
}

impl Control {
    fn rectangle(self, size: Size<i32, Logical>) -> Option<Rectangle<i32, Logical>> {
        let width = i32::from(self.width);
        let height = i32::from(self.height);
        let x = size.w - i32::from(self.right) - width;
        let y = i32::from(self.top);
        (width > 0 && height > 0 && x > 0 && y + height <= size.h)
            .then(|| Rectangle::new(Point::from((x, y)), Size::from((width, height))))
    }
}

pub(super) fn paint_background(pixels: &mut [u8], stride: usize, region: Rectangle<i32, Physical>) {
    let start = region.loc.x as usize * 4;
    let end = start + region.size.w as usize * 4;
    for row in pixels
        .chunks_exact_mut(stride)
        .skip(region.loc.y as usize)
        .take(region.size.h as usize)
    {
        let background: [u8; 4] = row[start - 4..start].try_into().expect("one RGBA pixel");
        let opacity = u16::from(background[3]);
        if opacity == 0 {
            continue;
        }
        for pixel in row[start..end].as_chunks_mut::<4>().0 {
            let alpha = u16::from(pixel[3]);
            for channel in 0..3 {
                pixel[channel] = (u16::from(background[channel]) * alpha / opacity) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_follow_the_right_edge_and_leave_other_pixels_and_alpha_intact() {
        let policy: BTreeMap<String, Vec<Control>> =
            serde_json::from_str(r#"{"app":[{"right":0,"top":0,"width":1,"height":1}]}"#)
                .expect("read test controls");
        let policy = Chrome {
            controls: policy,
            ..Chrome::default()
        };
        let size = Size::from((3, 2));
        assert_eq!(policy.regions(Some("elsewhere"), size).count(), 0);
        assert_eq!(policy.regions(Some("app"), Size::from((1, 1))).count(), 0);
        let mut pixels = [
            8, 20, 32, 255, 30, 60, 90, 255, 1, 2, 3, 128, 5, 6, 7, 255, 9, 10, 11, 255, 12, 13,
            14, 255,
        ];
        let original = pixels;
        let region = policy.regions(Some("app"), size).next().unwrap();
        paint_background(&mut pixels, 3 * 4, region.to_physical(1));
        assert_eq!(&pixels[8..12], &[15, 30, 45, 128]);
        assert_eq!(&pixels[..8], &original[..8]);
        assert_eq!(&pixels[12..], &original[12..]);
    }

    #[test]
    fn only_configured_apps_offer_an_integrated_header() {
        let policy = Chrome {
            integrated_headers: BTreeMap::from([("known".into(), true)]),
            ..Chrome::default()
        };
        assert!(policy.has_integrated_header(Some("known")));
        assert!(!policy.has_integrated_header(Some("unknown")));
        assert!(!policy.has_integrated_header(None));
    }
}
