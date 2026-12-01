//! Limit binary frames that have left the compositor but have yet to reach the native reader.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use tokio::sync::watch;

pub(super) const HEADER: &str = "x-subtract-frame-credit";
const MAX_BYTES: usize = 512 * 1024;
const MAX_PACKETS: usize = 4;

/// Receive cumulative acknowledgements from one native WebSocket connection.
#[derive(Debug)]
pub(super) struct Acks {
    sent: Arc<AtomicU64>,
    received: watch::Sender<u64>,
}

impl Acks {
    pub(super) fn receive(&self, received: u64) {
        if received > self.sent.load(Ordering::Acquire) {
            return;
        }
        self.received.send_if_modified(|previous| {
            if received <= *previous {
                return false;
            }
            *previous = received;
            true
        });
    }
}

/// A connection's reserved packets and the last surface it sent.
#[derive(Debug)]
pub(super) struct FrameCredit {
    sent: Arc<AtomicU64>,
    received: watch::Receiver<u64>,
    acknowledged: u64,
    packets: VecDeque<usize>,
    bytes: usize,
    cursor: Option<u32>,
}

impl FrameCredit {
    pub(super) fn new() -> (Self, Acks) {
        let sent = Arc::new(AtomicU64::new(0));
        let (acknowledge, received) = watch::channel(0);
        (
            Self {
                sent: Arc::clone(&sent),
                received,
                acknowledged: 0,
                packets: VecDeque::new(),
                bytes: 0,
                cursor: None,
            },
            Acks {
                sent,
                received: acknowledge,
            },
        )
    }

    fn ready(&mut self, next: usize) -> bool {
        let received = *self.received.borrow_and_update();
        while self.acknowledged < received {
            let Some(size) = self.packets.pop_front() else {
                break;
            };
            self.bytes -= size;
            self.acknowledged += 1;
        }
        self.packets.is_empty()
            || (self.packets.len() < MAX_PACKETS && next <= MAX_BYTES.saturating_sub(self.bytes))
    }

    pub(super) fn reserve(&mut self, surface: u32, bytes: usize) -> bool {
        if !self.ready(bytes) {
            return false;
        }
        self.bytes += bytes;
        self.packets.push_back(bytes);
        self.cursor = Some(surface);
        // Reserve before sending. A reader can acknowledge before the send future returns.
        self.sent.fetch_add(1, Ordering::Release);
        true
    }

    pub(super) async fn wait_for(&mut self, bytes: usize) -> Result<(), watch::error::RecvError> {
        while !self.ready(bytes) {
            self.received.changed().await?;
        }
        Ok(())
    }

    pub(super) fn cursor(&self) -> Option<u32> {
        self.cursor
    }

    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::{FrameCredit, MAX_BYTES, MAX_PACKETS};

    #[test]
    fn cumulative_ack_releases_only_packets_already_reserved() {
        let (mut credit, acks) = FrameCredit::new();
        assert!(credit.reserve(1, MAX_BYTES / 2));
        acks.receive(2);
        assert!(credit.reserve(2, MAX_BYTES / 2));
        assert!(!credit.reserve(3, 1));
        acks.receive(1);
        assert!(credit.reserve(3, 1));
        acks.receive(1);
        assert!(!credit.reserve(4, MAX_BYTES / 2));
        acks.receive(3);
        assert!(credit.reserve(4, MAX_BYTES));
        assert_eq!(credit.bytes(), MAX_BYTES);
    }

    #[test]
    fn reserves_one_oversized_update_and_bounds_small_updates() {
        let (mut credit, acks) = FrameCredit::new();
        for _ in 0..MAX_PACKETS {
            assert!(credit.reserve(1, 1));
        }
        assert!(!credit.reserve(1, 1));
        assert!(!credit.reserve(1, MAX_BYTES + 1));
        acks.receive(MAX_PACKETS as u64);
        assert!(credit.reserve(1, MAX_BYTES + 1));
        assert!(!credit.reserve(1, 1));
    }
}
