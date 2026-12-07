//! End-to-end stdio MCP tests for the context compiler and the bounded
//! reasoning tools (#175).

use std::io::{BufRead, Write};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const AS_OF: &str = "2026-01-01T00:00:00Z";
const SOURCE_A: u8 = 0x11;
const SOURCE_B: u8 = 0x12;
const SOURCE_OTHER: u8 = 0x13;
const CLAIM_SINGLE: u8 = 0x31;
const CLAIM_CORROBORATED: u8 = 0x32;
const EVIDENCE_SINGLE_A: u8 = 0x21;
const EVIDENCE_CORROBORATED_A: u8 = 0x22;
const EVIDENCE_CORROBORATED_B: u8 = 0x23;
const SOURCE_A_TEXT: &[u8] = b"cedar alpha notes: the cedar store uses a write-ahead log";
const SOURCE_B_TEXT: &[u8] = b"cedar beta notes: the cedar store replicates by quorum";
const SOURCE_OTHER_TEXT: &[u8] = b"cedar foreign notes: another project keeps its own store";

fn scope() -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        "cedar",
    )?)
}

fn other_scope() -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        "other",
    )?)
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

/// One workspace with a session authorized for `project:cedar` only.
struct Fixture {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    session: std::path::PathBuf,
}

impl Fixture {
    fn new() -> TestResult<Self> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let mut workspace = mneme_store::Workspace::create(
            &root,
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )?;
        seed(&mut workspace)?;
        let session = temp.path().join("session.json");
        std::fs::write(
            &session,
            serde_json::to_vec(&serde_json::json!({
                "principal": "context-agent",
                "workspace_root": root,
                "scopes": ["project:cedar"]
            }))?,
        )?;
        Ok(Fixture {
            _temp: temp,
            root,
            session,
        })
    }

    fn open(&self) -> TestResult<mneme_store::Workspace> {
        Ok(mneme_store::Workspace::open(
            &self.root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?)
    }

    /// The committed revision and eligibility generation.
    fn state(&self) -> TestResult<(mneme_core::WorkspaceRevisionId, u64)> {
        let workspace = self.open()?;
        Ok((
            workspace.current_revision()?,
            workspace.eligibility_generation()?,
        ))
    }

    fn serve(&self) -> TestResult<Mcp> {
        self.serve_with(&[])
    }

    fn serve_with(&self, removed: &[&str]) -> TestResult<Mcp> {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"));
        command
            .args(["agent", "mcp", "--session"])
            .arg(&self.session)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        for name in removed {
            command.env_remove(name);
        }
        let mut child = command.spawn()?;
        let stdout = child.stdout.take().ok_or("MCP stdout")?;
        Ok(Mcp {
            child,
            lines: std::io::BufReader::new(stdout).lines(),
            next_id: 1,
        })
    }
}

/// One long-lived stdio MCP server.
struct Mcp {
    child: std::process::Child,
    lines: std::io::Lines<std::io::BufReader<std::process::ChildStdout>>,
    next_id: u64,
}

impl Mcp {
    fn request(
        &mut self,
        method: &str,
        params: serde_json::Value,
    ) -> TestResult<serde_json::Value> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let stdin = self.child.stdin.as_mut().ok_or("MCP stdin")?;
        writeln!(
            stdin,
            "{}",
            serde_json::json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
        )?;
        stdin.flush()?;
        let line = self.lines.next().ok_or("MCP closed stdout")??;
        let frame: serde_json::Value = serde_json::from_str(&line)?;
        assert_eq!(frame["id"], id, "response frame id");
        Ok(frame)
    }

    fn call(&mut self, name: &str, arguments: serde_json::Value) -> TestResult<Reply> {
        let frame = self.request(
            "tools/call",
            serde_json::json!({ "name": name, "arguments": arguments }),
        )?;
        let text = frame["result"]["content"][0]["text"]
            .as_str()
            .ok_or_else(|| format!("tool text missing: {frame}"))?
            .to_owned();
        let is_error = frame["result"]["isError"]
            .as_bool()
            .ok_or_else(|| format!("isError missing: {frame}"))?;
        Ok(Reply { text, is_error })
    }

    fn finish(mut self) -> TestResult {
        drop(self.child.stdin.take());
        let status = self.child.wait()?;
        assert!(status.success(), "MCP server exits cleanly");
        Ok(())
    }
}

