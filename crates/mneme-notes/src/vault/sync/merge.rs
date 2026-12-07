//! Three-way line merge of note text over a shared ancestor.
//!
//! Two devices that changed one note both still hold the revision they
//! started from, recognisable by its content digest in the Merkle history.
//! [`three_way_merge`] aligns each device's text against that ancestor with
//! a Myers shortest edit script and merges the two scripts the way `diff3`
//! does: a region only one side changed takes that side's lines, a region
//! both sides changed identically takes the shared lines, and a region both
//! sides changed differently becomes a [`ConflictHunk`] for review in the
//! Inbox. Edits to different lines need at least one unchanged line between
//! them to merge without review; adjacent edits are a conflict, as in git.
//!
//! Lines keep their terminators, so `\n` and `\r\n` endings and the presence
//! or absence of a final newline survive every merge byte for byte. Each
//! input is bounded by [`MergeLimits`]; text over a bound is refused rather
//! than aligned. Nothing here reads a file or a clock.

/// Bounds on the inputs [`three_way_merge`] aligns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MergeLimits {
    /// Most bytes in any one of the three texts.
    pub max_bytes: u64,
    /// Most lines in any one of the three texts.
    pub max_lines: u64,
    /// Most inserted plus removed lines between the ancestor and either
    /// side. The alignment keeps a table of `(edits + 1)²` positions.
    pub max_edits: u64,
}

impl MergeLimits {
    /// Eight MiB, one hundred thousand lines and two thousand edited lines a
    /// side: the alignment table stays under seventeen MiB.
    pub const DEFAULT: Self = Self {
        max_bytes: 8 * 1024 * 1024,
        max_lines: 100_000,
        max_edits: 2_000,
    };
}

/// The ancestor and the two revisions to merge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MergeInput<'text> {
    /// The shared ancestor text both revisions descend from.
    pub base: &'text str,
    /// This device's revision.
    pub ours: &'text str,
    /// The other device's revision.
    pub theirs: &'text str,
    /// Bounds the three texts must fit.
    pub limits: MergeLimits,
}

/// Which input a refusal names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeSide {
    /// The shared ancestor.
    Base,
    /// This device's revision.
    Ours,
    /// The other device's revision.
    Theirs,
}

/// Why a merge was not attempted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeRefusal {
    /// A text has more bytes than [`MergeLimits::max_bytes`].
    TooManyBytes {
        /// The oversized input.
        side: MergeSide,
        /// Its length in bytes.
        bytes: u64,
        /// The bound it exceeds.
        limit: u64,
    },
    /// A text has more lines than [`MergeLimits::max_lines`].
    TooManyLines {
        /// The oversized input.
        side: MergeSide,
        /// Its line count.
        lines: u64,
        /// The bound it exceeds.
        limit: u64,
    },
    /// A side differs from the ancestor by more than
    /// [`MergeLimits::max_edits`] inserted and removed lines.
    TooManyEdits {
        /// The side whose edit script is too long.
        side: MergeSide,
        /// The bound it exceeds.
        limit: u64,
    },
}

/// A region both sides changed differently. Each line keeps its terminator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictHunk {
    /// The ancestor's lines in the region.
    pub base_lines: Vec<String>,
    /// This device's lines replacing them.
    pub ours_lines: Vec<String>,
    /// The other device's lines replacing them.
    pub theirs_lines: Vec<String>,
    /// First ancestor line of the region, counted from zero.
    pub base_line_start: u64,
    /// Ancestor line just past the region; equal to the start when both
    /// sides inserted lines at the same place.
    pub base_line_end: u64,
}

/// The result of [`three_way_merge`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MergeOutcome {
    /// Every changed region merged without review.
    Clean {
        /// The merged text.
        merged: String,
        /// Changed regions taken from one side or from both identically.
        hunks_applied: u64,
    },
    /// At least one region needs review.
    Conflict {
        /// The merged text with each conflict shown between `<<<<<<< ours`,
        /// `||||||| base`, `=======` and `>>>>>>> theirs` lines.
        merged_preview: String,
        /// The conflicting regions in ancestor order.
        conflicts: Vec<ConflictHunk>,
    },
    /// An input exceeded its bound; nothing was aligned.
    Refused(MergeRefusal),
}

