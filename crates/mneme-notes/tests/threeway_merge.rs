//! Three-way merge of note text over a shared ancestor.

/// The three texts of one merge, named so a call cannot swap them.
#[derive(Clone, Copy)]
struct Sides<'text> {
    base: &'text str,
    ours: &'text str,
    theirs: &'text str,
}

fn merge(sides: Sides<'_>) -> mneme_notes::vault::sync::merge::Outcome {
    merge_within(sides, mneme_notes::vault::sync::merge::Limits::DEFAULT)
}

fn clean(merged: &str, hunks_applied: u64) -> mneme_notes::vault::sync::merge::Outcome {
    mneme_notes::vault::sync::merge::Outcome::Clean {
        merged: merged.to_owned(),
        hunks_applied,
    }
}

fn owned(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

fn conflicts_of(
    outcome: mneme_notes::vault::sync::merge::Outcome,
) -> Result<Vec<mneme_notes::vault::sync::merge::ConflictHunk>, String> {
    match outcome {
        mneme_notes::vault::sync::merge::Outcome::Conflict { conflicts, .. } => Ok(conflicts),
        other => Err(format!("expected a conflict, got {other:?}")),
    }
}

fn preview_of(outcome: mneme_notes::vault::sync::merge::Outcome) -> Result<String, String> {
    match outcome {
        mneme_notes::vault::sync::merge::Outcome::Conflict { merged_preview, .. } => {
            Ok(merged_preview)
        }
        other => Err(format!("expected a conflict, got {other:?}")),
    }
}

fn merged_of(outcome: mneme_notes::vault::sync::merge::Outcome) -> Result<String, String> {
    match outcome {
        mneme_notes::vault::sync::merge::Outcome::Clean { merged, .. } => Ok(merged),
        other => Err(format!("expected a clean merge, got {other:?}")),
    }
}

const BASE: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";

#[test]
fn unchanged_sides_take_the_other_side() {
    let edited = "one\nTWO\nthree\nfour\nfive\nsix\nseven\neight\n";
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours: BASE,
            theirs: edited
        }),
        clean(edited, 2)
    );
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours: edited,
            theirs: BASE
        }),
        clean(edited, 2)
    );
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours: edited,
            theirs: edited
        }),
        clean(edited, 2)
    );
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours: BASE,
            theirs: BASE
        }),
        clean(BASE, 0)
    );
    assert_eq!(
        merge(Sides {
            base: "",
            ours: "",
            theirs: ""
        }),
        clean("", 0)
    );
}

#[test]
fn disjoint_edits_at_top_middle_and_bottom_merge() {
    let ours = "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\n";
    let theirs = "one\ntwo\nthree\nFOUR\nfive\nsix\nSEVEN\n";
    let merged = "ONE\ntwo\nthree\nFOUR\nfive\nsix\nSEVEN\n";
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours,
            theirs
        }),
        clean(merged, 3)
    );
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours: theirs,
            theirs: ours
        }),
        clean(merged, 3)
    );
}

#[test]
fn insertions_and_deletions_on_separate_lines_merge() {
    let ours = "zero\none\ntwo\nthree\nfour\nfive\nsix\nseven\n";
    let theirs = "one\ntwo\nthree\nfive\nsix\nseven\n";
    let merged = "zero\none\ntwo\nthree\nfive\nsix\nseven\n";
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours,
            theirs
        }),
        clean(merged, 2)
    );
}

#[test]
fn identical_edits_converge_without_conflict() {
    let both = "one\ntwo\n3\nfour\nfive\nsix\nseven\n";
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours: both,
            theirs: both
        }),
        clean(both, 1)
    );
}

