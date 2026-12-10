//! Capability #5: Zoomable Glass Citations with Source Drift (`mneme explore peek`).
//!
//! Opens a workspace strictly read-only, resolves a durable `mneme-passage:...`
//! URI at its exact pinned historical revision, compares it against the
//! document's current HEAD revision, and computes revision drift plus a
//! compact unified line diff focused around the cited span.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mneme_core::{
    RecordEnvelope, RecordId, RevisionId, ScopeClass, ScopeId, SourcePin, WorkspaceRevisionId,
};
use mneme_desktop::model::research::passage::{Citation, MAX_SOURCE};
use mneme_doc::DocumentView;
use mneme_memory::{Access, SourceStatus, View};
use mneme_store::{NoFaults, SuppressionMode, SystemClock, Workspace, WorkspaceConfig};
use serde::Serialize;

/// Maximum DP matrix cells (`old_mid * new_mid`) before falling back to a
/// span-centered window so huge documents stay strictly bounded.
const MAX_LCS_CELLS: usize = 4_000_000;

/// Half-window size used when falling back on very large documents.
const FALLBACK_WINDOW_LINES: usize = 128;

/// Maximum unified diff lines emitted in one peek response.
const MAX_DIFF_LINES: usize = 120;

/// Maximum context lines honored from CLI input.
const MAX_CONTEXT_LINES: u32 = 32;

/// CLI arguments for `mneme explore peek`.
#[derive(Clone, Debug, clap::Args)]
pub struct PeekArgs {
    /// Workspace root directory.
    pub root: PathBuf,
    /// Scope authorized to read the cited document and source (`class:local`).
    #[arg(long, default_value = "user:default")]
    pub scope: String,
    /// Durable `mneme-passage:...` citation URI.
    pub uri: String,
    /// Number of surrounding context lines included in excerpts and diffs.
    #[arg(long, default_value_t = 2)]
    pub context_lines: u32,
}

/// Structured read-only peek report comparing a pinned citation to HEAD.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeekReport {
    pub uri: String,
    pub scope: String,
    pub document_id: String,
    pub path: Option<String>,
    pub representation: String,
    pub start: u64,
    pub end: u64,
    pub cited_revision: String,
    pub cited_workspace_revision: String,
    pub cited_source: String,
    pub cited_source_revision: String,
    pub cited_quote: String,
    pub cited_excerpt: String,
    pub current_revision: String,
    pub current_workspace_revision: String,
    pub current_head_sequence: u64,
    pub drift_revisions: u64,
    pub source_drifted: bool,
    pub cited_span_modified: bool,
    pub current_excerpt: String,
    pub diff_lines: Vec<String>,
    pub source_url: Option<String>,
    pub captured: Option<String>,
}

/// Execute `mneme explore peek` and return its JSON payload.
pub fn run_peek(args: &PeekArgs) -> Result<serde_json::Value, String> {
    let report = peek_citation(args)?;
    serde_json::to_value(&report).map_err(|err| format!("failed to serialize peek report: {err}"))
}

