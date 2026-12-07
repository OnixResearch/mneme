//! Three-way line merge of note text over a shared ancestor.
//!
//! Two devices that changed one note both still hold the revision they
//! started from, recognisable by its content digest in the Merkle history.
//! [`three_way_merge`] aligns each device's text against that ancestor with
//! a Myers shortest edit script and merges the two scripts the way `diff3`
//! does: a region only one side changed takes that side's lines, a region
//! both sides changed identically takes the shared lines, and a region both
//! sides changed differently becomes a [`ConflictHunk`] for review in the
//! Inbox.
//!
//! Change ranges are half-open over ancestor line offsets. Two replacements
//! conflict only when their ranges intersect, so edits to adjacent but
//! different lines merge without review. An insertion, an empty range at one
//! offset, conflicts with a replacement only when its offset lies strictly
//! inside the replacement's range; an offset equal to either end is adjacent
//! and merges. Two insertions at one offset conflict only when their lines
//! differ; identical insertions merge once. When an insertion and a
//! replacement start at the same offset the insertion comes first, so the
//! merge is deterministic and commutes with swapping the sides.
//!
//! Lines keep their terminators, so `\n` and `\r\n` endings and the presence
//! or absence of a final newline survive every merge byte for byte. Each
//! input is bounded by [`MergeLimits`]; text over a bound is refused rather
//! than aligned, and an alignment that would exceed the work budget is
//! refused as well, before the work or its memory is spent. Nothing here
//! reads a file or a clock.

/// Bounds on the inputs [`three_way_merge`] aligns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MergeLimits {
    /// Most bytes in any one of the three texts.
    pub max_bytes: u64,
    /// Most lines in any one of the three texts, and at most
    /// `u32::MAX / 4` so all three texts fit the `u32` line identities.
    pub max_lines: u64,
    /// Most inserted plus removed lines between the ancestor and either
    /// side. The alignment keeps a table of `(edits + 1)²` positions.
    pub max_edits: u64,
    /// Most units of alignment work comparing one revision with the
    /// ancestor. Each diagonal an edit round visits costs one unit, charged
    /// for the whole round before its vector is allocated, and each line
    /// comparison costs one unit, charged before it is made. Interning lines
    /// to `u32` identities makes a comparison one integer test. The bound
    /// caps both the time and the table memory of an alignment.
    pub max_steps: u64,
}

