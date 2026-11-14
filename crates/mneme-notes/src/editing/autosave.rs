//! When an unsaved draft is committed without the user asking.
//!
//! A draft is saved once typing has paused for [`IDLE_MILLIS`], unless a
//! workspace command is already running, the note is unavailable, the draft is
//! based on an older revision and needs the user's choice, or the last
//! automatic save of this same text failed.

/// Milliseconds without an edit before a draft is saved.
pub const IDLE_MILLIS: u64 = 2_000;

/// What the shell knows about the open note when it asks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// Whether the editor holds text that differs from the committed source.
    pub has_draft: bool,
    /// Milliseconds since the last edit.
    pub idle_millis: u64,
    pub is_command_running: bool,
    pub is_unavailable: bool,
    /// Whether the draft was written against an older revision of the note.
    pub is_stale: bool,
    /// Whether an automatic save of the current text already failed.
    pub has_failed: bool,
}

/// What to do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Save,
    /// Nothing to save, or typing has not paused long enough yet.
    Wait,
    /// A save would be wrong now; the shell shows why instead.
    Hold(Hold),
}

/// Why a draft is held back from an automatic save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Busy,
    Unavailable,
    Stale,
    Failed,
}

impl Hold {
    /// The status the shell shows.
    pub fn reason(self) -> &'static str {
        match self {
            Hold::Busy => "autosave waits for the running command",
            Hold::Unavailable => "the note is unavailable; the draft is not saved",
            Hold::Stale => "the draft is based on an older revision; review it before saving",
            Hold::Failed => "autosave failed; edit the note or save it manually",
        }
    }
}

/// Decide whether to save the open note's draft now.
pub fn decide(facts: Facts) -> Decision {
    if !facts.has_draft || facts.idle_millis < IDLE_MILLIS {
        return Decision::Wait;
    }
    if facts.is_unavailable {
        return Decision::Hold(Hold::Unavailable);
    }
    if facts.is_stale {
        return Decision::Hold(Hold::Stale);
    }
    if facts.has_failed {
        return Decision::Hold(Hold::Failed);
    }
    if facts.is_command_running {
        return Decision::Hold(Hold::Busy);
    }
    Decision::Save
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle_draft() -> Facts {
        Facts {
            has_draft: true,
            idle_millis: IDLE_MILLIS,
            ..Facts::default()
        }
    }

    #[test]
    fn a_draft_saves_once_typing_has_paused() {
        assert_eq!(decide(idle_draft()), Decision::Save);
        let typing = Facts {
            idle_millis: IDLE_MILLIS - 1,
            ..idle_draft()
        };
        assert_eq!(decide(typing), Decision::Wait);
        assert_eq!(decide(Facts::default()), Decision::Wait);
    }

    #[test]
    fn unavailable_stale_failed_and_busy_drafts_are_held_in_that_order() {
        let everything = Facts {
            is_command_running: true,
            is_unavailable: true,
            is_stale: true,
            has_failed: true,
            ..idle_draft()
        };
        assert_eq!(decide(everything), Decision::Hold(Hold::Unavailable));
        let stale = Facts {
            is_unavailable: false,
            ..everything
        };
        assert_eq!(decide(stale), Decision::Hold(Hold::Stale));
        let failed = Facts {
            is_stale: false,
            ..stale
        };
        assert_eq!(decide(failed), Decision::Hold(Hold::Failed));
        let busy = Facts {
            has_failed: false,
            ..failed
        };
        assert_eq!(decide(busy), Decision::Hold(Hold::Busy));
    }
}