/// Merge `ours` and `theirs` over their shared ancestor `base`.
pub fn three_way_merge(input: MergeInput<'_>) -> MergeOutcome {
    let base = lines_of(input.base);
    let ours = lines_of(input.ours);
    let theirs = lines_of(input.theirs);
    let sides = [
        (MergeSide::Base, input.base, &base),
        (MergeSide::Ours, input.ours, &ours),
        (MergeSide::Theirs, input.theirs, &theirs),
    ];
    for (side, text, lines) in sides {
        if let Some(refusal) = oversized(side, text, lines, input.limits) {
            return MergeOutcome::Refused(refusal);
        }
    }
    let ours_grid = Grid {
        base: &base,
        other: &ours,
    };
    let Some(ours_map) = matching(ours_grid, input.limits.max_edits) else {
        return too_many_edits(MergeSide::Ours, input.limits);
    };
    let theirs_grid = Grid {
        base: &base,
        other: &theirs,
    };
    let Some(theirs_map) = matching(theirs_grid, input.limits.max_edits) else {
        return too_many_edits(MergeSide::Theirs, input.limits);
    };
    let texts = Texts {
        base: &base,
        ours: &ours,
        theirs: &theirs,
    };
    let alignment = Alignment {
        ours: ours_map,
        theirs: theirs_map,
    };
    let chunks = chunks(&texts, &alignment);
    render(&texts, &chunks, line_ending(&texts))
}

fn too_many_edits(side: MergeSide, limits: MergeLimits) -> MergeOutcome {
    MergeOutcome::Refused(MergeRefusal::TooManyEdits {
        side,
        limit: limits.max_edits,
    })
}

/// The lines of `text`, each with its terminator; a final line without one
/// is its own line.
fn lines_of(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn oversized(
    side: MergeSide,
    text: &str,
    lines: &[&str],
    limits: MergeLimits,
) -> Option<MergeRefusal> {
    let bytes = widen(text.len());
    if bytes > limits.max_bytes {
        return Some(MergeRefusal::TooManyBytes {
            side,
            bytes,
            limit: limits.max_bytes,
        });
    }
    let count = widen(lines.len());
    if count > limits.max_lines || u32::try_from(lines.len()).is_err() {
        return Some(MergeRefusal::TooManyLines {
            side,
            lines: count,
            limit: limits.max_lines,
        });
    }
    None
}

/// A length or index as `u64`: `usize` is at most 64 bits on every target
/// Rust supports, so the widening never loses a bit.
fn widen(count: usize) -> u64 {
    count as u64
}

/// For each ancestor line, the line of `other` the shortest edit script
/// keeps it as, or `None` when `other` removed it. `None` overall when the
/// script is longer than `max_edits`.
fn matching(grid: Grid<'_, '_>, max_edits: u64) -> Option<Vec<Option<usize>>> {
    let (base, other) = (grid.base, grid.other);
    let prefix = base
        .iter()
        .zip(other)
        .take_while(|(left, right)| left == right)
        .count();
    let suffix = base[prefix..]
        .iter()
        .rev()
        .zip(other[prefix..].iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let middle = Grid {
        base: &base[prefix..base.len() - suffix],
        other: &other[prefix..other.len() - suffix],
    };
    let mut map: Vec<Option<usize>> = vec![None; base.len()];
    for (index, slot) in map.iter_mut().enumerate().take(prefix) {
        *slot = Some(index);
    }
    for offset in 0..suffix {
        let base_index = base.len() - suffix + offset;
        map[base_index] = Some(other.len() - suffix + offset);
    }
    for kept in middle.myers(max_edits)? {
        map[prefix + kept.x] = Some(prefix + kept.y);
    }
    Some(map)
}

/// The furthest-reaching positions of one Myers round: entry `k + d` holds
/// the base index reached on diagonal `k` after `d` edits.
type Round = Vec<u32>;

/// The edit graph from `base` (across) to `other` (down).
#[derive(Clone, Copy)]
struct Grid<'lines, 'text> {
    base: &'lines [&'text str],
    other: &'lines [&'text str],
}

/// A point of the edit graph: `x` lines of `base` and `y` lines of `other`
/// consumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Point {
    x: usize,
    y: usize,
}

impl Grid<'_, '_> {
    /// The kept line pairs of a shortest edit script from `base` to
    /// `other`, in order, or `None` when it needs more than `max_edits`.
    fn myers(self, max_edits: u64) -> Option<Vec<Point>> {
        let rounds = self.forward_rounds(max_edits)?;
        self.backtrack(&rounds)
    }

    fn forward_rounds(self, max_edits: u64) -> Option<Vec<Round>> {
        let total = self.base.len().checked_add(self.other.len())?;
        let mut rounds: Vec<Round> = Vec::new();
        for edits in 0..=total {
            if u64::try_from(edits).ok()? > max_edits {
                return None;
            }
            let round = self.next_round(rounds.last(), edits)?;
            let finished = self.reaches_end(&round, edits);
            rounds.push(round);
            if finished {
                return Some(rounds);
            }
        }
        None
    }