/// Resolve a `mneme-passage:...` URI strictly read-only and compute source drift.
pub fn peek_citation(args: &PeekArgs) -> Result<PeekReport, String> {
    let citation = Citation::from_uri(&args.uri)?;
    let scope = parse_scope_id(&args.scope)?;
    let context_lines = usize::try_from(args.context_lines.min(MAX_CONTEXT_LINES))
        .map_err(|err| format!("invalid context_lines: {err}"))?;

    let workspace = open_read_only(&args.root)?;
    let status = workspace
        .status()
        .map_err(|err| format!("failed to read workspace status: {err}"))?;
    let current = view_at(
        &workspace,
        &scope,
        status.revision,
        status.eligibility_generation,
    )?;

    let document_id = RecordId::from_hex(&citation.document).map_err(str::to_owned)?;
    let cited_doc_revision =
        RevisionId::from_hex(&citation.document_revision).map_err(str::to_owned)?;
    let cited_ws_revision =
        WorkspaceRevisionId::from_hex(&citation.workspace_revision).map_err(str::to_owned)?;

    // Enforce current scope & suppression rules before reading historical bytes.
    let current_doc_record = scoped_record(&current, document_id, &scope)?;
    let current_doc = DocumentView::parse(current_doc_record.clone())
        .map_err(|err| format!("failed to parse current document record: {err}"))?;

    let historic = view_at(
        &workspace,
        &scope,
        cited_ws_revision,
        status.eligibility_generation,
    )?;
    let historic_doc_record = scoped_record(&historic, document_id, &scope)?;
    let historic_doc = DocumentView::parse(historic_doc_record.clone())
        .map_err(|err| format!("failed to parse cited document record: {err}"))?;

    if historic_doc_record.revision_id != cited_doc_revision
        || historic_doc.source.source.to_hex() != citation.source
        || historic_doc.source.revision.to_hex() != citation.source_revision
    {
        return Err("citation is not bound to this document revision".to_owned());
    }

    let cited_source = exact_source(&current, &scope, citation.pin()?)?;
    let cited_quote = citation.checked_quote(&cited_source)?.to_owned();

    let current_source_pin = SourcePin::new(current_doc.source.source, current_doc.source.revision);
    let current_source = exact_source(&current, &scope, current_source_pin)?;

    let drift_revisions = compute_drift_revisions(
        &workspace,
        document_id,
        cited_doc_revision,
        current_doc_record.revision_id,
    )?;

    let path = current_doc
        .path
        .clone()
        .or_else(|| historic_doc.path.clone());
    let properties = mneme_notes::vault::properties::of_source(
        &cited_source,
        mneme_notes::Format::of_path(historic_doc.path.as_deref().unwrap_or("")),
    );
    let source_url = properties
        .iter()
        .find(|prop| prop.name == "source")
        .map(|prop| prop.value.clone())
        .filter(|url| mneme_notes::linking::web::is_http_url(url));
    let captured = properties
        .iter()
        .find(|prop| prop.name == "captured")
        .map(|prop| prop.value.clone());

    let span_range = citation.range()?;
    let comparison = compare_sources(&cited_source, &current_source, span_range, context_lines);

    workspace
        .recheck(current.snapshot())
        .map_err(|err| format!("workspace changed during peek: {err}"))?;
    workspace
        .recheck(historic.snapshot())
        .map_err(|err| format!("workspace changed during historical peek: {err}"))?;

    Ok(PeekReport {
        uri: citation.uri(),
        scope: scope.to_string(),
        document_id: document_id.to_hex(),
        path,
        representation: citation.representation,
        start: citation.start,
        end: citation.end,
        cited_revision: cited_doc_revision.to_hex(),
        cited_workspace_revision: cited_ws_revision.to_hex(),
        cited_source: citation.source,
        cited_source_revision: citation.source_revision,
        cited_quote,
        cited_excerpt: comparison.cited_excerpt,
        current_revision: current_doc_record.revision_id.to_hex(),
        current_workspace_revision: status.revision.to_hex(),
        current_head_sequence: status.sequence,
        drift_revisions,
        source_drifted: comparison.source_drifted,
        cited_span_modified: comparison.cited_span_modified,
        current_excerpt: comparison.current_excerpt,
        diff_lines: comparison.diff_lines,
        source_url,
        captured,
    })
}

fn open_read_only(root: &Path) -> Result<Workspace, String> {
    Workspace::open_read_only(
        root,
        WorkspaceConfig::new(Box::new(SystemClock), Box::new(NoFaults)),
    )
    .map_err(|err| format!("failed to open workspace read-only: {err}"))
}

fn parse_scope_id(text: &str) -> Result<ScopeId, String> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| "scope must be class:local".to_owned())?;
    let class = ScopeClass::parse(class).ok_or_else(|| format!("unknown scope class `{class}`"))?;
    ScopeId::new(class, local).map_err(str::to_owned)
}

