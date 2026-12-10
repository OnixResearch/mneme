//! Capability #4: Living Standing-Query Atlas Notes (`mneme explore atlas-note`).
//!
//! Generates a portable, source-first AsciiDoc dashboard containing real
//! `mneme-doc` `[mneme-query, ...]` inline Datalog standing-query blocks
//! (active entities, relations, undefeated beliefs, open conflicts/disputes,
//! and unlinked entities) with zero host-local paths, validates it via
//! `mneme_doc::Documents::validate_source`, and optionally evaluates a live
//! read-only preview without mutating the ledger.

#![forbid(unsafe_code)]

use std::io::Write;
use std::path::{Path, PathBuf};

use mneme_core::{ScopeClass, ScopeId};
use mneme_doc::datalog::{self, EvaluationContext, QueryCell, QueryLayout, QueryOutcome};
use mneme_doc::{Diagnostic, DocumentPolicy, Documents, ImportRequest, RenderConfig};
use mneme_store::{NoFaults, SystemClock, Workspace, WorkspaceConfig};
use serde::Serialize;

/// Logical path used during read-only dry-run validation (never host-local).
const LOGICAL_ATLAS_PATH: &str = "atlas/living-atlas.adoc";

/// Diagnostic code emitted by dry-run `validate_source` before live query host runs.
const DRY_RUN_UNAVAILABLE_CODE: &str = "datalog-query-unavailable";

/// Marker substring emitted by `mneme-doc` preview for unavailable dry-run query blocks.
const UNAVAILABLE_SECTION_MARKER: &str = "data-code=\"datalog-query-unavailable\"";

/// CLI arguments for `mneme explore atlas-note`.
#[derive(Clone, Debug, clap::Args)]
pub struct AtlasNoteArgs {
    /// Workspace root directory.
    pub root: PathBuf,
    /// Scope queried by the living atlas note (`class:local`).
    #[arg(long, default_value = "user:default")]
    pub scope: String,
    /// Optional document title (defaults to `Living Vault Atlas (<scope>)`).
    #[arg(long)]
    pub title: Option<String>,
    /// Optional output file path to write the generated AsciiDoc atomically.
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Evaluate every standing query live and return the rendered preview without mutating the ledger.
    #[arg(long)]
    pub preview: bool,
}

/// Serializable diagnostic from AsciiDoc validation or standing-query evaluation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasDiagnostic {
    pub code: String,
    pub message: String,
    pub line: u64,
    pub column: u64,
    pub fatal: bool,
}

/// Serializable cell in a standing-query result row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluatedQueryCell {
    pub display: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
}

/// Result of evaluating one standing `[mneme-query]` block live.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluatedStandingQuery {
    pub relation: String,
    pub status: String,
    pub revision: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<EvaluatedQueryCell>>,
    pub row_count: u64,
    pub work: u64,
    pub truncated: bool,
    pub exhaustive: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<AtlasDiagnostic>,
}

/// Live read-only preview of a generated living atlas note.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasPreview {
    pub revision: String,
    pub html: String,
    pub queries: Vec<EvaluatedStandingQuery>,
    pub diagnostics: Vec<AtlasDiagnostic>,
}

/// Structured output returned by `mneme explore atlas-note`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasNoteReport {
    pub title: String,
    pub scope: String,
    pub revision: String,
    pub asciidoc: String,
    pub valid: bool,
    pub standing_queries_evaluated: u64,
    pub diagnostics: Vec<AtlasDiagnostic>,
    pub preview: Option<AtlasPreview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written_path: Option<String>,
}

/// Execute `mneme explore atlas-note` and return its JSON payload.
pub fn run_atlas_note(args: &AtlasNoteArgs) -> Result<serde_json::Value, String> {
    let report = generate_atlas_note(args)?;
    serde_json::to_value(&report)
        .map_err(|err| format!("failed to serialize atlas-note report: {err}"))
}

