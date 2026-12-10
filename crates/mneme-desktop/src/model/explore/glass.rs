//! Capabilities #4 & #5:
//! - Capability #5: Zoomable Glass Citation resolver with historical quote,
//!   current HEAD drift count, and compact line diff;
//! - Capability #4: Living Standing-Query block summary extraction from
//!   rendered previews.
//!
//! Strictly read-only: opens workspaces with `Workspace::open_read_only`,
//! respects current retention suppressions and scope access, and reuses
//! [`crate::model::research::passage::Citation`] and
//! [`mneme_notes::listing::revisions::compare`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{bounded_usize, len_u32, load_scoped_view_at, open_read_only};
use crate::model::UiError;
use crate::model::research::passage::Citation;

/// Default lines of surrounding context returned with a Glass Citation.
pub const DEFAULT_CONTEXT_LINES: u32 = 2;
/// Maximum lines of surrounding context admitted around a cited span.
pub const MAX_CONTEXT_LINES: u32 = 16;
/// Maximum document history pages walked when counting HEAD drift revisions.
const MAX_HISTORY_PAGES: u32 = 16;
/// Maximum lines fed into the bounded line diff window.
const MAX_DIFF_WINDOW_LINES: usize = 200;
/// Maximum compact diff lines returned to the UI overlay.
const MAX_DIFF_OUTPUT_LINES: usize = 128;
/// Maximum sample rows kept per living standing-query summary card.
const MAX_SAMPLE_ROWS: usize = 16;

/// Request for [`resolve_glass_citation`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlassCitationRequest {
    pub root: PathBuf,
    pub scope: mneme_core::ScopeId,
    pub citation: Citation,
    pub context_lines: u32,
}

impl GlassCitationRequest {
    /// Parse a `mneme-passage:...` URI into a [`GlassCitationRequest`].
    pub fn from_uri(
        root: impl Into<PathBuf>,
        scope: mneme_core::ScopeId,
        uri: &str,
        context_lines: u32,
    ) -> Result<Self, UiError> {
        let citation = Citation::from_uri(uri).map_err(UiError::State)?;
        Ok(Self {
            root: root.into(),
            scope,
            citation,
            context_lines,
        })
    }
}

/// Role of one line in a compact Glass Citation diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffLineKind {
    Unchanged,
    Removed,
    Added,
}

impl DiffLineKind {
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Unchanged => " ",
            Self::Removed => "-",
            Self::Added => "+",
        }
    }
}

/// One line of the compact diff between cited source bytes and current HEAD.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlassDiffLine {
    pub kind: DiffLineKind,
    pub text: String,
}

impl GlassDiffLine {
    /// Format as a classic unified diff line (`" "` / `"-"` / `"+"`).
    #[must_use]
    pub fn unified(&self) -> String {
        format!("{}{}", self.kind.prefix(), self.text)
    }
}

/// Resolved Zoomable Glass Citation with exact historical quote, current HEAD
/// drift status, and compact line diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlassCitation {
    pub citation: Citation,
    pub document_id: mneme_core::RecordId,
    pub document_path: Option<String>,
    pub document_title: String,
    pub cited_workspace_revision: mneme_core::WorkspaceRevisionId,
    pub current_workspace_revision: mneme_core::WorkspaceRevisionId,
    pub current_document_revision: mneme_core::RevisionId,
    pub current_head_sequence: u64,
    pub cited_quote: String,
    pub cited_line_start: u32,
    pub cited_line_end: u32,
    pub cited_context_before: Vec<String>,
    pub cited_context_after: Vec<String>,
    pub current_excerpt: String,
    pub source_drifted: bool,
    pub drift_revisions: u64,
    pub diff_lines: Vec<GlassDiffLine>,
    pub diff_truncated: bool,
}