fn view_at(
    workspace: &Workspace,
    scope: &ScopeId,
    revision: WorkspaceRevisionId,
    generation: u64,
) -> Result<View, String> {
    let snapshot = workspace
        .snapshot_at(revision, Some(generation))
        .map_err(|err| format!("failed to load workspace snapshot: {err}"))?;
    let context = mneme_memory::view_context(workspace, &snapshot)
        .map_err(|err| format!("failed to build memory view context: {err}"))?;
    let suppressions = workspace
        .active_suppressions()
        .map_err(|err| format!("failed to load retention suppressions: {err}"))?;
    Ok(View::with_retention(
        snapshot,
        workspace.root(),
        context.history,
        context.revision_sequences,
        suppressions,
    )
    .with_access(Access::scopes([scope.clone()])))
}

fn scoped_record<'a>(
    view: &'a View,
    id: RecordId,
    scope: &ScopeId,
) -> Result<&'a RecordEnvelope, String> {
    let record = view
        .record(id)
        .map_err(|_| format!("record {} is unavailable or denied", id.to_hex()))?;
    if record.scope != *scope
        || view
            .suppression_for(record)
            .is_some_and(|suppression| suppression.mode == SuppressionMode::Forgotten)
    {
        return Err(format!(
            "record {} is outside scope {scope} or suppressed",
            id.to_hex()
        ));
    }
    Ok(record)
}

fn exact_source(view: &View, scope: &ScopeId, pin: SourcePin) -> Result<String, String> {
    let source = view
        .source_at(pin.source(), pin.revision())
        .map_err(|_| "retained passage source is unavailable or denied".to_owned())?;
    if source.record.scope != *scope {
        return Err(format!("passage source is outside scope {scope}"));
    }
    match view
        .source_status_for(&source)
        .map_err(|err| format!("failed to inspect source status: {err}"))?
    {
        SourceStatus::Retained(bytes) if bytes.len() <= MAX_SOURCE => {
            String::from_utf8(bytes).map_err(|_| "retained source is not UTF-8".to_owned())
        }
        SourceStatus::Retained(_) => Err("retained source exceeds the 4 MiB read bound".to_owned()),
        status => Err(format!(
            "passage source unavailable: {:?}",
            status.availability()
        )),
    }
}

fn compute_drift_revisions(
    workspace: &Workspace,
    document_id: RecordId,
    cited_revision: RevisionId,
    current_revision: RevisionId,
) -> Result<u64, String> {
    if cited_revision == current_revision {
        return Ok(0);
    }
    let revisions = workspace
        .record_revisions(document_id)
        .map_err(|err| format!("failed to read document revisions: {err}"))?;
    let cited_pos = revisions
        .iter()
        .position(|env| env.revision_id == cited_revision);
    let current_pos = revisions
        .iter()
        .rposition(|env| env.revision_id == current_revision);
    match (cited_pos, current_pos) {
        (Some(cited_idx), Some(curr_idx)) if curr_idx >= cited_idx => {
            u64::try_from(curr_idx - cited_idx)
                .map_err(|err| format!("revision count overflow: {err}"))
        }
        _ => Ok(1),
    }
}

