//! Record click and scroll timing through native presentation submission.

use std::{
    collections::VecDeque,
    num::NonZeroU64,
    sync::OnceLock,
    time::{Duration, Instant},
};

use crate::{protocol::Frame, session::UpdateTiming};

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(2);
const SCROLL_ACTIVITY: Duration = Duration::from_secs(2);
const MAX_SCROLL_INPUTS: usize = 1024;

#[derive(Default)]
pub(crate) struct Latency {
    press: Option<Press>,
    response: Option<Response>,
    scroll: ScrollTrace,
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
    pub(crate) fn reset(&mut self) {
        self.press = None;
        self.response = None;
        self.scroll.reset();
    }

    pub(crate) fn pressed(&mut self, button: u8, time: Instant) {
        self.press = Some(Press { time, button });
        self.response = None;
    }

    pub(crate) fn next_scroll_id(&self) -> u64 {
        self.scroll.next_input_id()
    }

    pub(crate) fn scrolled(&mut self, window: u32, queued: bool, time: Instant) {
        let input = self.scroll.record_input(queued, time);
        eprintln!(
            "wayland_scroll_input window={window} input={} at_ms={:.2} queued={queued}",
            input.id,
            trace_timestamp(time),
        );
    }

    pub(crate) fn updated(&mut self, frame: &Frame, timing: UpdateTiming, upload_in: Duration) {
        if let Some(trace_id) = frame.trace_id {
            trace_client_frame(frame, trace_id, &timing, upload_in);
        }
        self.scroll.updated(frame, &timing, upload_in);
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

    pub(crate) fn presented(&mut self, window: u32, draw_started: Instant) {
        let now = Instant::now();
        self.scroll.presented(window, now, draw_started);
        let Some(response) = self.response.take() else {
            return;
        };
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

#[derive(Clone, Copy)]
struct ScrollInput {
    id: u64,
    time: Instant,
}

#[derive(Default)]
struct ScrollTrace {
    input_id: u64,
    submission_id: u64,
    inputs: VecDeque<ScrollInput>,
    latest: Option<ScrollInput>,
    batch: Option<ScrollBatch>,
    last_submission: Option<Instant>,
    last_receive: Option<Instant>,
}

struct ScrollBatch {
    first_input: ScrollInput,
    last_input: ScrollInput,
    new_inputs: usize,
    first_receive: Instant,
    last_receive: Instant,
    first_frame: Option<NonZeroU64>,
    last_frame: Option<NonZeroU64>,
    updates: usize,
    regions: usize,
    pixels: u64,
    encoded_bytes: usize,
    decode_queued_for: Duration,
    decoded_in: Duration,
    upload_in: Duration,
}

impl ScrollTrace {
    fn reset(&mut self) {
        self.inputs.clear();
        self.latest = None;
        self.batch = None;
        self.last_submission = None;
        self.last_receive = None;
    }

    fn next_input_id(&self) -> u64 {
        self.input_id + 1
    }

    fn record_input(&mut self, queued: bool, time: Instant) -> ScrollInput {
        self.input_id = self.next_input_id();
        let input = ScrollInput {
            id: self.input_id,
            time,
        };
        if queued {
            // Keep a bounded history even if the app never returns any frames.
            while self.inputs.front().is_some_and(|input| {
                time.duration_since(input.time) > SCROLL_ACTIVITY
                    || self.inputs.len() == MAX_SCROLL_INPUTS
            }) {
                self.inputs.pop_front();
            }
            self.inputs.push_back(input);
        }
        input
    }

    fn updated(&mut self, frame: &Frame, timing: &UpdateTiming, upload_in: Duration) {
        if frame.popup || frame.regions.is_empty() {
            return;
        }
        let received = timing.received;
        let mut first_input = None;
        let mut new_inputs = 0;
        // An input delivered to AppKit after this update was received cannot have caused it.
        while self
            .inputs
            .front()
            .is_some_and(|input| input.time <= received)
        {
            let Some(input) = self.inputs.pop_front() else {
                break;
            };
            if received.duration_since(input.time) <= SCROLL_ACTIVITY {
                first_input.get_or_insert(input);
                self.latest = Some(input);
                new_inputs += 1;
            }
        }
        let Some(latest) = self
            .latest
            .filter(|input| received.duration_since(input.time) <= SCROLL_ACTIVITY)
        else {
            return;
        };
        let batch = self.batch.get_or_insert(ScrollBatch {
            first_input: first_input.unwrap_or(latest),
            last_input: latest,
            new_inputs: 0,
            first_receive: received,
            last_receive: received,
            first_frame: frame.trace_id,
            last_frame: frame.trace_id,
            updates: 0,
            regions: 0,
            pixels: 0,
            encoded_bytes: 0,
            decode_queued_for: Duration::ZERO,
            decoded_in: Duration::ZERO,
            upload_in: Duration::ZERO,
        });
        batch.last_input = latest;
        batch.new_inputs += new_inputs;
        batch.last_receive = received;
        if let Some(trace_id) = frame.trace_id {
            batch.first_frame.get_or_insert(trace_id);
            batch.last_frame = Some(trace_id);
        }
        batch.updates += 1;
        batch.regions += frame.regions.len();
        batch.pixels += frame
            .regions
            .iter()
            .map(|region| u64::from(region.width) * u64::from(region.height))
            .sum::<u64>();
        batch.encoded_bytes += timing.encoded_bytes;
        batch.decode_queued_for += timing.decode_queued_for;
        batch.decoded_in += timing.decoded_in;
        batch.upload_in += upload_in;
    }

    fn presented(&mut self, window: u32, now: Instant, draw_started: Instant) {
        let Some(batch) = self.batch.take() else {
            return;
        };
        self.submission_id += 1;
        eprintln!(
            "wayland_scroll_present window={window} submission={} at_ms={:.2} first_candidate_input={} last_candidate_input={} new_inputs={} updates={} submit_gap_ms={} receive_gap_ms={} first_input_to_receive_ms={:.2} last_input_to_receive_ms={:.2} first_receive_to_submit_ms={:.2} decode_queue_ms={:.2} decode_ms={:.2} upload_ms={:.2} draw_submit_ms={:.2} regions={} pixels={} encoded_bytes={} first_frame={} last_frame={}",
            self.submission_id,
            trace_timestamp(now),
            batch.first_input.id,
            batch.last_input.id,
            batch.new_inputs,
            batch.updates,
            cadence(self.last_submission, now),
            cadence(self.last_receive, batch.last_receive),
            ms(batch.first_receive.duration_since(batch.first_input.time)),
            ms(batch.last_receive.duration_since(batch.last_input.time)),
            ms(now.duration_since(batch.first_receive)),
            ms(batch.decode_queued_for),
            ms(batch.decoded_in),
            ms(batch.upload_in),
            ms(now.duration_since(draw_started)),
            batch.regions,
            batch.pixels,
            batch.encoded_bytes,
            frame_label(batch.first_frame),
            frame_label(batch.last_frame),
        );
        self.last_submission = Some(now);
        self.last_receive = Some(batch.last_receive);
    }
}

fn trace_client_frame(
    frame: &Frame,
    trace_id: NonZeroU64,
    timing: &UpdateTiming,
    upload_in: Duration,
) {
    let damage_top = frame.regions.iter().map(|region| region.y).min();
    let damage_bottom = frame
        .regions
        .iter()
        .map(|region| region.y + region.height)
        .max();
    let damage = match (damage_top, damage_bottom) {
        (Some(top), Some(bottom)) => format!("{top}-{bottom}"),
        _ => "none".to_owned(),
    };
    eprintln!(
        "wayland_trace_client_frame frame={trace_id} window={} surface={} received_ms={:.2} width={} height={} scale={} popup={} regions={} encoded_bytes={} decode_queue_ms={:.2} decode_ms={:.2} upload_ms={:.2} damage_y={damage}",
        frame.id,
        frame.surface,
        trace_timestamp(timing.received),
        frame.width,
        frame.height,
        frame.scale,
        frame.popup,
        frame.regions.len(),
        timing.encoded_bytes,
        ms(timing.decode_queued_for),
        ms(timing.decoded_in),
        ms(upload_in),
    );
}

fn frame_label(frame: Option<NonZeroU64>) -> String {
    frame.map_or_else(|| "none".to_owned(), |id| id.to_string())
}

fn cadence(previous: Option<Instant>, now: Instant) -> String {
    previous
        .map(|time| now.duration_since(time))
        .filter(|interval| *interval <= SCROLL_ACTIVITY)
        .map_or_else(
            || "none".to_owned(),
            |interval| format!("{:.2}", ms(interval)),
        )
}

pub(crate) fn trace_timestamp(now: Instant) -> f64 {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    let started = *STARTED.get_or_init(|| now);
    if let Some(elapsed) = now.checked_duration_since(started) {
        ms(elapsed)
    } else {
        -ms(started.duration_since(now))
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Region;

    #[test]
    fn scroll_trace_matches_only_preceding_queued_inputs_and_batches_updates() {
        let mut scroll = ScrollTrace::default();
        let time = Instant::now();
        let at = |ms| time + Duration::from_millis(ms);
        let mut frame = Frame {
            id: 7,
            surface: 2,
            x: 0,
            y: 0,
            width: 4,
            height: 4,
            scale: 2,
            popup: true,
            reset: false,
            trace_id: NonZeroU64::new(712),
            regions: vec![Region {
                x: 0,
                y: 0,
                width: 2,
                height: 3,
                rgba: vec![0; 24],
            }],
        };
        let timing = |received| UpdateTiming {
            received: at(received),
            decode_queued_for: Duration::from_millis(2),
            decoded_in: Duration::from_millis(3),
            encoded_bytes: 40,
        };

        let wire_input = scroll.next_input_id();
        let first = scroll.record_input(true, at(10));
        assert_eq!(wire_input, first.id);
        scroll.record_input(false, at(20));
        let latest = scroll.record_input(true, at(30));
        scroll.updated(&frame, &timing(15), Duration::from_millis(1));
        assert!(scroll.batch.is_none(), "popup must not consume inputs");
        frame.popup = false;
        scroll.updated(&frame, &timing(9), Duration::from_millis(1));
        assert!(scroll.batch.is_none(), "update predates all eligible input");
        scroll.updated(&frame, &timing(25), Duration::from_millis(1));
        assert!(scroll.batch.as_ref().is_some_and(|batch| {
            batch.first_input.id == first.id && batch.last_input.id == first.id
        }));

        frame.trace_id = NonZeroU64::new(744);
        scroll.updated(&frame, &timing(40), Duration::from_millis(1));
        let batch = scroll.batch.take().expect("paired two raster updates");
        assert_eq!(batch.last_input.id, latest.id);
        assert_eq!(batch.new_inputs, 2);
        assert_eq!(batch.updates, 2);
        assert_eq!(batch.encoded_bytes, 80);
        assert_eq!(batch.pixels, 12);
        assert_eq!(batch.decode_queued_for, Duration::from_millis(4));
        assert_eq!(batch.first_frame, NonZeroU64::new(712));
        assert_eq!(batch.last_frame, NonZeroU64::new(744));

        scroll.updated(&frame, &timing(50), Duration::ZERO);
        assert_eq!(scroll.batch.take().expect("trailing update").new_inputs, 0);
        scroll.updated(&frame, &timing(2100), Duration::ZERO);
        assert!(scroll.batch.is_none(), "stale scroll must not pair");
        scroll.reset();
        assert_eq!(scroll.record_input(true, at(2101)).id, latest.id + 1);
    }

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
            trace_id: None,
            regions: Vec::new(),
        };
        let timing = || UpdateTiming {
            received: time + Duration::from_millis(20),
            decode_queued_for: Duration::ZERO,
            decoded_in: Duration::from_millis(1),
            encoded_bytes: 32,
        };
        latency.updated(&frame, timing(), Duration::ZERO);
        assert!(latency.response.is_none());
        frame.popup = true;
        latency.updated(&frame, timing(), Duration::ZERO);
        assert!(latency.response.is_some_and(|value| value.popup));
    }
}