#[test]
fn overlapping_edits_keep_every_slice_for_review() {
    let ours = "one\ntwo\nTHREE\nfour\nfive\nsix\nseven\n";
    let theirs = "one\ntwo\nthree-ish\nextra\nfour\nfive\nsix\nseven\n";
    let expected = mneme_notes::vault::sync::merge::ConflictHunk {
        base_lines: owned(&["three\n"]),
        ours_lines: owned(&["THREE\n"]),
        theirs_lines: owned(&["three-ish\n", "extra\n"]),
        base_line_start: 2,
        base_line_end: 3,
    };
    let preview = "one\ntwo\n<<<<<<< ours\nTHREE\n||||||| base\nthree\n=======\n\
                   three-ish\nextra\n>>>>>>> theirs\nfour\nfive\nsix\nseven\n";
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours,
            theirs
        }),
        mneme_notes::vault::sync::merge::Outcome::Conflict {
            merged_preview: preview.to_owned(),
            conflicts: vec![expected],
        }
    );
}

#[test]
fn adjacent_edits_to_different_lines_merge_cleanly() {
    let ours = "one\nTWO\nthree\nfour\nfive\nsix\nseven\n";
    let theirs = "one\ntwo\nTHREE\nfour\nfive\nsix\nseven\n";
    let merged = "one\nTWO\nTHREE\nfour\nfive\nsix\nseven\n";
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours,
            theirs
        }),
        clean(merged, 2)
    );
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours: theirs,
            theirs: ours
        }),
        clean(merged, 2)
    );
}

#[test]
fn edits_to_one_base_line_conflict() -> Result<(), String> {
    let ours = "one\ntwo\nTHREE\nfour\nfive\nsix\nseven\n";
    let theirs = "one\ntwo\nthree!\nfour\nfive\nsix\nseven\n";
    let hunk = mneme_notes::vault::sync::merge::ConflictHunk {
        base_lines: owned(&["three\n"]),
        ours_lines: owned(&["THREE\n"]),
        theirs_lines: owned(&["three!\n"]),
        base_line_start: 2,
        base_line_end: 3,
    };
    assert_eq!(
        conflicts_of(merge(Sides {
            base: BASE,
            ours,
            theirs
        }))?,
        vec![hunk]
    );
    Ok(())
}

#[test]
fn clean_edits_around_one_conflict_stay_out_of_the_hunk() {
    let ours = "one\nOURS-two\nthree\nfour\nfive\nOURS-six\nseven\n";
    let theirs = "one\nTHEIRS-two\nthree\nTHEIRS-four\nfive\nsix\nseven\n";
    let hunk = mneme_notes::vault::sync::merge::ConflictHunk {
        base_lines: owned(&["two\n"]),
        ours_lines: owned(&["OURS-two\n"]),
        theirs_lines: owned(&["THEIRS-two\n"]),
        base_line_start: 1,
        base_line_end: 2,
    };
    let preview = "one\n<<<<<<< ours\nOURS-two\n||||||| base\ntwo\n=======\n\
                   THEIRS-two\n>>>>>>> theirs\nthree\nTHEIRS-four\nfive\nOURS-six\nseven\n";
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours,
            theirs
        }),
        mneme_notes::vault::sync::merge::Outcome::Conflict {
            merged_preview: preview.to_owned(),
            conflicts: vec![hunk],
        }
    );
}

#[test]
fn insertions_at_a_replacement_boundary_merge_cleanly() {
    let ours = "one\ntwo\nTHREE\nfour\nfive\nsix\nseven\n";
    let start = "one\ntwo\nnew\nthree\nfour\nfive\nsix\nseven\n";
    let before = "one\ntwo\nnew\nTHREE\nfour\nfive\nsix\nseven\n";
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours,
            theirs: start
        }),
        clean(before, 2)
    );
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours: start,
            theirs: ours
        }),
        clean(before, 2)
    );
    let end = "one\ntwo\nthree\nnew\nfour\nfive\nsix\nseven\n";
    let after = "one\ntwo\nTHREE\nnew\nfour\nfive\nsix\nseven\n";
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours,
            theirs: end
        }),
        clean(after, 2)
    );
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours: end,
            theirs: ours
        }),
        clean(after, 2)
    );
}

#[test]
fn identical_insertions_at_one_point_merge_once() {
    let inserted = "one\ntwo\nsame\nthree\nfour\nfive\nsix\nseven\n";
    assert_eq!(
        merge(Sides {
            base: BASE,
            ours: inserted,
            theirs: inserted
        }),
        clean(inserted, 1)
    );
}