/// Generate, validate, optionally preview, and optionally write a living atlas note.
pub fn generate_atlas_note(args: &AtlasNoteArgs) -> Result<AtlasNoteReport, String> {
    let scope = parse_scope_id(&args.scope)?;
    let title = sanitize_title(
        args.title
            .as_deref()
            .unwrap_or(&format!("Living Vault Atlas ({scope})")),
    )?;
    let asciidoc = render_living_atlas_asciidoc(&title, &scope);

    let mut workspace = open_read_only(&args.root)?;
    let base_revision = workspace
        .current_revision()
        .map_err(|err| format!("failed to read workspace revision: {err}"))?;

    let request = ImportRequest {
        actor: "explore-atlas-note".to_owned(),
        scope: scope.clone(),
        base_revision,
        idempotency_key: format!("explore-atlas-note-{}", base_revision.to_hex()),
        document_id: None,
        path: LOGICAL_ATLAS_PATH.to_owned(),
        title: Some(title.clone()),
        policy: DocumentPolicy::default(),
        render_config: RenderConfig::default(),
    };

    let validated = Documents::new(&mut workspace)
        .validate_source(request, asciidoc.as_bytes())
        .map_err(|err| format!("failed to validate generated atlas note: {err}"))?;

    let diagnostics: Vec<AtlasDiagnostic> = validated
        .diagnostics
        .iter()
        .map(convert_diagnostic)
        .collect::<Result<Vec<_>, _>>()?;

    let (standing_queries_evaluated, preview) = if args.preview {
        let eval_ctx = EvaluationContext {
            revision: base_revision,
            scope: scope.clone(),
            allow_stale: true,
        };
        let blocks = extract_query_blocks(&asciidoc)?;
        let mut evaluated_queries = Vec::with_capacity(blocks.len());
        let mut rendered_sections = Vec::with_capacity(blocks.len());
        let mut preview_diagnostics: Vec<AtlasDiagnostic> = validated
            .preview_diagnostics
            .iter()
            .filter(|diag| diag.code != DRY_RUN_UNAVAILABLE_CODE)
            .map(convert_diagnostic)
            .collect::<Result<Vec<_>, _>>()?;

        for block in &blocks {
            let prepared = datalog::prepare(&block.spec, block.body.as_deref())?;
            let outcome = datalog::evaluate(&mut workspace, &eval_ctx, &prepared);
            if let Some(diag) = &outcome.diagnostic {
                preview_diagnostics.push(convert_diagnostic(diag)?);
            }
            rendered_sections.push(render_query_outcome_html(&outcome));
            evaluated_queries.push(convert_query_outcome(&outcome)?);
        }

        let live_html = splice_live_query_sections(&validated.preview_html, &rendered_sections);
        let count = u64::try_from(evaluated_queries.len())
            .map_err(|err| format!("standing query count overflow: {err}"))?;
        (
            count,
            Some(AtlasPreview {
                revision: base_revision.to_hex(),
                html: live_html,
                queries: evaluated_queries,
                diagnostics: preview_diagnostics,
            }),
        )
    } else {
        (0, None)
    };

    let after_revision = workspace
        .current_revision()
        .map_err(|err| format!("failed to verify read-only revision invariant: {err}"))?;
    if after_revision != base_revision {
        return Err("workspace revision changed unexpectedly during read-only preview".to_owned());
    }

    let written_path = match &args.out {
        Some(path) => {
            atomic_write_text(path, &asciidoc)?;
            Some(path.display().to_string())
        }
        None => None,
    };

    Ok(AtlasNoteReport {
        title,
        scope: scope.to_string(),
        revision: base_revision.to_hex(),
        asciidoc,
        valid: validated.valid,
        standing_queries_evaluated,
        diagnostics,
        preview,
        written_path,
    })
}

/// Build a portable, source-first AsciiDoc living atlas note with zero host-local paths.
pub fn render_living_atlas_asciidoc(title: &str, scope: &ScopeId) -> String {
    format!(
        "= {title}\n\
:mneme-kind: living-atlas-note\n\
:mneme-scope: {scope}\n\
\n\
Living standing-query atlas for scope `{scope}`.\n\
Every query block below evaluates read-only against the pinned workspace revision.\n\
\n\
== Active Entities\n\
\n\
[mneme-query, relation=entity, limit=50]\n\
\n\
== Active Relations\n\
\n\
[mneme-query, relation=relation, limit=50]\n\
\n\
== Undefeated Beliefs\n\
\n\
[mneme-query, relation=undefeated_belief, limit=50]\n\
----\n\
denied_claim(Subject, Predicate, Value) :- denial(Subject, Predicate, Value, _).\n\
undefeated_belief(Subject, Predicate, Value, Assertion) :- assertion(Subject, Predicate, Value, Assertion), not denied_claim(Subject, Predicate, Value).\n\
----\n\
\n\
== Open Conflicts and Disputes\n\
\n\
[mneme-query, relation=open_conflict, limit=50]\n\
----\n\
open_conflict(Subject, Predicate, Value, Assertion) :- assertion(Subject, Predicate, Value, Assertion), denial(Subject, Predicate, Value, _).\n\
open_conflict(Subject, Predicate, Value, Assertion) :- assertion(Subject, Predicate, Value, Assertion), assertion(Subject, Predicate, OtherValue, _), Value != OtherValue.\n\
----\n\
\n\
== Unlinked Entities\n\
\n\
[mneme-query, relation=unlinked_entities, limit=50]\n"
    )
}