/// One tool result: its text and whether it is an error.
struct Reply {
    text: String,
    is_error: bool,
}

impl Reply {
    fn json(&self) -> TestResult<serde_json::Value> {
        assert!(!self.is_error, "unexpected tool error: {}", self.text);
        Ok(serde_json::from_str(&self.text)?)
    }

    /// The API error class of a structured error document.
    fn error_code(&self) -> TestResult<String> {
        assert!(self.is_error, "expected a tool error: {}", self.text);
        let value = mneme_core::decode_document(&self.text)?;
        let code = field(field(&value, "error")?, "code")?
            .as_symbol()
            .ok_or("error code symbol")?;
        Ok(code.as_str().to_owned())
    }
}

fn field<'a>(value: &'a mneme_core::Value, name: &str) -> TestResult<&'a mneme_core::Value> {
    Ok(value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)))
        .ok_or_else(|| format!("missing field {name}"))?)
}

fn batch(
    key: &str,
    scope: mneme_core::ScopeId,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> mneme_memory::Batch {
    mneme_memory::Batch {
        actor: "fixture-author".to_owned(),
        scope,
        idempotency_key: key.to_owned(),
        records,
        source_blobs,
        publications: Vec::new(),
    }
}

fn commit(workspace: &mut mneme_store::Workspace, batch: mneme_memory::Batch) -> TestResult {
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine.commit(batch)?;
    Ok(())
}

fn seed(workspace: &mut mneme_store::Workspace) -> TestResult {
    seed_entities(workspace)?;
    for (key, id, text, scope) in [
        ("source-a", SOURCE_A, SOURCE_A_TEXT, scope()?),
        ("source-b", SOURCE_B, SOURCE_B_TEXT, scope()?),
        (
            "source-other",
            SOURCE_OTHER,
            SOURCE_OTHER_TEXT,
            other_scope()?,
        ),
    ] {
        let path = format!("{key}.txt");
        let (source, blob) = mneme_memory::build_source(
            rid(id),
            rev(id),
            &scope,
            mneme_memory::SourceOptions {
                bytes: text,
                media_type: "text/plain",
                entity: Some(mneme_core::fixtures::entity_id()),
                path_hint: Some(&path),
            },
        )?;
        commit(workspace, batch(key, scope, vec![source], vec![blob]))?;
    }
    seed_claims(workspace)?;
    accept(workspace, CLAIM_SINGLE, 0x41)?;
    accept(workspace, CLAIM_CORROBORATED, 0x42)
}

/// The fixture entity plus two papers for the Datalog projection.
fn seed_entities(workspace: &mut mneme_store::Workspace) -> TestResult {
    let entity = mneme_core::fixtures::entity();
    let mut drafts = vec![mneme_store::RecordDraft {
        schema_version: entity.schema_version,
        kind: entity.kind,
        record_id: entity.record_id,
        revision_id: entity.revision_id,
        predecessor: entity.predecessor,
        scope: scope()?,
        payload: entity.payload,
    }];
    for (byte, label) in [(0x61, "Alpha Paper"), (0x62, "Beta Paper")] {
        drafts.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: rid(byte),
            revision_id: rev(byte),
            predecessor: None,
            scope: scope()?,
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol("paper"),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(label),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::dictionary([]),
                ),
            ]),
        });
    }
    commit(workspace, batch("entities", scope()?, drafts, Vec::new()))
}