#[test]
fn insertions_at_one_place_conflict_with_an_empty_base_region() -> Result<(), String> {
    let ours = "one\ntwo\nmine\nthree\nfour\nfive\nsix\nseven\n";
    let theirs = "one\ntwo\nyours\nthree\nfour\nfive\nsix\nseven\n";
    let conflicts = conflicts_of(merge(Sides {
        base: BASE,
        ours,
        theirs,
    }))?;
    let hunk = mneme_notes::vault::sync::merge::ConflictHunk {
        base_lines: Vec::new(),
        ours_lines: owned(&["mine\n"]),
        theirs_lines: owned(&["yours\n"]),
        base_line_start: 2,
        base_line_end: 2,
    };
    assert_eq!(conflicts, vec![hunk]);
    Ok(())
}

#[test]
fn crlf_endings_survive_merges_and_conflict_markers() -> Result<(), String> {
    let base = "a\r\nb\r\nc\r\nd\r\n";
    let ours = "A\r\nb\r\nc\r\nd\r\n";
    let theirs = "a\r\nb\r\nc\r\nD\r\n";
    assert_eq!(
        merge(Sides { base, ours, theirs }),
        clean("A\r\nb\r\nc\r\nD\r\n", 2)
    );
    let outcome = merge(Sides {
        base,
        ours: "a\r\nX\r\nc\r\nd\r\n",
        theirs: "a\r\nY\r\nc\r\nd\r\n",
    });
    let preview = "a\r\n<<<<<<< ours\r\nX\r\n||||||| base\r\nb\r\n=======\r\nY\r\n\
                   >>>>>>> theirs\r\nc\r\nd\r\n";
    assert_eq!(preview_of(outcome)?, preview);
    Ok(())
}

#[test]
fn final_newline_presence_is_kept_exactly() -> Result<(), String> {
    let base = "a\nb\nc";
    assert_eq!(
        merge(Sides {
            base,
            ours: "A\nb\nc",
            theirs: "a\nb\nc\n"
        }),
        clean("A\nb\nc\n", 2)
    );
    assert_eq!(
        merge(Sides {
            base,
            ours: "A\nb\nc",
            theirs: base
        }),
        clean("A\nb\nc", 1)
    );
    assert_eq!(
        merge(Sides {
            base: "a\nb\nc\n",
            ours: "a\nb\nc",
            theirs: "A\nb\nc\n"
        }),
        clean("A\nb\nc", 2)
    );
    let outcome = merge(Sides {
        base,
        ours: "a\nb\nX",
        theirs: "a\nb\nY",
    });
    let preview = "a\nb\n<<<<<<< ours\nX\n||||||| base\nc\n=======\nY\n>>>>>>> theirs\n";
    assert_eq!(preview_of(outcome)?, preview);
    Ok(())
}

#[test]
fn oversized_inputs_are_refused_before_alignment() {
    let lines = mneme_notes::vault::sync::merge::Limits {
        max_lines: 3,
        ..mneme_notes::vault::sync::merge::Limits::DEFAULT
    };
    let refused =
        mneme_notes::vault::sync::merge::three_way(mneme_notes::vault::sync::merge::Input {
            base: "a\nb\n",
            ours: "a\nb\n",
            theirs: "a\nb\nc\nd\n",
            limits: lines,
        });
    let expected = mneme_notes::vault::sync::merge::Refusal::TooManyLines {
        side: mneme_notes::vault::sync::merge::Side::Theirs,
        lines: 4,
        max_lines: 3,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::Outcome::Refused(expected)
    );

    let bytes = mneme_notes::vault::sync::merge::Limits {
        max_bytes: 4,
        ..mneme_notes::vault::sync::merge::Limits::DEFAULT
    };
    let refused =
        mneme_notes::vault::sync::merge::three_way(mneme_notes::vault::sync::merge::Input {
            base: "a\nb\nc\n",
            ours: "",
            theirs: "",
            limits: bytes,
        });
    let expected = mneme_notes::vault::sync::merge::Refusal::TooManyBytes {
        side: mneme_notes::vault::sync::merge::Side::Base,
        bytes: 6,
        max_bytes: 4,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::Outcome::Refused(expected)
    );
}

