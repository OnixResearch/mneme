//! Vein structural clone import and read-only tool oracle verdict ingestion.

use super::index::workspace_status;
use super::payloads::prop_string;
use super::state::{
    lookup_current_record, metadata_page_capacity, query_entities_paged, query_relations_paged,
};
use super::{OracleRequest, RawScope, oracle};

pub(super) fn run_import_clones(
    vault_root: std::path::PathBuf,
    input: &str,
    scope: RawScope<'_>,
    actor: String,
    idempotency_key: Option<String>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let raw = crate::read_input(Some(input))?;
    import_clones_from_str(vault_root, &raw, scope, actor, idempotency_key)
}

fn import_clones_from_str(
    vault_root: std::path::PathBuf,
    raw: &str,
    scope: RawScope<'_>,
    actor: String,
    idempotency_key: Option<String>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let work = prepare_clone_import(vault_root, raw, scope)?;
    let outcome = apply_clone_import(work, raw, actor, idempotency_key)?;
    print_clone_import(&outcome)?;
    Ok(std::process::ExitCode::SUCCESS)
}

struct CloneImportWork {
    workspace: mneme_store::Workspace,
    status: mneme_store::WorkspaceStatus,
    scope: mneme_core::ScopeId,
    drafts: Vec<mneme_store::RecordDraft>,
    stats: oracle::VeinImportStats,
}

struct CloneImportOutcome {
    scope_text: String,
    committed: bool,
    revision: mneme_core::WorkspaceRevisionId,
    records_written: usize,
    stats: oracle::VeinImportStats,
}

struct CloneImportCommit<'a> {
    base: mneme_core::WorkspaceRevisionId,
    scope: &'a mneme_core::ScopeId,
    raw: &'a str,
    actor: String,
    idempotency_key: Option<String>,
    drafts: Vec<mneme_store::RecordDraft>,
}

fn prepare_clone_import(
    vault_root: std::path::PathBuf,
    raw: &str,
    scope: RawScope<'_>,
) -> Result<CloneImportWork, crate::CliError> {
    let report = oracle::parse_vein_report(raw).map_err(crate::CliError::Message)?;
    let scope = crate::parse_scope_id(scope.0)?;
    let workspace = crate::open_workspace(&vault_root)?;
    let status = workspace
        .status()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let next_sequence = status.sequence.saturating_add(1);
    let existing = load_vein_existing_records(&workspace, &scope)?;
    let (drafts, stats) = oracle::build_vein_drafts(&report, &existing, &scope, next_sequence);
    Ok(CloneImportWork {
        workspace,
        status,
        scope,
        drafts,
        stats,
    })
}

fn apply_clone_import(
    work: CloneImportWork,
    raw: &str,
    actor: String,
    idempotency_key: Option<String>,
) -> Result<CloneImportOutcome, crate::CliError> {
    if work.drafts.is_empty() {
        let base = work.status.revision;
        return Ok(work.into_outcome(base, false));
    }
    work.commit(raw, actor, idempotency_key)
}

impl CloneImportWork {
    fn into_outcome(
        self,
        revision: mneme_core::WorkspaceRevisionId,
        committed: bool,
    ) -> CloneImportOutcome {
        clone_import_outcome(
            self.scope.to_string(),
            committed,
            revision,
            self.drafts.len(),
            self.stats,
        )
    }

    fn commit(
        mut self,
        raw: &str,
        actor: String,
        idempotency_key: Option<String>,
    ) -> Result<CloneImportOutcome, crate::CliError> {
        let records_written = self.drafts.len();
        let scope_text = self.scope.to_string();
        let revision = self.apply_commit(raw, actor, idempotency_key)?;
        Ok(clone_import_outcome(
            scope_text,
            true,
            revision,
            records_written,
            self.stats,
        ))
    }

    fn apply_commit(
        &mut self,
        raw: &str,
        actor: String,
        idempotency_key: Option<String>,
    ) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
        let commit = CloneImportCommit {
            base: self.status.revision,
            scope: &self.scope,
            raw,
            actor,
            idempotency_key,
            drafts: std::mem::take(&mut self.drafts),
        };
        commit_clone_import(&mut self.workspace, commit)
    }
}