struct SourceComparison {
    source_drifted: bool,
    cited_span_modified: bool,
    cited_excerpt: String,
    current_excerpt: String,
    diff_lines: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiffOp {
    Equal(usize, usize),
    Delete(usize),
    Insert(usize),
}

fn compare_sources(
    cited_source: &str,
    current_source: &str,
    span: std::ops::Range<usize>,
    context_lines: usize,
) -> SourceComparison {
    let cited_lines: Vec<&str> = cited_source.lines().collect();
    let current_lines: Vec<&str> = current_source.lines().collect();
    let (span_start_line, span_end_line) = byte_range_to_line_range(cited_source, span);
    let cited_excerpt = slice_excerpt(&cited_lines, span_start_line, span_end_line, context_lines);

    if cited_source == current_source {
        return SourceComparison {
            source_drifted: false,
            cited_span_modified: false,
            cited_excerpt: cited_excerpt.clone(),
            current_excerpt: cited_excerpt,
            diff_lines: Vec::new(),
        };
    }

    if cited_lines == current_lines {
        return SourceComparison {
            source_drifted: true,
            cited_span_modified: false,
            cited_excerpt,
            current_excerpt: slice_excerpt(
                &current_lines,
                span_start_line,
                span_end_line,
                context_lines,
            ),
            diff_lines: vec!["\\ Line ending or trailing newline changed".to_owned()],
        };
    }

    let ops = diff_lines_bounded(&cited_lines, &current_lines, span_start_line, span_end_line);
    let cited_span_modified = is_span_modified(&ops, span_start_line, span_end_line);
    let (mapped_start, mapped_end) =
        map_old_span_to_new(&ops, span_start_line, span_end_line, current_lines.len());
    let current_excerpt = slice_excerpt(&current_lines, mapped_start, mapped_end, context_lines);
    let diff_lines = build_focused_unified_diff(
        &cited_lines,
        &current_lines,
        &ops,
        span_start_line,
        span_end_line,
        context_lines,
    );

    SourceComparison {
        source_drifted: true,
        cited_span_modified,
        cited_excerpt,
        current_excerpt,
        diff_lines,
    }
}

fn byte_range_to_line_range(source: &str, span: std::ops::Range<usize>) -> (usize, usize) {
    let start_line = source
        .get(..span.start)
        .map_or(0, |prefix| prefix.bytes().filter(|&b| b == b'\n').count());
    let inclusive_end = span.end.saturating_sub(1);
    let end_line = source.get(..inclusive_end).map_or(start_line, |prefix| {
        prefix.bytes().filter(|&b| b == b'\n').count()
    });
    (start_line, end_line.max(start_line))
}

fn slice_excerpt(lines: &[&str], start_line: usize, end_line: usize, context: usize) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let lo = start_line.saturating_sub(context).min(lines.len() - 1);
    let hi = end_line.saturating_add(context).min(lines.len() - 1);
    lines
        .get(lo..=hi)
        .map(|slice| slice.join("\n"))
        .unwrap_or_default()
}

fn diff_lines_bounded(
    old: &[&str],
    new: &[&str],
    span_start: usize,
    span_end: usize,
) -> Vec<DiffOp> {
    let prefix = old
        .iter()
        .zip(new.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let old_rem = old.len() - prefix;
    let new_rem = new.len() - prefix;
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count()
        .min(old_rem.min(new_rem));

    let old_mid_end = old.len() - suffix;
    let new_mid_end = new.len() - suffix;
    let old_mid = &old[prefix..old_mid_end];
    let new_mid = &new[prefix..new_mid_end];

    let mut ops = Vec::with_capacity(old.len().max(new.len()));
    for idx in 0..prefix {
        ops.push(DiffOp::Equal(idx, idx));
    }

    if old_mid.len().saturating_mul(new_mid.len()) <= MAX_LCS_CELLS {
        append_lcs_ops(old_mid, new_mid, prefix, prefix, &mut ops);
    } else {
        // Bounded fallback centered around the cited span so huge documents remain fast.
        let win_old_start = span_start
            .saturating_sub(FALLBACK_WINDOW_LINES)
            .clamp(prefix, old_mid_end);
        let win_old_end = span_end
            .saturating_add(FALLBACK_WINDOW_LINES + 1)
            .clamp(win_old_start, old_mid_end);
        let win_new_start = span_start
            .saturating_sub(FALLBACK_WINDOW_LINES)
            .clamp(prefix, new_mid_end);
        let win_new_end = span_end
            .saturating_add(FALLBACK_WINDOW_LINES + 1)
            .clamp(win_new_start, new_mid_end);
        for idx in prefix..win_old_start {
            ops.push(DiffOp::Delete(idx));
        }
        for idx in prefix..win_new_start {
            ops.push(DiffOp::Insert(idx));
        }
        append_lcs_ops(
            &old[win_old_start..win_old_end],
            &new[win_new_start..win_new_end],
            win_old_start,
            win_new_start,
            &mut ops,
        );
        for idx in win_old_end..old_mid_end {
            ops.push(DiffOp::Delete(idx));
        }
        for idx in win_new_end..new_mid_end {
            ops.push(DiffOp::Insert(idx));
        }
    }

    for offset in 0..suffix {
        ops.push(DiffOp::Equal(old_mid_end + offset, new_mid_end + offset));
    }
    ops
}

fn append_lcs_ops(
    old: &[&str],
    new: &[&str],
    old_base: usize,
    new_base: usize,
    out: &mut Vec<DiffOp>,
) {
    let n = old.len();
    let m = new.len();
    let cols = m + 1;
    let mut dp = vec![0_u32; (n + 1) * cols];

    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let val = if old[i] == new[j] {
                dp[(i + 1) * cols + (j + 1)].saturating_add(1)
            } else {
                dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
            };
            dp[i * cols + j] = val;
        }
    }

    let mut i = 0;
    let mut j = 0;
    while i < n && j < m {
        if old[i] == new[j] {
            out.push(DiffOp::Equal(old_base + i, new_base + j));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
            out.push(DiffOp::Delete(old_base + i));
            i += 1;
        } else {
            out.push(DiffOp::Insert(new_base + j));
            j += 1;
        }
    }
    while i < n {
        out.push(DiffOp::Delete(old_base + i));
        i += 1;
    }
    while j < m {
        out.push(DiffOp::Insert(new_base + j));
        j += 1;
    }
}