impl MergeLimits {
    /// Eight MiB, one hundred thousand lines, two thousand edited lines a
    /// side and sixteen million work units: the alignment table stays under
    /// seventeen MiB and a pathological alignment is refused in well under a
    /// second.
    pub const DEFAULT: Self = Self {
        max_bytes: 8 * 1024 * 1024,
        max_lines: 100_000,
        max_edits: 2_000,
        max_steps: 16 * 1024 * 1024,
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
    /// A side's alignment needed more diagonal steps than
    /// [`MergeLimits::max_steps`].
    TooManySteps {
        /// The side whose alignment exceeded the budget.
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
    if let Some(refusal) = oversized(input) {
        return MergeOutcome::Refused(refusal);
    }
    let base = lines_of(input.base);
    let ours = lines_of(input.ours);
    let theirs = lines_of(input.theirs);
    let [base_ids, ours_ids, theirs_ids] = intern([&base, &ours, &theirs]);
    let ours_map = match align(&base_ids, &ours_ids, MergeSide::Ours, input.limits) {
        Ok(map) => map,
        Err(outcome) => return outcome,
    };
    let theirs_map = match align(&base_ids, &theirs_ids, MergeSide::Theirs, input.limits) {
        Ok(map) => map,
        Err(outcome) => return outcome,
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
    render(&texts, &alignment)
}

/// The first bound one of the three texts exceeds. Every text's bytes are
/// checked before any text's lines are counted, so a refusal never allocates
/// a line index.
fn oversized(input: MergeInput<'_>) -> Option<MergeRefusal> {
    let sides = [
        (MergeSide::Base, input.base),
        (MergeSide::Ours, input.ours),
        (MergeSide::Theirs, input.theirs),
    ];
    for (side, text) in sides {
        let bytes = widen(text.len());
        if bytes > input.limits.max_bytes {
            return Some(MergeRefusal::TooManyBytes {
                side,
                bytes,
                limit: input.limits.max_bytes,
            });
        }
    }
    for (side, text) in sides {
        let lines = line_count(text);
        let limit = input.limits.max_lines.min(IDENTITY_LINE_LIMIT);
        if lines > limit {
            return Some(MergeRefusal::TooManyLines { side, lines, limit });
        }
    }
    None
}

/// The most lines one text may hold, chosen so the three texts together can
/// always be named by the `u32` identities the alignment compares.
const IDENTITY_LINE_LIMIT: u64 = u32::MAX as u64 / 4;

/// Lines in `text`, split as [`lines_of`] splits them, without allocating.
fn line_count(text: &str) -> u64 {
    let newlines = text.bytes().filter(|byte| *byte == b'\n').count();
    let count = if text.is_empty() || text.ends_with('\n') {
        newlines
    } else {
        newlines + 1
    };
    widen(count)
}

/// The lines of `text`, each with its terminator; a final line without one
/// is its own line.
fn lines_of(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// A length or index as `u64`: `usize` is at most 64 bits on every target
/// Rust supports, so the widening never loses a bit.
fn widen(count: usize) -> u64 {
    count as u64
}

/// Identify each distinct line across the three texts with a `u32`, so the
/// alignment compares small identities instead of whole lines. The line
/// bounds keep the total below `u32::MAX`, so the narrowing never loses a
/// bit.
fn intern<'text>(texts: [&[&'text str]; 3]) -> [Vec<u32>; 3] {
    let mut ids: std::collections::HashMap<&'text str, u32> = std::collections::HashMap::new();
    let mut interned: [Vec<u32>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for (lines, slot) in texts.into_iter().zip(interned.iter_mut()) {
        slot.reserve(lines.len());
        for line in lines {
            let next = ids.len() as u32;
            slot.push(*ids.entry(*line).or_insert(next));
        }
    }
    interned
}

/// Why an alignment stopped before reaching the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiffRefusal {
    /// More than [`MergeLimits::max_edits`] inserted and removed lines.
    Edits,
    /// More than [`MergeLimits::max_steps`] units of alignment work.
    Steps,
}

/// Align one revision with the ancestor, naming the side in a refusal.
fn align(
    base: &[u32],
    other: &[u32],
    side: MergeSide,
    limits: MergeLimits,
) -> Result<Vec<Option<usize>>, MergeOutcome> {
    matching(base, other, limits).map_err(|refusal| {
        let reason = match refusal {
            DiffRefusal::Edits => MergeRefusal::TooManyEdits {
                side,
                limit: limits.max_edits,
            },
            DiffRefusal::Steps => MergeRefusal::TooManySteps {
                side,
                limit: limits.max_steps,
            },
        };
        MergeOutcome::Refused(reason)
    })
}

/// For each ancestor line, the line of `other` the shortest edit script
/// keeps it as, or `None` when `other` removed it.
fn matching(
    base: &[u32],
    other: &[u32],
    limits: MergeLimits,
) -> Result<Vec<Option<usize>>, DiffRefusal> {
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
    for kept in middle.myers(limits)? {
        map[prefix + kept.x] = Some(prefix + kept.y);
    }
    Ok(map)
}

/// The furthest-reaching positions of one Myers round: entry `k + d` holds
/// the base index reached on diagonal `k` after `d` edits.
type Round = Vec<u32>;

/// The edit graph from `base` (across) to `other` (down), over interned
/// line identities.
#[derive(Clone, Copy)]
struct Grid<'lines> {
    base: &'lines [u32],
    other: &'lines [u32],
}

/// A point of the edit graph: `x` lines of `base` and `y` lines of `other`
/// consumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Point {
    x: usize,
    y: usize,
}

