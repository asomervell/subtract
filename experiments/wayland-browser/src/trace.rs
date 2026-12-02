use std::{
    collections::HashMap,
    sync::{
        OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use smithay::reexports::wayland_server::backend::ObjectId;

static STARTED: OnceLock<Instant> = OnceLock::new();
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static NEXT_FRAME: AtomicU64 = AtomicU64::new(1);
const MAX_RESPONSE_AGE: Duration = Duration::from_secs(2);

pub(crate) struct Session;

impl Session {
    pub(crate) fn begin() -> Self {
        STARTED.get_or_init(Instant::now);
        ACTIVE.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(crate) fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed) != 0
}

pub(crate) fn ms(at: Instant) -> f64 {
    let started = *STARTED.get_or_init(Instant::now);
    if at >= started {
        duration_ms(at - started)
    } else {
        -duration_ms(started - at)
    }
}

pub(crate) fn duration_ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[derive(Clone, Copy)]
pub(crate) struct Capture {
    pub(crate) id: u64,
    pub(crate) at: Instant,
}

impl Capture {
    pub(crate) fn complete() -> Self {
        Self {
            id: NEXT_FRAME.fetch_add(1, Ordering::Relaxed),
            at: Instant::now(),
        }
    }
}

#[derive(Clone, Copy)]
struct Scrolls {
    connection: u64,
    first_input: u64,
    last_input: u64,
    count: usize,
    first_dispatch: Instant,
    first_flushed: Option<Instant>,
    last_flushed: Option<Instant>,
}

impl Scrolls {
    fn new(connection: u64, input: u64, dispatched: Instant) -> Self {
        Self {
            connection,
            first_input: input,
            last_input: input,
            count: 0,
            first_dispatch: dispatched,
            first_flushed: None,
            last_flushed: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Wayland {
    pending: HashMap<ObjectId, Scrolls>,
    commits: HashMap<ObjectId, Commit>,
}

pub(crate) struct Commit {
    pub(crate) latest: Instant,
    candidate: Option<(Instant, Scrolls)>,
}

impl Commit {
    pub(crate) fn log_candidate(&self, capture: Capture) {
        if let Some((at, scrolls)) = self.candidate {
            let first_flushed = optional_ms(scrolls.first_flushed);
            let last_flushed = optional_ms(scrolls.last_flushed);
            eprintln!(
                "wayland_trace_candidate frame={} connection={} first_input={} last_input={} input_count={} first_input_flush_ms={first_flushed} input_flush_ms={last_flushed} candidate_commit_ms={:.2}",
                capture.id,
                scrolls.connection,
                scrolls.first_input,
                scrolls.last_input,
                scrolls.count,
                ms(at),
            );
        }
    }
}

impl Wayland {
    pub(crate) fn scroll(
        &mut self,
        surface: ObjectId,
        connection: u64,
        window: u32,
        input: u64,
        received: Instant,
        delta_y: f64,
    ) {
        let dispatched = Instant::now();
        let scrolls = self
            .pending
            .entry(surface)
            .or_insert_with(|| Scrolls::new(connection, input, dispatched));
        if scrolls.connection != connection
            || dispatched - scrolls.first_dispatch > MAX_RESPONSE_AGE
        {
            *scrolls = Scrolls::new(connection, input, dispatched);
        }
        scrolls.last_input = input;
        scrolls.count += 1;
        scrolls.last_flushed = None;
        let direction = if delta_y > 0.0 { "down" } else { "up" };
        eprintln!(
            "wayland_trace_input connection={connection} window={window} input={input} received_ms={:.2} dispatch_ms={:.2} direction={direction}",
            ms(received),
            ms(dispatched),
        );
    }

    pub(crate) fn flushed(&mut self) {
        if !self.pending.is_empty() {
            let now = Instant::now();
            for scrolls in self.pending.values_mut() {
                scrolls.first_flushed.get_or_insert(now);
                scrolls.last_flushed.get_or_insert(now);
            }
        }
    }

    pub(crate) fn committed(&mut self, surface: ObjectId, at: Instant) {
        let candidate = self
            .pending
            .remove(&surface)
            .filter(|scrolls| {
                at.saturating_duration_since(scrolls.first_dispatch) <= MAX_RESPONSE_AGE
            })
            .map(|scrolls| (at, scrolls));
        let commit = self.commits.entry(surface).or_insert(Commit {
            latest: at,
            candidate: None,
        });
        commit.latest = at;
        if candidate.is_some() {
            commit.candidate = candidate;
        }
    }

    pub(crate) fn take_commit(&mut self, surface: &ObjectId) -> Option<Commit> {
        self.commits.remove(surface)
    }

    pub(crate) fn clear_commits(&mut self) {
        self.commits.clear();
    }

    pub(crate) fn forget(&mut self, surface: &ObjectId) {
        self.pending.remove(surface);
        self.commits.remove(surface);
    }

    pub(crate) fn reset(&mut self) {
        self.pending.clear();
        self.clear_commits();
    }
}

pub(crate) fn optional_ms(at: Option<Instant>) -> String {
    at.map_or_else(|| "none".to_owned(), |at| format!("{:.2}", ms(at)))
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, MAX_RESPONSE_AGE, ObjectId, Wayland};

    #[test]
    fn first_candidate_survives_later_commits_before_capture() {
        let mut wayland = Wayland::default();
        let surface = ObjectId::null();
        wayland.scroll(surface.clone(), 3, 5, 7, Instant::now(), 1.0);
        wayland.flushed();
        wayland.scroll(surface.clone(), 3, 5, 8, Instant::now(), -1.0);
        wayland.flushed();
        let first = Instant::now() + Duration::from_millis(1);
        let latest = first + Duration::from_millis(2);
        wayland.committed(surface.clone(), first);
        wayland.committed(surface.clone(), latest);

        let commit = wayland.take_commit(&surface).expect("commit in capture");
        let (candidate, scrolls) = commit.candidate.expect("recent scroll batch");
        assert_eq!(commit.latest, latest);
        assert_eq!(candidate, first);
        assert_eq!(
            (scrolls.first_input, scrolls.last_input, scrolls.count),
            (7, 8, 2)
        );
        let first_flushed = scrolls.first_flushed.expect("first scroll was flushed");
        let last_flushed = scrolls.last_flushed.expect("last scroll was flushed");
        assert!(first_flushed <= last_flushed && last_flushed < candidate);
    }

    #[test]
    fn stale_scrolls_are_not_attributed_to_later_app_commits() {
        let mut wayland = Wayland::default();
        let surface = ObjectId::null();
        wayland.scroll(surface.clone(), 3, 5, 7, Instant::now(), 1.0);
        wayland.committed(
            surface.clone(),
            Instant::now() + MAX_RESPONSE_AGE + Duration::from_millis(1),
        );
        let commit = wayland
            .take_commit(&surface)
            .expect("capture the later commit");
        assert!(commit.candidate.is_none());
    }
}
