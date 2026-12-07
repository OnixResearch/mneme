//! Three-way line merge of note text over a shared ancestor.
//!
//! Two devices that changed one note both still hold the revision they
//! started from, recognisable by its content digest in the Merkle history.
//! [`three_way`] aligns each device's text against that ancestor with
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
//! input is bounded by [`Limits`]; text over a bound is refused rather
//! than aligned, and an alignment that would exceed the work budget is
//! refused as well, before the work or its memory is spent. Nothing here
//! reads a file or a clock.

/// Bounds on the inputs [`three_way`] aligns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Most bytes in any one of the three texts.
    pub max_bytes: u64,
    /// Most lines in any one of the three texts, and at most
    /// `u32::MAX / 4` so all three texts fit the `u32` line identities.
    pub max_lines: u64,
    /// Most inserted plus removed lines between the ancestor and either
    /// side. The alignment keeps a table of `(edits + 1)²` positions.
    pub max_edits: u64,
    /// Most units of alignment work comparing one revision with the
    /// ancestor. One budget covers the whole alignment of a side: each line
    /// comparison, in the common prefix and suffix scans as well as in the
    /// edit search, costs one unit charged before it is made, and each
    /// diagonal an edit round visits costs one unit, charged for the whole
    /// round before its vector is allocated. Interning lines to `u32`
    /// identities makes a comparison one integer test. The bound caps both
    /// the time and the table memory of an alignment; a zero budget refuses
    /// any pair of non-empty texts.
    pub max_steps: u64,
}

impl Limits {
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
pub struct Input<'text> {
    /// The shared ancestor text both revisions descend from.
    pub base: &'text str,
    /// This device's revision.
    pub ours: &'text str,
    /// The other device's revision.
    pub theirs: &'text str,
    /// Bounds the three texts must fit.
    pub limits: Limits,
}

/// Which input a refusal names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The shared ancestor.
    Base,
    /// This device's revision.
    Ours,
    /// The other device's revision.
    Theirs,
}

/// Why a merge was not attempted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A text has more bytes than [`Limits::max_bytes`].
    TooManyBytes {
        /// The oversized input.
        side: Side,
        /// Its length in bytes.
        bytes: u64,
        /// The bound it exceeds.
        max_bytes: u64,
    },
    /// A text has more lines than [`Limits::max_lines`].
    TooManyLines {
        /// The oversized input.
        side: Side,
        /// Its line count.
        lines: u64,
        /// The bound it exceeds.
        max_lines: u64,
    },
    /// A side differs from the ancestor by more than
    /// [`Limits::max_edits`] inserted and removed lines.
    TooManyEdits {
        /// The side whose edit script is too long.
        side: Side,
        /// The bound it exceeds.
        max_edits: u64,
    },
    /// A side's alignment needed more diagonal steps than
    /// [`Limits::max_steps`].
    TooManySteps {
        /// The side whose alignment exceeded the budget.
        side: Side,
        /// The bound it exceeds.
        max_steps: u64,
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

/// The result of [`three_way`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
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
    Refused(Refusal),
}