/// Resolve a revision-pinned passage citation strictly read-only, comparing
/// the exact cited bytes against the document's current HEAD revision.
pub fn resolve_glass_citation(request: &GlassCitationRequest) -> Result<GlassCitation, UiError> {
    request.citation.validate().map_err(UiError::State)?;
    let workspace = open_read_only(&request.root)?;
    let current_head_sequence = workspace.current_sequence()?;
    let current = load_scoped_view_at(&workspace, &request.scope, None)?;

    let document_id = mneme_core::RecordId::from_hex(&request.citation.document)
        .map_err(|msg| UiError::State(msg.to_owned()))?;
    let current_doc_record = scoped_active_record(&current, document_id, &request.scope)?;
    let current_doc = mneme_doc::DocumentView::parse(current_doc_record.clone())?;

    let cited_ws_rev =
        mneme_core::WorkspaceRevisionId::from_hex(&request.citation.workspace_revision)
            .map_err(|msg| UiError::State(msg.to_owned()))?;
    let historic = load_scoped_view_at(&workspace, &request.scope, Some(cited_ws_rev))?;
    let historic_doc_record = scoped_active_record(&historic, document_id, &request.scope)?;
    let historic_doc = mneme_doc::DocumentView::parse(historic_doc_record.clone())?;

    if historic_doc_record.revision_id.to_hex() != request.citation.document_revision
        || historic_doc.source.source.to_hex() != request.citation.source
        || historic_doc.source.revision.to_hex() != request.citation.source_revision
    {
        return Err(UiError::State(
            "citation is not bound to this document revision".to_owned(),
        ));
    }

    let cited_pin = request.citation.pin().map_err(UiError::State)?;
    let historical_source = exact_retained_source(&current, &request.scope, cited_pin)?;
    let cited_quote = request
        .citation
        .checked_quote(&historical_source)
        .map_err(UiError::State)?
        .to_owned();

    let current_pin =
        mneme_core::SourcePin::new(current_doc.source.source, current_doc.source.revision);
    let current_source = exact_retained_source(&current, &request.scope, current_pin)?;
    let current_digest =
        mneme_core::ContentDigest::of_source_bytes(current_source.as_bytes()).to_hex();
    let source_drifted = current_digest != request.citation.content_digest;

    let cited_doc_rev = mneme_core::RevisionId::from_hex(&request.citation.document_revision)
        .map_err(|msg| UiError::State(msg.to_owned()))?;
    let drift_revisions =
        count_drift_revisions(&workspace, document_id, cited_doc_rev, source_drifted)?;

    let span_range = request.citation.range().map_err(UiError::State)?;
    let context_lines = bounded_usize(
        request.context_lines,
        DEFAULT_CONTEXT_LINES,
        MAX_CONTEXT_LINES,
    );
    let (line_start_idx, line_end_idx, cited_context_before, cited_context_after) =
        extract_line_context(&historical_source, span_range.clone(), context_lines);

    let current_excerpt =
        extract_current_excerpt(&current_source, line_start_idx, line_end_idx, context_lines);

    let (diff_lines, diff_truncated) = if source_drifted {
        compute_compact_diff(
            &historical_source,
            &current_source,
            line_start_idx,
            line_end_idx,
            context_lines,
        )
    } else {
        (Vec::new(), false)
    };

    workspace.recheck(current.snapshot())?;
    workspace.recheck(historic.snapshot())?;

    Ok(GlassCitation {
        citation: request.citation.clone(),
        document_id,
        document_path: current_doc.path.or(historic_doc.path),
        document_title: current_doc.title,
        cited_workspace_revision: cited_ws_rev,
        current_workspace_revision: current.revision(),
        current_document_revision: current_doc_record.revision_id,
        current_head_sequence,
        cited_quote,
        cited_line_start: len_u32(line_start_idx.saturating_add(1)),
        cited_line_end: len_u32(line_end_idx.saturating_add(1)),
        cited_context_before,
        cited_context_after,
        current_excerpt,
        source_drifted,
        drift_revisions,
        diff_lines,
        diff_truncated,
    })
}

fn scoped_active_record<'a>(
    view: &'a mneme_memory::View,
    id: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<&'a mneme_core::RecordEnvelope, UiError> {
    let record = view.record(id).map_err(|_| UiError::Denied)?;
    if record.scope != *scope
        || view
            .suppression_for(record)
            .is_some_and(|s| s.mode == mneme_store::SuppressionMode::Forgotten)
    {
        return Err(UiError::Denied);
    }
    Ok(record)
}