impl Grid<'_> {
    /// The kept line pairs of a shortest edit script from `base` to
    /// `other`, in order. When either side is empty there is nothing to
    /// align: the script removes or inserts every line, and only the edit
    /// bound applies.
    fn myers(self, limits: MergeLimits) -> Result<Vec<Point>, DiffRefusal> {
        if self.base.len().min(self.other.len()) == 0 {
            let edits = self
                .base
                .len()
                .checked_add(self.other.len())
                .and_then(|edits| u64::try_from(edits).ok())
                .ok_or(DiffRefusal::Edits)?;
            return if edits > limits.max_edits {
                Err(DiffRefusal::Edits)
            } else {
                Ok(Vec::new())
            };
        }
        let rounds = self.forward_rounds(limits)?;
        self.backtrack(&rounds).ok_or(DiffRefusal::Edits)
    }

    /// The Myers rounds up to the one that reaches the end. Before a round
    /// is allocated its diagonals are charged against the work budget, and
    /// the round's comparisons are charged as they are made, so
    /// [`MergeLimits::max_steps`] bounds every round, comparison and table
    /// entry.
    fn forward_rounds(self, limits: MergeLimits) -> Result<Vec<Round>, DiffRefusal> {
        let total = self
            .base
            .len()
            .checked_add(self.other.len())
            .ok_or(DiffRefusal::Edits)?;
        let mut rounds: Vec<Round> = Vec::new();
        let mut steps_left = limits.max_steps;
        for edits in 0..=total {
            let edit_count = u64::try_from(edits).map_err(|_| DiffRefusal::Edits)?;
            if edit_count > limits.max_edits {
                return Err(DiffRefusal::Edits);
            }
            // Round `edits` visits `edits + 1` diagonals.
            steps_left = steps_left
                .checked_sub(edit_count.saturating_add(1))
                .ok_or(DiffRefusal::Steps)?;
            let (round, steps, exhausted) = self.next_round(rounds.last(), edits, steps_left)?;
            if exhausted {
                return Err(DiffRefusal::Steps);
            }
            steps_left = steps_left.saturating_sub(steps);
            let finished = self.reaches_end(&round, edits);
            rounds.push(round);
            if finished {
                return Ok(rounds);
            }
        }
        Err(DiffRefusal::Edits)
    }

    /// One round's furthest positions and the comparisons it spent. The
    /// last flag reports that the budget ran out before a comparison the
    /// round needed; that comparison is not made.
    fn next_round(
        self,
        previous: Option<&Round>,
        edits: usize,
        steps_left: u64,
    ) -> Result<(Round, u64, bool), DiffRefusal> {
        let span = isize::try_from(edits).map_err(|_| DiffRefusal::Edits)?;
        let capacity = edits
            .checked_mul(2)
            .and_then(|slots| slots.checked_add(1))
            .ok_or(DiffRefusal::Edits)?;
        let mut round = Vec::with_capacity(capacity);
        let mut steps = 0u64;
        for k in (-span..=span).step_by(2) {
            let mut x = start_of(previous, edits, k).ok_or(DiffRefusal::Edits)?;
            let mut y = isize::try_from(x)
                .ok()
                .and_then(|position| position.checked_sub(k))
                .and_then(|row| usize::try_from(row).ok());
            while let Some(row) = y {
                if x >= self.base.len() || row >= self.other.len() {
                    break;
                }
                if steps >= steps_left {
                    return Ok((round, steps, true));
                }
                steps += 1;
                if self.base[x] != self.other[row] {
                    break;
                }
                x += 1;
                y = Some(row + 1);
            }
            round.push(u32::try_from(x).map_err(|_| DiffRefusal::Edits)?);
            if k < span {
                // Odd diagonals of this round are never read; keep the slot
                // so entry `k + d` stays addressable.
                round.push(0);
            }
        }
        Ok((round, steps, false))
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

/// One side's change against the ancestor: ancestor lines
/// `base_start..base_end` replaced by side lines `side_start..side_end`. An
/// empty ancestor range is an insertion at that offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Unit {
    base_start: usize,
    base_end: usize,
    side_start: usize,
    side_end: usize,
}

impl Unit {
    /// An insertion: an empty ancestor range at one offset.
    fn insertion(self) -> bool {
        self.base_start == self.base_end
    }
}

/// The change ranges of one alignment. Kept ancestor lines separate them,
/// so one side's ranges never overlap or touch.
fn units(map: &[Option<usize>], side_len: usize) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut base = 0usize;
    let mut side = 0usize;
    for (index, mapped) in map.iter().enumerate() {
        let Some(position) = *mapped else {
            continue;
        };
        if index > base || position > side {
            units.push(Unit {
                base_start: base,
                base_end: index,
                side_start: side,
                side_end: position,
            });
        }
        base = index + 1;
        side = position + 1;
    }
    if base < map.len() || side < side_len {
        units.push(Unit {
            base_start: base,
            base_end: map.len(),
            side_start: side,
            side_end: side_len,
        });
    }
    units
}