fn clone_import_outcome(
    scope_text: String,
    committed: bool,
    revision: mneme_core::WorkspaceRevisionId,
    records_written: usize,
    stats: oracle::VeinImportStats,
) -> CloneImportOutcome {
    CloneImportOutcome {
        scope_text,
        committed,
        revision,
        records_written,
        stats,
    }
}

fn commit_clone_import(
    workspace: &mut mneme_store::Workspace,
    commit: CloneImportCommit<'_>,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    let outcome = workspace
        .commit(commit.into_command())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(outcome.revision)
}

impl<'a> CloneImportCommit<'a> {
    fn into_command(self) -> mneme_store::CommitCommand {
        let idempotency_key = self.idempotency_key.unwrap_or_else(|| {
            let digest = mneme_core::ContentDigest::of_source_bytes(self.raw.as_bytes());
            format!("import-clones:{}:{}", self.scope, digest.to_hex())
        });
        mneme_store::CommitCommand {
            base: self.base,
            actor: self.actor,
            scope: self.scope.clone(),
            idempotency_key,
            records: self.drafts,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        }
    }
}

fn print_clone_import(outcome: &CloneImportOutcome) -> Result<(), crate::CliError> {
    crate::print_json(&serde_json::json!({
        "scope": outcome.scope_text.as_str(),
        "committed": outcome.committed,
        "revision": outcome.revision.to_hex(),
        "matchesRead": outcome.stats.matches_read,
        "proposedCloneRelations": outcome.stats.clone_relations,
        "seamClustersRead": outcome.stats.seam_clusters_read,
        "seamClusters": outcome.stats.seam_clusters,
        "proposedMemberOfRelations": outcome.stats.member_of_relations,
        "typeShapeClustersRead": outcome.stats.type_shape_clusters_read,
        "typeShapeClusters": outcome.stats.type_shape_clusters,
        "typeUnits": outcome.stats.type_units,
        "proposedIsomorphicTypeShapes": outcome.stats.isomorphic_type_shape_relations,
        "proposals": outcome.stats.proposals,
        "recordsWritten": outcome.records_written,
    }))
}