fn exact_retained_source(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    pin: mneme_core::SourcePin,
) -> Result<String, UiError> {
    let source = view
        .source_at(pin.source(), pin.revision())
        .map_err(|_| UiError::Denied)?;
    if source.record.scope != *scope {
        return Err(UiError::Denied);
    }
    match view.source_status_for(&source)? {
        mneme_memory::SourceStatus::Retained(bytes)
            if bytes.len() <= crate::model::research::passage::MAX_SOURCE =>
        {
            String::from_utf8(bytes)
                .map_err(|_| UiError::State("retained source is not UTF-8".to_owned()))
        }
        mneme_memory::SourceStatus::Retained(_) => Err(UiError::State(
            "retained source exceeds the 4 MiB read bound".to_owned(),
        )),
        status => Err(UiError::State(format!(
            "passage source unavailable: {:?}",
            status.availability()
        ))),
    }
}

fn count_drift_revisions(
    workspace: &mneme_store::Workspace,
    document_id: mneme_core::RecordId,
    cited_doc_revision: mneme_core::RevisionId,
    source_drifted: bool,
) -> Result<u64, UiError> {
    let mut drift = 0_u64;
    let mut before_sequence = None;
    let mut found = false;
    for _ in 0..MAX_HISTORY_PAGES {
        let page = workspace.record_revision_commits(document_id, before_sequence)?;
        for entry in &page.entries {
            if entry.record.revision_id == cited_doc_revision {
                found = true;
                break;
            }
            drift = drift.saturating_add(1);
        }
        if found || !page.has_more {
            break;
        }
        before_sequence = page.next_before_sequence;
    }
    if drift == 0 && source_drifted {
        Ok(1)
    } else {
        Ok(drift)
    }
}

fn extract_line_context(
    source: &str,
    range: std::ops::Range<usize>,
    context_lines: usize,
) -> (usize, usize, Vec<String>, Vec<String>) {
    let lines: Vec<&str> = source
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if lines.is_empty() {
        return (0, 0, Vec::new(), Vec::new());
    }
    let prefix = source.get(..range.start).unwrap_or("");
    let start_line = prefix.bytes().filter(|byte| *byte == b'\n').count();
    let end_offset = range.end.saturating_sub(1);
    let end_prefix = source.get(..end_offset).unwrap_or(prefix);
    let end_line = end_prefix
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count()
        .min(lines.len().saturating_sub(1));
    let start_line = start_line.min(end_line);

    let before_start = start_line.saturating_sub(context_lines);
    let before = lines
        .get(before_start..start_line)
        .unwrap_or(&[])
        .iter()
        .map(|line| (*line).to_owned())
        .collect();
    let after_start = end_line.saturating_add(1).min(lines.len());
    let after_end = after_start.saturating_add(context_lines).min(lines.len());
    let after = lines
        .get(after_start..after_end)
        .unwrap_or(&[])
        .iter()
        .map(|line| (*line).to_owned())
        .collect();
    (start_line, end_line, before, after)
}

fn extract_current_excerpt(
    current_source: &str,
    line_start: usize,
    line_end: usize,
    context_lines: usize,
) -> String {
    let lines: Vec<&str> = current_source
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let from = line_start
        .saturating_sub(context_lines)
        .min(lines.len().saturating_sub(1));
    let to = line_end
        .saturating_add(context_lines)
        .saturating_add(1)
        .min(lines.len());
    lines.get(from..to).unwrap_or(&[]).join("\n")
}

