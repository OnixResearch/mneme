//! Back and forward through the notes one window opened, and the tabs it
//! keeps open.
//!
//! Every value here is returned, never changed in place, so the shell keeps
//! the newest trail and tab strip and can test each step without a window.

/// Notes a trail remembers in each direction at most.
pub const TRAIL_LIMIT: usize = 100;

/// Tabs a tab strip keeps open at most; opening another closes the oldest.
pub const TAB_LIMIT: usize = 8;

/// The notes behind and ahead of the open one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trail {
    back: Vec<mneme_core::RecordId>,
    current: Option<mneme_core::RecordId>,
    forward: Vec<mneme_core::RecordId>,
}

impl Trail {
    /// A trail with no note opened yet.
    pub fn empty() -> Trail {
        Trail {
            back: Vec::new(),
            current: None,
            forward: Vec::new(),
        }
    }

    /// The open note.
    pub fn current(&self) -> Option<mneme_core::RecordId> {
        self.current
    }

    /// Whether a step back is possible.
    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// Whether a step forward is possible.
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// The trail after opening `document` other than by stepping: the open note
    /// goes behind and the notes ahead are dropped. Opening the open note
    /// changes nothing.
    pub fn visit(self, document: mneme_core::RecordId) -> Trail {
        if self.current == Some(document) {
            return self;
        }
        let mut back = self.back;
        back.extend(self.current);
        let overflow = back.len().saturating_sub(TRAIL_LIMIT);
        back.drain(..overflow);
        Trail {
            back,
            current: Some(document),
            forward: Vec::new(),
        }
    }

    /// One step back: the trail after it and the note to open, or the trail
    /// unchanged at its start.
    pub fn back(self) -> Result<(Trail, mneme_core::RecordId), Trail> {
        let mut back = self.back;
        let Some(previous) = back.pop() else {
            return Err(Trail {
                back,
                current: self.current,
                forward: self.forward,
            });
        };
        let mut forward = self.forward;
        forward.extend(self.current);
        Ok((
            Trail {
                back,
                current: Some(previous),
                forward,
            },
            previous,
        ))
    }

    /// One step forward: the trail after it and the note to open, or the
    /// trail unchanged at its end.
    pub fn forward(self) -> Result<(Trail, mneme_core::RecordId), Trail> {
        let mut forward = self.forward;
        let Some(next) = forward.pop() else {
            return Err(Trail {
                back: self.back,
                current: self.current,
                forward,
            });
        };
        let mut back = self.back;
        back.extend(self.current);
        Ok((
            Trail {
                back,
                current: Some(next),
                forward,
            },
            next,
        ))
    }

    /// The trail without `document`, after the note is deleted.
    pub fn without(self, document: mneme_core::RecordId) -> Trail {
        Trail {
            back: self.back.into_iter().filter(|id| *id != document).collect(),
            current: self.current.filter(|id| *id != document),
            forward: self
                .forward
                .into_iter()
                .filter(|id| *id != document)
                .collect(),
        }
    }
}

/// The notes open as tabs, oldest first, and the active one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tabs {
    open: Vec<mneme_core::RecordId>,
    active: Option<mneme_core::RecordId>,
}

impl Tabs {
    /// No open tabs.
    pub fn empty() -> Tabs {
        Tabs {
            open: Vec::new(),
            active: None,
        }
    }

    /// The open tabs, oldest first.
    pub fn open(&self) -> &[mneme_core::RecordId] {
        &self.open
    }

    /// The active tab.
    pub fn active(&self) -> Option<mneme_core::RecordId> {
        self.active
    }

    /// The tabs after `document` is shown: an open tab becomes active, and a
    /// new one opens after the others, closing the oldest past [`TAB_LIMIT`]
    /// unless it is the one being shown.
    pub fn show(self, document: mneme_core::RecordId) -> Tabs {
        let mut open = self.open;
        if !open.contains(&document) {
            open.push(document);
        }
        let overflow = open.len().saturating_sub(TAB_LIMIT);
        open.drain(..overflow);
        Tabs {
            open,
            active: Some(document),
        }
    }

    /// The tabs after closing `document`, and the tab to show next when the
    /// closed one was active: its right neighbour, otherwise its left one.
    pub fn close(self, document: mneme_core::RecordId) -> (Tabs, Option<mneme_core::RecordId>) {
        let Some(position) = self.open.iter().position(|id| *id == document) else {
            return (self, None);
        };
        let mut open = self.open;
        open.remove(position);
        if self.active != Some(document) {
            return (
                Tabs {
                    open,
                    active: self.active,
                },
                None,
            );
        }
        let next = open
            .get(position)
            .or_else(|| position.checked_sub(1).and_then(|left| open.get(left)))
            .copied();
        (Tabs { open, active: next }, next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(byte: u8) -> mneme_core::RecordId {
        mneme_core::RecordId::from_bytes([byte; 16])
    }

    #[test]
    fn steps_go_back_and_forward_and_a_visit_drops_the_way_ahead() {
        let trail = Trail::empty()
            .visit(id(1))
            .visit(id(2))
            .visit(id(3))
            .visit(id(3));
        let (trail, previous) = trail.back().expect("back");
        assert_eq!((previous, trail.current()), (id(2), Some(id(2))));
        let (trail, previous) = trail.back().expect("back again");
        assert_eq!(previous, id(1));
        assert!(trail.clone().back().is_err(), "the start has no step back");
        let (trail, next) = trail.forward().expect("forward");
        assert_eq!(next, id(2));
        let trail = trail.visit(id(4));
        assert!(!trail.can_go_forward(), "a visit drops the notes ahead");
        let (trail, previous) = trail.back().expect("back from the visit");
        assert_eq!(previous, id(2));
        let trail = trail.without(id(1));
        assert_eq!(trail.clone().back().map(|(_, note)| note).ok(), None);
        assert!(trail.can_go_forward());
    }

    #[test]
    fn a_trail_keeps_at_most_its_limit_behind() {
        let trail = (0..=TRAIL_LIMIT).fold(Trail::empty(), |trail, step| {
            trail.visit(mneme_core::RecordId::from_bytes(
                [u8::try_from(step % 250).expect("byte"); 16],
            ))
        });
        let mut steps = 0;
        let mut walking = trail;
        while let Ok((next, _)) = walking.back() {
            walking = next;
            steps += 1;
        }
        assert_eq!(steps, TRAIL_LIMIT);
    }

    #[test]
    fn tabs_open_reuse_close_and_cap() {
        let tabs = Tabs::empty()
            .show(id(1))
            .show(id(2))
            .show(id(3))
            .show(id(2));
        assert_eq!(tabs.open(), &[id(1), id(2), id(3)]);
        assert_eq!(tabs.active(), Some(id(2)));
        let (tabs, next) = tabs.close(id(2));
        assert_eq!((tabs.open(), next), (&[id(1), id(3)][..], Some(id(3))));
        let (tabs, next) = tabs.close(id(3));
        assert_eq!(
            next,
            Some(id(1)),
            "the last tab falls back to its left neighbour"
        );
        let (tabs, next) = tabs.show(id(4)).close(id(1));
        assert_eq!((tabs.active(), next), (Some(id(4)), None));
        let capped = (0..10).fold(Tabs::empty(), |tabs, byte| tabs.show(id(byte)));
        assert_eq!(capped.open().len(), TAB_LIMIT);
        assert_eq!(capped.open()[0], id(2));
    }
}
