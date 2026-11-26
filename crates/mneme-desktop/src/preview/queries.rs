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
        .collect();
    if query_blocks.is_empty() {
        return std::collections::BTreeMap::new();
    }
    let Some(vault) = vault else {
        return std::collections::BTreeMap::new();
    };
    let Ok(mut workspace) = mneme_store::Workspace::open_read_only_with_cache(
        vault.root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
        cache,
    ) else {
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
    for (idx, (key, spec_res, body)) in query_blocks.into_iter().enumerate() {
        let outcome = if idx >= PER_NOTE_LIMIT {
            let (relation, layout) = match spec_res {
                Ok(spec) => (spec.relation.as_deref().unwrap_or("unknown"), spec.layout),
                Err(_) => ("unknown", mneme_doc::datalog::QueryLayout::Table),
            };
            limit_exceeded_outcome(relation, layout, revision)
        } else {
            match spec_res {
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
            }
        };
        outcomes.insert(key.to_owned(), outcome);
    }
    outcomes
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