#[test]
fn long_edit_scripts_are_refused() {
    let base: String = (0..50).map(|line| format!("base {line}\n")).collect();
    let ours: String = (0..50).map(|line| format!("ours {line}\n")).collect();
    let limits = mneme_notes::vault::sync::merge::Limits {
        max_edits: 20,
        ..mneme_notes::vault::sync::merge::Limits::DEFAULT
    };
    let refused =
        mneme_notes::vault::sync::merge::three_way(mneme_notes::vault::sync::merge::Input {
            base: &base,
            ours: &ours,
            theirs: &base,
            limits,
        });
    let expected = mneme_notes::vault::sync::merge::Refusal::TooManyEdits {
        side: mneme_notes::vault::sync::merge::Side::Ours,
        max_edits: 20,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::Outcome::Refused(expected)
    );
    let mut huge = String::new();
    for line in 0..120_000 {
        huge.push_str(&format!("{line}\n"));
    }
    let refused = merge(Sides {
        base: &huge,
        ours: &huge,
        theirs: "",
    });
    let expected = mneme_notes::vault::sync::merge::Refusal::TooManyLines {
        side: mneme_notes::vault::sync::merge::Side::Base,
        lines: 120_000,
        max_lines: 100_000,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::Outcome::Refused(expected)
    );
}

#[test]
fn newline_dense_text_is_refused_before_a_line_index() {
    let dense = "\n".repeat(150_000);
    let refused = merge(Sides {
        base: &dense,
        ours: "",
        theirs: "",
    });
    let expected = mneme_notes::vault::sync::merge::Refusal::TooManyLines {
        side: mneme_notes::vault::sync::merge::Side::Base,
        lines: 150_000,
        max_lines: 100_000,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::Outcome::Refused(expected)
    );
}

#[test]
fn text_over_the_byte_ceiling_is_refused_first() {
    let huge = "a".repeat(8 * 1024 * 1024 + 1);
    let refused = merge(Sides {
        base: &huge,
        ours: "",
        theirs: "",
    });
    let expected = mneme_notes::vault::sync::merge::Refusal::TooManyBytes {
        side: mneme_notes::vault::sync::merge::Side::Base,
        bytes: 8 * 1024 * 1024 + 1,
        max_bytes: 8 * 1024 * 1024,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::Outcome::Refused(expected)
    );
}

#[test]
fn long_equal_prefixes_merge_without_quadratic_scanning() -> Result<(), String> {
    let mut base = String::new();
    for line in 0..99_000 {
        base.push_str(&format!("line {line}\n"));
    }
    let mut ours = base.clone();
    ours.push_str("tail\n");
    assert_eq!(
        merged_of(merge(Sides {
            base: &base,
            ours: &ours,
            theirs: &base
        }))?,
        ours
    );
    Ok(())
}

#[test]
fn dense_repeated_lines_exhaust_the_step_budget() {
    // Alternating lines let many diagonals share long matching runs, and the
    // periodic substitutions keep the edit script just under `max_edits`, so
    // only the step budget can stop the alignment.
    let mut base = String::with_capacity(200_000);
    let mut ours = String::with_capacity(210_000);
    for line in 0..98_000 {
        let text = if line % 2 == 0 { "a\n" } else { "b\n" };
        base.push_str(text);
        ours.push_str(if line % 98 == 0 { "b\n" } else { text });
    }
    let refused = merge(Sides {
        base: &base,
        ours: &ours,
        theirs: &base,
    });
    let expected = mneme_notes::vault::sync::merge::Refusal::TooManySteps {
        side: mneme_notes::vault::sync::merge::Side::Ours,
        max_steps: mneme_notes::vault::sync::merge::Limits::DEFAULT.max_steps,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::Outcome::Refused(expected)
    );
}