fn sanitize_title(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("atlas note title must not be empty".to_owned());
    }
    if trimmed.contains('\n') || trimmed.contains('\r') || trimmed.contains('\0') {
        return Err("atlas note title must be a single line without NUL characters".to_owned());
    }
    Ok(trimmed.to_owned())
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

struct ParsedQueryBlock {
    spec: datalog::QuerySpec,
    body: Option<String>,
}

/// Extract `[mneme-query, ...]` blocks (standing or with delimited `----` body)
/// in document order matching `mneme-doc`'s preview scanner.
fn extract_query_blocks(asciidoc: &str) -> Result<Vec<ParsedQueryBlock>, String> {
    let lines: Vec<&str> = asciidoc.lines().collect();
    let mut blocks = Vec::new();
    let mut idx = 0_usize;

    while idx < lines.len() {
        let trimmed = lines[idx].trim();
        if let Some(parsed) = datalog::parse_attribute_line(trimmed) {
            let spec = parsed?;
            idx += 1;
            if let Some(delim) = lines.get(idx).map(|line| line.trim())
                && is_listing_delimiter(delim)
            {
                idx += 1;
                let mut body_lines = Vec::new();
                while idx < lines.len() {
                    if lines[idx].trim() == delim {
                        idx += 1;
                        break;
                    }
                    body_lines.push(lines[idx]);
                    idx += 1;
                }
                blocks.push(ParsedQueryBlock {
                    spec,
                    body: Some(body_lines.join("\n")),
                });
            } else {
                blocks.push(ParsedQueryBlock { spec, body: None });
            }
        } else {
            idx += 1;
        }
    }

    Ok(blocks)
}

fn is_listing_delimiter(trimmed: &str) -> bool {
    trimmed.len() >= 4 && trimmed.bytes().all(|byte| byte == b'-')
}

fn convert_diagnostic(diag: &Diagnostic) -> Result<AtlasDiagnostic, String> {
    let line =
        u64::try_from(diag.line).map_err(|err| format!("diagnostic line overflow: {err}"))?;
    let column =
        u64::try_from(diag.column).map_err(|err| format!("diagnostic column overflow: {err}"))?;
    Ok(AtlasDiagnostic {
        code: diag.code.to_owned(),
        message: diag.message.clone(),
        line,
        column,
        fatal: diag.fatal,
    })
}

fn convert_query_outcome(outcome: &QueryOutcome) -> Result<EvaluatedStandingQuery, String> {
    let rows: Vec<Vec<EvaluatedQueryCell>> = outcome
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| EvaluatedQueryCell {
                    display: cell.display.clone(),
                    record_id: cell.record_id.map(|id| id.to_hex()),
                    document_id: cell.document_id.map(|id| id.to_hex()),
                })
                .collect()
        })
        .collect();
    let row_count =
        u64::try_from(rows.len()).map_err(|err| format!("row count overflow: {err}"))?;
    let diagnostic = outcome
        .diagnostic
        .as_ref()
        .map(convert_diagnostic)
        .transpose()?;
    Ok(EvaluatedStandingQuery {
        relation: outcome.relation.clone(),
        status: outcome.status.name().to_owned(),
        revision: outcome.revision.to_hex(),
        columns: outcome.columns.clone(),
        rows,
        row_count,
        work: outcome.work,
        truncated: outcome.truncated,
        exhaustive: outcome.exhaustive,
        diagnostic,
    })
}