/// Which units the two sides made identically: those merge once.
fn shared(texts: &Texts<'_, '_>, ours: &[Unit], theirs: &[Unit]) -> (Vec<bool>, Vec<bool>) {
    let mut ours_shared = vec![false; ours.len()];
    let mut theirs_shared = vec![false; theirs.len()];
    let mut at = 0usize;
    for (index, unit) in ours.iter().enumerate() {
        while at < theirs.len() && theirs[at].base_start < unit.base_start {
            at += 1;
        }
        let Some(other) = theirs.get(at) else {
            break;
        };
        let same = other.base_start == unit.base_start
            && other.base_end == unit.base_end
            && texts.ours[unit.side_start..unit.side_end]
                == texts.theirs[other.side_start..other.side_end];
        if same {
            ours_shared[index] = true;
            theirs_shared[at] = true;
        }
    }
    (ours_shared, theirs_shared)
}

/// Unit order for the sweep: by ancestor offset, an insertion before a
/// replacement that starts at the same offset.
fn ordered(unit: Unit, other: Unit) -> bool {
    (unit.base_start, !unit.insertion()) <= (other.base_start, !other.insertion())
}

/// Whether `unit` joins a conflict group spanning `lo..hi`. Non-empty
/// ranges join when they intersect; an insertion joins only when its offset
/// is strictly inside the group; insertions at one offset join each other.
fn joins(lo: usize, hi: usize, unit: Unit) -> bool {
    if unit.insertion() {
        (lo == hi && unit.base_start == hi) || (lo < unit.base_start && unit.base_start < hi)
    } else {
        unit.base_start < hi
    }
}

/// One connected component of the sweep: a lone change, or a conflict
/// cluster when both sides contributed.
struct Group {
    lo: usize,
    hi: usize,
    ours: Vec<usize>,
    theirs: Vec<usize>,
}

/// Group the units that overlap or touch as the conflict rules require.
/// Shared identical changes stay out, so they never form a group.
fn groups(
    ours: &[Unit],
    theirs: &[Unit],
    ours_shared: &[bool],
    theirs_shared: &[bool],
) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    let (mut oi, mut ti) = (0usize, 0usize);
    loop {
        while oi < ours.len() && ours_shared[oi] {
            oi += 1;
        }
        while ti < theirs.len() && theirs_shared[ti] {
            ti += 1;
        }
        let (unit, from_theirs, index) = match (ours.get(oi), theirs.get(ti)) {
            (Some(unit), Some(other)) => {
                if ordered(*unit, *other) {
                    (*unit, false, oi)
                } else {
                    (*other, true, ti)
                }
            }
            (Some(unit), None) => (*unit, false, oi),
            (None, Some(other)) => (*other, true, ti),
            (None, None) => break,
        };
        if from_theirs {
            ti += 1;
        } else {
            oi += 1;
        }
        match groups.last_mut() {
            Some(group) if joins(group.lo, group.hi, unit) => {
                group.hi = group.hi.max(unit.base_end);
                if from_theirs {
                    group.theirs.push(index);
                } else {
                    group.ours.push(index);
                }
            }
            Some(_) | None => {
                let mut group = Group {
                    lo: unit.base_start,
                    hi: unit.base_end,
                    ours: Vec::new(),
                    theirs: Vec::new(),
                };
                if from_theirs {
                    group.theirs.push(index);
                } else {
                    group.ours.push(index);
                }
                groups.push(group);
            }
        }
    }
    groups
}

/// Mark the units in a conflict cluster, for exclusion from the clean merge.
fn conflict_marks(groups: &[Group], ours_len: usize, theirs_len: usize) -> (Vec<bool>, Vec<bool>) {
    let mut ours = vec![false; ours_len];
    let mut theirs = vec![false; theirs_len];
    for group in groups {
        let conflict = !group.ours.is_empty() && !group.theirs.is_empty();
        for index in &group.ours {
            ours[*index] = conflict;
        }
        for index in &group.theirs {
            theirs[*index] = conflict;
        }
    }
    (ours, theirs)
}

/// One conflict cluster: the ancestor span both sides changed differently
/// and the side text replacing it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cluster {
    base: std::ops::Range<usize>,
    ours: std::ops::Range<usize>,
    theirs: std::ops::Range<usize>,
}

