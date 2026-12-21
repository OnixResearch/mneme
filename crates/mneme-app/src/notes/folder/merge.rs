//! Three-way Merkle-ancestor merge helpers for folder-vault sync conflicts.
//!
//! When a file-sync tool leaves a conflict copy beside a committed note, this
//! module looks up the note's immediate prior committed source revision in
//! `mneme-store` history while strictly enforcing active erasure, forgetting,
//! pruning, and withdrawal barriers. If a retained, non-forgotten ancestor
//! exists and both sides diverged from it, [`mneme_notes::vault::sync::merge::three_way`]
//! merges non-overlapping edits cleanly or surfaces structured hunk-level
//! conflicts for review.

/// Provenance tag recorded when a folder conflict auto-merges cleanly.
pub const THREE_WAY_PROVENANCE: &str = "three-way-merged";

/// Maximum prior document revisions scanned when searching for a distinct
/// ancestor source pin.
const MAX_ANCESTOR_REVISIONS: usize = 16;

/// Maximum history pages fetched for one source record when resolving an
/// ancestor pin.
const MAX_SOURCE_HISTORY_PAGES: usize = 8;

/// Maximum source revision entries loaded when resolving one ancestor pin.
const MAX_SOURCE_HISTORY_ENTRIES: usize = 128;

/// A conflict copy that merged cleanly against its shared committed ancestor
/// without leaving a conflict file behind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoMerged {
    /// Logical path of the merged note.
    pub path: String,
    /// Conflict copy path that was consumed after atomic commit.
    pub copy: String,
    /// Document identity of the merged note.
    pub document: mneme_core::RecordId,
    /// Committed workspace revision that supplied the shared ancestor.
    pub ancestor_revision: mneme_core::WorkspaceRevisionId,
    /// New workspace revision that committed the merged text.
    pub merged_revision: mneme_core::WorkspaceRevisionId,
    /// Number of non-overlapping change hunks applied by `three_way`.
    pub hunks_applied: u64,
    /// Provenance marker (`"three-way-merged"`).
    pub provenance: &'static str,
}

/// One structured overlapping conflict hunk from a three-way merge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkConflict {
    /// Zero-based index of this hunk in ancestor order.
    pub index: u32,
    /// First ancestor line of the conflicting span, zero-based.
    pub ancestor_line_start: u64,
    /// Ancestor line just past the conflicting span, zero-based.
    pub ancestor_line_end: u64,
    /// Ancestor lines in this span.
    pub ancestor_lines: Vec<String>,
    /// Local (this device's) lines in this span.
    pub local_lines: Vec<String>,
    /// Remote (conflict copy's) lines in this span.
    pub remote_lines: Vec<String>,
    /// Exact byte start of this hunk's marker block inside [`ThreeWayConflict::merged_preview`].
    pub preview_byte_start: u64,
    /// Exact byte end of this hunk's marker block inside [`ThreeWayConflict::merged_preview`].
    pub preview_byte_end: u64,
}

/// Per-hunk resolution choice for structured three-way conflict review.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum HunkChoice {
    /// Keep this device's lines for this hunk.
    KeepLocal,
    /// Take the remote conflict copy's lines for this hunk.
    KeepRemote,
    /// Keep local lines followed by remote lines for this hunk.
    KeepBoth,
    /// Replace this hunk with explicit custom merged text.
    Custom(String),
}

/// Structured three-way merge state attached to a conflict that has true
/// overlapping hunks against a retained, non-forgotten ancestor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreeWayConflict {
    /// Committed workspace revision that supplied the shared ancestor.
    pub ancestor_revision: mneme_core::WorkspaceRevisionId,
    /// Content digest of the shared ancestor text.
    pub ancestor_digest: mneme_core::ContentDigest,
    /// Preview text containing diff3 conflict blocks for overlapping regions
    /// and cleanly merged text everywhere else.
    pub merged_preview: String,
    /// Structured overlapping hunks in ancestor order.
    pub hunks: Vec<HunkConflict>,
}

