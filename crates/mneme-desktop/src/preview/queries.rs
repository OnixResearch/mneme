//! What the table and board views of a preview show: each `mneme-view`
//! block's definition parsed and run over the committed note index.

/// The fenced-code language that marks a view.
pub const VIEW_LANGUAGE: &str = "mneme-view";
/// Views run for one note at most.
pub const PER_NOTE_LIMIT: usize = 8;

/// What one view shows, or why it shows nothing.
pub type Shown = Result<mneme_notes::listing::query::Shown, String>;

/// Every view of `blocks`, run over `index`, by definition.
pub fn of_blocks(
    index: &mneme_notes::vault::NoteIndex,
    blocks: &[super::Block],
) -> std::collections::BTreeMap<String, Shown> {
    blocks
        .iter()
        .filter_map(|block| match block {
            super::Block::View { definition } => Some(definition),
            super::Block::Heading { .. }
            | super::Block::Paragraph(_)
            | super::Block::List { .. }
            | super::Block::Code { .. }
            | super::Block::Math { .. }
            | super::Block::Diagram { .. }
            | super::Block::Footnotes { .. }
            | super::Block::Fallback { .. }
            | super::Block::Quote(_)
            | super::Block::Admonition { .. }
            | super::Block::Image { .. }
            | super::Block::Rule
            | super::Block::Embed { .. }
            | super::Block::Query { .. }
            | super::Block::Table { .. } => None,
        })
        .take(PER_NOTE_LIMIT)
        .map(|definition| {
            let shown = mneme_notes::listing::query::parse(definition)
                .map(|view| mneme_notes::listing::query::run(index, &view));
            (definition.clone(), shown)
        })
        .collect()
}

/// Evaluate every `[mneme-query]` block of `blocks` read-only against the
/// current workspace revision.
pub fn of_datalog_blocks(
    vault: Option<&crate::notes::Vault>,
    blocks: &[super::Block],
) -> std::collections::BTreeMap<String, mneme_doc::datalog::QueryOutcome> {
    let query_blocks: Vec<(
        &str,
        &Result<mneme_doc::datalog::QuerySpec, String>,
        Option<&str>,
    )> = blocks
        .iter()
        .filter_map(|block| match block {
            super::Block::Query { key, spec, body } => Some((key.as_str(), spec, body.as_deref())),
            _ => None,
        })
        .take(PER_NOTE_LIMIT)
        .collect();
    if query_blocks.is_empty() {
        return std::collections::BTreeMap::new();
    }
    let Some(vault) = vault else {
        return std::collections::BTreeMap::new();
    };
    let Ok(mut workspace) = vault.open_workspace_handle() else {
        return std::collections::BTreeMap::new();
    };
    let Ok(revision) = workspace.current_revision() else {
        return std::collections::BTreeMap::new();
    };
    let ctx = mneme_doc::datalog::EvaluationContext {
        revision,
        scope: vault.scope().clone(),
        allow_stale: false,
    };
    let mut outcomes = std::collections::BTreeMap::new();
    for (key, spec_res, body) in query_blocks {
        let outcome = match spec_res {
            Ok(spec) => match mneme_doc::datalog::prepare(spec, body) {
                Ok(prepared) => mneme_doc::datalog::evaluate(&mut workspace, &ctx, &prepared),
                Err(msg) => failed_outcome(
                    spec.relation.as_deref().unwrap_or("unknown"),
                    spec.layout,
                    revision,
                    msg,
                ),
            },
            Err(msg) => failed_outcome(
                "unknown",
                mneme_doc::datalog::QueryLayout::Table,
                revision,
                msg.clone(),
            ),
        };
        outcomes.insert(key.to_owned(), outcome);
    }
    outcomes
}

fn failed_outcome(
    relation: &str,
    layout: mneme_doc::datalog::QueryLayout,
    revision: mneme_core::WorkspaceRevisionId,
    message: String,
) -> mneme_doc::datalog::QueryOutcome {
    mneme_doc::datalog::QueryOutcome {
        relation: relation.to_owned(),
        layout,
        status: mneme_datalog::ExecutionStatus::Failed,
        columns: Vec::new(),
        rows: Vec::new(),
        truncated: false,
        exhaustive: false,
        absence_established: false,
        work: 0,
        diagnostic: Some(mneme_doc::Diagnostic::warning(
            "datalog-query-invalid",
            message,
            1,
            1,
            None,
        )),
        revision,
    }
}
