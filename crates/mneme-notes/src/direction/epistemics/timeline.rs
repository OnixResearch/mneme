//! Bitemporal scrub cursor over committed workspace revisions.
//!
//! The recorded-time cursor is either live or one exact stop of an ordered
//! window. Live is not a stop: a reader sees only the revisions that changed
//! its scope, so the newest stop it sees need not be the workspace head, and
//! live reads whatever the head is when it is read. Every stop, the newest
//! included, is an exact position: selecting it reads that revision, never
//! the head. A new commit therefore moves a live view forward and leaves an
//! exact one where it is. The valid-time cursor is an independent instant
//! that filters which claims apply.
//!
//! A stop is numbered on its reader's own timeline ([`Stop::ordinal`]), never
//! by the workspace's commit sequence: a reader of one scope must not learn
//! how many commits other scopes made between two of its own.

/// Most stops one timeline window holds.
pub const MAX_STOPS: u32 = 64;

/// How many records of each epistemic kind a revision holds in view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub sources: u32,
    pub claims: u32,
    pub decisions: u32,
    pub summaries: u32,
}

/// One committed revision on the timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    /// Transport spelling of the workspace revision identity.
    pub revision: String,
    /// The stop's 1-based position on its reader's timeline, oldest first:
    /// monotonic and gap-free, so it says nothing of other scopes' commits.
    pub ordinal: u64,
    /// Recorded (transaction) time of the commit, in Unix nanoseconds.
    pub recorded_at: i64,
    /// Counts for this stop, when the reader measured them.
    pub counts: Option<Counts>,
}

/// Ordered stops plus the recorded-time and valid-time scrub cursors.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    stops: Vec<Stop>,
    /// Index of the exact stop scrubbed to; `None` is live.
    recorded: Option<u32>,
    /// Valid-time instant claims must hold at, in Unix nanoseconds.
    valid: Option<i64>,
}

impl Cursor {
    /// A live cursor over `stops`, ordered by ordinal with duplicate
    /// ordinals removed and at most [`MAX_STOPS`] of the newest kept.
    pub fn new(stops: Vec<Stop>) -> Self {
        Cursor {
            stops: ordered(stops),
            recorded: None,
            valid: None,
        }
    }

    /// Replace the stops and keep the cursors anchored to the same revision.
    ///
    /// A scrubbed revision that left the window returns the cursor to live;
    /// it never lands on a neighbour.
    pub fn reload(self, stops: Vec<Stop>) -> Self {
        let anchor = self.recorded_revision().map(str::to_owned);
        let next = Cursor {
            stops: ordered(stops),
            recorded: None,
            valid: self.valid,
        };
        match anchor {
            Some(revision) => next.jump_to_revision(&revision),
            None => next,
        }
    }

    pub fn stops(&self) -> &[Stop] {
        &self.stops
    }

    pub fn stop_count(&self) -> u32 {
        // At most MAX_STOPS stops are held, so counting cannot saturate.
        self.stops
            .iter()
            .fold(0_u32, |count, _| count.saturating_add(1))
    }

    /// The exact stop's index, or `None` on live.
    pub fn recorded_index(&self) -> Option<u32> {
        self.recorded
    }

    /// The exact stop's revision, or `None` on live.
    pub fn recorded_revision(&self) -> Option<&str> {
        self.selected().map(|stop| stop.revision.as_str())
    }

    /// The valid-time filter instant, if one is set.
    pub fn valid_time(&self) -> Option<i64> {
        self.valid
    }

    pub fn is_live(&self) -> bool {
        self.recorded.is_none()
    }

    /// Whether the view differs from live on either time axis.
    pub fn is_scrubbed(&self) -> bool {
        self.recorded.is_some() || self.valid.is_some()
    }

    /// The exact stop the view reads; `None` on live, which is not a stop.
    pub fn selected(&self) -> Option<&Stop> {
        self.stop(self.recorded?)
    }

    /// The newest stop of the window.
    pub fn newest(&self) -> Option<&Stop> {
        self.stops.last()
    }

    /// Move one committed revision back: from live to the newest stop, then
    /// one stop at a time, stopping at the oldest.
    pub fn step_earlier(self) -> Self {
        let target = match self.recorded {
            Some(index) => Some(index.saturating_sub(1)),
            None => self.last_index(),
        };
        Cursor {
            recorded: target,
            ..self
        }
    }

    /// Move one committed revision forward; past the newest stop is live.
    pub fn step_later(self) -> Self {
        let next = self.recorded.map(|index| index.saturating_add(1));
        let recorded = next.filter(|next| self.last_index().is_some_and(|last| *next <= last));
        Cursor { recorded, ..self }
    }

    /// Scrub to the exact stop at `index`, clamped to the newest stop; an
    /// empty timeline stays live.
    pub fn jump_to_index(self, index: u32) -> Self {
        let recorded = self.last_index().map(|last| index.min(last));
        Cursor { recorded, ..self }
    }

    pub fn jump_to_live(self) -> Self {
        Cursor {
            recorded: None,
            ..self
        }
    }

    /// Scrub to the stop with this revision. A revision outside the window
    /// is live: the cursor never lands on a neighbour of a revision it
    /// cannot find.
    pub fn jump_to_revision(self, revision: &str) -> Self {
        let recorded = self.position(revision);
        Cursor { recorded, ..self }
    }

    /// Filter claims to those valid at `at`; `None` removes the filter.
    pub fn set_valid_time_filter(self, at: Option<i64>) -> Self {
        Cursor { valid: at, ..self }
    }

    /// Return both cursors to live with no valid-time filter.
    pub fn clear_scrub(self) -> Self {
        Cursor {
            recorded: None,
            valid: None,
            ..self
        }
    }

    fn last_index(&self) -> Option<u32> {
        self.stop_count().checked_sub(1)
    }

    fn stop(&self, index: u32) -> Option<&Stop> {
        self.stops.get(usize::try_from(index).ok()?)
    }

    fn position(&self, revision: &str) -> Option<u32> {
        let index = self
            .stops
            .iter()
            .position(|stop| stop.revision == revision)?;
        u32::try_from(index).ok()
    }
}

/// Stops ordered by ordinal, deduplicated, the newest [`MAX_STOPS`] kept.
fn ordered(mut stops: Vec<Stop>) -> Vec<Stop> {
    stops.sort_by_key(|stop| stop.ordinal);
    stops.dedup_by_key(|stop| stop.ordinal);
    let mut newest: Vec<Stop> = stops
        .into_iter()
        .rev()
        .zip(0..MAX_STOPS)
        .map(|(stop, _)| stop)
        .collect();
    newest.reverse();
    newest
}