impl ThreeWayConflict {
    /// Resolve every overlapping hunk in [`Self::merged_preview`] according to
    /// `choices` (one choice per hunk in ancestor order), slicing at the exact
    /// recorded byte spans and preserving all cleanly merged non-overlapping
    /// regions byte-for-byte.
    pub fn resolve_hunks(&self, choices: &[HunkChoice]) -> Result<String, String> {
        if choices.len() != self.hunks.len() {
            return Err(format!(
                "expected {} hunk choice(s), received {}",
                self.hunks.len(),
                choices.len()
            ));
        }
        let ending = detect_marker_ending(&self.merged_preview);
        let preview_len = self.merged_preview.len();
        let mut output = String::with_capacity(preview_len);
        let mut cursor = 0usize;
        for (hunk, choice) in self.hunks.iter().zip(choices) {
            let start = usize::try_from(hunk.preview_byte_start).map_err(|_| {
                format!(
                    "hunk {} byte start overflows host address space",
                    hunk.index
                )
            })?;
            let end = usize::try_from(hunk.preview_byte_end).map_err(|_| {
                format!("hunk {} byte end overflows host address space", hunk.index)
            })?;
            if start < cursor
                || start > end
                || end > preview_len
                || !self.merged_preview.is_char_boundary(start)
                || !self.merged_preview.is_char_boundary(end)
            {
                return Err(format!(
                    "hunk {} byte span {start}..{end} is invalid for merge preview",
                    hunk.index
                ));
            }
            let expected_block = render_expected_block(hunk, ending);
            if self.merged_preview[start..end] != expected_block {
                return Err(format!(
                    "hunk {} marker span did not match expected conflict block",
                    hunk.index
                ));
            }
            output.push_str(&self.merged_preview[cursor..start]);
            let has_tail = end < preview_len;
            append_hunk_choice(&mut output, hunk, choice, ending, has_tail);
            cursor = end;
        }
        output.push_str(&self.merged_preview[cursor..]);
        Ok(output)
    }
}

/// Why a conflict fell back to two-way review instead of producing a three-way
/// merge or structured three-way hunks.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum MergeFallback {
    /// The note has no prior committed source revision in workspace history.
    NoPriorAncestor,
    /// The prior ancestor revision was forgotten, erased, pruned, or withheld
    /// by active retention barriers — fail closed to two-way conflict review.
    AncestorForgottenOrErased,
    /// The three-way merge engine refused the inputs due to size or work bounds.
    MergeRefused(String),
    /// The conflict could not auto-merge safely (non-concurrent edits or
    /// unsaved local drafts).
    NotConcurrent(String),
}

/// A retained, non-forgotten shared ancestor recovered from workspace history.
pub(super) struct Ancestor {
    pub(super) revision: mneme_core::WorkspaceRevisionId,
    pub(super) digest: mneme_core::ContentDigest,
    pub(super) text: String,
}

/// Result of searching workspace history for a note's shared committed ancestor.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum AncestorLookup {
    Found(Ancestor),
    NoPriorRevision,
    ForgottenOrErased,
}

/// Maximum candidate line-boundary positions recorded when disambiguating
/// duplicate diff3 prose in one merge preview.
const MAX_SPAN_CANDIDATES: usize = 64;

/// Lossless host-width `usize` to `u64` widening without fallible conversion.
fn widen_usize(value: usize) -> u64 {
    let mut bytes = [0_u8; std::mem::size_of::<u64>()];
    for (slot, byte) in bytes.iter_mut().zip(value.to_le_bytes()) {
        *slot = byte;
    }
    u64::from_le_bytes(bytes)
}

/// Convert raw `mneme_notes::vault::sync::merge::ConflictHunk` items into
/// indexed [`HunkConflict`] entries with exact line-boundary byte spans inside
/// `merged_preview`.
///
/// When literal diff3-shaped prose appears earlier in the note, surrounding
/// ancestor context lines disambiguate the real conflict block from prose.
pub(super) fn into_hunk_conflicts(
    ancestor_text: &str,
    merged_preview: &str,
    raw: Vec<mneme_notes::vault::sync::merge::ConflictHunk>,
) -> Vec<HunkConflict> {
    let ending = detect_marker_ending(merged_preview);
    let ancestor_lines: Vec<&str> = ancestor_text.split_inclusive('\n').collect();
    let mut hunks = Vec::with_capacity(raw.len());
    let mut cursor = 0usize;
    let mut index = 0u32;
    for hunk in raw {
        let mut entry = HunkConflict {
            index,
            ancestor_line_start: hunk.base_line_start,
            ancestor_line_end: hunk.base_line_end,
            ancestor_lines: hunk.base_lines,
            local_lines: hunk.ours_lines,
            remote_lines: hunk.theirs_lines,
            preview_byte_start: 0,
            preview_byte_end: 0,
        };
        let block = render_expected_block(&entry, ending);
        let (start, end) = locate_hunk_span(
            merged_preview,
            cursor,
            &block,
            &ancestor_lines,
            hunk.base_line_start,
            hunk.base_line_end,
        );
        entry.preview_byte_start = widen_usize(start);
        entry.preview_byte_end = widen_usize(end);
        cursor = end;
        hunks.push(entry);
        index = index.saturating_add(1);
    }
    hunks
}