#[test]
fn a_zero_step_budget_refuses_wholly_different_texts_before_any_round() {
    // Fifty thousand lines a side that share none: a Myers search would
    // need fifty thousand rounds and a quadratic table. With no work budget
    // the very first round is refused before it is allocated, however
    // large `max_edits` is.
    let base: String = (0..50_000).map(|line| format!("base {line}\n")).collect();
    let ours: String = (0..50_000).map(|line| format!("ours {line}\n")).collect();
    let limits = mneme_notes::vault::sync::merge::Limits {
        max_edits: 200_000,
        max_steps: 0,
        ..mneme_notes::vault::sync::merge::Limits::DEFAULT
    };
    let refused =
        mneme_notes::vault::sync::merge::three_way(mneme_notes::vault::sync::merge::Input {
            base: &base,
            ours: &ours,
            theirs: &base,
            limits,
        });
    let expected = mneme_notes::vault::sync::merge::Refusal::TooManySteps {
        side: mneme_notes::vault::sync::merge::Side::Ours,
        max_steps: 0,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::Outcome::Refused(expected)
    );
}

/// Merge with `limits` instead of the defaults.
fn merge_within(
    sides: Sides<'_>,
    limits: mneme_notes::vault::sync::merge::Limits,
) -> mneme_notes::vault::sync::merge::Outcome {
    mneme_notes::vault::sync::merge::three_way(mneme_notes::vault::sync::merge::Input {
        base: sides.base,
        ours: sides.ours,
        theirs: sides.theirs,
        limits,
    })
}

#[test]
fn a_zero_step_budget_refuses_identical_texts_before_the_prefix_scan() {
    // Fifty thousand identical lines in all three inputs: the common prefix
    // covers everything and the edit search would have nothing left to do.
    // The prefix comparisons are work too, so a zero budget refuses them.
    let text: String = (0..50_000).map(|line| format!("line {line}\n")).collect();
    let limits = mneme_notes::vault::sync::merge::Limits {
        max_steps: 0,
        ..mneme_notes::vault::sync::merge::Limits::DEFAULT
    };
    let expected = mneme_notes::vault::sync::merge::Refusal::TooManySteps {
        side: mneme_notes::vault::sync::merge::Side::Ours,
        max_steps: 0,
    };
    assert_eq!(
        merge_within(
            Sides {
                base: &text,
                ours: &text,
                theirs: &text
            },
            limits
        ),
        mneme_notes::vault::sync::merge::Outcome::Refused(expected)
    );
}

#[test]
fn the_step_budget_runs_out_during_a_long_common_suffix() {
    // The first line differs, so the prefix scan costs one comparison; the
    // thousand shared lines after it are the suffix scan's to compare, and
    // the budget runs out halfway through them.
    let tail: String = (0..1_000).map(|line| format!("line {line}\n")).collect();
    let base = format!("base\n{tail}");
    let ours = format!("ours\n{tail}");
    let limits = mneme_notes::vault::sync::merge::Limits {
        max_steps: 500,
        ..mneme_notes::vault::sync::merge::Limits::DEFAULT
    };
    let expected = mneme_notes::vault::sync::merge::Refusal::TooManySteps {
        side: mneme_notes::vault::sync::merge::Side::Ours,
        max_steps: 500,
    };
    assert_eq!(
        merge_within(
            Sides {
                base: &base,
                ours: &ours,
                theirs: &base
            },
            limits
        ),
        mneme_notes::vault::sync::merge::Outcome::Refused(expected)
    );
}

#[test]
fn a_budget_covering_the_suffix_scan_merges_the_same_texts() {
    // One prefix comparison, a thousand suffix comparisons, then a one-line
    // replacement for the edit search: well inside two thousand units.
    let tail: String = (0..1_000).map(|line| format!("line {line}\n")).collect();
    let base = format!("base\n{tail}");
    let ours = format!("ours\n{tail}");
    let limits = mneme_notes::vault::sync::merge::Limits {
        max_steps: 2_000,
        ..mneme_notes::vault::sync::merge::Limits::DEFAULT
    };
    assert_eq!(
        merged_of(merge_within(
            Sides {
                base: &base,
                ours: &ours,
                theirs: &base
            },
            limits
        )),
        Ok(ours)
    );
}