/// Merge `ours` and `theirs` over their shared ancestor `base`.
pub fn three_way(input: Input<'_>) -> Outcome {
    if let Some(refusal) = oversized(input) {
        return Outcome::Refused(refusal);
    }
    let base = lines_of(input.base);
    let ours = lines_of(input.ours);
    let theirs = lines_of(input.theirs);
    let [base_ids, ours_ids, theirs_ids] = intern([&base, &ours, &theirs]);
    let ours_map = match matching(&base_ids, &ours_ids, Side::Ours, input.limits) {
        Ok(map) => map,
        Err(refusal) => return Outcome::Refused(refusal),
    };
    let theirs_map = match matching(&base_ids, &theirs_ids, Side::Theirs, input.limits) {
        Ok(map) => map,
        Err(refusal) => return Outcome::Refused(refusal),
    };
    debug_assert_eq!(ours_map.len(), base.len());
    debug_assert_eq!(theirs_map.len(), base.len());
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
fn oversized(input: Input<'_>) -> Option<Refusal> {
    let sides = [
        (Side::Base, input.base),
        (Side::Ours, input.ours),
        (Side::Theirs, input.theirs),
    ];
    sides
        .into_iter()
        .find_map(|(side, text)| byte_refusal(side, text, input.limits))
        .or_else(|| {
            sides
                .into_iter()
                .find_map(|(side, text)| line_refusal(side, text, input.limits))
        })
}

/// The byte-bound refusal for `text`, when it exceeds [`Limits::max_bytes`].
fn byte_refusal(side: Side, text: &str, limits: Limits) -> Option<Refusal> {
    let bytes = widen(text.len());
    if bytes > limits.max_bytes {
        return Some(Refusal::TooManyBytes {
            side,
            bytes,
            max_bytes: limits.max_bytes,
        });
    }
    None
}

/// The line-bound refusal for `text`, when it exceeds [`Limits::max_lines`]
/// or [`IDENTITY_LINE_LIMIT`].
fn line_refusal(side: Side, text: &str, limits: Limits) -> Option<Refusal> {
    let lines = line_count(text);
    let max_lines = limits.max_lines.min(u64::from(IDENTITY_LINE_LIMIT));
    if lines > max_lines {
        return Some(Refusal::TooManyLines {
            side,
            lines,
            max_lines,
        });
    }
    None
}

/// The most lines one text may hold, chosen so the three texts together can
/// always be named by the `u32` identities the alignment compares: a quarter
/// of the `u32` space each.
const IDENTITY_LINE_LIMIT: u32 = u32::MAX / 4;

/// Lines in `text`, split as [`lines_of`] splits them, without allocating.
fn line_count(text: &str) -> u64 {
    let newlines = widen(text.bytes().filter(|byte| *byte == b'\n').count());
    let has_unterminated_tail = !text.is_empty() && !text.ends_with('\n');
    newlines.saturating_add(u64::from(has_unterminated_tail))
}

/// The lines of `text`, each with its terminator; a final line without one
/// is its own line.
fn lines_of(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// A host count as `u64`. Every target Rust supports has a pointer width of
/// at most 64 bits, so copying the little-endian bytes widens exactly.
fn widen(count: usize) -> u64 {
    let mut widened = [0_u8; std::mem::size_of::<u64>()];
    for (slot, byte) in widened.iter_mut().zip(count.to_le_bytes()) {
        *slot = byte;
    }
    u64::from_le_bytes(widened)
}

/// Identify each distinct line across the three texts with a `u32`, so the
/// alignment compares small identities instead of whole lines. [`oversized`]
/// bounds each text by [`IDENTITY_LINE_LIMIT`], so the three together never
/// reach `u32::MAX` and the identity counter never saturates.
fn intern<'text>(texts: [&[&'text str]; 3]) -> [Vec<u32>; 3] {
    // At most one identity per line of the three texts.
    let mut ids: std::collections::HashMap<&'text str, u32> =
        std::collections::HashMap::with_capacity(
            texts
                .iter()
                .map(|lines| lines.len())
                .fold(0_usize, usize::saturating_add),
        );
    let mut interned: [Vec<u32>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let mut next_id: u32 = 0;
    for (lines, slot) in texts.into_iter().zip(interned.iter_mut()) {
        slot.reserve(lines.len());
        for line in lines {
            if let Some(id) = ids.get(*line) {
                slot.push(*id);
                continue;
            }
            ids.insert(*line, next_id);
            slot.push(next_id);
            next_id = next_id.saturating_add(1);
        }
        debug_assert_eq!(slot.len(), lines.len());
    }
    debug_assert!(next_id < IDENTITY_LINE_LIMIT.saturating_mul(3));
    interned
}

/// One side's remaining alignment work and the bound it started from.
#[derive(Clone, Copy)]
struct WorkBudget {
    /// Units of alignment work still available.
    remaining_steps: u64,
    /// The [`Limits::max_steps`] bound the budget started from.
    max_steps: u64,
    /// The side a refusal names.
    side: Side,
}

impl WorkBudget {
    /// The whole work budget of one side's alignment.
    fn new(limits: Limits, side: Side) -> Self {
        Self {
            remaining_steps: limits.max_steps,
            max_steps: limits.max_steps,
            side,
        }
    }

    /// Refuse before `units` of work would exhaust the budget.
    fn charge(self, units: u64) -> Result<Self, Refusal> {
        let remaining_steps = self
            .remaining_steps
            .checked_sub(units)
            .ok_or_else(|| self.steps_refusal())?;
        Ok(Self {
            remaining_steps,
            ..self
        })
    }

    /// The budget left after `spent` comparisons, which never exceed it.
    fn debit(self, spent: u64) -> Self {
        Self {
            remaining_steps: self.remaining_steps.saturating_sub(spent),
            ..self
        }
    }

    /// The refusal this budget's bound produces.
    fn steps_refusal(self) -> Refusal {
        Refusal::TooManySteps {
            side: self.side,
            max_steps: self.max_steps,
        }
    }
}

/// The furthest-reaching positions of one Myers round: entry `k + d` holds
/// the base index reached on diagonal `k` after `d` edits.
type Round = Vec<u32>;

/// The edit graph from `base` (across) to `other` (down), over interned
/// line identities, with the bounds and side its refusals name.
#[derive(Clone, Copy)]
struct Grid<'lines> {
    base: &'lines [u32],
    other: &'lines [u32],
    limits: Limits,
    side: Side,
}

