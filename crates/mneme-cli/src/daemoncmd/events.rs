//! Bounded live notification fan-out.
//!
//! Each subscriber owns a fixed-depth queue. Publishing never blocks: a
//! subscriber whose queue is full has fallen behind and is dropped (its
//! connection then ends), so a slow reader costs at most its queue depth and
//! never grows daemon memory.

/// Most concurrent subscribers across every transport.
const MAX_SUBSCRIBERS: usize = 64;

/// Events one subscriber may have pending before it is dropped.
const QUEUE_DEPTH: usize = 32;

/// The subscriber registry.
#[derive(Default)]
pub(super) struct Hub {
    subscribers: std::sync::Mutex<Vec<std::sync::mpsc::SyncSender<serde_json::Value>>>,
}

impl Hub {
    /// Register one subscriber, or `None` when the registry is full.
    pub(super) fn subscribe(&self) -> Option<std::sync::mpsc::Receiver<serde_json::Value>> {
        let mut subscribers = lock(&self.subscribers);
        if subscribers.len() >= MAX_SUBSCRIBERS {
            return None;
        }
        let (sender, receiver) = std::sync::mpsc::sync_channel(QUEUE_DEPTH);
        subscribers.push(sender);
        Some(receiver)
    }

    /// Offer `event` to every subscriber, dropping the gone and the lagging.
    pub(super) fn publish(&self, event: &serde_json::Value) {
        lock(&self.subscribers).retain(|subscriber| subscriber.try_send(event.clone()).is_ok());
    }

    /// The registered subscriber count.
    pub(super) fn count(&self) -> u32 {
        // Bounded by MAX_SUBSCRIBERS, which fits in u32.
        lock(&self.subscribers).len() as u32
    }
}

/// Lock `mutex`, recovering the data from a poisoned lock.
///
/// Every guarded value here is replaced whole under the lock, so a stopped
/// thread can never leave it half-updated.
pub(super) fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