fn compute_compact_diff(
    historical_source: &str,
    current_source: &str,
    line_start: usize,
    line_end: usize,
    context_lines: usize,
) -> (Vec<GlassDiffLine>, bool) {
    let window_radius = context_lines.saturating_add(12);
    let old_window = slice_line_window(historical_source, line_start, line_end, window_radius);
    let new_window = slice_line_window(current_source, line_start, line_end, window_radius);

    let Ok(changes) = mneme_notes::listing::revisions::compare(&old_window, &new_window) else {
        return (Vec::new(), true);
    };

    let mut diff_lines = Vec::new();
    let mut truncated = false;
    let changed_indices: Vec<usize> = changes
        .iter()
        .enumerate()
        .filter(|(_, change)| change.kind != mneme_notes::listing::revisions::Kind::Unchanged)
        .map(|(index, _)| index)
        .collect();

    for (index, change) in changes.into_iter().enumerate() {
        let near_change = changed_indices
            .iter()
            .any(|changed| changed.abs_diff(index) <= context_lines.max(1));
        if !near_change {
            continue;
        }
        if diff_lines.len() >= MAX_DIFF_OUTPUT_LINES {
            truncated = true;
            break;
        }
        let kind = match change.kind {
            mneme_notes::listing::revisions::Kind::Unchanged => DiffLineKind::Unchanged,
            mneme_notes::listing::revisions::Kind::Removed => DiffLineKind::Removed,
            mneme_notes::listing::revisions::Kind::Added => DiffLineKind::Added,
        };
        diff_lines.push(GlassDiffLine {
            kind,
            text: change.text,
        });
    }
    (diff_lines, truncated)
}

fn slice_line_window(source: &str, line_start: usize, line_end: usize, radius: usize) -> String {
    let lines: Vec<&str> = source
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if lines.len() <= MAX_DIFF_WINDOW_LINES {
        return lines.join("\n");
    }
    let from = line_start.saturating_sub(radius).min(lines.len());
    let to = line_end
        .saturating_add(radius)
        .saturating_add(1)
        .min(lines.len())
        .min(from.saturating_add(MAX_DIFF_WINDOW_LINES));
    lines.get(from..to).unwrap_or(&[]).join("\n")
}

// ---------------------------------------------------------------------------
// Capability #4: Living Standing-Query Block Summary Extraction
// ---------------------------------------------------------------------------

/// High-level evaluation status of one living standing-query block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandingQueryStatus {
    Ok,
    Empty,
    Truncated,
    Failed,
    Pending,
}

impl StandingQueryStatus {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Empty => "empty",
            Self::Truncated => "truncated",
            Self::Failed => "failed",
            Self::Pending => "pending",
        }
    }
}

/// Requested presentation layout of one standing-query block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandingQueryLayout {
    Table,
    List,
}

/// Compact model summary of one `[mneme-query, ...]` block extracted from a
/// rendered preview and its read-only [`mneme_doc::datalog::QueryOutcome`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingQuerySummary {
    pub key: String,
    pub bundle: Option<String>,
    pub relation: String,
    pub layout: StandingQueryLayout,
    pub is_inline: bool,
    pub status: StandingQueryStatus,
    pub columns: Vec<String>,
    pub row_count: u32,
    pub sample_rows: Vec<Vec<String>>,
    pub truncated: bool,
    pub exhaustive: bool,
    pub absence_established: bool,
    pub work: u64,
    pub diagnostic: Option<String>,
    pub revision: Option<mneme_core::WorkspaceRevisionId>,
}

/// Aggregate living-query summary for one previewed document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LivingPreviewSummary {
    pub total_queries: u32,
    pub evaluated_queries: u32,
    pub total_rows: u32,
    pub failed_queries: u32,
    pub queries: Vec<StandingQuerySummary>,
}