fn load_vein_existing_records(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<mneme_core::RecordEnvelope>, crate::CliError> {
    let entity_rows = query_entities_paged(workspace, Some(scope), None)?;
    let mut records = current_records(workspace, &entity_rows)?;
    for meta in &entity_rows {
        let proposal_id = match meta.entity_type.as_str() {
            "seam_cluster" => Some(super::oracle_platonic::seam_cluster_proposal_id(
                meta.record_id,
            )),
            "type_shape_cluster" => Some(super::oracle_platonic::type_shape_cluster_proposal_id(
                meta.record_id,
            )),
            _ => None,
        };
        if let Some(prop_id) = proposal_id
            && let Some(prop) = lookup_current_record(workspace, prop_id)?
        {
            records.push(prop);
        }
    }
    for rel_type in [
        "ast_clone_of",
        "in_repo",
        "member_of",
        "isomorphic_type_shape",
    ] {
        records.extend(current_relation_records(workspace, scope, rel_type)?);
    }
    Ok(records)
}

fn current_records(
    workspace: &mneme_store::Workspace,
    metas: &[mneme_store::EntityMetadata],
) -> Result<Vec<mneme_core::RecordEnvelope>, crate::CliError> {
    let mut records = Vec::with_capacity(metas.len());
    for meta in metas {
        if let Some(rec) = lookup_current_record(workspace, meta.record_id)? {
            records.push(rec);
        }
    }
    Ok(records)
}

fn current_relation_records(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    rel_type: &str,
) -> Result<Vec<mneme_core::RecordEnvelope>, crate::CliError> {
    let mut records = Vec::with_capacity(metadata_page_capacity());
    for meta in query_relations_paged(workspace, Some(scope), Some(rel_type))? {
        if let Some(rec) = lookup_current_record(workspace, meta.record_id)? {
            if rel_type == "ast_clone_of" {
                let prop_id =
                    oracle::det_record_id(&format!("code:proposal:ast_clone_of:{}", rec.record_id));
                if let Some(prop) = lookup_current_record(workspace, prop_id)? {
                    records.push(prop);
                }
            }
            records.push(rec);
        }
    }
    Ok(records)
}

pub(super) fn run_ingest_oracle(
    req: OracleRequest,
) -> Result<std::process::ExitCode, crate::CliError> {
    let raw = crate::read_input(Some(&req.input))?;
    let detected = detect_oracle_format(req.kind, &raw)?;
    if detected == oracle::InputFormat::Vein {
        return import_vein_oracle(req, &raw);
    }
    let verdicts = parse_oracle_verdicts(detected, &raw)?;
    let timestamp = oracle_timestamp(req.at.as_deref())?;
    let session = open_oracle_session(&req)?;
    let (drafts, verdict_count) = build_oracle_drafts(&req, &session, &verdicts, timestamp)?;
    let ingest = commit_oracle_ingest(session, drafts, verdict_count, &raw, req)?;
    print_oracle_ingest(&ingest)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn import_vein_oracle(
    req: OracleRequest,
    raw: &str,
) -> Result<std::process::ExitCode, crate::CliError> {
    import_clones_from_str(
        req.vault_root,
        raw,
        RawScope(req.scope.as_str()),
        req.actor,
        req.idempotency_key,
    )
}

struct OracleSession {
    workspace: mneme_store::Workspace,
    status: mneme_store::WorkspaceStatus,
    scope: mneme_core::ScopeId,
    next_sequence: u64,
}

fn open_oracle_session(req: &OracleRequest) -> Result<OracleSession, crate::CliError> {
    let scope = crate::parse_scope_id(&req.scope)?;
    let workspace = crate::open_workspace(&req.vault_root)?;
    let status = workspace_status(&workspace)?;
    let next_sequence = status.sequence.saturating_add(1);
    Ok(OracleSession {
        workspace,
        status,
        scope,
        next_sequence,
    })
}

fn build_oracle_drafts(
    req: &OracleRequest,
    session: &OracleSession,
    verdicts: &[oracle::ParsedVerdict],
    timestamp: mneme_core::Timestamp,
) -> Result<(Vec<mneme_store::RecordDraft>, u64), crate::CliError> {
    let existing = load_oracle_existing_records(
        &session.workspace,
        &session.scope,
        verdicts,
        req.repo.as_deref(),
        req.git_rev.as_deref(),
    )?;
    let context = oracle_verdict_context(req, session, timestamp);
    Ok(oracle::build_verdict_drafts(verdicts, &existing, &context))
}

fn oracle_verdict_context<'a>(
    req: &'a OracleRequest,
    session: &'a OracleSession,
    timestamp: mneme_core::Timestamp,
) -> oracle::VerdictContext<'a> {
    oracle::VerdictContext {
        scope: &session.scope,
        repo_name: req.repo.as_deref(),
        git_rev: req.git_rev.as_deref(),
        timestamp,
        next_sequence: session.next_sequence,
    }
}

struct OracleIngest {
    scope_text: String,
    committed: bool,
    revision: mneme_core::WorkspaceRevisionId,
    verdict_count: u64,
    records_written: usize,
}

struct OracleCommitIdentity {
    actor: String,
    idempotency_key: String,
}

fn commit_oracle_ingest(
    session: OracleSession,
    drafts: Vec<mneme_store::RecordDraft>,
    verdict_count: u64,
    raw: &str,
    req: OracleRequest,
) -> Result<OracleIngest, crate::CliError> {
    let records_written = drafts.len();
    let is_committed = records_written != 0;
    let scope_text = session.scope.to_string();
    let revision = commit_oracle_if_ingested(session, drafts, raw, req)?;
    Ok(oracle_ingest_outcome(
        scope_text,
        is_committed,
        revision,
        verdict_count,
        records_written,
    ))
}

fn commit_oracle_if_ingested(
    session: OracleSession,
    drafts: Vec<mneme_store::RecordDraft>,
    raw: &str,
    req: OracleRequest,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    if drafts.is_empty() {
        return Ok(session.status.revision);
    }
    let key = oracle_ingest_key(req.idempotency_key, &session.scope, raw);
    let identity = OracleCommitIdentity {
        actor: req.actor,
        idempotency_key: key,
    };
    apply_oracle_commit(session, drafts, identity)
}

fn oracle_ingest_outcome(
    scope_text: String,
    committed: bool,
    revision: mneme_core::WorkspaceRevisionId,
    verdict_count: u64,
    records_written: usize,
) -> OracleIngest {
    OracleIngest {
        scope_text,
        committed,
        revision,
        verdict_count,
        records_written,
    }
}