    fn next_round(self, previous: Option<&Round>, edits: usize) -> Option<Round> {
        let span = isize::try_from(edits).ok()?;
        let mut round = Vec::with_capacity(edits.checked_mul(2)?.checked_add(1)?);
        for k in (-span..=span).step_by(2) {
            let mut x = start_of(previous, edits, k)?;
            let mut y = usize::try_from(isize::try_from(x).ok()?.checked_sub(k)?).ok();
            while let Some(row) = y {
                if x < self.base.len() && row < self.other.len() && self.base[x] == self.other[row]
                {
                    x += 1;
                    y = Some(row + 1);
                } else {
                    break;
                }
            }
            round.push(u32::try_from(x).ok()?);
            if k < span {
                // Odd diagonals of this round are never read; keep the slot
                // so entry `k + d` stays addressable.
                round.push(0);
            }
        }
        Some(round)
    }

    fn reaches_end(self, round: &Round, edits: usize) -> bool {
        let target = isize::try_from(self.base.len())
            .ok()
            .zip(isize::try_from(self.other.len()).ok())
            .and_then(|(width, height)| width.checked_sub(height));
        let index = target.and_then(|k| {
            let span = isize::try_from(edits).ok()?;
            usize::try_from(k.checked_add(span)?).ok()
        });
        let (Some(k), Some(index)) = (target, index) else {
            return false;
        };
        round
            .get(index)
            .and_then(|value| usize::try_from(*value).ok())
            .is_some_and(|x| x >= self.base.len() && k.unsigned_abs() <= edits && index % 2 == 0)
    }

    /// Walk the rounds back from the end, collecting the diagonal runs.
    fn backtrack(self, rounds: &[Round]) -> Option<Vec<Point>> {
        let mut kept = Vec::new();
        let mut at = Point {
            x: self.base.len(),
            y: self.other.len(),
        };
        for edits in (0..rounds.len()).rev() {
            let start = if edits == 0 {
                Point { x: 0, y: 0 }
            } else {
                step_origin(rounds.get(edits - 1)?, edits, at)?
            };
            while at.x > start.x && at.y > start.y {
                at = Point {
                    x: at.x - 1,
                    y: at.y - 1,
                };
                kept.push(at);
            }
            at = start;
        }
        kept.reverse();
        Some(kept)
    }
}

/// The position on diagonal `k` reached by round `edits`, from the previous
/// round's neighbours: an insertion comes down from diagonal `k + 1`, a
/// removal comes right from diagonal `k - 1`.
fn start_of(previous: Option<&Round>, edits: usize, k: isize) -> Option<usize> {
    let Some(previous) = previous else {
        return Some(0);
    };
    let at = |diagonal: isize| -> Option<usize> {
        let index =
            usize::try_from(diagonal.checked_add(isize::try_from(edits).ok()? - 1)?).ok()?;
        previous
            .get(index)
            .and_then(|value| usize::try_from(*value).ok())
    };
    let low = -isize::try_from(edits).ok()?;
    let high = isize::try_from(edits).ok()?;
    if k == low || (k != high && at(k - 1)? < at(k + 1)?) {
        at(k + 1)
    } else {
        at(k - 1)?.checked_add(1)
    }
}

/// Where the single edit of round `edits` whose run ends at `end` began.
fn step_origin(previous: &Round, edits: usize, end: Point) -> Option<Point> {
    let k = isize::try_from(end.x)
        .ok()?
        .checked_sub(isize::try_from(end.y).ok()?)?;
    let span = isize::try_from(edits).ok()?;
    let read = |diagonal: isize| -> Option<usize> {
        let index = usize::try_from(diagonal.checked_add(span - 1)?).ok()?;
        usize::try_from(*previous.get(index)?).ok()
    };
    let down = k == -span || (k != span && read(k - 1)? < read(k + 1)?);
    let origin_k = if down { k + 1 } else { k - 1 };
    let x = read(origin_k)?;
    let y = usize::try_from(isize::try_from(x).ok()?.checked_sub(origin_k)?).ok()?;
    Some(Point { x, y })
}

struct Texts<'lines, 'text> {
    base: &'lines [&'text str],
    ours: &'lines [&'text str],
    theirs: &'lines [&'text str],
}

/// For each ancestor line, the line each side keeps it as.
struct Alignment {
    ours: Vec<Option<usize>>,
    theirs: Vec<Option<usize>>,
}

/// Ranges of one aligned region in the ancestor and both sides.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Chunk {
    base: std::ops::Range<usize>,
    ours: std::ops::Range<usize>,
    theirs: std::ops::Range<usize>,
    stable: bool,
}