/// Extract structured standing-query summaries from already-parsed preview
/// blocks and evaluated [`crate::preview::queries::of_datalog_blocks`] outcomes.
#[must_use]
pub fn extract_standing_queries(
    blocks: &[crate::preview::Block],
    outcomes: &BTreeMap<String, mneme_doc::datalog::QueryOutcome>,
) -> LivingPreviewSummary {
    let mut summary = LivingPreviewSummary::default();
    for block in blocks {
        let crate::preview::Block::Query { key, spec, body } = block else {
            continue;
        };
        summary.total_queries = summary.total_queries.saturating_add(1);
        let is_inline = body.as_deref().is_some_and(|text| !text.trim().is_empty());
        let (bundle, spec_relation, spec_layout, spec_error) = match spec {
            Ok(parsed) => (
                parsed.bundle.clone(),
                parsed
                    .relation
                    .clone()
                    .unwrap_or_else(|| "query".to_owned()),
                map_layout(parsed.layout),
                None,
            ),
            Err(message) => (
                None,
                "invalid".to_owned(),
                StandingQueryLayout::Table,
                Some(message.clone()),
            ),
        };

        let entry = match outcomes.get(key) {
            Some(outcome) => {
                summary.evaluated_queries = summary.evaluated_queries.saturating_add(1);
                let row_count = len_u32(outcome.rows.len());
                summary.total_rows = summary.total_rows.saturating_add(row_count);
                let status = classify_outcome(outcome);
                if status == StandingQueryStatus::Failed {
                    summary.failed_queries = summary.failed_queries.saturating_add(1);
                }
                let sample_rows = outcome
                    .rows
                    .iter()
                    .take(MAX_SAMPLE_ROWS)
                    .map(|row| row.iter().map(|cell| cell.display.clone()).collect())
                    .collect();
                StandingQuerySummary {
                    key: key.clone(),
                    bundle,
                    relation: outcome.relation.clone(),
                    layout: map_layout(outcome.layout),
                    is_inline,
                    status,
                    columns: outcome.columns.clone(),
                    row_count,
                    sample_rows,
                    truncated: outcome.truncated,
                    exhaustive: outcome.exhaustive,
                    absence_established: outcome.absence_established,
                    work: outcome.work,
                    diagnostic: outcome
                        .diagnostic
                        .as_ref()
                        .map(|diag| format!("{}: {}", diag.code, diag.message))
                        .or(spec_error),
                    revision: Some(outcome.revision),
                }
            }
            None => {
                let status = if spec_error.is_some() {
                    summary.failed_queries = summary.failed_queries.saturating_add(1);
                    StandingQueryStatus::Failed
                } else {
                    StandingQueryStatus::Pending
                };
                StandingQuerySummary {
                    key: key.clone(),
                    bundle,
                    relation: spec_relation,
                    layout: spec_layout,
                    is_inline,
                    status,
                    columns: Vec::new(),
                    row_count: 0,
                    sample_rows: Vec::new(),
                    truncated: false,
                    exhaustive: false,
                    absence_established: false,
                    work: 0,
                    diagnostic: spec_error,
                    revision: None,
                }
            }
        };
        summary.queries.push(entry);
    }
    summary
}

/// Parse `source` in `format`, evaluate its `[mneme-query]` blocks strictly
/// read-only against `(root, scope)`, and return a [`LivingPreviewSummary`].
pub fn evaluate_living_preview(
    root: &Path,
    scope: &mneme_core::ScopeId,
    format: mneme_notes::Format,
    source: &str,
) -> Result<LivingPreviewSummary, UiError> {
    // Verify the vault opens strictly read-only before running preview queries.
    let _workspace = open_read_only(root)?;
    let blocks = crate::preview::parse_in(format, source);
    let vault = crate::notes::Vault::open(root, "explore-living-preview", scope.clone());
    let outcomes = crate::preview::queries::of_datalog_blocks(Some(&vault), &blocks);
    Ok(extract_standing_queries(&blocks, &outcomes))
}

fn map_layout(layout: mneme_doc::datalog::QueryLayout) -> StandingQueryLayout {
    match layout {
        mneme_doc::datalog::QueryLayout::Table => StandingQueryLayout::Table,
        mneme_doc::datalog::QueryLayout::List => StandingQueryLayout::List,
    }
}

fn classify_outcome(outcome: &mneme_doc::datalog::QueryOutcome) -> StandingQueryStatus {
    match outcome.status {
        mneme_datalog::ExecutionStatus::Failed
        | mneme_datalog::ExecutionStatus::Timeout
        | mneme_datalog::ExecutionStatus::Cancelled => StandingQueryStatus::Failed,
        mneme_datalog::ExecutionStatus::Partial => StandingQueryStatus::Truncated,
        mneme_datalog::ExecutionStatus::Complete if outcome.truncated => {
            StandingQueryStatus::Truncated
        }
        mneme_datalog::ExecutionStatus::Complete if outcome.rows.is_empty() => {
            StandingQueryStatus::Empty
        }
        mneme_datalog::ExecutionStatus::Complete => StandingQueryStatus::Ok,
    }
}