/// A point of the edit graph: `x` lines of `base` and `y` lines of `other`
/// consumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Point {
    x: usize,
    y: usize,
}

impl Grid<'_> {
    /// The refusal an over-long edit script produces.
    fn edits_refusal(self) -> Refusal {
        Refusal::TooManyEdits {
            side: self.side,
            max_edits: self.limits.max_edits,
        }
    }

    /// How many leading `pairs` hold equal lines. Each comparison is charged
    /// one unit of `budget` before it is made, so an exhausted budget stops
    /// the scan with [`Refusal::TooManySteps`] instead of comparing.
    fn common_run<'ids>(
        self,
        pairs: impl Iterator<Item = (&'ids u32, &'ids u32)>,
        budget: WorkBudget,
    ) -> Result<(usize, WorkBudget), Refusal> {
        let mut run: usize = 0;
        let mut budget = budget;
        for (left, right) in pairs {
            budget = budget.charge(1)?;
            if left != right {
                break;
            }
            run = run.checked_add(1).ok_or_else(|| budget.steps_refusal())?;
        }
        Ok((run, budget))
    }

    /// The kept line pairs of a shortest edit script from `base` to
    /// `other`, in order. When either side is empty there is nothing to
    /// align: the script removes or inserts every line, and only the edit
    /// bound applies. `budget` is what the prefix and suffix scans left of
    /// the side's work budget.
    fn myers(self, budget: WorkBudget) -> Result<Vec<Point>, Refusal> {
        if self.base.len().min(self.other.len()) == 0 {
            let edits = self
                .base
                .len()
                .checked_add(self.other.len())
                .ok_or_else(|| self.edits_refusal())?;
            let edit_count = u64::try_from(edits).map_err(|_| self.edits_refusal())?;
            return if edit_count > self.limits.max_edits {
                Err(self.edits_refusal())
            } else {
                Ok(Vec::new())
            };
        }
        let rounds = self.forward_rounds(budget)?;
        self.backtrack(&rounds).ok_or_else(|| self.edits_refusal())
    }

    /// The Myers rounds up to the one that reaches the end. Before a round
    /// is allocated its diagonals are charged against the work budget, and
    /// the round's comparisons are charged as they are made, so the
    /// remaining budget of [`Limits::max_steps`] bounds every round,
    /// comparison and table entry.
    fn forward_rounds(self, budget: WorkBudget) -> Result<Vec<Round>, Refusal> {
        let total = self
            .base
            .len()
            .checked_add(self.other.len())
            .ok_or_else(|| self.edits_refusal())?;
        // Round `edits` visits `edits + 1` diagonals, so one round per edit
        // count is the whole sweep.
        let rounds_bound = total.saturating_add(1);
        let mut rounds: Vec<Round> = Vec::new();
        let mut budget = budget;
        for edits in 0..=total {
            debug_assert_eq!(rounds.len(), edits);
            let edit_count = u64::try_from(edits).map_err(|_| self.edits_refusal())?;
            if edit_count > self.limits.max_edits {
                return Err(self.edits_refusal());
            }
            budget = budget.charge(edit_count.saturating_add(1))?;
            let (round, spent, is_exhausted) = self.next_round(rounds.last(), edits, budget)?;
            if is_exhausted {
                return Err(budget.steps_refusal());
            }
            budget = budget.debit(spent);
            let is_finished = self.reaches_end(&round, edits);
            if rounds.len() >= rounds_bound {
                return Err(self.edits_refusal());
            }
            rounds.push(round);
            debug_assert!(rounds.len() <= rounds_bound);
            if is_finished {
                return Ok(rounds);
            }
        }
        Err(self.edits_refusal())
    }

    /// One round's furthest positions and the comparisons it spent. The
    /// last flag reports that the budget ran out before a comparison the
    /// round needed; that comparison is not made.
    fn next_round(
        self,
        previous: Option<&Round>,
        edits: usize,
        budget: WorkBudget,
    ) -> Result<(Round, u64, bool), Refusal> {
        let span = isize::try_from(edits).map_err(|_| self.edits_refusal())?;
        let slot_count = edits
            .checked_mul(2)
            .and_then(|slots| slots.checked_add(1))
            .ok_or_else(|| self.edits_refusal())?;
        let mut round = Vec::with_capacity(slot_count);
        let mut steps = 0u64;
        for k in (-span..=span).step_by(2) {
            let mut x = start_of(previous, edits, k).ok_or_else(|| self.edits_refusal())?;
            let mut y = isize::try_from(x)
                .ok()
                .and_then(|position| position.checked_sub(k))
                .and_then(|row| usize::try_from(row).ok());
            while let Some(row) = y {
                if x >= self.base.len() || row >= self.other.len() {
                    break;
                }
                if steps >= budget.remaining_steps {
                    return Ok((round, steps, true));
                }
                steps = steps.saturating_add(1);
                if self.base[x] != self.other[row] {
                    break;
                }
                x = x.saturating_add(1);
                y = Some(row.saturating_add(1));
            }
            round.push(u32::try_from(x).map_err(|_| self.edits_refusal())?);
            if k < span {
                // Odd diagonals of this round are never read; keep the slot
                // so entry `k + d` stays addressable.
                round.push(0);
            }
        }
        debug_assert_eq!(round.len(), slot_count);
        debug_assert!(steps <= budget.remaining_steps);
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
        debug_assert!(!rounds.is_empty());
        let mut kept: Vec<Point> = Vec::with_capacity(self.base.len().min(self.other.len()));
        let mut at = Point {
            x: self.base.len(),
            y: self.other.len(),
        };
        for edits in (0..rounds.len()).rev() {
            let start = if edits == 0 {
                Point { x: 0, y: 0 }
            } else {
                step_origin(rounds.get(edits.checked_sub(1)?)?, edits, at)?
            };
            debug_assert!(start.x <= at.x);
            debug_assert!(start.y <= at.y);
            while at.x > start.x && at.y > start.y {
                let x = at.x.checked_sub(1)?;
                let y = at.y.checked_sub(1)?;
                at = Point { x, y };
                kept.push(at);
            }
            at = start;
        }
        kept.reverse();
        Some(kept)
    }
}

