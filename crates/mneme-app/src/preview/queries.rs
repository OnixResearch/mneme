//! What the table and board views of a preview show: each `mneme-view`
//! block's definition parsed and run over the committed note index.

/// The fenced-code language that marks a view.
pub const VIEW_LANGUAGE: &str = "mneme-view";
/// Views and inline queries run for one note at most.
pub const PER_NOTE_LIMIT: usize = mneme_doc::datalog::MAX_INLINE_QUERIES_PER_PREVIEW;

/// What one view shows, or why it shows nothing.
pub type Shown = Result<mneme_notes::listing::query::Shown, String>;

/// Every view of `blocks`, run over `index`, by definition.
pub fn of_blocks(
    index: &mneme_notes::vault::NoteIndex,
    blocks: &[super::Block],
) -> std::collections::BTreeMap<String, Shown> {
    blocks
        .iter()
        .filter_map(|block| {
            let super::Block::View { definition } = block else {
                return None;
            };
            Some(definition)
        })
        .take(PER_NOTE_LIMIT)
        .map(|definition| {
            let shown = mneme_notes::listing::query::parse(definition)
                .map(|view| mneme_notes::listing::query::run(index, &view));
            (definition.clone(), shown)
        })
        .collect()
}

/// Evaluate every `[mneme-query]` block of `blocks` strictly read-only against
/// the current workspace revision.
pub fn of_datalog_blocks(
    vault: Option<&crate::notes::Vault>,
    blocks: &[super::Block],
) -> std::collections::BTreeMap<String, mneme_doc::datalog::QueryOutcome> {
    of_datalog_blocks_with_cache(vault, mneme_store::SharedRecordCache::new(), blocks)
}

/// Evaluate every `[mneme-query]` block of `blocks` strictly read-only against
/// the current workspace revision, sharing verified records through `cache`.
pub fn of_datalog_blocks_with_cache(
    vault: Option<&crate::notes::Vault>,
    cache: mneme_store::SharedRecordCache,
    blocks: &[super::Block],
) -> std::collections::BTreeMap<String, mneme_doc::datalog::QueryOutcome> {
    let query_blocks = query_blocks(blocks);
    if query_blocks.is_empty() {
        return std::collections::BTreeMap::new();
    }
    let Some(vault) = vault else {
        return std::collections::BTreeMap::new();
    };
    let Some((workspace, ctx)) = open_evaluation(vault, cache) else {
        return std::collections::BTreeMap::new();
    };
    evaluate_blocks(workspace, &ctx, query_blocks)
}

/// Evaluate the parsed query blocks in source order against one revision.
fn evaluate_blocks(
    mut workspace: mneme_store::Workspace,
    ctx: &mneme_doc::datalog::EvaluationContext,
    blocks: Vec<QueryBlock<'_>>,
) -> std::collections::BTreeMap<String, mneme_doc::datalog::QueryOutcome> {
    blocks
        .into_iter()
        .enumerate()
        .map(|(index, block)| {
            let outcome = evaluate_query_block(&mut workspace, ctx, index, &block);
            (block.key.to_owned(), outcome)
        })
        .collect()
}

/// One `[mneme-query]` block: its key and parsed definition.
struct QueryBlock<'a> {
    key: &'a str,
    spec: &'a Result<mneme_doc::datalog::QuerySpec, String>,
    body: Option<&'a str>,
}

/// Every query block of `blocks`, in source order.
fn query_blocks(blocks: &[super::Block]) -> Vec<QueryBlock<'_>> {
    blocks
        .iter()
        .filter_map(|block| {
            let super::Block::Query { key, spec, body } = block else {
                return None;
            };
            Some(QueryBlock {
                key: key.as_str(),
                spec,
                body: body.as_deref(),
            })
        })
        .collect()
}

/// The read-only workspace and the evaluation context for one preview pass.
fn open_evaluation(
    vault: &crate::notes::Vault,
    cache: mneme_store::SharedRecordCache,
) -> Option<(
    mneme_store::Workspace,
    mneme_doc::datalog::EvaluationContext,
)> {
    let Ok(workspace) = mneme_store::Workspace::open_read_only_with_cache(
        vault.root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
        cache,
    ) else {
        return None;
    };
    let revision = workspace.current_revision().ok()?;
    let ctx = mneme_doc::datalog::EvaluationContext {
        revision,
        scope: vault.scope().clone(),
        allow_stale: false,
    };
    Some((workspace, ctx))
}