/// Supporting evidence citing bytes `0..=4` of one source.
fn evidence(id: u8, claim: u8, source: u8) -> TestResult<mneme_store::RecordDraft> {
    Ok(mneme_memory::build_evidence(
        rid(id),
        rev(id),
        &scope()?,
        mneme_memory::EvidenceOptions {
            assertion: rid(claim),
            source: rid(source),
            source_revision: rev(source),
            span: Some(mneme_core::SourceSpan::new(0, 4)?),
            anchor: Some("cedar"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    ))
}

fn claim(
    id: u8,
    predicate: &str,
    value: &str,
    cites: &[u8],
) -> TestResult<mneme_store::RecordDraft> {
    let references: Vec<mneme_core::Reference> = cites
        .iter()
        .map(|byte| mneme_core::Reference::local(rid(*byte), mneme_core::RecordKind::Evidence))
        .collect();
    Ok(mneme_memory::build_proposed_assertion(
        rid(id),
        rev(id),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate,
            value: mneme_core::Value::String(value.to_owned()),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "fixture-author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &references,
            extraction: None,
            superseded_by: None,
        },
    ))
}

/// One claim cited only by source A, one corroborated by sources A and B.
fn seed_claims(workspace: &mut mneme_store::Workspace) -> TestResult {
    let records = vec![
        evidence(EVIDENCE_SINGLE_A, CLAIM_SINGLE, SOURCE_A)?,
        claim(
            CLAIM_SINGLE,
            "cedar_journal",
            "cedar write-ahead log",
            &[EVIDENCE_SINGLE_A],
        )?,
        evidence(EVIDENCE_CORROBORATED_A, CLAIM_CORROBORATED, SOURCE_A)?,
        evidence(EVIDENCE_CORROBORATED_B, CLAIM_CORROBORATED, SOURCE_B)?,
        claim(
            CLAIM_CORROBORATED,
            "cedar_store",
            "cedar replicated store",
            &[EVIDENCE_CORROBORATED_A, EVIDENCE_CORROBORATED_B],
        )?,
    ];
    commit(workspace, batch("claims", scope()?, records, Vec::new()))
}

fn accept(workspace: &mut mneme_store::Workspace, claim: u8, decision: u8) -> TestResult {
    let base = workspace.current_revision()?;
    let current = workspace
        .record_revisions(rid(claim))?
        .last()
        .cloned()
        .ok_or("claim revision")?;
    let decision_draft = mneme_memory::build_decision(
        rid(decision),
        rev(decision),
        &scope()?,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: rid(claim),
            actor: "fixture-author",
            policy: "fixture-policy/v1",
            input_revision: base,
            outcome: "accepted",
            rationale: "accepted for the context compiler fixture",
            evidence: &[],
            related: &[],
        },
    );
    let accepted = mneme_memory::build_assertion_revision(
        &current,
        rev(decision.saturating_add(0x10)),
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(rid(decision), mneme_core::RecordKind::Decision),
        None,
    );
    let key = format!("accept-{claim}");
    commit(
        workspace,
        batch(&key, scope()?, vec![decision_draft, accepted], Vec::new()),
    )
}

fn compile_arguments(token_budget: u32, max_bytes: Option<u32>) -> serde_json::Value {
    let mut arguments = serde_json::json!({
        "contract_version": 1,
        "request_id": "compile",
        "scope": "project:cedar",
        "task": "cedar store",
        "as_of": AS_OF,
        "token_budget": token_budget,
    });
    if let (Some(bytes), Some(object)) = (max_bytes, arguments.as_object_mut()) {
        object.insert("max_bytes".to_owned(), serde_json::json!(bytes));
    }
    arguments
}