/// SplitMix64: a fixed seed gives the same trials on every run.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        // A `usize` from as many low bytes of the next draw as it holds,
        // with no cast or fallible conversion.
        let mut bytes = [0_u8; std::mem::size_of::<usize>()];
        for (byte, drawn) in bytes.iter_mut().zip(self.next().to_le_bytes()) {
            *byte = drawn;
        }
        usize::from_le_bytes(bytes)
            .checked_rem(bound)
            .unwrap_or_default()
    }
}

/// One side's edit: ancestor lines `start..end` replaced by `inserted`.
#[derive(Clone, Debug)]
struct Edit {
    start: usize,
    end: usize,
    inserted: Vec<String>,
}

impl Edit {
    fn random(rng: &mut Seeded, base_len: usize, tag: &str) -> Self {
        loop {
            let start = rng.below(base_len.saturating_add(1));
            let span = base_len.saturating_sub(start).min(3);
            let end = start.saturating_add(rng.below(span.saturating_add(1)));
            let count = rng.below(4);
            if start == end && count == 0 {
                continue;
            }
            let ending = if rng.below(2) == 0 { "\n" } else { "\r\n" };
            let inserted = (0..count)
                .map(|index| format!("{tag} {start} {index}{ending}"))
                .collect();
            return Self {
                start,
                end,
                inserted,
            };
        }
    }

    fn apply(&self, lines: &mut Vec<String>) {
        lines.splice(self.start..self.end, self.inserted.iter().cloned());
    }

    fn insertion(&self) -> bool {
        self.start == self.end
    }

    /// The conflict rule: intersecting replacement ranges conflict, an
    /// insertion conflicts only strictly inside the other range, and two
    /// insertions at one offset conflict only when their lines differ.
    fn conflicts_with(&self, other: &Self) -> bool {
        match (self.insertion(), other.insertion()) {
            (true, true) => self.start == other.start && self.inserted != other.inserted,
            (true, false) => other.start < self.start && self.start < other.end,
            (false, true) => self.start < other.start && other.start < self.end,
            (false, false) => self.start < other.end && other.start < self.end,
        }
    }

    fn same_as(&self, other: &Self) -> bool {
        self.start == other.start && self.end == other.end && self.inserted == other.inserted
    }
}

struct Trial {
    base: Vec<String>,
    ours: Edit,
    theirs: Edit,
}

impl Trial {
    fn random(rng: &mut Seeded) -> Self {
        let base: Vec<String> = (0..rng.below(16))
            .map(|line| {
                let ending = if rng.below(3) == 0 { "\r\n" } else { "\n" };
                format!("base line {line}{ending}")
            })
            .collect();
        let ours = Edit::random(rng, base.len(), "ours");
        let theirs = if rng.below(8) == 0 && ours.inserted.is_empty() {
            ours.clone()
        } else {
            Edit::random(rng, base.len(), "theirs")
        };
        Self { base, ours, theirs }
    }

    fn edited(&self, edits: &[&Edit]) -> String {
        let mut lines = self.base.clone();
        let mut ordered: Vec<&&Edit> = edits.iter().collect();
        // Apply later edits first; at one offset the replacement runs before
        // an insertion there, so the insertion keeps its place before the line.
        ordered.sort_by_key(|edit| (std::cmp::Reverse(edit.start), edit.insertion()));
        for edit in ordered {
            edit.apply(&mut lines);
        }
        lines.concat()
    }

    fn untouched(&self) -> Vec<&String> {
        let touched = |index: usize, edit: &Edit| (edit.start..edit.end).contains(&index);
        self.base
            .iter()
            .enumerate()
            .filter(|(index, _)| !touched(*index, &self.ours) && !touched(*index, &self.theirs))
            .map(|(_, line)| line)
            .collect()
    }
}

