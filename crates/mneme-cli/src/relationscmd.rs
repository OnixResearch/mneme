//! Automatic deterministic relation discovery + optional Datalog closure
//! (`mneme memory discover-relations`).
//!
//! Commits every discovered entity and relation strictly as `proposed` records
//! with exact source-document and byte-span provenance. Never auto-promotes
//! beliefs or modifies existing accepted assertions.

pub(crate) mod extract;

use std::collections::{BTreeMap, BTreeSet};

/// CLI options for `mneme memory discover-relations`.
#[derive(Debug, clap::Args)]
pub(crate) struct DiscoverOptions {
    #[arg(long)]
    pub(crate) scope: String,
    #[arg(long, default_value = "local-operator")]
    pub(crate) actor: String,
    #[arg(long)]
    pub(crate) idempotency_key: Option<String>,
    /// Minimum TF-IDF cosine similarity for `lexically_similar` candidate pairs.
    #[arg(long, default_value_t = 0.25)]
    pub(crate) min_cosine: f64,
    /// Maximum lexical neighbors proposed per document.
    #[arg(long, default_value_t = 3)]
    pub(crate) top_k: usize,
    /// Preview discovered entities and relations without committing.
    #[arg(long)]
    pub(crate) dry_run: bool,
    /// Run the built-in Datalog closure query (`shared_artifact`, `co_author`) after discovery.
    #[arg(long)]
    pub(crate) run_datalog: bool,
}