/// Every root source id the packet's evidence groups name, one per group.
fn evidence_roots(packet: &serde_json::Value) -> TestResult<Vec<Vec<String>>> {
    let groups = packet["evidence"].as_array().ok_or("evidence array")?;
    let mut roots = Vec::with_capacity(groups.len());
    for group in groups {
        let ids = group["roots"]
            .as_array()
            .ok_or("roots array")?
            .iter()
            .filter_map(|root| root["source_id"].as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        roots.push(ids);
    }
    Ok(roots)
}

fn tool_names(listing: &serde_json::Value) -> TestResult<Vec<String>> {
    Ok(listing["result"]["tools"]
        .as_array()
        .ok_or("tools array")?
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect())
}

#[test]
fn tools_list_registers_the_context_compiler_and_reasoning_tools() -> TestResult {
    let fixture = Fixture::new()?;
    let mut mcp = fixture.serve()?;
    let listing = mcp.request("tools/list", serde_json::json!({}))?;
    let names = tool_names(&listing)?;
    let tools = listing["result"]["tools"].as_array().ok_or("tools array")?;
    for name in [
        "mneme_compile_context",
        "mneme_blast_radius",
        "mneme_query_datalog",
        "mneme_reason_prolog",
    ] {
        assert!(names.iter().any(|known| known == name), "missing {name}");
        let tool = tools
            .iter()
            .find(|tool| tool["name"] == name)
            .ok_or("tool schema")?;
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        let required = tool["inputSchema"]["required"]
            .as_array()
            .ok_or("required list")?;
        assert!(
            required.iter().any(|field| field == "scope"),
            "{name} scope"
        );
    }
    mcp.finish()
}

#[test]
fn compile_context_is_deterministic_cited_and_root_deduplicated() -> TestResult {
    let fixture = Fixture::new()?;
    let (revision, generation) = fixture.state()?;
    let mut mcp = fixture.serve()?;
    let first = mcp.call("mneme_compile_context", compile_arguments(8192, None))?;
    let second = mcp.call("mneme_compile_context", compile_arguments(8192, None))?;
    assert_eq!(first.text, second.text, "one snapshot compiles one packet");
    let packet = first.json()?;
    assert_eq!(packet["format"], "mneme.context-packet");
    assert_eq!(packet["revision"], revision.to_hex());
    assert_eq!(packet["eligibility_generation"], generation);
    assert_eq!(packet["ledger"]["revision"], revision.to_hex());
    assert_eq!(packet["boundary"]["may_change_scope"], false);
    let text_bytes = u64::try_from(first.text.len())?;
    assert_eq!(packet["budget"]["serialized_bytes"], text_bytes);
    assert_eq!(packet["budget"]["estimated_tokens"], text_bytes.div_ceil(4));

    let roots = evidence_roots(&packet)?;
    let source_a = rid(SOURCE_A).to_hex();
    let source_b = rid(SOURCE_B).to_hex();
    let only_a = roots
        .iter()
        .filter(|ids| **ids == [source_a.clone()])
        .count();
    assert_eq!(only_a, 1, "source A is one corroboration root: {roots:?}");
    assert!(
        roots.iter().any(|ids| *ids == [source_b.clone()]),
        "{roots:?}"
    );
    assert!(
        roots
            .iter()
            .all(|ids| *ids == [source_a.clone()] || *ids == [source_b.clone()]),
        "no out-of-scope root: {roots:?}"
    );
    assert_exact_citation(&packet, &source_a, rid(EVIDENCE_SINGLE_A))?;
    assert_exact_citation(&packet, &source_a, rid(EVIDENCE_CORROBORATED_A))?;
    assert_exact_citation(&packet, &source_b, rid(EVIDENCE_CORROBORATED_B))?;
    let groups = packet["evidence"].as_array().ok_or("evidence")?;
    assert!(groups.iter().all(|group| group["data_only"] == true));
    mcp.finish()
}

/// The root group of `source` holds the exact span cited by `evidence`.
fn assert_exact_citation(
    packet: &serde_json::Value,
    source: &str,
    evidence: mneme_core::RecordId,
) -> TestResult {
    let groups = packet["evidence"].as_array().ok_or("evidence")?;
    let group = groups
        .iter()
        .find(|group| group["roots"][0]["source_id"] == source)
        .ok_or("root group")?;
    let citations = group["citations"].as_array().ok_or("citations")?;
    let citation = citations
        .iter()
        .find(|citation| citation["evidence_id"] == evidence.to_hex())
        .ok_or_else(|| format!("citation for {evidence:?} in {group}"))?;
    assert_eq!(citation["source_id"], source);
    assert_eq!(citation["byte_start"], 0);
    assert_eq!(citation["byte_end"], 4);
    let revision = group["roots"][0]["source_revision"].clone();
    assert_eq!(citation["source_revision"], revision);
    Ok(())
}

#[test]
fn compile_context_respects_tight_budgets_with_an_omissions_ledger() -> TestResult {
    let fixture = Fixture::new()?;
    let mut mcp = fixture.serve()?;
    for (token_budget, max_bytes, binding) in [
        (256_u32, None, "token_budget"),
        (8192, Some(1200_u32), "max_bytes"),
    ] {
        let reply = mcp.call(
            "mneme_compile_context",
            compile_arguments(token_budget, max_bytes),
        )?;
        let limit = u64::from(max_bytes.unwrap_or(u32::MAX)).min(u64::from(token_budget) * 4);
        let length = u64::try_from(reply.text.len())?;
        assert!(length <= limit, "{length} bytes exceed {limit}");
        let packet = reply.json()?;
        let omitted = &packet["ledger"]["omitted_items"];
        assert!(omitted["count"].as_u64().ok_or("count")? > 0, "{packet}");
        let reasons = omitted["reasons"].as_array().ok_or("reasons")?;
        assert!(
            reasons.iter().any(|reason| reason["reason"] == binding),
            "{binding} omission recorded: {reasons:?}"
        );
        assert_eq!(packet["ledger"]["complete"], false);
    }
    let unbounded = mcp.call("mneme_compile_context", compile_arguments(8192, None))?;
    let full = unbounded.json()?;
    let full_count = full["evidence"].as_array().ok_or("evidence")?.len();
    let tight = mcp.call("mneme_compile_context", compile_arguments(256, None))?;
    let trimmed = tight.json()?;
    let trimmed_count = trimmed["evidence"].as_array().ok_or("evidence")?.len();
    assert!(trimmed_count < full_count, "evidence was trimmed");
    let over = mcp.call("mneme_compile_context", compile_arguments(65_536, None))?;
    assert_eq!(
        over.error_code()?,
        "limit",
        "token_budget above the hard cap"
    );
    mcp.finish()
}

/// Forget one source through the typed MCP tool; logical withdrawal is what
/// the read paths depend on, so a `partial` physical cleanup is accepted.
fn forget_source(mcp: &mut Mcp, fixture: &Fixture, source: u8) -> TestResult {
    let (base, _) = fixture.state()?;
    let reply = mcp.call(
        "mneme_forget",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "forget-source",
            "scope": "project:cedar",
            "base_revision": base.to_hex(),
            "idempotency_key": "forget-source",
            "selector": { "kind": "source", "target": rid(source).to_hex() }
        }),
    )?;
    let value = mneme_core::decode_document(&reply.text)?;
    let withdrawn = field(field(&value, "data")?, "logical-withdrawal")?;
    assert_eq!(
        *withdrawn,
        mneme_core::Value::Boolean(true),
        "forget did not withdraw: {}",
        reply.text
    );
    Ok(())
}