/// Replace dry-run `datalog-query-unavailable` sections with live evaluated query HTML.
fn splice_live_query_sections(dry_run_html: &str, live_sections: &[String]) -> String {
    let mut output = String::with_capacity(dry_run_html.len().saturating_add(1024));
    let mut rest = dry_run_html;
    let mut live_iter = live_sections.iter();

    while let Some(section_start) = rest.find("<section class=\"mneme-query\"") {
        output.push_str(&rest[..section_start]);
        let after_start = &rest[section_start..];
        let Some(section_end_rel) = after_start.find("</section>") else {
            output.push_str(after_start);
            return output;
        };
        let section_end = section_end_rel + "</section>".len();
        let section = &after_start[..section_end];
        if section.contains(UNAVAILABLE_SECTION_MARKER)
            && let Some(replacement) = live_iter.next()
        {
            output.push_str(replacement);
        } else {
            output.push_str(section);
        }
        rest = &after_start[section_end..];
    }
    output.push_str(rest);
    output
}

fn render_query_outcome_html(outcome: &QueryOutcome) -> String {
    let rel = escape_html(&outcome.relation);
    let status = escape_html(outcome.status.name());
    let rev = escape_html(&outcome.revision.to_hex());
    let mut html = format!(
        "<section class=\"mneme-query\" data-relation=\"{rel}\" data-status=\"{status}\" data-revision=\"{rev}\">"
    );
    if let Some(diag) = &outcome.diagnostic {
        let code = escape_html(diag.code);
        let msg = escape_html(&diag.message);
        html.push_str(&format!(
            "<div class=\"mneme-query-diagnostic\" data-code=\"{code}\">{msg}</div>"
        ));
    }
    if outcome.rows.is_empty() {
        html.push_str("<p class=\"mneme-query-empty\">No matching rows.</p></section>");
        return html;
    }
    match outcome.layout {
        QueryLayout::Table => render_query_table_html(outcome, &mut html),
        QueryLayout::List => render_query_list_html(outcome, &mut html),
    }
    html.push_str("</section>");
    html
}

fn render_query_table_html(outcome: &QueryOutcome, html: &mut String) {
    html.push_str("<table class=\"mneme-query-table\">");
    if !outcome.columns.is_empty() {
        html.push_str("<thead><tr>");
        for col in &outcome.columns {
            html.push_str(&format!("<th>{}</th>", escape_html(col)));
        }
        html.push_str("</tr></thead>");
    }
    html.push_str("<tbody>");
    for row in &outcome.rows {
        html.push_str("<tr>");
        for cell in row {
            html.push_str("<td>");
            render_query_cell_html(cell, html);
            html.push_str("</td>");
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table>");
}

fn render_query_list_html(outcome: &QueryOutcome, html: &mut String) {
    html.push_str("<ul class=\"mneme-query-list\">");
    for row in &outcome.rows {
        html.push_str("<li>");
        for (idx, cell) in row.iter().enumerate() {
            if idx > 0 {
                html.push_str(" | ");
            }
            render_query_cell_html(cell, html);
        }
        html.push_str("</li>");
    }
    html.push_str("</ul>");
}

fn render_query_cell_html(cell: &QueryCell, html: &mut String) {
    let display = escape_html(&cell.display);
    if let Some(target_id) = cell.document_id.or(cell.record_id) {
        let hex = escape_html(&target_id.to_hex());
        html.push_str(&format!(
            "<a class=\"mneme-record-link\" href=\"mneme://record/{hex}\" data-record-id=\"{hex}\">{display}</a>"
        ));
    } else {
        html.push_str(&display);
    }
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn atomic_write_text(path: &Path, content: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|err| {
        format!(
            "failed to create parent directory {}: {err}",
            parent.display()
        )
    })?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|err| {
        format!(
            "failed to create temporary file in {}: {err}",
            parent.display()
        )
    })?;
    temp.write_all(content.as_bytes())
        .map_err(|err| format!("failed to write temporary atlas note: {err}"))?;
    temp.as_file()
        .sync_all()
        .map_err(|err| format!("failed to sync temporary atlas note: {err}"))?;
    temp.persist(path).map_err(|err| {
        format!(
            "failed to persist atlas note to {}: {}",
            path.display(),
            err.error
        )
    })?;
    Ok(())
}