fn oracle_ingest_key(
    idempotency_key: Option<String>,
    scope: &mneme_core::ScopeId,
    raw: &str,
) -> String {
    idempotency_key.unwrap_or_else(|| {
        let digest = mneme_core::ContentDigest::of_source_bytes(raw.as_bytes());
        format!("ingest-oracle:{scope}:{}", digest.to_hex())
    })
}

fn apply_oracle_commit(
    mut session: OracleSession,
    drafts: Vec<mneme_store::RecordDraft>,
    identity: OracleCommitIdentity,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    commit_oracle(
        &mut session.workspace,
        OracleCommitPlan {
            base: session.status.revision,
            actor: identity.actor,
            scope: session.scope,
            idempotency_key: identity.idempotency_key,
            records: drafts,
        },
    )
}

fn print_oracle_ingest(ingest: &OracleIngest) -> Result<(), crate::CliError> {
    crate::print_json(&serde_json::json!({
        "scope": ingest.scope_text.as_str(),
        "committed": ingest.committed,
        "revision": ingest.revision.to_hex(),
        "verdictsIngested": ingest.verdict_count,
        "recordsWritten": ingest.records_written,
    }))
}

fn detect_oracle_format(
    kind: oracle::InputFormat,
    raw: &str,
) -> Result<oracle::InputFormat, crate::CliError> {
    if kind == oracle::InputFormat::Auto {
        oracle::detect_format(raw).map_err(crate::CliError::Message)
    } else {
        Ok(kind)
    }
}

fn parse_oracle_verdicts(
    detected: oracle::InputFormat,
    raw: &str,
) -> Result<Vec<oracle::ParsedVerdict>, crate::CliError> {
    match detected {
        oracle::InputFormat::CargoTest => {
            oracle::parse_cargo_test(raw).map_err(crate::CliError::Message)
        }
        oracle::InputFormat::CargoOctet => {
            oracle::parse_cargo_octet(raw).map_err(crate::CliError::Message)
        }
        oracle::InputFormat::JustProofs => {
            let environment = oracle::ProofEnvironment::capture(std::env::var_os);
            oracle::parse_just_proofs(raw, &environment).map_err(crate::CliError::Message)
        }
        oracle::InputFormat::Auto | oracle::InputFormat::Vein => Ok(Vec::new()),
    }
}

fn oracle_timestamp(at: Option<&str>) -> Result<mneme_core::Timestamp, crate::CliError> {
    match at {
        Some(text) => mneme_core::Timestamp::parse(text)
            .map_err(|msg| crate::CliError::Message(msg.to_owned())),
        None => crate::now_timestamp(),
    }
}

/// Inputs for one `ingest-oracle` commit decision.
struct OracleCommitPlan {
    base: mneme_core::WorkspaceRevisionId,
    actor: String,
    scope: mneme_core::ScopeId,
    idempotency_key: String,
    records: Vec<mneme_store::RecordDraft>,
}