fn is_span_modified(ops: &[DiffOp], span_start: usize, span_end: usize) -> bool {
    let mut last_old: Option<usize> = None;
    for &op in ops {
        match op {
            DiffOp::Equal(old_i, _) => {
                last_old = Some(old_i);
            }
            DiffOp::Delete(old_i) => {
                if (span_start..=span_end).contains(&old_i) {
                    return true;
                }
                last_old = Some(old_i);
            }
            DiffOp::Insert(_) => {
                if let Some(prev) = last_old
                    && prev >= span_start
                    && prev < span_end
                {
                    return true;
                }
            }
        }
    }
    false
}

fn map_old_span_to_new(
    ops: &[DiffOp],
    span_start: usize,
    span_end: usize,
    new_len: usize,
) -> (usize, usize) {
    if new_len == 0 {
        return (0, 0);
    }
    let mut old_to_new: BTreeMap<usize, usize> = BTreeMap::new();
    let mut current_new = 0_usize;
    let mut mapped_start: Option<usize> = None;
    let mut mapped_end: Option<usize> = None;

    for &op in ops {
        match op {
            DiffOp::Equal(old_i, new_i) => {
                old_to_new.insert(old_i, new_i);
                if (span_start..=span_end).contains(&old_i) {
                    mapped_start = Some(mapped_start.map_or(new_i, |cur| cur.min(new_i)));
                    mapped_end = Some(mapped_end.map_or(new_i, |cur| cur.max(new_i)));
                }
                current_new = new_i + 1;
            }
            DiffOp::Delete(old_i) => {
                if (span_start..=span_end).contains(&old_i) {
                    let approx = current_new.min(new_len - 1);
                    mapped_start = Some(mapped_start.map_or(approx, |cur| cur.min(approx)));
                    mapped_end = Some(mapped_end.map_or(approx, |cur| cur.max(approx)));
                }
            }
            DiffOp::Insert(new_i) => {
                if mapped_start.is_some()
                    && old_to_new.keys().next_back().is_none_or(|&k| k <= span_end)
                {
                    mapped_end = Some(mapped_end.map_or(new_i, |cur| cur.max(new_i)));
                }
                current_new = new_i + 1;
            }
        }
    }

    let lo = mapped_start
        .unwrap_or_else(|| span_start.min(new_len - 1))
        .min(new_len - 1);
    let hi = mapped_end.unwrap_or(lo).max(lo).min(new_len - 1);
    (lo, hi)
}

struct HunkRange {
    op_start: usize,
    op_end: usize,
    touches_span: bool,
}