#[test]
fn compile_context_refuses_cross_scope_and_excludes_forgotten_sources() -> TestResult {
    let fixture = Fixture::new()?;
    let mut mcp = fixture.serve()?;
    let mut cross = compile_arguments(8192, None);
    if let Some(object) = cross.as_object_mut() {
        object.insert("scope".to_owned(), serde_json::json!("project:other"));
    }
    let denied = mcp.call("mneme_compile_context", cross)?;
    assert_eq!(denied.error_code()?, "denied");
    let mut unknown = compile_arguments(8192, None);
    if let Some(object) = unknown.as_object_mut() {
        object.insert("widen".to_owned(), serde_json::json!(true));
    }
    let refused = mcp.call("mneme_compile_context", unknown)?;
    assert_eq!(refused.error_code()?, "invalid-input");

    forget_source(&mut mcp, &fixture, SOURCE_A)?;
    let (revision, generation) = fixture.state()?;
    let packet = mcp
        .call("mneme_compile_context", compile_arguments(8192, None))?
        .json()?;
    assert_eq!(packet["revision"], revision.to_hex());
    assert_eq!(packet["eligibility_generation"], generation);
    let source_a = rid(SOURCE_A).to_hex();
    assert!(
        !packet.to_string().contains(&source_a),
        "forgotten source A leaked into {packet}"
    );
    let roots = evidence_roots(&packet)?;
    assert!(
        roots.iter().any(|ids| *ids == [rid(SOURCE_B).to_hex()]),
        "{roots:?}"
    );
    mcp.finish()
}