/// The side text of `chosen` units over the ancestor `span`: narrow `span`
/// by the kept lines before the first change and after the last.
fn cluster_range(
    units: &[Unit],
    chosen: &[usize],
    span: &std::ops::Range<usize>,
) -> std::ops::Range<usize> {
    match (chosen.first(), chosen.last()) {
        (Some(first), Some(last)) => {
            let (Some(first), Some(last)) = (units.get(*first), units.get(*last)) else {
                return span.clone();
            };
            let start = first.side_start - (first.base_start - span.start);
            let end = last.side_end + (span.end - last.base_end);
            start..end
        }
        (Some(_), None) | (None, Some(_)) | (None, None) => span.clone(),
    }
}

/// The conflict clusters of one merge, in ancestor order.
fn clusters(ours: &[Unit], theirs: &[Unit], groups: &[Group]) -> Vec<Cluster> {
    groups
        .iter()
        .filter(|group| !group.ours.is_empty() && !group.theirs.is_empty())
        .map(|group| {
            let span = group.lo..group.hi;
            Cluster {
                ours: cluster_range(ours, &group.ours, &span),
                theirs: cluster_range(theirs, &group.theirs, &span),
                base: span,
            }
        })
        .collect()
}

/// Merge the aligned sides: clean regions between conflict clusters, each
/// cluster written with markers.
fn render(texts: &Texts<'_, '_>, alignment: &Alignment) -> MergeOutcome {
    let ours = units(&alignment.ours, texts.ours.len());
    let theirs = units(&alignment.theirs, texts.theirs.len());
    let (ours_shared, theirs_shared) = shared(texts, &ours, &theirs);
    let groups = groups(&ours, &theirs, &ours_shared, &theirs_shared);
    let clusters = clusters(&ours, &theirs, &groups);
    let (ours_conflict, theirs_conflict) = conflict_marks(&groups, ours.len(), theirs.len());
    let ours_clean = clean_units(&ours, &ours_conflict);
    let theirs_clean = clean_units(&theirs, &theirs_conflict);
    let ending = line_ending(texts);
    let mut merged = String::new();
    let mut conflicts = Vec::new();
    let mut hunks = 0u64;
    let mut at = 0usize;
    for cluster in &clusters {
        let (text, applied) = clean_part(texts, &ours_clean, &theirs_clean, at..cluster.base.start);
        merged.push_str(&text);
        hunks += applied;
        let (preview, hunk) = render_cluster(texts, cluster, ending);
        merged.push_str(&preview);
        conflicts.push(hunk);
        at = cluster.base.end;
    }
    let (text, applied) = clean_part(texts, &ours_clean, &theirs_clean, at..texts.base.len());
    merged.push_str(&text);
    hunks += applied;
    if conflicts.is_empty() {
        MergeOutcome::Clean {
            merged,
            hunks_applied: hunks,
        }
    } else {
        MergeOutcome::Conflict {
            merged_preview: merged,
            conflicts,
        }
    }
}

/// The clean units of one side: every unit outside a conflict cluster.
fn clean_units(units: &[Unit], conflict: &[bool]) -> Vec<Unit> {
    units
        .iter()
        .zip(conflict)
        .filter(|(_, conflict)| !**conflict)
        .map(|(unit, _)| *unit)
        .collect()
}

/// One `take_insertions` call's text and where each side's cursor lands.
struct Taken {
    text: String,
    hunks: u64,
    ours: usize,
    theirs: usize,
}

/// The insertions either side makes at ancestor offset `at`, shared
/// insertions once.
fn take_insertions(
    texts: &Texts<'_, '_>,
    ours: &[Unit],
    theirs: &[Unit],
    ours_at: usize,
    theirs_at: usize,
    at: usize,
) -> Taken {
    let ours_unit = ours
        .get(ours_at)
        .copied()
        .filter(|unit| unit.base_start == at && unit.insertion());
    let theirs_unit = theirs
        .get(theirs_at)
        .copied()
        .filter(|unit| unit.base_start == at && unit.insertion());
    match (ours_unit, theirs_unit) {
        (Some(unit), Some(_)) => Taken {
            text: line_text(texts.ours, unit),
            hunks: 1,
            ours: ours_at + 1,
            theirs: theirs_at + 1,
        },
        (Some(unit), None) => Taken {
            text: line_text(texts.ours, unit),
            hunks: 1,
            ours: ours_at + 1,
            theirs: theirs_at,
        },
        (None, Some(unit)) => Taken {
            text: line_text(texts.theirs, unit),
            hunks: 1,
            ours: ours_at,
            theirs: theirs_at + 1,
        },
        (None, None) => Taken {
            text: String::new(),
            hunks: 0,
            ours: ours_at,
            theirs: theirs_at,
        },
    }
}