/// Find the line-boundary `(start, end)` byte span of `block` in
/// `merged_preview[cursor..]`, disambiguating duplicate prose occurrences
/// using immediate ancestor context lines before and after the hunk.
fn locate_hunk_span(
    merged_preview: &str,
    cursor: usize,
    block: &str,
    ancestor_lines: &[&str],
    base_start: u64,
    base_end: u64,
) -> (usize, usize) {
    let mut candidates = Vec::with_capacity(MAX_SPAN_CANDIDATES);
    let mut search_from = cursor;
    while candidates.len() < MAX_SPAN_CANDIDATES
        && let Some(remaining) = merged_preview.get(search_from..)
    {
        let Some(rel) = remaining.find(block) else {
            break;
        };
        let abs = search_from.saturating_add(rel);
        let at_line_start =
            abs == 0 || merged_preview.as_bytes().get(abs.saturating_sub(1)) == Some(&b'\n');
        if at_line_start {
            candidates.push(abs);
        }
        search_from = abs.saturating_add(1);
        while search_from < merged_preview.len() && !merged_preview.is_char_boundary(search_from) {
            search_from = search_from.saturating_add(1);
        }
    }
    let Some(&first_pos) = candidates.first() else {
        return (cursor, cursor);
    };
    let chosen = if candidates.len() == 1 {
        first_pos
    } else {
        let prev_ctx = usize::try_from(base_start)
            .ok()
            .and_then(|start| start.checked_sub(1))
            .and_then(|idx| ancestor_lines.get(idx).copied());
        let next_ctx = usize::try_from(base_end)
            .ok()
            .and_then(|idx| ancestor_lines.get(idx).copied());
        let mut best_pos = first_pos;
        let mut best_score = 0u8;
        for &pos in &candidates {
            let end = pos.saturating_add(block.len());
            let mut score = 0u8;
            if let Some(prev) = prev_ctx
                && merged_preview
                    .get(..pos)
                    .is_some_and(|before| before.ends_with(prev))
            {
                score = score.saturating_add(2);
            }
            if let Some(next) = next_ctx
                && merged_preview
                    .get(end..)
                    .is_some_and(|after| after.starts_with(next))
            {
                score = score.saturating_add(2);
            }
            if score >= best_score {
                best_score = score;
                best_pos = pos;
            }
        }
        best_pos
    };
    (chosen, chosen.saturating_add(block.len()))
}

/// Human-readable description of a three-way merge refusal.
pub(super) fn describe_refusal(refusal: mneme_notes::vault::sync::merge::Refusal) -> String {
    match refusal {
        mneme_notes::vault::sync::merge::Refusal::TooManyBytes {
            side, max_bytes, ..
        } => format!("{side:?} text exceeds {max_bytes}-byte merge bound"),
        mneme_notes::vault::sync::merge::Refusal::TooManyLines {
            side, max_lines, ..
        } => format!("{side:?} text exceeds {max_lines}-line merge bound"),
        mneme_notes::vault::sync::merge::Refusal::TooManyEdits { side, max_edits } => {
            format!("{side:?} exceeds {max_edits} edited lines for three-way merge")
        }
        mneme_notes::vault::sync::merge::Refusal::TooManySteps { side, max_steps } => {
            format!("{side:?} exceeded {max_steps} alignment steps for three-way merge")
        }
    }
}