/// Split the three texts into regions both sides kept unchanged (stable)
/// and regions between them where either side changed something.
fn chunks(texts: &Texts<'_, '_>, alignment: &Alignment) -> Vec<Chunk> {
    let (ours_map, theirs_map) = (&alignment.ours, &alignment.theirs);
    let mut chunks = Vec::new();
    let (mut base, mut ours, mut theirs) = (0, 0, 0);
    loop {
        let run = (0..)
            .take_while(|offset: &usize| {
                let at = base + offset;
                at < texts.base.len()
                    && ours_map[at] == Some(ours + offset)
                    && theirs_map[at] == Some(theirs + offset)
            })
            .count();
        if run > 0 {
            chunks.push(Chunk {
                base: base..base + run,
                ours: ours..ours + run,
                theirs: theirs..theirs + run,
                stable: true,
            });
            (base, ours, theirs) = (base + run, ours + run, theirs + run);
            continue;
        }
        let next = (base..texts.base.len())
            .find_map(|at| Some((at, ours_map[at]?, theirs_map[at]?)))
            .unwrap_or((texts.base.len(), texts.ours.len(), texts.theirs.len()));
        if next == (base, ours, theirs) {
            return chunks;
        }
        chunks.push(Chunk {
            base: base..next.0,
            ours: ours..next.1,
            theirs: theirs..next.2,
            stable: false,
        });
        (base, ours, theirs) = next;
    }
}

/// The terminator conflict markers use: the first one in the ancestor, then
/// in this device's text, then in the other's; `\n` when none has one.
fn line_ending(texts: &Texts<'_, '_>) -> &'static str {
    let first = [texts.base, texts.ours, texts.theirs]
        .into_iter()
        .flat_map(|lines| lines.iter())
        .find(|line| line.ends_with('\n'));
    match first {
        Some(line) if line.ends_with("\r\n") => "\r\n",
        _ => "\n",
    }
}

/// How one changed region resolves.
enum Resolution<'lines, 'text> {
    Take(&'lines [&'text str]),
    Conflict,
}

fn resolve<'lines, 'text>(
    [base, ours, theirs]: [&'lines [&'text str]; 3],
) -> Resolution<'lines, 'text> {
    if ours == base {
        Resolution::Take(theirs)
    } else if theirs == base || ours == theirs {
        Resolution::Take(ours)
    } else {
        Resolution::Conflict
    }
}

fn render(texts: &Texts<'_, '_>, chunks: &[Chunk], ending: &str) -> MergeOutcome {
    let mut merged = String::new();
    let mut conflicts = Vec::new();
    let mut hunks_applied: u64 = 0;
    for chunk in chunks {
        let base = &texts.base[chunk.base.clone()];
        let ours = &texts.ours[chunk.ours.clone()];
        let theirs = &texts.theirs[chunk.theirs.clone()];
        if chunk.stable {
            merged.extend(base.iter().copied());
            continue;
        }
        match resolve([base, ours, theirs]) {
            Resolution::Take(lines) => {
                merged.extend(lines.iter().copied());
                hunks_applied = hunks_applied.saturating_add(1);
            }
            Resolution::Conflict => {
                write_markers(&mut merged, [base, ours, theirs], ending);
                conflicts.push(conflict_hunk(chunk, [base, ours, theirs]));
            }
        }
    }
    if conflicts.is_empty() {
        MergeOutcome::Clean {
            merged,
            hunks_applied,
        }
    } else {
        MergeOutcome::Conflict {
            merged_preview: merged,
            conflicts,
        }
    }
}

fn write_markers(out: &mut String, [base, ours, theirs]: [&[&str]; 3], ending: &str) {
    let sections = [
        ("<<<<<<< ours", ours),
        ("||||||| base", base),
        ("=======", theirs),
    ];
    for (marker, lines) in sections {
        terminate(out, ending);
        out.push_str(marker);
        out.push_str(ending);
        out.extend(lines.iter().copied());
    }
    terminate(out, ending);
    out.push_str(">>>>>>> theirs");
    out.push_str(ending);
}

/// End the last line of `out` so a marker starts a line of its own.
fn terminate(out: &mut String, ending: &str) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(ending);
    }
}

fn conflict_hunk(chunk: &Chunk, [base, ours, theirs]: [&[&str]; 3]) -> ConflictHunk {
    let owned = |lines: &[&str]| lines.iter().map(|line| (*line).to_owned()).collect();
    ConflictHunk {
        base_lines: owned(base),
        ours_lines: owned(ours),
        theirs_lines: owned(theirs),
        base_line_start: widen(chunk.base.start),
        base_line_end: widen(chunk.base.end),
    }
}
