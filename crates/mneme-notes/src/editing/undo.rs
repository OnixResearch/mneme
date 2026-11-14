//! Undo and redo over whole-source snapshots.
//!
//! A step holds the source and caret from before a run of edits. An edit
//! extends the open run when it continues it from where the run left the caret:
//! typing a word and the spaces or punctuation after it, or repeated deletes.
//! A line break, a paste, a replacement the shell makes, a caret jump, or a
//! switch between typing and deleting starts a new step; so does the first
//! letter typed after a space, which gives one step per word. The history keeps
//! at most [`STEP_LIMIT`] steps and [`BYTE_LIMIT`] bytes of snapshots, dropping
//! the oldest steps first.

/// Undo steps one history keeps.
pub const STEP_LIMIT: usize = 500;

/// Bytes of source one history keeps across its undo and redo snapshots.
pub const BYTE_LIMIT: usize = 16 * 1024 * 1024;

/// A source and the caret in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub source: String,
    pub caret: crate::editing::Caret,
}

/// What one edit did, as the history groups it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// One typed character; `is_word` when it is alphanumeric.
    Type { is_word: bool },
    /// A character or a selection deleted.
    Delete,
    /// A line break.
    Break,
    /// Pasted text.
    Paste,
    /// A change the shell made for the user: a replacement, a completed link or
    /// a toggled checklist item.
    Replace,
}

/// The kind of run the last edit belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunKind {
    /// Letters and digits of one word.
    Word,
    /// Spaces or punctuation typed after a word, or on their own.
    Gap,
    /// Consecutive deletes.
    Delete,
}

/// The open run: its kind and where its last edit left the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    kind: RunKind,
    caret: crate::editing::Caret,
}

/// The undo and redo history of one note's source.
///
/// Every change returns the next history; nothing is changed in place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stack {
    undo: std::collections::VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    run: Option<Run>,
    /// Source bytes held by `undo` and `redo` together.
    bytes: usize,
}

/// A history after one step back or forward, and the snapshot to restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stepped {
    pub stack: Stack,
    pub restored: Snapshot,
}

impl Stack {
    /// An empty history.
    pub fn new() -> Stack {
        Stack::default()
    }

    /// The history after an edit made at `from` that left the caret at `to`.
    ///
    /// `before` yields the source and caret before the edit; it is called only
    /// when the edit starts a new step, so continuing a run copies nothing.
    /// Any edit discards the redo history.
    pub fn record(
        self,
        edit: Edit,
        from: crate::editing::Caret,
        to: crate::editing::Caret,
        before: impl FnOnce() -> Snapshot,
    ) -> Stack {
        let continued = self.continued(edit, from);
        let stack = self.without_redo();
        match continued {
            Some(kind) => Stack {
                run: Some(Run { kind, caret: to }),
                ..stack
            },
            None => Stack {
                run: run_after(edit).map(|kind| Run { kind, caret: to }),
                ..stack.with_undo(before())
            },
        }
    }

    /// The history with its open run ended: the next edit starts a new step.
    pub fn sealed(self) -> Stack {
        Stack { run: None, ..self }
    }

    /// Whether `edit` at `from` would start a new step, so the caller copies
    /// the source before the edit only when [`Stack::record`] will keep it.
    pub fn starts_step(&self, edit: Edit, from: crate::editing::Caret) -> bool {
        self.continued(edit, from).is_none()
    }

    /// Step back from `current`, or `Err` with the unchanged history when
    /// there is nothing to undo.
    pub fn undo(self, current: Snapshot) -> Result<Stepped, Stack> {
        let Stack {
            mut undo,
            mut redo,
            bytes,
            ..
        } = self;
        let Some(restored) = undo.pop_back() else {
            return Err(Stack {
                undo,
                redo,
                run: None,
                bytes,
            });
        };
        let bytes = bytes
            .saturating_sub(restored.source.len())
            .saturating_add(current.source.len());
        redo.push(current);
        let stack = Stack {
            undo,
            redo,
            run: None,
            bytes,
        }
        .trimmed();
        Ok(Stepped { stack, restored })
    }