fn swapped(
    conflicts: &[mneme_notes::vault::sync::merge::ConflictHunk],
) -> Vec<mneme_notes::vault::sync::merge::ConflictHunk> {
    conflicts
        .iter()
        .map(|hunk| mneme_notes::vault::sync::merge::ConflictHunk {
            ours_lines: hunk.theirs_lines.clone(),
            theirs_lines: hunk.ours_lines.clone(),
            ..hunk.clone()
        })
        .collect()
}

fn check_trial(trial: &Trial) -> Result<(), String> {
    let base = trial.base.concat();
    let ours = trial.edited(&[&trial.ours]);
    let theirs = trial.edited(&[&trial.theirs]);
    let forward = merge(Sides {
        base: &base,
        ours: &ours,
        theirs: &theirs,
    });
    let backward = merge(Sides {
        base: &base,
        ours: &theirs,
        theirs: &ours,
    });
    let is_identical = trial.ours.same_as(&trial.theirs);
    let is_conflict = trial.ours.conflicts_with(&trial.theirs);
    if is_identical || !is_conflict {
        let expected = if is_identical {
            ours.clone()
        } else {
            trial.edited(&[&trial.ours, &trial.theirs])
        };
        let hunks = if is_identical { 1 } else { 2 };
        assert_eq!(
            forward,
            clean(&expected, hunks),
            "trial {base:?} {ours:?} {theirs:?}"
        );
        assert_eq!(backward, forward, "clean merges commute");
        for line in trial.untouched() {
            let kept = expected
                .split_inclusive('\n')
                .filter(|text| text == line)
                .count();
            assert_eq!(kept, 1, "untouched line {line:?} kept once");
        }
        return Ok(());
    }
    let preview = preview_of(forward.clone())?;
    let conflicts = conflicts_of(forward)?;
    assert_eq!(
        conflicts_of(backward)?,
        swapped(&conflicts),
        "conflicts mirror when sides swap"
    );
    let low = u64::try_from(trial.ours.start.min(trial.theirs.start)).map_err(|e| e.to_string())?;
    let high = u64::try_from(trial.ours.end.max(trial.theirs.end)).map_err(|e| e.to_string())?;
    let is_covered = conflicts
        .iter()
        .any(|hunk| hunk.base_line_start <= low && hunk.base_line_end >= high);
    assert!(is_covered, "a conflict covers both edits: {conflicts:?}");
    for line in trial.untouched() {
        let kept = preview
            .split_inclusive('\n')
            .filter(|text| text == line)
            .count();
        assert_eq!(kept, 1, "untouched line {line:?} kept once in the preview");
    }
    Ok(())
}

#[test]
fn seeded_random_edit_pairs_merge_or_conflict_as_regions_dictate() -> Result<(), String> {
    let mut rng = Seeded(0x6D6E_656D_652D_3137);
    for _ in 0..400 {
        check_trial(&Trial::random(&mut rng))?;
    }
    Ok(())
}

/// Text with repeated lines: either side unchanged takes the other exactly.
#[test]
fn seeded_random_texts_with_repeated_lines_round_trip() -> Result<(), String> {
    let mut rng = Seeded(0x0178_0184);
    let alphabet = ["a\n", "b\n", "c\n", "a\r\n", "\n"];
    let text = |rng: &mut Seeded| -> String {
        (0..rng.below(24))
            .map(|_| alphabet[rng.below(alphabet.len())])
            .collect()
    };
    for _ in 0..300 {
        let base = text(&mut rng);
        let other = text(&mut rng);
        assert_eq!(
            merged_of(merge(Sides {
                base: &base,
                ours: &base,
                theirs: &other
            }))?,
            other
        );
        assert_eq!(
            merge(Sides {
                base: &base,
                ours: &other,
                theirs: &base
            }),
            merge(Sides {
                base: &base,
                ours: &base,
                theirs: &other
            })
        );
        assert_eq!(
            merge(Sides {
                base: &base,
                ours: &other,
                theirs: &other
            }),
            merge(Sides {
                base: &base,
                ours: &base,
                theirs: &other
            })
        );
    }
    Ok(())
}