/// Locate the immediate prior committed source revision of `current` in
/// `mneme-store` history while strictly enforcing current erasure, forgetting,
/// pruning, and withdrawal barriers.
///
/// If the ancestor revision (or its source) was forgotten, erased, pruned, or
/// withdrawn, this returns [`AncestorLookup::ForgottenOrErased`] so callers
/// fail closed to two-way conflict review and NEVER resurrect forgotten bytes.
pub(super) fn find_shared_ancestor(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    reads: &mneme_doc::DocumentReads,
    current: &mneme_doc::DocumentView,
) -> Result<AncestorLookup, crate::model::UiError> {
    let snapshot = reads.snapshot();
    let suppressions = workspace.active_suppressions()?;
    if is_record_suppressed(
        &suppressions,
        current.record.record_id,
        Some(current.record.revision_id),
    ) || is_record_suppressed(
        &suppressions,
        current.source.source,
        Some(current.source.revision),
    ) {
        return Ok(AncestorLookup::ForgottenOrErased);
    }

    let mut before = snapshot.sequence.checked_add(1);
    let mut inspected = 0usize;
    while inspected < MAX_ANCESTOR_REVISIONS {
        let page = workspace.record_revision_commits(current.record.record_id, before)?;
        if page.entries.is_empty() {
            break;
        }
        for entry in page.entries {
            if entry.commit.sequence > snapshot.sequence
                || entry.record.revision_id == current.record.revision_id
            {
                continue;
            }
            inspected = inspected.saturating_add(1);
            if inspected > MAX_ANCESTOR_REVISIONS {
                return Ok(AncestorLookup::NoPriorRevision);
            }
            if &entry.record.scope != scope {
                return Err(crate::model::UiError::Denied);
            }
            if is_record_suppressed(
                &suppressions,
                entry.record.record_id,
                Some(entry.record.revision_id),
            ) {
                return Ok(AncestorLookup::ForgottenOrErased);
            }
            let prior = mneme_doc::DocumentView::parse(entry.record.clone())?;
            if is_record_suppressed(
                &suppressions,
                prior.source.source,
                Some(prior.source.revision),
            ) {
                return Ok(AncestorLookup::ForgottenOrErased);
            }
            if prior.source == current.source {
                continue;
            }
            return load_retained_ancestor(
                workspace,
                scope,
                snapshot,
                suppressions,
                prior.source,
                entry.commit.revision,
                entry.commit.sequence,
            );
        }
        if !page.has_more || page.next_before_sequence.is_none() {
            break;
        }
        before = page.next_before_sequence;
    }

    Ok(AncestorLookup::NoPriorRevision)
}

fn load_retained_ancestor(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    snapshot: &mneme_store::Snapshot,
    suppressions: Vec<mneme_store::RetentionSuppression>,
    pin: mneme_doc::SourcePin,
    ancestor_revision: mneme_core::WorkspaceRevisionId,
    pin_sequence: u64,
) -> Result<AncestorLookup, crate::model::UiError> {
    let mut history_entries = Vec::with_capacity(MAX_SOURCE_HISTORY_ENTRIES);
    let mut sequence_entries = Vec::with_capacity(MAX_SOURCE_HISTORY_ENTRIES.saturating_add(1));
    sequence_entries.push((snapshot.revision, snapshot.sequence));
    let mut before = pin_sequence.checked_add(1);
    for _ in 0..MAX_SOURCE_HISTORY_PAGES {
        let source_page = workspace.record_revision_commits(pin.source, before)?;
        if source_page.entries.is_empty() {
            break;
        }
        let mut found_pin = false;
        for entry in source_page.entries {
            if entry.commit.sequence <= pin_sequence {
                if history_entries.len() >= MAX_SOURCE_HISTORY_ENTRIES {
                    break;
                }
                if entry.record.revision_id == pin.revision {
                    found_pin = true;
                }
                sequence_entries.push((entry.commit.revision, entry.commit.sequence));
                history_entries.push((
                    (entry.record.record_id, entry.record.revision_id),
                    entry.record,
                ));
            }
        }
        if found_pin
            || history_entries.len() >= MAX_SOURCE_HISTORY_ENTRIES
            || !source_page.has_more
            || source_page.next_before_sequence.is_none()
        {
            break;
        }
        before = source_page.next_before_sequence;
    }

    workspace.recheck(snapshot)?;
    let view = mneme_memory::View::with_retention(
        snapshot.clone(),
        workspace.root(),
        history_entries.into_iter().collect(),
        sequence_entries.into_iter().collect(),
        suppressions,
    )
    .with_access(mneme_memory::Access::Operator);

    let source = match view.source_at(pin.source, pin.revision) {
        Ok(source) => source,
        Err(mneme_memory::EvidenceError::Missing { .. }) => {
            return Ok(AncestorLookup::ForgottenOrErased);
        }
        Err(error) => return Err(crate::model::UiError::Engine(error)),
    };
    if &source.record.scope != scope {
        return Err(crate::model::UiError::Denied);
    }
    if view.suppression_for(&source.record).is_some() {
        return Ok(AncestorLookup::ForgottenOrErased);
    }
    let bytes = match view.source_status_for(&source)? {
        mneme_memory::SourceStatus::Retained(bytes) => bytes,
        mneme_memory::SourceStatus::Pruned
        | mneme_memory::SourceStatus::Erased
        | mneme_memory::SourceStatus::Inaccessible(_) => {
            return Ok(AncestorLookup::ForgottenOrErased);
        }
        mneme_memory::SourceStatus::Corrupt(_) => {
            return Err(crate::model::UiError::State(
                "ancestor source failed its integrity check".to_owned(),
            ));
        }
    };
    if bytes.len() > mneme_notes::vault::INDEX_SOURCE_LIMIT {
        return Err(crate::model::UiError::State(
            "ancestor source exceeds the source bound".to_owned(),
        ));
    }
    let text = String::from_utf8(bytes).map_err(|_| {
        crate::model::UiError::State("ancestor source is not UTF-8 text".to_owned())
    })?;
    workspace.recheck(snapshot)?;
    let digest = mneme_core::ContentDigest::of_source_bytes(text.as_bytes());
    Ok(AncestorLookup::Found(Ancestor {
        revision: ancestor_revision,
        digest,
        text,
    }))
}