    /// Step forward from `current`, or `Err` with the unchanged history when
    /// there is nothing to redo.
    pub fn redo(self, current: Snapshot) -> Result<Stepped, Stack> {
        let Stack {
            undo,
            mut redo,
            bytes,
            ..
        } = self;
        let Some(restored) = redo.pop() else {
            return Err(Stack {
                undo,
                redo,
                run: None,
                bytes,
            });
        };
        let stack = Stack {
            undo,
            redo,
            run: None,
            bytes: bytes.saturating_sub(restored.source.len()),
        }
        .with_undo(current);
        Ok(Stepped { stack, restored })
    }

    /// Whether a step can be undone.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether an undone step can be redone.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The run `edit` at `from` continues, with its kind after the edit.
    fn continued(&self, edit: Edit, from: crate::editing::Caret) -> Option<RunKind> {
        let run = self.run.filter(|run| run.caret == from)?;
        match (run.kind, edit) {
            (RunKind::Word, Edit::Type { is_word: true }) => Some(RunKind::Word),
            (RunKind::Word | RunKind::Gap, Edit::Type { is_word: false }) => Some(RunKind::Gap),
            (RunKind::Delete, Edit::Delete) => Some(RunKind::Delete),
            (RunKind::Gap | RunKind::Delete, Edit::Type { is_word: true })
            | (RunKind::Delete, Edit::Type { is_word: false })
            | (RunKind::Word | RunKind::Gap, Edit::Delete)
            | (_, Edit::Break | Edit::Paste | Edit::Replace) => None,
        }
    }

    fn without_redo(self) -> Stack {
        let freed = self.redo.iter().fold(0_usize, |total, snapshot| {
            total.saturating_add(snapshot.source.len())
        });
        Stack {
            redo: Vec::new(),
            bytes: self.bytes.saturating_sub(freed),
            ..self
        }
    }

    fn with_undo(self, snapshot: Snapshot) -> Stack {
        let Stack {
            mut undo,
            redo,
            run,
            bytes,
        } = self;
        let bytes = bytes.saturating_add(snapshot.source.len());
        undo.push_back(snapshot);
        Stack {
            undo,
            redo,
            run,
            bytes,
        }
        .trimmed()
    }

    /// The history with its oldest undo steps dropped until both limits hold.
    fn trimmed(self) -> Stack {
        let Stack {
            mut undo,
            redo,
            run,
            mut bytes,
        } = self;
        while undo.len() > STEP_LIMIT || bytes > BYTE_LIMIT {
            let Some(oldest) = undo.pop_front() else {
                break;
            };
            bytes = bytes.saturating_sub(oldest.source.len());
        }
        Stack {
            undo,
            redo,
            run,
            bytes,
        }
    }
}