/// The lines of `unit` from the side's text, concatenated.
fn line_text(lines: &[&str], unit: Unit) -> String {
    lines[unit.side_start..unit.side_end].concat()
}

/// The clean text of ancestor span `span`: shared changes once, one-sided
/// changes from that side, and every unchanged ancestor line. Insertions at
/// the span's end are included so a following conflict hunk starts after
/// them.
fn clean_part(
    texts: &Texts<'_, '_>,
    ours: &[Unit],
    theirs: &[Unit],
    span: std::ops::Range<usize>,
) -> (String, u64) {
    let mut out = String::new();
    let mut hunks = 0u64;
    let mut ours_at = ours.partition_point(|unit| unit.base_start < span.start);
    let mut theirs_at = theirs.partition_point(|unit| unit.base_start < span.start);
    let mut at = span.start;
    while at < span.end {
        let taken = take_insertions(texts, ours, theirs, ours_at, theirs_at, at);
        out.push_str(&taken.text);
        hunks += taken.hunks;
        ours_at = taken.ours;
        theirs_at = taken.theirs;
        let ours_unit = ours
            .get(ours_at)
            .copied()
            .filter(|unit| unit.base_start == at);
        let theirs_unit = theirs
            .get(theirs_at)
            .copied()
            .filter(|unit| unit.base_start == at);
        match (ours_unit, theirs_unit) {
            (Some(unit), Some(_)) => {
                out.push_str(&line_text(texts.ours, unit));
                hunks += 1;
                at = unit.base_end;
                ours_at += 1;
                theirs_at += 1;
            }
            (Some(unit), None) => {
                out.push_str(&line_text(texts.ours, unit));
                hunks += 1;
                at = unit.base_end;
                ours_at += 1;
            }
            (None, Some(unit)) => {
                out.push_str(&line_text(texts.theirs, unit));
                hunks += 1;
                at = unit.base_end;
                theirs_at += 1;
            }
            (None, None) => {
                out.push_str(texts.base[at]);
                at += 1;
            }
        }
    }
    let taken = take_insertions(texts, ours, theirs, ours_at, theirs_at, at);
    out.push_str(&taken.text);
    hunks += taken.hunks;
    (out, hunks)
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
        Some(_) | None => "\n",
    }
}

/// A conflict cluster's marked-up preview and reviewed hunk.
fn render_cluster(
    texts: &Texts<'_, '_>,
    cluster: &Cluster,
    ending: &str,
) -> (String, ConflictHunk) {
    let base = &texts.base[cluster.base.clone()];
    let ours = &texts.ours[cluster.ours.clone()];
    let theirs = &texts.theirs[cluster.theirs.clone()];
    let preview = write_markers([base, ours, theirs], ending);
    let hunk = ConflictHunk {
        base_lines: owned(base),
        ours_lines: owned(ours),
        theirs_lines: owned(theirs),
        base_line_start: widen(cluster.base.start),
        base_line_end: widen(cluster.base.end),
    };
    (preview, hunk)
}

fn owned(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

/// The marked-up text of one conflict: each side's lines between markers,
/// starting on a line of its own.
fn write_markers([base, ours, theirs]: [&[&str]; 3], ending: &str) -> String {
    let sections = [
        ("<<<<<<< ours", ours),
        ("||||||| base", base),
        ("=======", theirs),
    ];
    let mut out = String::new();
    for (marker, lines) in sections {
        out = terminate(out, ending);
        out.push_str(marker);
        out.push_str(ending);
        out.extend(lines.iter().copied());
    }
    let mut out = terminate(out, ending);
    out.push_str(">>>>>>> theirs");
    out.push_str(ending);
    out
}

/// End the last line of `out` so a marker starts a line of its own.
fn terminate(mut out: String, ending: &str) -> String {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(ending);
    }
    out
}