fn blast_arguments(target: u8, scope: &str) -> serde_json::Value {
    serde_json::json!({
        "contract_version": 1,
        "request_id": "blast",
        "scope": scope,
        "target_record_id": rid(target).to_hex(),
        "as_of": AS_OF,
    })
}

fn conclusion_ids(report: &serde_json::Value, name: &str) -> TestResult<Vec<String>> {
    Ok(report[name]
        .as_array()
        .ok_or_else(|| format!("{name} array"))?
        .iter()
        .filter_map(|row| row["claim_id"].as_str().map(str::to_owned))
        .collect())
}

#[test]
fn blast_radius_separates_collapsing_from_surviving_without_mutation() -> TestResult {
    let fixture = Fixture::new()?;
    let before = fixture.state()?;
    let mut mcp = fixture.serve()?;
    let report = mcp
        .call(
            "mneme_blast_radius",
            blast_arguments(SOURCE_A, "project:cedar"),
        )?
        .json()?;
    assert_eq!(fixture.state()?, before, "blast radius writes nothing");
    assert_eq!(report["mutated"], false);
    assert_eq!(report["revision"], before.0.to_hex());
    assert_eq!(report["complete"], true, "{report}");
    let collapsing = conclusion_ids(&report, "collapsing_conclusions")?;
    let surviving = conclusion_ids(&report, "surviving_conclusions")?;
    assert_eq!(collapsing, [rid(CLAIM_SINGLE).to_hex()], "{report}");
    assert_eq!(surviving, [rid(CLAIM_CORROBORATED).to_hex()], "{report}");
    let survivor = &report["surviving_conclusions"][0];
    let kept = survivor["surviving_roots"].as_array().ok_or("roots")?;
    assert!(
        kept.iter()
            .all(|root| root["source_id"] == rid(SOURCE_B).to_hex())
    );
    assert_eq!(kept.len(), 1);
    let lost = report["collapsing_conclusions"][0]["lost_roots"][0]["source_id"].clone();
    assert_eq!(lost, rid(SOURCE_A).to_hex());

    let unaffected = mcp
        .call(
            "mneme_blast_radius",
            blast_arguments(SOURCE_B, "project:cedar"),
        )?
        .json()?;
    assert_eq!(
        conclusion_ids(&unaffected, "collapsing_conclusions")?.len(),
        0
    );
    let premise = mcp
        .call(
            "mneme_blast_radius",
            blast_arguments(CLAIM_SINGLE, "project:cedar"),
        )?
        .json()?;
    assert_eq!(premise["target"]["kind"], "assertion");
    assert_eq!(fixture.state()?, before, "repeated queries write nothing");
    mcp.finish()
}

