//! Estimate click-to-present submission latency for a single native window.

use std::time::{Duration, Instant};

use crate::{protocol::Frame, session::UpdateTiming};

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct Latency {
    press: Option<Press>,
    response: Option<Response>,
}

#[derive(Clone, Copy)]
struct Press {
    time: Instant,
    button: u8,
}

struct Response {
    press: Press,
    timing: UpdateTiming,
    popup: bool,
    regions: usize,
    pixels: u32,
}

impl Latency {
    pub(crate) fn pressed(&mut self, button: u8, time: Instant) {
        self.press = Some(Press { time, button });
        self.response = None;
    }

    pub(crate) fn updated(&mut self, frame: &Frame, timing: UpdateTiming) {
        let Some(press) = self.press else { return };
        let Some(elapsed) = timing.received.checked_duration_since(press.time) else {
            return;
        };
        if elapsed > RESPONSE_TIMEOUT {
            self.press = None;
            return;
        }
        // A continuously animating toplevel can paint before its right-click menu arrives.
        if press.button == 2 && !frame.popup {
            return;
        }
        self.press = None;
        self.response = Some(Response {
            press,
            timing,
            popup: frame.popup,
            regions: frame.regions.len(),
            pixels: frame
                .regions
                .iter()
                .map(|region| region.width * region.height)
                .sum(),
        });
    }

    pub(crate) fn presented(&mut self, window: u32) {
        let Some(response) = self.response.take() else {
            return;
        };
        let now = Instant::now();
        let elapsed = now.duration_since(response.press.time);
        if elapsed > RESPONSE_TIMEOUT {
            return;
        }
        eprintln!(
            "wayland_latency window={window} button={} click_to_present_ms={:.2} receive_to_present_ms={:.2} decode_ms={:.2} popup={} regions={} pixels={} encoded_bytes={}",
            response.press.button,
            elapsed.as_secs_f64() * 1_000.0,
            now.duration_since(response.timing.received).as_secs_f64() * 1_000.0,
            response.timing.decoded_in.as_secs_f64() * 1_000.0,
            response.popup,
            response.regions,
            response.pixels,
            response.timing.encoded_bytes,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_click_latency_waits_for_the_popup_during_main_window_animation() {
        let time = Instant::now();
        let mut latency = Latency::default();
        latency.pressed(2, time);
        let mut frame = Frame {
            id: 1,
            surface: 2,
            x: 0,
            y: 0,
            width: 128,
            height: 128,
            scale: 1,
            popup: false,
            reset: false,
            regions: Vec::new(),
        };
        let timing = || UpdateTiming {
            received: time + Duration::from_millis(20),
            decoded_in: Duration::from_millis(1),
            encoded_bytes: 32,
        };
        latency.updated(&frame, timing());
        assert!(latency.response.is_none());
        frame.popup = true;
        latency.updated(&frame, timing());
        assert!(latency.response.is_some_and(|value| value.popup));
    }
}