/// The run an edit that starts a step opens, if it opens one.
fn run_after(edit: Edit) -> Option<RunKind> {
    match edit {
        Edit::Type { is_word: true } => Some(RunKind::Word),
        Edit::Type { is_word: false } => Some(RunKind::Gap),
        Edit::Delete => Some(RunKind::Delete),
        Edit::Break | Edit::Paste | Edit::Replace => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(column: usize) -> crate::editing::Caret {
        crate::editing::Caret { line: 0, column }
    }

    /// A tiny single-line editor that records into a history the way the shell does.
    struct Pad {
        source: String,
        stack: Stack,
    }

    impl Pad {
        fn new() -> Pad {
            Pad {
                source: String::new(),
                stack: Stack::new(),
            }
        }

        fn snapshot(&self) -> Snapshot {
            Snapshot {
                source: self.source.clone(),
                caret: at(self.source.len()),
            }
        }

        fn edit(&mut self, edit: Edit, change: impl FnOnce(&mut String)) {
            let from = at(self.source.len());
            let before = self.snapshot();
            change(&mut self.source);
            let to = at(self.source.len());
            self.stack = std::mem::take(&mut self.stack).record(edit, from, to, || before);
        }

        fn type_text(&mut self, text: &str) {
            for character in text.chars() {
                let edit = Edit::Type {
                    is_word: character.is_alphanumeric(),
                };
                self.edit(edit, |source| source.push(character));
            }
        }

        fn backspace(&mut self) {
            self.edit(Edit::Delete, |source| {
                source.pop();
            });
        }

        fn back(&mut self) -> bool {
            let current = self.snapshot();
            let stepped = std::mem::take(&mut self.stack).undo(current);
            self.apply(stepped)
        }

        fn forward(&mut self) -> bool {
            let current = self.snapshot();
            let stepped = std::mem::take(&mut self.stack).redo(current);
            self.apply(stepped)
        }

        fn apply(&mut self, stepped: Result<Stepped, Stack>) -> bool {
            match stepped {
                Ok(Stepped { stack, restored }) => {
                    self.stack = stack;
                    self.source = restored.source;
                    true
                }
                Err(stack) => {
                    self.stack = stack;
                    false
                }
            }
        }
    }

    #[test]
    fn typing_steps_back_one_word_at_a_time_and_forward_in_order() {
        let mut pad = Pad::new();
        pad.type_text("hello world");
        assert!(pad.back());
        assert_eq!(pad.source, "hello ");
        assert!(pad.back());
        assert_eq!(pad.source, "");
        assert!(!pad.back());
        assert!(pad.forward());
        assert_eq!(pad.source, "hello ");
        assert!(pad.forward());
        assert_eq!(pad.source, "hello world");
        assert!(!pad.forward());
    }

    #[test]
    fn deletes_group_and_a_switch_back_to_typing_starts_a_step() {
        let mut pad = Pad::new();
        pad.type_text("cats");
        pad.backspace();
        pad.backspace();
        pad.type_text("ke");
        assert_eq!(pad.source, "cake");
        assert!(pad.back());
        assert_eq!(pad.source, "ca");
        assert!(pad.back());
        assert_eq!(pad.source, "cats");
        assert!(pad.back());
        assert_eq!(pad.source, "");
    }

    #[test]
    fn a_caret_jump_and_shell_changes_start_their_own_steps() {
        let snapshot = |source: &str| Snapshot {
            source: source.to_owned(),
            caret: at(source.len()),
        };
        let mut stack = Stack::new()
            .record(Edit::Type { is_word: true }, at(0), at(1), || snapshot(""))
            .record(Edit::Type { is_word: true }, at(5), at(6), || snapshot("a"))
            .record(Edit::Replace, at(6), at(9), || snapshot("ab"))
            .record(Edit::Type { is_word: true }, at(9), at(10), || {
                snapshot("abc")
            });
        let mut restored = Vec::with_capacity(4);
        let mut current = snapshot("abcd");
        while let Ok(stepped) = stack.clone().undo(current.clone()) {
            restored.push(stepped.restored.source.clone());
            current = stepped.restored;
            stack = stepped.stack;
        }
        assert_eq!(restored, vec!["abc", "ab", "a", ""]);
    }

    #[test]
    fn a_new_edit_after_stepping_back_discards_the_redo_history() {
        let mut pad = Pad::new();
        pad.type_text("one two");
        assert!(pad.back());
        assert!(pad.stack.can_redo());
        pad.type_text("x");
        assert!(!pad.stack.can_redo());
        assert!(!pad.forward());
        assert_eq!(pad.source, "one x");
    }

    #[test]
    fn the_history_keeps_the_newest_steps_within_its_limits() {
        let mut stack = Stack::new();
        for step in 0..STEP_LIMIT + 20 {
            stack = stack.record(Edit::Paste, at(step), at(step + 1), || Snapshot {
                source: format!("{step}"),
                caret: at(step),
            });
        }
        let mut count = 0;
        let mut oldest = String::new();
        let mut current = Snapshot::default();
        while let Ok(stepped) = stack.clone().undo(current.clone()) {
            count += 1;
            oldest.clone_from(&stepped.restored.source);
            current = stepped.restored;
            stack = stepped.stack;
        }
        assert_eq!(count, STEP_LIMIT);
        assert_eq!(oldest, "20");

        let big = "x".repeat(BYTE_LIMIT / 2 + 1);
        let mut large = Stack::new();
        for step in 0..3 {
            large = large.record(Edit::Paste, at(step), at(step + 1), || Snapshot {
                source: big.clone(),
                caret: at(step),
            });
        }
        assert!(large.bytes <= BYTE_LIMIT);
        assert!(large.can_undo());
    }
}