fn is_record_suppressed(
    suppressions: &[mneme_store::RetentionSuppression],
    target: mneme_core::RecordId,
    revision: Option<mneme_core::RevisionId>,
) -> bool {
    suppressions.iter().any(|suppression| {
        suppression.target == target
            && match (suppression.revision, revision) {
                (None, _) => true,
                (Some(suppressed_rev), Some(candidate_rev)) => {
                    suppressed_rev == candidate_rev
                        || suppression.mode == mneme_store::SuppressionMode::Forgotten
                }
                (Some(_), None) => suppression.mode == mneme_store::SuppressionMode::Forgotten,
            }
    })
}

fn detect_marker_ending(preview: &str) -> &'static str {
    if preview.contains("<<<<<<< ours\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn render_expected_block(hunk: &HunkConflict, ending: &str) -> String {
    let mut out = String::new();
    for (marker, lines) in [
        ("<<<<<<< ours", &hunk.local_lines),
        ("||||||| base", &hunk.ancestor_lines),
        ("=======", &hunk.remote_lines),
    ] {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(ending);
        }
        out.push_str(marker);
        out.push_str(ending);
        for line in lines {
            out.push_str(line);
        }
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(ending);
    }
    out.push_str(">>>>>>> theirs");
    out.push_str(ending);
    out
}

fn append_hunk_choice(
    output: &mut String,
    hunk: &HunkConflict,
    choice: &HunkChoice,
    ending: &str,
    has_tail: bool,
) {
    match choice {
        HunkChoice::KeepLocal => {
            for line in &hunk.local_lines {
                output.push_str(line);
            }
            if has_tail && !hunk.local_lines.is_empty() && !output.ends_with('\n') {
                output.push_str(ending);
            }
        }
        HunkChoice::KeepRemote => {
            for line in &hunk.remote_lines {
                output.push_str(line);
            }
            if has_tail && !hunk.remote_lines.is_empty() && !output.ends_with('\n') {
                output.push_str(ending);
            }
        }
        HunkChoice::KeepBoth => {
            for line in &hunk.local_lines {
                output.push_str(line);
            }
            if !hunk.local_lines.is_empty()
                && !hunk.remote_lines.is_empty()
                && !output.ends_with('\n')
            {
                output.push_str(ending);
            }
            for line in &hunk.remote_lines {
                output.push_str(line);
            }
            if has_tail
                && (!hunk.local_lines.is_empty() || !hunk.remote_lines.is_empty())
                && !output.ends_with('\n')
            {
                output.push_str(ending);
            }
        }
        HunkChoice::Custom(text) => {
            output.push_str(text);
            if has_tail && !text.is_empty() && !output.ends_with('\n') {
                output.push_str(ending);
            }
        }
    }
}