/// For each ancestor line, the line of `other` the shortest edit script
/// keeps it as, or `None` when `other` removed it.
fn matching(
    base: &[u32],
    other: &[u32],
    side: Side,
    limits: Limits,
) -> Result<Vec<Option<usize>>, Refusal> {
    let grid = Grid {
        base,
        other,
        limits,
        side,
    };
    let budget = WorkBudget::new(limits, side);
    let (prefix, budget) = grid.common_run(base.iter().zip(other), budget)?;
    debug_assert!(prefix <= base.len().min(other.len()));
    let (suffix, budget) = grid.common_run(
        base[prefix..]
            .iter()
            .rev()
            .zip(other[prefix..].iter().rev()),
        budget,
    )?;
    debug_assert!(prefix.saturating_add(suffix) <= base.len().min(other.len()));
    let trailing_base = base.len().saturating_sub(suffix);
    let trailing_other = other.len().saturating_sub(suffix);
    let middle = Grid {
        base: &base[prefix..trailing_base],
        other: &other[prefix..trailing_other],
        limits,
        side,
    };
    let mut map: Vec<Option<usize>> = vec![None; base.len()];
    for (index, slot) in map.iter_mut().enumerate().take(prefix) {
        *slot = Some(index);
    }
    for (slot, offset) in map[trailing_base..].iter_mut().zip(0..suffix) {
        *slot = Some(trailing_other.saturating_add(offset));
    }
    for point in middle.myers(budget)? {
        map[prefix.saturating_add(point.x)] = Some(prefix.saturating_add(point.y));
    }
    Ok(map)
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
    let is_down = k == -span || (k != span && read(k - 1)? < read(k + 1)?);
    let origin_k = if is_down { k + 1 } else { k - 1 };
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
    let mut units: Vec<Unit> = Vec::with_capacity(map.len().saturating_add(1));
    let mut base = 0usize;
    let mut side = 0usize;
    for (index, mapped) in map.iter().enumerate() {
        let Some(position) = *mapped else {
            continue;
        };
        debug_assert!(base <= index);
        debug_assert!(side <= position);
        if index > base || position > side {
            units.push(Unit {
                base_start: base,
                base_end: index,
                side_start: side,
                side_end: position,
            });
        }
        base = index.saturating_add(1);
        side = position.saturating_add(1);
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
    debug_assert_eq!(ours_shared.len(), ours.len());
    debug_assert_eq!(theirs_shared.len(), theirs.len());
    let mut at = 0usize;
    for (index, unit) in ours.iter().enumerate() {
        while at < theirs.len() && theirs[at].base_start < unit.base_start {
            at = at.saturating_add(1);
        }
        let Some(other) = theirs.get(at) else {
            break;
        };
        let is_same = other.base_start == unit.base_start
            && other.base_end == unit.base_end
            && texts.ours[unit.side_start..unit.side_end]
                == texts.theirs[other.side_start..other.side_end];
        if is_same {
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

/// Whether `unit` joins a conflict group spanning `span`. Non-empty ranges
/// join when they intersect; an insertion joins only when its offset is
/// strictly inside the group; insertions at one offset join each other.
fn joins(span: std::ops::Range<usize>, unit: Unit) -> bool {
    if !unit.insertion() {
        return unit.base_start < span.end;
    }
    if span.is_empty() {
        return unit.base_start == span.start;
    }
    span.start < unit.base_start && unit.base_start < span.end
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
    let mut groups: Vec<Group> = Vec::with_capacity(ours.len().saturating_add(theirs.len()));
    let (mut oi, mut ti) = (0usize, 0usize);
    loop {
        debug_assert!(oi <= ours.len());
        debug_assert!(ti <= theirs.len());
        while oi < ours.len() && ours_shared[oi] {
            oi = oi.saturating_add(1);
        }
        while ti < theirs.len() && theirs_shared[ti] {
            ti = ti.saturating_add(1);
        }
        let (unit, is_theirs, index) = match (ours.get(oi), theirs.get(ti)) {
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
        if is_theirs {
            ti = ti.saturating_add(1);
        } else {
            oi = oi.saturating_add(1);
        }
        match groups.last_mut() {
            Some(group) if joins(group.lo..group.hi, unit) => {
                group.hi = group.hi.max(unit.base_end);
                if is_theirs {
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
                if is_theirs {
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
fn conflict_marks(groups: &[Group], ours: &[Unit], theirs: &[Unit]) -> (Vec<bool>, Vec<bool>) {
    let mut ours_marked = vec![false; ours.len()];
    let mut theirs_marked = vec![false; theirs.len()];
    for group in groups {
        let is_conflict = !group.ours.is_empty() && !group.theirs.is_empty();
        for index in &group.ours {
            ours_marked[*index] = is_conflict;
        }
        for index in &group.theirs {
            theirs_marked[*index] = is_conflict;
        }
    }
    (ours_marked, theirs_marked)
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
    let (Some(first), Some(last)) = (chosen.first(), chosen.last()) else {
        return span.clone();
    };
    let (Some(first), Some(last)) = (units.get(*first), units.get(*last)) else {
        return span.clone();
    };
    let start = first
        .side_start
        .saturating_sub(first.base_start.saturating_sub(span.start));
    let end = last
        .side_end
        .saturating_add(span.end.saturating_sub(last.base_end));
    start..end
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
fn render(texts: &Texts<'_, '_>, alignment: &Alignment) -> Outcome {
    let ours = units(&alignment.ours, texts.ours.len());
    let theirs = units(&alignment.theirs, texts.theirs.len());
    let (ours_shared, theirs_shared) = shared(texts, &ours, &theirs);
    let groups = groups(&ours, &theirs, &ours_shared, &theirs_shared);
    let clusters = clusters(&ours, &theirs, &groups);
    let (ours_marked, theirs_marked) = conflict_marks(&groups, &ours, &theirs);
    let ours_clean = clean_units(&ours, &ours_marked);
    let theirs_clean = clean_units(&theirs, &theirs_marked);
    let ending = line_ending(texts);
    let mut merged = String::new();
    let mut conflicts: Vec<ConflictHunk> = Vec::with_capacity(clusters.len());
    let mut hunks = 0u64;
    let mut at = 0usize;
    for cluster in &clusters {
        debug_assert!(at <= cluster.base.start);
        let (text, applied) = clean_part(texts, &ours_clean, &theirs_clean, at..cluster.base.start);
        merged.push_str(&text);
        hunks = hunks.saturating_add(applied);
        let (preview, hunk) = render_cluster(texts, cluster, ending);
        merged.push_str(&preview);
        conflicts.push(hunk);
        at = cluster.base.end;
    }
    debug_assert!(at <= texts.base.len());
    let (text, applied) = clean_part(texts, &ours_clean, &theirs_clean, at..texts.base.len());
    merged.push_str(&text);
    hunks = hunks.saturating_add(applied);
    if conflicts.is_empty() {
        Outcome::Clean {
            merged,
            hunks_applied: hunks,
        }
    } else {
        Outcome::Conflict {
            merged_preview: merged,
            conflicts,
        }
    }
}

/// The clean units of one side: every unit outside a conflict cluster.
fn clean_units(units: &[Unit], marked: &[bool]) -> Vec<Unit> {
    units
        .iter()
        .zip(marked)
        .filter(|(_, marked)| !**marked)
        .map(|(unit, _)| *unit)
        .collect()
}

/// Where the unit sweep stands: the next unit of each side and the ancestor
/// line both are positioned before.
#[derive(Clone, Copy)]
struct Cursors {
    ours: usize,
    theirs: usize,
    at: usize,
}

/// One `take_insertions` call's text, hunk count and advanced cursors.
struct Taken {
    text: String,
    hunks: u64,
    cursors: Cursors,
}

/// The insertions either side makes at the cursor's ancestor offset, shared
/// insertions once.
fn take_insertions(
    texts: &Texts<'_, '_>,
    ours: &[Unit],
    theirs: &[Unit],
    cursors: Cursors,
) -> Taken {
    debug_assert!(cursors.ours <= ours.len());
    debug_assert!(cursors.theirs <= theirs.len());
    let ours_unit = ours
        .get(cursors.ours)
        .copied()
        .filter(|unit| unit.base_start == cursors.at && unit.insertion());
    let theirs_unit = theirs
        .get(cursors.theirs)
        .copied()
        .filter(|unit| unit.base_start == cursors.at && unit.insertion());
    match (ours_unit, theirs_unit) {
        (Some(unit), Some(other)) => {
            // Only identical insertions stay out of a conflict cluster, so
            // the two texts are the same and one copy is written.
            debug_assert_eq!(
                texts.ours[unit.side_start..unit.side_end],
                texts.theirs[other.side_start..other.side_end]
            );
            Taken {
                text: line_text(texts.ours, unit),
                hunks: 1,
                cursors: Cursors {
                    ours: cursors.ours.saturating_add(1),
                    theirs: cursors.theirs.saturating_add(1),
                    at: cursors.at,
                },
            }
        }
        (Some(unit), None) => Taken {
            text: line_text(texts.ours, unit),
            hunks: 1,
            cursors: Cursors {
                ours: cursors.ours.saturating_add(1),
                ..cursors
            },
        },
        (None, Some(unit)) => Taken {
            text: line_text(texts.theirs, unit),
            hunks: 1,
            cursors: Cursors {
                theirs: cursors.theirs.saturating_add(1),
                ..cursors
            },
        },
        (None, None) => Taken {
            text: String::new(),
            hunks: 0,
            cursors,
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
    debug_assert!(span.start <= span.end);
    let mut out = String::new();
    let mut hunks = 0u64;
    let mut cursors = Cursors {
        ours: ours.partition_point(|unit| unit.base_start < span.start),
        theirs: theirs.partition_point(|unit| unit.base_start < span.start),
        at: span.start,
    };
    while cursors.at < span.end {
        let taken = take_insertions(texts, ours, theirs, cursors);
        out.push_str(&taken.text);
        hunks = hunks.saturating_add(taken.hunks);
        cursors = taken.cursors;
        let ours_unit = ours
            .get(cursors.ours)
            .copied()
            .filter(|unit| unit.base_start == cursors.at);
        let theirs_unit = theirs
            .get(cursors.theirs)
            .copied()
            .filter(|unit| unit.base_start == cursors.at);
        match (ours_unit, theirs_unit) {
            (Some(unit), Some(_)) => {
                out.push_str(&line_text(texts.ours, unit));
                hunks = hunks.saturating_add(1);
                cursors = Cursors {
                    ours: cursors.ours.saturating_add(1),
                    theirs: cursors.theirs.saturating_add(1),
                    at: unit.base_end,
                };
            }
            (Some(unit), None) => {
                out.push_str(&line_text(texts.ours, unit));
                hunks = hunks.saturating_add(1);
                cursors = Cursors {
                    ours: cursors.ours.saturating_add(1),
                    at: unit.base_end,
                    ..cursors
                };
            }
            (None, Some(unit)) => {
                out.push_str(&line_text(texts.theirs, unit));
                hunks = hunks.saturating_add(1);
                cursors = Cursors {
                    theirs: cursors.theirs.saturating_add(1),
                    at: unit.base_end,
                    ..cursors
                };
            }
            (None, None) => {
                out.push_str(texts.base[cursors.at]);
                cursors = Cursors {
                    at: cursors.at.saturating_add(1),
                    ..cursors
                };
            }
        }
    }
    let taken = take_insertions(texts, ours, theirs, cursors);
    out.push_str(&taken.text);
    hunks = hunks.saturating_add(taken.hunks);
    debug_assert!(cursors.at >= span.end);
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