/// One query block's outcome, honouring the per-note query limit.
fn evaluate_query_block(
    workspace: &mut mneme_store::Workspace,
    ctx: &mneme_doc::datalog::EvaluationContext,
    index: usize,
    block: &QueryBlock<'_>,
) -> mneme_doc::datalog::QueryOutcome {
    if index >= PER_NOTE_LIMIT {
        return limit_outcome(block, ctx.revision);
    }
    within_limit_outcome(workspace, ctx, block)
}

/// The outcome of a query block beyond the per-note limit.
fn limit_outcome(
    block: &QueryBlock<'_>,
    revision: mneme_core::WorkspaceRevisionId,
) -> mneme_doc::datalog::QueryOutcome {
    let (relation, layout) = match block.spec {
        Ok(spec) => (spec.relation.as_deref().unwrap_or("unknown"), spec.layout),
        Err(_) => ("unknown", mneme_doc::datalog::QueryLayout::Table),
    };
    limit_exceeded_outcome(relation, layout, revision)
}

/// The outcome of a query block within the per-note limit.
fn within_limit_outcome(
    workspace: &mut mneme_store::Workspace,
    ctx: &mneme_doc::datalog::EvaluationContext,
    block: &QueryBlock<'_>,
) -> mneme_doc::datalog::QueryOutcome {
    match block.spec {
        Ok(spec) => match mneme_doc::datalog::prepare(spec, block.body) {
            Ok(prepared) => mneme_doc::datalog::evaluate(workspace, ctx, &prepared),
            Err(msg) => failed_outcome(
                spec.relation.as_deref().unwrap_or("unknown"),
                spec.layout,
                ctx.revision,
                msg,
            ),
        },
        Err(msg) => failed_outcome(
            "unknown",
            mneme_doc::datalog::QueryLayout::Table,
            ctx.revision,
            msg.clone(),
        ),
    }
}

fn limit_exceeded_outcome(
    relation: &str,
    layout: mneme_doc::datalog::QueryLayout,
    revision: mneme_core::WorkspaceRevisionId,
) -> mneme_doc::datalog::QueryOutcome {
    mneme_doc::datalog::QueryOutcome {
        relation: relation.to_owned(),
        layout,
        status: mneme_datalog::ExecutionStatus::Failed,
        columns: Vec::new(),
        rows: Vec::new(),
        truncated: true,
        exhaustive: false,
        absence_established: false,
        work: 0,
        diagnostic: Some(mneme_doc::Diagnostic::warning(
            "datalog-query-limit",
            format!("Per-note query limit ({PER_NOTE_LIMIT}) exceeded"),
            1,
            1,
            None,
        )),
        revision,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_note_limit_aligns_to_doc_cap_and_diagnoses_overflow_blocks() {
        assert_eq!(
            PER_NOTE_LIMIT,
            mneme_doc::datalog::MAX_INLINE_QUERIES_PER_PREVIEW
        );
        assert_eq!(PER_NOTE_LIMIT, 16);

        let dir = tempfile::tempdir().expect("tempdir");
        let scope =
            mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
        let _ws = mneme_store::Workspace::create(
            dir.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        let vault = crate::notes::Vault::open(dir.path(), "tester", scope);

        let mut blocks = Vec::with_capacity(18);
        for index in 0..18_usize {
            let spec = mneme_doc::datalog::QuerySpec {
                relation: Some("entity".to_owned()),
                ..Default::default()
            };
            blocks.push(crate::preview::Block::Query {
                key: format!("q-{index}"),
                spec: Ok(spec),
                body: Some("entity(Id, Label) :- mneme_entity(Id, _, Label).".to_owned()),
            });
        }

        let outcomes = of_datalog_blocks(Some(&vault), &blocks);
        assert_eq!(outcomes.len(), 18, "all 18 blocks must have an outcome");

        for index in 0..PER_NOTE_LIMIT {
            let outcome = outcomes
                .get(&format!("q-{index}"))
                .expect("in-cap block evaluated");
            assert_ne!(
                outcome.diagnostic.as_ref().map(|d| d.code),
                Some("datalog-query-limit"),
                "block {index} is within PER_NOTE_LIMIT"
            );
        }

        for index in PER_NOTE_LIMIT..18 {
            let outcome = outcomes
                .get(&format!("q-{index}"))
                .expect("over-cap block must have an explicit diagnostic outcome");
            assert_eq!(outcome.status, mneme_datalog::ExecutionStatus::Failed);
            assert!(outcome.truncated);
            assert!(!outcome.exhaustive);
            assert!(!outcome.absence_established);
            let diag = outcome
                .diagnostic
                .as_ref()
                .expect("limit exceeded diagnostic");
            assert_eq!(diag.code, "datalog-query-limit");
            assert_eq!(diag.message, "Per-note query limit (16) exceeded");
        }
    }
}