/// Execute `mneme memory discover-relations`.
pub(crate) fn run(
    root: std::path::PathBuf,
    options: DiscoverOptions,
    limits: &crate::DatalogLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    if !options.min_cosine.is_finite() || !(0.0..=1.0).contains(&options.min_cosine) {
        return Err(crate::CliError::Message(
            "--min-cosine must be a finite number in [0.0, 1.0]".to_owned(),
        ));
    }
    let scope = crate::parse_scope_id(&options.scope)?;
    let mut workspace = if options.dry_run {
        mneme_store::Workspace::open_read_only(&root, crate::workspace_config())
            .map_err(|error| crate::CliError::Message(error.to_string()))?
    } else {
        crate::open_workspace(&root)?
    };
    let base_revision = workspace
        .current_revision()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let existing_entities = collect_entities_indexed(&workspace, &scope)?;
    let documents = collect_documents_indexed(&workspace, &scope)?;

    let config = extract::DiscoveryConfig {
        min_cosine: options.min_cosine,
        top_k: options.top_k,
        max_documents: 4096,
    };
    let plan = extract::discover_relations(&documents, &existing_entities, &config);

    let mut new_entities = Vec::new();
    for entity in &plan.entities {
        if !record_exists_or_suppressed(&workspace, entity.record_id)? {
            new_entities.push(entity);
        }
    }
    let mut new_relations = Vec::new();
    for relation in &plan.relations {
        if !record_exists_or_suppressed(&workspace, relation.record_id)? {
            new_relations.push(relation);
        }
    }

    let mut committed_revision = base_revision;
    let mut committed = false;

    if !options.dry_run && (!new_entities.is_empty() || !new_relations.is_empty()) {
        let mut drafts = Vec::with_capacity(new_entities.len() + new_relations.len());
        for entity in &new_entities {
            drafts.push(build_entity_draft(entity, &scope));
        }
        for relation in &new_relations {
            drafts.push(build_relation_draft(relation, &scope));
        }
        let key = options
            .idempotency_key
            .unwrap_or_else(|| format!("discover-relations-{}-{}", scope, base_revision.to_hex()));
        let outcome = workspace
            .commit(mneme_store::CommitCommand {
                base: base_revision,
                actor: options.actor,
                scope: scope.clone(),
                idempotency_key: key,
                records: drafts,
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        committed_revision = outcome.revision;
        committed = true;
    }

    let datalog_summary = if options.run_datalog {
        Some(run_builtin_datalog(
            &mut workspace,
            &scope,
            committed_revision,
            limits,
        )?)
    } else {
        None
    };

    let mut counts_by_type: BTreeMap<&str, usize> = BTreeMap::new();
    for relation in &new_relations {
        *counts_by_type
            .entry(relation.relation_type.as_str())
            .or_insert(0) += 1;
    }

    let output = serde_json::json!({
        "scope": scope.to_string(),
        "baseRevision": base_revision.to_hex(),
        "revision": committed_revision.to_hex(),
        "dryRun": options.dry_run,
        "committed": committed,
        "documentsScanned": documents.len(),
        "discoveredEntities": plan.entities.len(),
        "discoveredRelations": plan.relations.len(),
        "newEntities": new_entities.len(),
        "newRelations": new_relations.len(),
        "newRelationsByType": counts_by_type,
        "datalog": datalog_summary,
    });
    crate::print_json(&output)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn record_exists_or_suppressed(
    workspace: &mneme_store::Workspace,
    record_id: mneme_core::RecordId,
) -> Result<bool, crate::CliError> {
    match workspace.current_record(record_id) {
        Ok(Some(_)) | Err(mneme_store::Failure::RetentionSuppressed { .. }) => Ok(true),
        Ok(None) => Ok(false),
        Err(error) => Err(crate::CliError::Message(error.to_string())),
    }
}

fn collect_entities_indexed(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<extract::EntityInput>, crate::CliError> {
    let mut entities = Vec::new();
    let mut after = None;
    loop {
        let page = workspace
            .query_entities(&mneme_store::EntityQuery {
                scope: Some(scope.clone()),
                entity_type: None,
                external_id: None,
                after,
                limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
            })
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        for row in page.items {
            entities.push(extract::EntityInput {
                entity_id: row.record_id,
                entity_type: row.entity_type,
                label: row.label,
            });
        }
        if !page.has_more {
            break;
        }
        after = page.next_after;
    }
    Ok(entities)
}

fn collect_documents_indexed(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<extract::DocumentInput>, crate::CliError> {
    let mut inputs = Vec::new();
    let mut after = None;
    loop {
        let page = workspace
            .query_documents(&mneme_store::DocumentQuery {
                scope: Some(scope.clone()),
                path: None,
                after,
                limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
            })
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        for doc in page.items {
            let Ok(Some(record)) = workspace.current_record(doc.record_id) else {
                continue;
            };
            let Some(entity_id) = extract_local_ref(&record, "entity") else {
                continue;
            };
            let Some(src_id) = doc.source_revision_id else {
                continue;
            };
            let Ok(Some(src_rec)) = workspace.current_record(src_id) else {
                continue;
            };
            let Some(content_val) = src_rec.payload.get("content") else {
                continue;
            };
            let Ok(mneme_core::SourceContent::Retained(retained)) =
                mneme_core::SourceContent::from_value(content_val, &mneme_core::Path::root())
            else {
                continue;
            };
            let Ok(bytes) = mneme_store::payload::read(workspace.root(), retained.digest()) else {
                continue;
            };
            let Ok(text) = String::from_utf8(bytes) else {
                continue;
            };
            inputs.push(extract::DocumentInput {
                entity_id,
                document_id: doc.record_id,
                title: doc.title,
                text,
            });
        }
        if !page.has_more {
            break;
        }
        after = page.next_after;
    }
    Ok(inputs)
}

fn extract_local_ref(
    record: &mneme_core::RecordEnvelope,
    field: &str,
) -> Option<mneme_core::RecordId> {
    let value = record.payload.get(field)?;
    let outer = value.as_record()?;
    if outer.label().as_symbol()?.as_str() != "local-ref" {
        return None;
    }
    let id_rec = outer.fields().first()?.as_record()?;
    if id_rec.label().as_symbol()?.as_str() != "record-id" {
        return None;
    }
    let hex = id_rec.fields().first()?.as_string()?;
    mneme_core::RecordId::from_hex(hex).ok()
}

fn build_entity_draft(
    entity: &extract::ProposedEntity,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    let props = mneme_core::Value::symbol_dictionary([(
        mneme_core::Symbol::from("external-id"),
        mneme_core::Value::string(entity.external_id.clone()),
    )]);
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(entity.entity_type.clone()),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(entity.label.clone()),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: entity.record_id,
        revision_id: entity.revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn build_relation_draft(
    relation: &extract::ProposedRelation,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    let local_ref = |id: mneme_core::RecordId| {
        mneme_core::Value::record(
            mneme_core::Value::symbol("local-ref"),
            vec![id.to_value(), mneme_core::Value::symbol("entity")],
        )
    };
    let props = mneme_core::Value::symbol_dictionary(relation.properties.iter().map(|(k, v)| {
        let val = if k == "status" {
            mneme_core::Value::symbol(v.clone())
        } else {
            mneme_core::Value::string(v.clone())
        };
        (mneme_core::Symbol::from(k.as_str()), val)
    }));
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(relation.relation_type.clone()),
        ),
        (mneme_core::Symbol::from("from"), local_ref(relation.from)),
        (mneme_core::Symbol::from("to"), local_ref(relation.to)),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: relation.record_id,
        revision_id: relation.revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn run_builtin_datalog(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    limits: &crate::DatalogLimits,
) -> Result<serde_json::Value, crate::CliError> {
    let bundle = builtin_closure_bundle()?;
    let mut service = mneme_datalog::Service::new(workspace);
    let build = service
        .build(mneme_datalog::BuildRequest {
            actor: "auto-relation-discovery".to_owned(),
            scope: scope.clone(),
            revision,
            bundle,
            limits: limits.limits(),
            publish: false,
            incomplete_extents: BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let shared = service
        .query_build(&build, mneme_datalog::Query::all("shared_artifact", 100))
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let co_author = service
        .query_build(&build, mneme_datalog::Query::all("co_author", 100))
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    Ok(serde_json::json!({
        "sharedArtifactRows": shared.rows.len(),
        "sharedArtifactStatus": shared.status.name(),
        "coAuthorRows": co_author.rows.len(),
        "coAuthorStatus": co_author.status.name(),
    }))
}

fn builtin_closure_bundle() -> Result<mneme_datalog::RuleBundle, crate::CliError> {
    let var = |name: &str| {
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("kind"),
                mneme_core::Value::symbol("variable"),
            ),
            (
                mneme_core::Symbol::from("name"),
                mneme_core::Value::string(name),
            ),
        ])
    };
    let const_sym = |val: &str| {
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("kind"),
                mneme_core::Value::symbol("constant"),
            ),
            (
                mneme_core::Symbol::from("value"),
                mneme_core::Value::symbol(val),
            ),
        ])
    };
    let atom = |pred: &str, terms: Vec<mneme_core::Value>| {
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("predicate"),
                mneme_core::Value::string(pred),
            ),
            (
                mneme_core::Symbol::from("terms"),
                mneme_core::Value::sequence(terms),
            ),
        ])
    };
    let pos = |a: mneme_core::Value| {
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("kind"),
                mneme_core::Value::symbol("positive"),
            ),
            (mneme_core::Symbol::from("atom"), a),
        ])
    };
    let rule = |id: &str, head: mneme_core::Value, body: Vec<mneme_core::Value>| {
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("id"),
                mneme_core::Value::string(id),
            ),
            (mneme_core::Symbol::from("head"), head),
            (
                mneme_core::Symbol::from("body"),
                mneme_core::Value::sequence(body),
            ),
        ])
    };

    let bundle_val = mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("id"),
            mneme_core::Value::string("builtin-auto-relations"),
        ),
        (
            mneme_core::Symbol::from("version"),
            mneme_core::Value::string("1"),
        ),
        (
            mneme_core::Symbol::from("schema-version"),
            mneme_core::Value::integer(3),
        ),
        (
            mneme_core::Symbol::from("base-predicates"),
            mneme_core::Value::symbol_dictionary([
                (
                    mneme_core::Symbol::from("entity"),
                    mneme_core::Value::integer(3),
                ),
                (
                    mneme_core::Symbol::from("relation"),
                    mneme_core::Value::integer(3),
                ),
            ]),
        ),
        (
            mneme_core::Symbol::from("complete-predicates"),
            mneme_core::Value::sequence(vec![
                mneme_core::Value::string("entity"),
                mneme_core::Value::string("relation"),
            ]),
        ),
        (
            mneme_core::Symbol::from("rules"),
            mneme_core::Value::sequence(vec![
                rule(
                    "shared-repo",
                    atom("shared_artifact", vec![var("A"), var("B"), var("Target")]),
                    vec![
                        pos(atom(
                            "relation",
                            vec![const_sym("links_repo"), var("A"), var("Target")],
                        )),
                        pos(atom(
                            "relation",
                            vec![const_sym("links_repo"), var("B"), var("Target")],
                        )),
                    ],
                ),
                rule(
                    "shared-paper",
                    atom("shared_artifact", vec![var("A"), var("B"), var("Target")]),
                    vec![
                        pos(atom(
                            "relation",
                            vec![const_sym("cites_arxiv"), var("A"), var("Target")],
                        )),
                        pos(atom(
                            "relation",
                            vec![const_sym("cites_arxiv"), var("B"), var("Target")],
                        )),
                    ],
                ),
                rule(
                    "co-author",
                    atom("co_author", vec![var("A"), var("B"), var("Author")]),
                    vec![
                        pos(atom(
                            "relation",
                            vec![const_sym("authored_by"), var("A"), var("Author")],
                        )),
                        pos(atom(
                            "relation",
                            vec![const_sym("authored_by"), var("B"), var("Author")],
                        )),
                    ],
                ),
            ]),
        ),
    ]);
    mneme_api::parse_bundle(&bundle_val, &mneme_core::Path::root())
        .map_err(|error| crate::CliError::Message(crate::api_error_text(&error)))
}