fn commit_oracle(
    workspace: &mut mneme_store::Workspace,
    plan: OracleCommitPlan,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    let outcome = workspace
        .commit(mneme_store::CommitCommand {
            base: plan.base,
            actor: plan.actor,
            scope: plan.scope,
            idempotency_key: plan.idempotency_key,
            records: plan.records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(outcome.revision)
}

fn load_oracle_existing_records(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    verdicts: &[oracle::ParsedVerdict],
    repo_name: Option<&str>,
    git_rev: Option<&str>,
) -> Result<Vec<mneme_core::RecordEnvelope>, crate::CliError> {
    let file_rows = query_entities_paged(workspace, Some(scope), Some("file"))?;
    let mut existing = OracleExistingRecords::new(file_rows.len());
    collect_oracle_file_entities(workspace, repo_name, file_rows, &mut existing)?;
    let file_entities = std::mem::take(&mut existing.file_entries)
        .into_iter()
        .collect();
    collect_oracle_verdicts(workspace, verdicts, git_rev, &file_entities, &mut existing)?;
    Ok(existing.records)
}

struct OracleExistingRecords {
    records: Vec<mneme_core::RecordEnvelope>,
    seen_ids: std::collections::BTreeSet<mneme_core::RecordId>,
    file_entries: Vec<(String, mneme_core::RecordId)>,
}

impl OracleExistingRecords {
    fn new(file_rows: usize) -> Self {
        Self {
            records: Vec::with_capacity(file_rows.saturating_mul(2)),
            seen_ids: std::collections::BTreeSet::new(),
            file_entries: Vec::with_capacity(file_rows),
        }
    }

    fn insert_current(
        &mut self,
        workspace: &mneme_store::Workspace,
        record_id: mneme_core::RecordId,
    ) -> Result<(), crate::CliError> {
        if self.seen_ids.insert(record_id)
            && let Some(rec) = lookup_current_record(workspace, record_id)?
        {
            self.records.push(rec);
        }
        Ok(())
    }

    fn push_record(&mut self, rec: mneme_core::RecordEnvelope) {
        if self.seen_ids.insert(rec.record_id) {
            self.records.push(rec);
        }
    }
}

fn collect_oracle_file_entities(
    workspace: &mneme_store::Workspace,
    repo_name: Option<&str>,
    file_rows: Vec<mneme_store::EntityMetadata>,
    existing: &mut OracleExistingRecords,
) -> Result<(), crate::CliError> {
    for meta in file_rows {
        let Some(rec) = lookup_current_record(workspace, meta.record_id)? else {
            continue;
        };
        collect_oracle_file_entity(workspace, repo_name, existing, rec)?;
    }
    Ok(())
}

fn collect_oracle_file_entity(
    workspace: &mneme_store::Workspace,
    repo_name: Option<&str>,
    existing: &mut OracleExistingRecords,
    rec: mneme_core::RecordEnvelope,
) -> Result<(), crate::CliError> {
    if oracle_file_matches(&rec, repo_name)
        && let Some(path) = prop_string(&rec, "path").map(str::to_owned)
        && let Some(repo) = prop_string(&rec, "repo").map(str::to_owned)
    {
        let src_id = oracle::det_record_id(&format!("code:source:{repo}:{path}"));
        existing.insert_current(workspace, src_id)?;
        existing.file_entries.push((path, rec.record_id));
    }
    existing.push_record(rec);
    Ok(())
}

fn oracle_file_matches(rec: &mneme_core::RecordEnvelope, repo_name: Option<&str>) -> bool {
    repo_name.is_none_or(|wanted| prop_string(rec, "repo") == Some(wanted))
}

fn collect_oracle_verdicts(
    workspace: &mneme_store::Workspace,
    verdicts: &[oracle::ParsedVerdict],
    git_rev: Option<&str>,
    file_entities: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    existing: &mut OracleExistingRecords,
) -> Result<(), crate::CliError> {
    let rev_tag = git_rev.unwrap_or("unpinned");
    for (idx, v) in verdicts.iter().enumerate() {
        collect_oracle_verdict(workspace, v, (rev_tag, idx), file_entities, existing)?;
    }
    Ok(())
}

fn collect_oracle_verdict(
    workspace: &mneme_store::Workspace,
    verdict: &oracle::ParsedVerdict,
    position: (&str, usize),
    file_entities: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    existing: &mut OracleExistingRecords,
) -> Result<(), crate::CliError> {
    let (rev_tag, idx) = position;
    let seed = oracle_verdict_seed(verdict, rev_tag, idx);
    let ep_id = oracle::det_record_id(&format!("ep:{seed}"));
    let ent_id = oracle::det_record_id(&format!("ent:{seed}"));
    existing.insert_current(workspace, ep_id)?;
    existing.insert_current(workspace, ent_id)?;
    if let Some(file) = verdict.file.as_deref()
        && let Some(&target_id) = file_entities.get(file)
    {
        let rel_id =
            oracle::det_record_id(&format!("code:rel:oracle_verdict:{ent_id}:{target_id}"));
        existing.insert_current(workspace, rel_id)?;
    }
    Ok(())
}

fn oracle_verdict_seed(verdict: &oracle::ParsedVerdict, rev_tag: &str, idx: usize) -> String {
    let file_tag = verdict.file.as_deref().unwrap_or("");
    let code_tag = verdict.code.as_deref().unwrap_or("");
    format!(
        "oracle:{}:{}:{rev_tag}:{file_tag}:{}:{code_tag}:{}:{idx}",
        verdict.tool,
        verdict.verdict,
        oracle::LineTag(verdict.line),
        verdict.summary
    )
}
