//! Three-way merge of note text over a shared ancestor.

fn merge(base: &str, ours: &str, theirs: &str) -> mneme_notes::vault::sync::merge::MergeOutcome {
    mneme_notes::vault::sync::merge::three_way_merge(mneme_notes::vault::sync::merge::MergeInput {
        base,
        ours,
        theirs,
        limits: mneme_notes::vault::sync::merge::MergeLimits::DEFAULT,
    })
}

fn clean(merged: &str, hunks_applied: u64) -> mneme_notes::vault::sync::merge::MergeOutcome {
    mneme_notes::vault::sync::merge::MergeOutcome::Clean {
        merged: merged.to_owned(),
        hunks_applied,
    }
}

fn owned(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

fn conflicts_of(
    outcome: mneme_notes::vault::sync::merge::MergeOutcome,
) -> Result<Vec<mneme_notes::vault::sync::merge::ConflictHunk>, String> {
    match outcome {
        mneme_notes::vault::sync::merge::MergeOutcome::Conflict { conflicts, .. } => Ok(conflicts),
        other => Err(format!("expected a conflict, got {other:?}")),
    }
}

fn preview_of(outcome: mneme_notes::vault::sync::merge::MergeOutcome) -> Result<String, String> {
    match outcome {
        mneme_notes::vault::sync::merge::MergeOutcome::Conflict { merged_preview, .. } => {
            Ok(merged_preview)
        }
        other => Err(format!("expected a conflict, got {other:?}")),
    }
}

fn merged_of(outcome: mneme_notes::vault::sync::merge::MergeOutcome) -> Result<String, String> {
    match outcome {
        mneme_notes::vault::sync::merge::MergeOutcome::Clean { merged, .. } => Ok(merged),
        other => Err(format!("expected a clean merge, got {other:?}")),
    }
}

const BASE: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";

#[test]
fn unchanged_sides_take_the_other_side() {
    let edited = "one\nTWO\nthree\nfour\nfive\nsix\nseven\neight\n";
    assert_eq!(merge(BASE, BASE, edited), clean(edited, 2));
    assert_eq!(merge(BASE, edited, BASE), clean(edited, 2));
    assert_eq!(merge(BASE, edited, edited), clean(edited, 2));
    assert_eq!(merge(BASE, BASE, BASE), clean(BASE, 0));
    assert_eq!(merge("", "", ""), clean("", 0));
}

#[test]
fn disjoint_edits_at_top_middle_and_bottom_merge() {
    let ours = "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\n";
    let theirs = "one\ntwo\nthree\nFOUR\nfive\nsix\nSEVEN\n";
    let merged = "ONE\ntwo\nthree\nFOUR\nfive\nsix\nSEVEN\n";
    assert_eq!(merge(BASE, ours, theirs), clean(merged, 3));
    assert_eq!(merge(BASE, theirs, ours), clean(merged, 3));
}

#[test]
fn insertions_and_deletions_on_separate_lines_merge() {
    let ours = "zero\none\ntwo\nthree\nfour\nfive\nsix\nseven\n";
    let theirs = "one\ntwo\nthree\nfive\nsix\nseven\n";
    let merged = "zero\none\ntwo\nthree\nfive\nsix\nseven\n";
    assert_eq!(merge(BASE, ours, theirs), clean(merged, 2));
}

#[test]
fn identical_edits_converge_without_conflict() {
    let both = "one\ntwo\n3\nfour\nfive\nsix\nseven\n";
    assert_eq!(merge(BASE, both, both), clean(both, 1));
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
        merge(BASE, ours, theirs),
        mneme_notes::vault::sync::merge::MergeOutcome::Conflict {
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
    assert_eq!(merge(BASE, ours, theirs), clean(merged, 2));
    assert_eq!(merge(BASE, theirs, ours), clean(merged, 2));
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
    assert_eq!(conflicts_of(merge(BASE, ours, theirs))?, vec![hunk]);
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
        merge(BASE, ours, theirs),
        mneme_notes::vault::sync::merge::MergeOutcome::Conflict {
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
    assert_eq!(merge(BASE, ours, start), clean(before, 2));
    assert_eq!(merge(BASE, start, ours), clean(before, 2));
    let end = "one\ntwo\nthree\nnew\nfour\nfive\nsix\nseven\n";
    let after = "one\ntwo\nTHREE\nnew\nfour\nfive\nsix\nseven\n";
    assert_eq!(merge(BASE, ours, end), clean(after, 2));
    assert_eq!(merge(BASE, end, ours), clean(after, 2));
}

#[test]
fn identical_insertions_at_one_point_merge_once() {
    let inserted = "one\ntwo\nsame\nthree\nfour\nfive\nsix\nseven\n";
    assert_eq!(merge(BASE, inserted, inserted), clean(inserted, 1));
}

#[test]
fn insertions_at_one_place_conflict_with_an_empty_base_region() -> Result<(), String> {
    let ours = "one\ntwo\nmine\nthree\nfour\nfive\nsix\nseven\n";
    let theirs = "one\ntwo\nyours\nthree\nfour\nfive\nsix\nseven\n";
    let conflicts = conflicts_of(merge(BASE, ours, theirs))?;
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
    assert_eq!(merge(base, ours, theirs), clean("A\r\nb\r\nc\r\nD\r\n", 2));
    let outcome = merge(base, "a\r\nX\r\nc\r\nd\r\n", "a\r\nY\r\nc\r\nd\r\n");
    let preview = "a\r\n<<<<<<< ours\r\nX\r\n||||||| base\r\nb\r\n=======\r\nY\r\n\
                   >>>>>>> theirs\r\nc\r\nd\r\n";
    assert_eq!(preview_of(outcome)?, preview);
    Ok(())
}

#[test]
fn final_newline_presence_is_kept_exactly() -> Result<(), String> {
    let base = "a\nb\nc";
    assert_eq!(merge(base, "A\nb\nc", "a\nb\nc\n"), clean("A\nb\nc\n", 2));
    assert_eq!(merge(base, "A\nb\nc", base), clean("A\nb\nc", 1));
    assert_eq!(
        merge("a\nb\nc\n", "a\nb\nc", "A\nb\nc\n"),
        clean("A\nb\nc", 2)
    );
    let outcome = merge(base, "a\nb\nX", "a\nb\nY");
    let preview = "a\nb\n<<<<<<< ours\nX\n||||||| base\nc\n=======\nY\n>>>>>>> theirs\n";
    assert_eq!(preview_of(outcome)?, preview);
    Ok(())
}

#[test]
fn oversized_inputs_are_refused_before_alignment() {
    let lines = mneme_notes::vault::sync::merge::MergeLimits {
        max_lines: 3,
        ..mneme_notes::vault::sync::merge::MergeLimits::DEFAULT
    };
    let refused = mneme_notes::vault::sync::merge::three_way_merge(
        mneme_notes::vault::sync::merge::MergeInput {
            base: "a\nb\n",
            ours: "a\nb\n",
            theirs: "a\nb\nc\nd\n",
            limits: lines,
        },
    );
    let expected = mneme_notes::vault::sync::merge::MergeRefusal::TooManyLines {
        side: mneme_notes::vault::sync::merge::MergeSide::Theirs,
        lines: 4,
        limit: 3,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::MergeOutcome::Refused(expected)
    );

    let bytes = mneme_notes::vault::sync::merge::MergeLimits {
        max_bytes: 4,
        ..mneme_notes::vault::sync::merge::MergeLimits::DEFAULT
    };
    let refused = mneme_notes::vault::sync::merge::three_way_merge(
        mneme_notes::vault::sync::merge::MergeInput {
            base: "a\nb\nc\n",
            ours: "",
            theirs: "",
            limits: bytes,
        },
    );
    let expected = mneme_notes::vault::sync::merge::MergeRefusal::TooManyBytes {
        side: mneme_notes::vault::sync::merge::MergeSide::Base,
        bytes: 6,
        limit: 4,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::MergeOutcome::Refused(expected)
    );
}

#[test]
fn long_edit_scripts_are_refused() {
    let base: String = (0..50).map(|line| format!("base {line}\n")).collect();
    let ours: String = (0..50).map(|line| format!("ours {line}\n")).collect();
    let limits = mneme_notes::vault::sync::merge::MergeLimits {
        max_edits: 20,
        ..mneme_notes::vault::sync::merge::MergeLimits::DEFAULT
    };
    let refused = mneme_notes::vault::sync::merge::three_way_merge(
        mneme_notes::vault::sync::merge::MergeInput {
            base: &base,
            ours: &ours,
            theirs: &base,
            limits,
        },
    );
    let expected = mneme_notes::vault::sync::merge::MergeRefusal::TooManyEdits {
        side: mneme_notes::vault::sync::merge::MergeSide::Ours,
        limit: 20,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::MergeOutcome::Refused(expected)
    );
    let mut huge = String::new();
    for line in 0..120_000 {
        huge.push_str(&format!("{line}\n"));
    }
    let refused = merge(&huge, &huge, "");
    let expected = mneme_notes::vault::sync::merge::MergeRefusal::TooManyLines {
        side: mneme_notes::vault::sync::merge::MergeSide::Base,
        lines: 120_000,
        limit: 100_000,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::MergeOutcome::Refused(expected)
    );
}

#[test]
fn newline_dense_text_is_refused_before_a_line_index() {
    let dense = "\n".repeat(150_000);
    let refused = merge(&dense, "", "");
    let expected = mneme_notes::vault::sync::merge::MergeRefusal::TooManyLines {
        side: mneme_notes::vault::sync::merge::MergeSide::Base,
        lines: 150_000,
        limit: 100_000,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::MergeOutcome::Refused(expected)
    );
}

#[test]
fn text_over_the_byte_ceiling_is_refused_first() {
    let huge = "a".repeat(8 * 1024 * 1024 + 1);
    let refused = merge(&huge, "", "");
    let expected = mneme_notes::vault::sync::merge::MergeRefusal::TooManyBytes {
        side: mneme_notes::vault::sync::merge::MergeSide::Base,
        bytes: 8 * 1024 * 1024 + 1,
        limit: 8 * 1024 * 1024,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::MergeOutcome::Refused(expected)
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
    assert_eq!(merged_of(merge(&base, &ours, &base))?, ours);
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
    let refused = merge(&base, &ours, &base);
    let expected = mneme_notes::vault::sync::merge::MergeRefusal::TooManySteps {
        side: mneme_notes::vault::sync::merge::MergeSide::Ours,
        limit: mneme_notes::vault::sync::merge::MergeLimits::DEFAULT.max_steps,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::MergeOutcome::Refused(expected)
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
    let limits = mneme_notes::vault::sync::merge::MergeLimits {
        max_edits: 200_000,
        max_steps: 0,
        ..mneme_notes::vault::sync::merge::MergeLimits::DEFAULT
    };
    let refused = mneme_notes::vault::sync::merge::three_way_merge(
        mneme_notes::vault::sync::merge::MergeInput {
            base: &base,
            ours: &ours,
            theirs: &base,
            limits,
        },
    );
    let expected = mneme_notes::vault::sync::merge::MergeRefusal::TooManySteps {
        side: mneme_notes::vault::sync::merge::MergeSide::Ours,
        limit: 0,
    };
    assert_eq!(
        refused,
        mneme_notes::vault::sync::merge::MergeOutcome::Refused(expected)
    );
    // A side that only appends needs no search, so it still merges.
    let appended = format!("{base}tail\n");
    let merged = mneme_notes::vault::sync::merge::three_way_merge(
        mneme_notes::vault::sync::merge::MergeInput {
            base: &base,
            ours: &appended,
            theirs: &base,
            limits,
        },
    );
    assert_eq!(merged_of(merged).as_deref(), Ok(appended.as_str()));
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
        usize::from_le_bytes(bytes) % bound.max(1)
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
            let start = rng.below(base_len + 1);
            let end = start + rng.below((base_len - start).min(3) + 1);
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
    let forward = merge(&base, &ours, &theirs);
    let backward = merge(&base, &theirs, &ours);
    let identical = trial.ours.same_as(&trial.theirs);
    let conflict = trial.ours.conflicts_with(&trial.theirs);
    if identical || !conflict {
        let expected = if identical {
            ours.clone()
        } else {
            trial.edited(&[&trial.ours, &trial.theirs])
        };
        let hunks = if identical { 1 } else { 2 };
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
    let low = trial.ours.start.min(trial.theirs.start);
    let high = trial.ours.end.max(trial.theirs.end);
    let covering = conflicts
        .iter()
        .any(|hunk| hunk.base_line_start <= low as u64 && hunk.base_line_end >= high as u64);
    assert!(covering, "a conflict covers both edits: {conflicts:?}");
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
        assert_eq!(merged_of(merge(&base, &base, &other))?, other);
        assert_eq!(merge(&base, &other, &base), merge(&base, &base, &other));
        assert_eq!(merge(&base, &other, &other), merge(&base, &base, &other));
    }
    Ok(())
}
