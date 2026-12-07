//! Bounded live notification fan-out.
//!
//! Each subscriber owns a fixed-depth queue. Publishing never blocks: a
//! subscriber whose queue is full has fallen behind and is dropped (its
//! connection then ends), so a slow reader costs at most its queue depth and
//! never grows daemon memory. A [`Subscription`] unregisters itself when it is
//! dropped. Its waiting loop re-checks the live grant every [`LIVENESS_TICK`]
//! and again after dequeuing an event, so an event dequeued after a
//! revocation is never handed out, and an idle subscription is offered a
//! keepalive every [`KEEPALIVE_TICKS`] ticks. A peer's departure is found by
//! the failure of those bounded writes, never by reading: a client that
//! closed only its write half after subscribing still receives events.

/// Most concurrent subscribers across every transport.
const MAX_SUBSCRIBERS: usize = 64;

/// Events one subscriber may have pending before it is dropped.
const QUEUE_DEPTH: usize = 32;

/// How often an idle subscription re-checks that it may continue.
const LIVENESS_TICK: std::time::Duration = std::time::Duration::from_secs(1);

/// Liveness ticks between keepalives on an idle subscription.
const KEEPALIVE_TICKS: u32 = 2;

/// Registered subscribers and the next registration identity.
#[derive(Default)]
struct Registry {
    next: u64,
    senders: Vec<(u64, std::sync::mpsc::SyncSender<serde_json::Value>)>,
}

/// The subscriber registry.
#[derive(Default)]
pub(super) struct Hub {
    registry: std::sync::Mutex<Registry>,
}

/// One registered subscriber, unregistered when dropped.
pub(super) struct Subscription<'hub> {
    hub: &'hub Hub,
    id: u64,
    receiver: std::sync::mpsc::Receiver<serde_json::Value>,
}

/// What a subscription delivers next.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum Next {
    /// An event to deliver.
    Event(serde_json::Value),
    /// Nothing happened for a keepalive interval.
    Keepalive,
    /// The subscription is refused from now on, for the stated reason.
    End(&'static str),
}

impl Hub {
    /// Register one subscriber, or `None` when the registry is full.
    pub(super) fn subscribe(&self) -> Option<Subscription<'_>> {
        let mut registry = lock(&self.registry);
        if registry.senders.len() >= MAX_SUBSCRIBERS {
            return None;
        }
        let (sender, receiver) = std::sync::mpsc::sync_channel(QUEUE_DEPTH);
        let id = registry.next;
        registry.next = registry.next.wrapping_add(1);
        registry.senders.push((id, sender));
        Some(Subscription {
            hub: self,
            id,
            receiver,
        })
    }

    /// Offer `event` to every subscriber, dropping the gone and the lagging.
    pub(super) fn publish(&self, event: &serde_json::Value) {
        lock(&self.registry)
            .senders
            .retain(|(_, subscriber)| subscriber.try_send(event.clone()).is_ok());
    }

    /// The registered subscriber count; `None` only where it cannot be
    /// represented, which [`MAX_SUBSCRIBERS`] rules out.
    pub(super) fn count(&self) -> Option<u32> {
        u32::try_from(lock(&self.registry).senders.len()).ok()
    }
}

impl Subscription<'_> {
    /// Wait for the next event, a keepalive, or the end of the subscription.
    ///
    /// `live` is asked every tick, and again after an event is dequeued,
    /// whether the subscription may continue; an `Err` ends it.
    pub(super) fn next(&self, live: impl Fn() -> Result<(), &'static str>) -> Next {
        for tick in 0..KEEPALIVE_TICKS {
            debug_assert!(
                tick < KEEPALIVE_TICKS,
                "no wait outlasts the keepalive interval"
            );
            if let Err(reason) = live() {
                return Next::End(reason);
            }
            match self.receiver.recv_timeout(LIVENESS_TICK) {
                Ok(event) => {
                    debug_assert!(event.is_object(), "every published event is an object");
                    return match live() {
                        Ok(()) => Next::Event(event),
                        Err(reason) => Next::End(reason),
                    };
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Next::End("subscriber fell behind and was dropped");
                }
            }
        }
        match live() {
            Ok(()) => Next::Keepalive,
            Err(reason) => Next::End(reason),
        }
    }
}

impl Drop for Subscription<'_> {
    fn drop(&mut self) {
        lock(&self.hub.registry)
            .senders
            .retain(|(id, _)| *id != self.id);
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