#[test]
fn blast_radius_fails_closed_on_scope_erasure_and_limits() -> TestResult {
    let fixture = Fixture::new()?;
    let mut mcp = fixture.serve()?;
    let foreign = mcp.call(
        "mneme_blast_radius",
        blast_arguments(SOURCE_OTHER, "project:cedar"),
    )?;
    assert_eq!(foreign.error_code()?, "unavailable", "out-of-scope target");
    let denied = mcp.call(
        "mneme_blast_radius",
        blast_arguments(SOURCE_OTHER, "project:other"),
    )?;
    assert_eq!(denied.error_code()?, "denied");
    let mut over = blast_arguments(SOURCE_A, "project:cedar");
    if let Some(object) = over.as_object_mut() {
        object.insert(
            "limits".to_owned(),
            serde_json::json!({ "max_rows": 100_000 }),
        );
    }
    assert_eq!(mcp.call("mneme_blast_radius", over)?.error_code()?, "limit");

    forget_source(&mut mcp, &fixture, SOURCE_A)?;
    let forgotten = mcp.call(
        "mneme_blast_radius",
        blast_arguments(SOURCE_A, "project:cedar"),
    )?;
    assert_eq!(forgotten.error_code()?, "unavailable", "forgotten target");
    mcp.finish()
}

fn datalog_arguments(limits: serde_json::Value, scope: &str) -> serde_json::Value {
    serde_json::json!({
        "contract_version": 1,
        "request_id": "datalog",
        "scope": scope,
        "relation": "known_entity",
        "bundle": {
            "id": "context-compiler-entities",
            "version": "1",
            "schema-version": 3,
            "base-predicates": { "entity": 3 },
            "complete-predicates": [],
            "rules": [{
                "id": "known-entity",
                "head": {
                    "predicate": "known_entity",
                    "terms": [
                        { "kind": { "$symbol": "variable" }, "name": "E" },
                        { "kind": { "$symbol": "variable" }, "name": "Name" }
                    ]
                },
                "body": [{
                    "kind": { "$symbol": "positive" },
                    "atom": {
                        "predicate": "entity",
                        "terms": [
                            { "kind": { "$symbol": "variable" }, "name": "E" },
                            { "kind": { "$symbol": "variable" }, "name": "Type" },
                            { "kind": { "$symbol": "variable" }, "name": "Name" }
                        ]
                    }
                }]
            }]
        },
        "limits": limits,
    })
}

#[test]
fn query_datalog_bounds_rows_and_refuses_ceiling_and_scope_violations() -> TestResult {
    let fixture = Fixture::new()?;
    let before = fixture.state()?;
    let mut mcp = fixture.serve()?;
    let full = mcp
        .call(
            "mneme_query_datalog",
            datalog_arguments(serde_json::json!({}), "project:cedar"),
        )?
        .json()?;
    assert_eq!(full["served_revision"], before.0.to_hex());
    let rows = full["rows"].as_array().ok_or("rows")?;
    assert_eq!(rows.len(), 3, "{full}");
    assert_eq!(full["truncated"], false);
    let bounded = mcp
        .call(
            "mneme_query_datalog",
            datalog_arguments(serde_json::json!({ "max_rows": 1 }), "project:cedar"),
        )?
        .json()?;
    let bounded_rows = bounded["rows"].as_array().ok_or("rows")?;
    assert!(bounded_rows.len() <= 1, "{bounded}");
    assert_eq!(bounded["truncated"], true, "{bounded}");
    assert_eq!(bounded["exhaustive"], false);
    assert_eq!(bounded["limits"]["max_rows"], 1);

    let over = mcp.call(
        "mneme_query_datalog",
        datalog_arguments(
            serde_json::json!({ "max_work": 1_000_000 }),
            "project:cedar",
        ),
    )?;
    assert_eq!(over.error_code()?, "limit");
    let denied = mcp.call(
        "mneme_query_datalog",
        datalog_arguments(serde_json::json!({}), "project:other"),
    )?;
    assert_eq!(denied.error_code()?, "denied");
    assert_eq!(
        fixture.state()?,
        before,
        "Datalog evaluation writes nothing"
    );
    mcp.finish()
}

