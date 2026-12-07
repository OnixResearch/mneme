//! Bitemporal scrub cursor over committed workspace revisions.
//!
//! The recorded-time cursor names one stop of an ordered timeline. The last
//! stop is the live head, so a cursor on it is represented as live rather than
//! as a pinned index: a new commit then moves the live view forward instead of
//! leaving it on a revision that silently became historical. The valid-time
//! cursor is an independent instant that filters which claims apply.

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
    /// Monotonic commit sequence of the revision.
    pub sequence: u64,
    /// Recorded (transaction) time of the commit, in Unix nanoseconds.
    pub recorded_at: i64,
    /// Counts for this stop, when the reader measured them.
    pub counts: Option<Counts>,
}

/// Ordered stops plus the recorded-time and valid-time scrub cursors.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timeline {
    stops: Vec<Stop>,
    /// Index of the scrubbed stop; `None` is the live head.
    recorded: Option<u32>,
    /// Valid-time instant claims must hold at, in Unix nanoseconds.
    valid: Option<i64>,
}

impl Timeline {
    /// A live timeline over `stops`, ordered by sequence with duplicate
    /// sequences removed and at most [`MAX_STOPS`] of the newest kept.
    pub fn new(stops: Vec<Stop>) -> Self {
        Timeline {
            stops: ordered(stops),
            recorded: None,
            valid: None,
        }
    }

    /// Replace the stops and keep the cursors anchored to the same revision.
    ///
    /// A scrubbed revision that left the window, or became the newest stop,
    /// returns the cursor to the live head; it never lands on a neighbour.
    pub fn reload(self, stops: Vec<Stop>) -> Self {
        let anchor = self.recorded_revision().map(str::to_owned);
        let next = Timeline {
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

    /// The scrubbed index, or `None` on the live head.
    pub fn recorded_index(&self) -> Option<u32> {
        self.recorded
    }

    /// The scrubbed revision, or `None` on the live head.
    pub fn recorded_revision(&self) -> Option<&str> {
        self.recorded
            .and_then(|index| self.stop(index))
            .map(|stop| stop.revision.as_str())
    }

    /// The valid-time filter instant, if one is set.
    pub fn valid_time(&self) -> Option<i64> {
        self.valid
    }

    pub fn is_live(&self) -> bool {
        self.recorded.is_none()
    }

    /// Whether the view differs from the live head on either time axis.
    pub fn is_scrubbed(&self) -> bool {
        self.recorded.is_some() || self.valid.is_some()
    }

    /// The stop the view reads: the scrubbed stop, or the newest on live.
    pub fn selected(&self) -> Option<&Stop> {
        match self.recorded {
            Some(index) => self.stop(index),
            None => self.stops.last(),
        }
    }

    /// Index of the stop the view reads, live included.
    pub fn selected_index(&self) -> Option<u32> {
        self.recorded.or_else(|| self.stop_count().checked_sub(1))
    }

    /// Move one committed revision back, stopping at the oldest stop.
    pub fn step_earlier(self) -> Self {
        let target = self.selected_index().map(|index| index.saturating_sub(1));
        match target {
            Some(index) => self.jump_to_index(index),
            None => self,
        }
    }

    /// Move one committed revision forward; the newest stop is live.
    pub fn step_later(self) -> Self {
        match self.recorded {
            Some(index) => self.jump_to_index(index.saturating_add(1)),
            None => self,
        }
    }

    /// Scrub to `index`, clamped to the timeline. The newest stop is live.
    pub fn jump_to_index(self, index: u32) -> Self {
        let head = self.stop_count().checked_sub(1);
        let recorded = head.and_then(|head| (index < head).then_some(index));
        Timeline { recorded, ..self }
    }

    pub fn jump_to_live(self) -> Self {
        Timeline {
            recorded: None,
            ..self
        }
    }

    /// Scrub to the stop with this revision. A revision outside the window,
    /// or the newest stop, is the live head: the cursor never lands on a
    /// neighbour of a revision it cannot find.
    pub fn jump_to_revision(self, revision: &str) -> Self {
        match self.position(revision) {
            Some(index) => self.jump_to_index(index),
            None => self.jump_to_live(),
        }
    }

    /// Filter claims to those valid at `at`; `None` removes the filter.
    pub fn set_valid_time_filter(self, at: Option<i64>) -> Self {
        Timeline { valid: at, ..self }
    }

    /// Return both cursors to the live head with no valid-time filter.
    pub fn clear_scrub(self) -> Self {
        Timeline {
            recorded: None,
            valid: None,
            ..self
        }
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

fn ordered(mut stops: Vec<Stop>) -> Vec<Stop> {
    stops.sort_by_key(|stop| stop.sequence);
    stops.dedup_by_key(|stop| stop.sequence);
    // Widening: every supported target's usize holds a u32.
    let excess = stops.len().saturating_sub(MAX_STOPS as usize);
    stops.split_off(excess)
}