fn build_focused_unified_diff(
    old: &[&str],
    new: &[&str],
    ops: &[DiffOp],
    span_start: usize,
    span_end: usize,
    context: usize,
) -> Vec<String> {
    let change_indices: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter_map(|(idx, op)| (!matches!(op, DiffOp::Equal(_, _))).then_some(idx))
        .collect();
    if change_indices.is_empty() {
        return Vec::new();
    }

    let span_lo = span_start.saturating_sub(context);
    let span_hi = span_end.saturating_add(context);
    let mut hunks: Vec<HunkRange> = Vec::new();
    let mut group_start = change_indices[0];
    let mut group_end = change_indices[0];

    for &idx in change_indices.iter().skip(1) {
        if idx <= group_end.saturating_add(context.saturating_mul(2).saturating_add(1)) {
            group_end = idx;
        } else {
            hunks.push(finalize_hunk(
                ops,
                group_start,
                group_end,
                context,
                span_lo,
                span_hi,
            ));
            group_start = idx;
            group_end = idx;
        }
    }
    hunks.push(finalize_hunk(
        ops,
        group_start,
        group_end,
        context,
        span_lo,
        span_hi,
    ));

    let any_touches = hunks.iter().any(|hunk| hunk.touches_span);
    let mut lines = Vec::new();
    for hunk in hunks {
        if any_touches && !hunk.touches_span {
            continue;
        }
        format_hunk(old, new, &ops[hunk.op_start..=hunk.op_end], &mut lines);
        if lines.len() >= MAX_DIFF_LINES {
            lines.truncate(MAX_DIFF_LINES);
            lines.push("... (diff truncated)".to_owned());
            break;
        }
    }
    lines
}

fn finalize_hunk(
    ops: &[DiffOp],
    group_start: usize,
    group_end: usize,
    context: usize,
    span_lo: usize,
    span_hi: usize,
) -> HunkRange {
    let op_start = group_start.saturating_sub(context);
    let op_end = group_end
        .saturating_add(context)
        .min(ops.len().saturating_sub(1));
    let mut touches_span = false;
    for &op in &ops[op_start..=op_end] {
        match op {
            DiffOp::Equal(old_i, _) | DiffOp::Delete(old_i) => {
                if (span_lo..=span_hi).contains(&old_i) {
                    touches_span = true;
                    break;
                }
            }
            DiffOp::Insert(_) => {}
        }
    }
    HunkRange {
        op_start,
        op_end,
        touches_span,
    }
}

fn format_hunk(old: &[&str], new: &[&str], slice: &[DiffOp], out: &mut Vec<String>) {
    let mut old_start: Option<usize> = None;
    let mut new_start: Option<usize> = None;
    let mut old_count = 0_usize;
    let mut new_count = 0_usize;

    for &op in slice {
        match op {
            DiffOp::Equal(oi, ni) => {
                old_start.get_or_insert(oi + 1);
                new_start.get_or_insert(ni + 1);
                old_count += 1;
                new_count += 1;
            }
            DiffOp::Delete(oi) => {
                old_start.get_or_insert(oi + 1);
                old_count += 1;
            }
            DiffOp::Insert(ni) => {
                new_start.get_or_insert(ni + 1);
                new_count += 1;
            }
        }
    }

    let old_begin = old_start.unwrap_or(1);
    let new_begin = new_start.unwrap_or(1);
    out.push(format!(
        "@@ -{old_begin},{old_count} +{new_begin},{new_count} @@"
    ));

    for &op in slice {
        match op {
            DiffOp::Equal(oi, _) => {
                if let Some(line) = old.get(oi) {
                    out.push(format!(" {line}"));
                }
            }
            DiffOp::Delete(oi) => {
                if let Some(line) = old.get(oi) {
                    out.push(format!("-{line}"));
                }
            }
            DiffOp::Insert(ni) => {
                if let Some(line) = new.get(ni) {
                    out.push(format!("+{line}"));
                }
            }
        }
    }
}