fn variable(name: &str) -> mneme_core::Value {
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
}

fn goal(predicate: &str, terms: Vec<mneme_core::Value>) -> serde_json::Value {
    mneme_core::encode_value(&mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("predicate"),
            mneme_core::Value::string(predicate),
        ),
        (
            mneme_core::Symbol::from("terms"),
            mneme_core::Value::sequence(terms),
        ),
    ]))
}

fn prolog_arguments(
    goal: serde_json::Value,
    scope: &str,
    limits: serde_json::Value,
) -> serde_json::Value {
    serde_json::json!({
        "contract_version": 1,
        "request_id": "prolog",
        "scope": scope,
        "mode": "find-one",
        "goal": goal,
        "limits": limits,
    })
}

fn image_goal() -> serde_json::Value {
    goal(
        "assertion",
        vec![
            variable("Predicate"),
            variable("Subject"),
            variable("Value"),
        ],
    )
}

#[test]
fn reason_prolog_refuses_forbidden_predicates_scope_and_ceilings() -> TestResult {
    let fixture = Fixture::new()?;
    let mut mcp = fixture.serve()?;
    let forbidden = mcp.call(
        "mneme_reason_prolog",
        prolog_arguments(
            goal("consult", vec![variable("File")]),
            "project:cedar",
            serde_json::json!({}),
        ),
    )?;
    assert_eq!(forbidden.error_code()?, "denied", "clause-store predicate");
    let denied = mcp.call(
        "mneme_reason_prolog",
        prolog_arguments(image_goal(), "project:other", serde_json::json!({})),
    )?;
    assert_eq!(denied.error_code()?, "denied", "unauthorized scope");
    let over = mcp.call(
        "mneme_reason_prolog",
        prolog_arguments(
            image_goal(),
            "project:cedar",
            serde_json::json!({ "max_solutions": 1_000 }),
        ),
    )?;
    assert_eq!(over.error_code()?, "limit");
    mcp.finish()
}

#[test]
fn reason_prolog_is_unavailable_without_an_engine() -> TestResult {
    let fixture = Fixture::new()?;
    let mut mcp = fixture.serve_with(&["MNEME_SCRYER_PROLOG"])?;
    let reply = mcp.call(
        "mneme_reason_prolog",
        prolog_arguments(image_goal(), "project:cedar", serde_json::json!({})),
    )?;
    assert_eq!(reply.error_code()?, "unavailable");
    mcp.finish()
}

#[test]
fn reason_prolog_runs_bounded_when_the_host_configures_an_engine() -> TestResult {
    let configured = std::env::var_os("MNEME_SCRYER_PROLOG")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_file());
    let fixture = Fixture::new()?;
    let mut mcp = fixture.serve()?;
    let reply = mcp.call(
        "mneme_reason_prolog",
        prolog_arguments(
            image_goal(),
            "project:cedar",
            serde_json::json!({ "max_solutions": 1, "max_time_ms": 2_000 }),
        ),
    )?;
    if configured.is_none() {
        assert_eq!(reply.error_code()?, "unavailable");
        return mcp.finish();
    }
    assert!(!reply.is_error, "bounded query failed: {}", reply.text);
    let value = mneme_core::decode_document(&reply.text)?;
    let status = field(&value, "status")?
        .as_symbol()
        .ok_or("status symbol")?
        .as_str()
        .to_owned();
    assert!(
        ["ok", "partial", "timeout"].contains(&status.as_str()),
        "bounded status {status}: {}",
        reply.text
    );
    mcp.finish()
}
