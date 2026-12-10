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
const SOURCE_COPY: u8 = 0x14;
const CLAIM_DERIVED: u8 = 0x71;
const CLAIM_TWICE_DERIVED: u8 = 0x72;
const DERIVATION_DERIVED: u8 = 0x73;
const DERIVATION_TWICE_DERIVED: u8 = 0x74;
const FOREIGN_DECISION: u8 = 0x4f;
const EVIDENCE_SINGLE_A: u8 = 0x21;
const EVIDENCE_CORROBORATED_A: u8 = 0x22;
const EVIDENCE_CORROBORATED_B: u8 = 0x23;
const EVIDENCE_POINTER: u8 = 0x25;
const EVIDENCE_CHALLENGE_A: u8 = 0x26;
const EVIDENCE_SUPPORT_B: u8 = 0x27;
const CLAIM_POINTER: u8 = 0x35;
const CLAIM_CHALLENGED: u8 = 0x36;
const SOURCE_OTHER_LATER: u8 = 0x15;
const CLAIM_BEYOND: u8 = 0x37;
const EVIDENCE_BEYOND_B: u8 = 0x28;
const EVIDENCE_BEYOND_A: u8 = 0x29;
const DERIVATION_BEYOND: u8 = 0x77;
const PROFILE: u8 = 0x81;
const ANSWER: u8 = 0x82;
const VERDICT_CONTROL: u8 = 0x91;
const VERDICT_UNSCOPED: u8 = 0x92;
const ABSENT_RECORD: u8 = 0x99;
const SOURCE_CONFIDENTIAL: u8 = 0x16;
/// One direction profile with one open question and no pinned inputs.
const PROFILE_JSON: &str = r#"{"version":1,"objective":"Ship the cedar store","interpretation":"Durability first","change_reason":"initial direction","references":[],"questions":[{"id":"replication","choice":"Which replication mode?","options":["quorum","primary"],"recommendation":"quorum","meanwhile":"keep quorum","validity":[]}],"delegation":null}"#;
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
        assert!(root.is_dir());
        let session = temp.path().join("session.json");
        std::fs::write(
            &session,
            serde_json::to_vec(&serde_json::json!({
                "principal": "context-agent",
                "workspace_root": root,
                "scopes": ["project:cedar"]
            }))?,
        )?;
        assert!(session.is_file());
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
            .args(["agent", "mcp", "--full-catalog", "--session"])
            .arg(&self.session)
            .env_remove("MNEME_MCP_CODE_MODE")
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

    /// Send one request line and return its raw response line, without the
    /// trailing newline.
    fn raw_line(&mut self, request: &serde_json::Value) -> TestResult<String> {
        let stdin = self.child.stdin.as_mut().ok_or("MCP stdin")?;
        writeln!(stdin, "{request}")?;
        stdin.flush()?;
        Ok(self.lines.next().ok_or("MCP closed stdout")??)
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
        assert!(!text.is_empty());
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
        assert_eq!(source.kind, mneme_core::RecordKind::SourceRevision);
        commit(workspace, batch(key, scope, vec![source], vec![blob]))?;
    }
    seed_claims(workspace)?;
    accept(
        workspace,
        Acceptance {
            claim: CLAIM_SINGLE,
            decision: 0x41,
        },
    )?;
    accept(
        workspace,
        Acceptance {
            claim: CLAIM_CORROBORATED,
            decision: 0x42,
        },
    )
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
    assert_eq!(drafts.len(), 3);
    assert!(drafts.iter().all(|draft| draft.record_id != rid(0)));
    commit(workspace, batch("entities", scope()?, drafts, Vec::new()))
}

/// Supporting evidence citing bytes `0..=4` of one source.
fn evidence(cite: &Cite) -> TestResult<mneme_store::RecordDraft> {
    related_evidence(cite, mneme_memory::SupportRelation::Supports)
}

/// One evidence record: its id, the claim it is about and the cited source.
struct Cite {
    id: u8,
    claim: u8,
    source: u8,
}

/// Evidence of `relation` citing bytes `0..=4` of one source.
fn related_evidence(
    cite: &Cite,
    relation: mneme_memory::SupportRelation,
) -> TestResult<mneme_store::RecordDraft> {
    Ok(mneme_memory::build_evidence(
        rid(cite.id),
        rev(cite.id),
        &scope()?,
        mneme_memory::EvidenceOptions {
            assertion: rid(cite.claim),
            source: rid(cite.source),
            source_revision: rev(cite.source),
            span: Some(mneme_core::SourceSpan::new(0, 4)?),
            anchor: Some("cedar"),
            relation,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    ))
}

fn valued_claim(
    id: u8,
    predicate: &str,
    value: mneme_core::Value,
    cites: &[u8],
) -> TestResult<mneme_store::RecordDraft> {
    let references: Vec<mneme_core::Reference> = cites
        .iter()
        .map(|byte| mneme_core::Reference::local(rid(*byte), mneme_core::RecordKind::Evidence))
        .collect();
    assert_eq!(references.len(), cites.len());
    assert!(!predicate.is_empty());
    Ok(mneme_memory::build_proposed_assertion(
        rid(id),
        rev(id),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate,
            value,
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
        evidence(&Cite {
            id: EVIDENCE_SINGLE_A,
            claim: CLAIM_SINGLE,
            source: SOURCE_A,
        })?,
        valued_claim(
            CLAIM_SINGLE,
            "cedar_journal",
            mneme_core::Value::string("cedar write-ahead log"),
            &[EVIDENCE_SINGLE_A],
        )?,
        evidence(&Cite {
            id: EVIDENCE_CORROBORATED_A,
            claim: CLAIM_CORROBORATED,
            source: SOURCE_A,
        })?,
        evidence(&Cite {
            id: EVIDENCE_CORROBORATED_B,
            claim: CLAIM_CORROBORATED,
            source: SOURCE_B,
        })?,
        valued_claim(
            CLAIM_CORROBORATED,
            "cedar_store",
            mneme_core::Value::string("cedar replicated store"),
            &[EVIDENCE_CORROBORATED_A, EVIDENCE_CORROBORATED_B],
        )?,
    ];
    assert_eq!(records.len(), 5);
    assert!(records.iter().all(|record| record.revision_id != rev(0)));
    commit(workspace, batch("claims", scope()?, records, Vec::new()))
}

/// One acceptance: the claim it accepts and the id of its decision record.
struct Acceptance {
    claim: u8,
    decision: u8,
}

fn accept(workspace: &mut mneme_store::Workspace, acceptance: Acceptance) -> TestResult {
    let Acceptance { claim, decision } = acceptance;
    let base = workspace.current_revision()?;
    let current = workspace
        .record_revisions(rid(claim))?
        .last()
        .cloned()
        .ok_or("claim revision")?;
    assert_eq!(current.kind, mneme_core::RecordKind::Assertion);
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
    assert_eq!(decision_draft.kind, mneme_core::RecordKind::Decision);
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
    let expected =
        std::collections::BTreeSet::from([vec![source_a.clone()], vec![source_b.clone()]]);
    let found = roots
        .iter()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    assert!(
        found.is_subset(&expected),
        "no out-of-scope root: {roots:?}"
    );
    assert_exact_citation(
        &packet,
        &source_a,
        rid(CLAIM_SINGLE),
        rid(EVIDENCE_SINGLE_A),
    )?;
    assert_exact_citation(
        &packet,
        &source_a,
        rid(CLAIM_CORROBORATED),
        rid(EVIDENCE_CORROBORATED_A),
    )?;
    assert_exact_citation(
        &packet,
        &source_b,
        rid(CLAIM_CORROBORATED),
        rid(EVIDENCE_CORROBORATED_B),
    )?;
    let groups = packet["evidence"].as_array().ok_or("evidence")?;
    assert!(groups.iter().all(|group| group["data_only"] == true));
    let gaps = packet["ledger"]["coverage_gaps"]
        .as_array()
        .ok_or("coverage gaps")?;
    assert!(gaps.iter().any(|gap| gap == "playbooks"), "{gaps:?}");
    assert!(gaps.iter().any(|gap| gap == "recall:semantic"), "{gaps:?}");
    assert_eq!(
        packet["ledger"]["complete"], false,
        "a packet with coverage gaps is never complete"
    );
    mcp.finish()
}

/// The root group of `source` holds, under the support of `claim`, the exact
/// span cited by `evidence`.
fn assert_exact_citation(
    packet: &serde_json::Value,
    source: &str,
    claim: mneme_core::RecordId,
    evidence: mneme_core::RecordId,
) -> TestResult {
    let groups = packet["evidence"].as_array().ok_or("evidence")?;
    let group = groups
        .iter()
        .find(|group| group["roots"][0]["source_id"] == source)
        .ok_or("root group")?;
    let support = group["supports"]
        .as_array()
        .ok_or("supports")?
        .iter()
        .find(|support| support["claim_id"] == claim.to_hex())
        .ok_or_else(|| format!("support for {claim:?} in {group}"))?;
    let citations = support["citations"].as_array().ok_or("citations")?;
    let citation = citations
        .iter()
        .find(|citation| citation["evidence_id"] == evidence.to_hex())
        .ok_or_else(|| format!("citation for {evidence:?} in {support}"))?;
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
        let limit_bytes = u64::from(max_bytes.unwrap_or(u32::MAX)).min(u64::from(token_budget) * 4);
        let length_bytes = u64::try_from(reply.text.len())?;
        assert!(
            length_bytes <= limit_bytes,
            "{length_bytes} bytes exceed {limit_bytes}"
        );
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
    assert!(!reply.text.is_empty());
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

/// B2: a decision a more privileged writer recorded in another scope about a
/// claim of this scope is absent from the packet: neither shown nor counted.
#[test]
fn compile_context_hides_foreign_decisions_about_scoped_claims() -> TestResult {
    let fixture = Fixture::new()?;
    {
        let mut workspace = fixture.open()?;
        let base = workspace.current_revision()?;
        let foreign = mneme_memory::build_decision(
            rid(FOREIGN_DECISION),
            rev(FOREIGN_DECISION),
            &other_scope()?,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::ConflictResolution,
                target: rid(CLAIM_SINGLE),
                actor: "fixture-author",
                policy: "foreign-policy/v1",
                input_revision: base,
                outcome: "noted",
                rationale: "a review recorded in another project",
                evidence: &[],
                related: &[],
            },
        );
        // A store-level writer authorized for the other scope records a
        // decision whose target is a claim of this scope.
        workspace.commit(mneme_store::CommitCommand {
            base,
            actor: "fixture-author".to_owned(),
            scope: other_scope()?,
            idempotency_key: "foreign-decision".to_owned(),
            records: vec![foreign],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })?;
    }
    let mut mcp = fixture.serve()?;
    let packet = mcp
        .call("mneme_compile_context", compile_arguments(8192, None))?
        .json()?;
    let text = packet.to_string();
    assert!(
        !text.contains(&rid(FOREIGN_DECISION).to_hex()),
        "foreign decision leaked into {packet}"
    );
    assert!(
        !text.contains("outside_scope"),
        "a foreign decision is never counted: {packet}"
    );
    mcp.finish()
}

/// M6: two stored copies of identical bytes are one independent root.
#[test]
fn compile_context_groups_identical_content_as_one_root() -> TestResult {
    let fixture = Fixture::new()?;
    {
        let mut workspace = fixture.open()?;
        let (source, blob) = mneme_memory::build_source(
            rid(SOURCE_COPY),
            rev(SOURCE_COPY),
            &scope()?,
            mneme_memory::SourceOptions {
                bytes: SOURCE_A_TEXT,
                media_type: "text/plain",
                entity: Some(mneme_core::fixtures::entity_id()),
                path_hint: Some("source-copy.txt"),
            },
        )?;
        commit(
            &mut workspace,
            batch("source-copy", scope()?, vec![source], vec![blob]),
        )?;
    }
    let mut mcp = fixture.serve()?;
    let packet = mcp
        .call("mneme_compile_context", compile_arguments(8192, None))?
        .json()?;
    let source_a = rid(SOURCE_A).to_hex();
    let copy = rid(SOURCE_COPY).to_hex();
    let holding = evidence_roots(&packet)?
        .into_iter()
        .filter(|ids| ids.contains(&source_a) || ids.contains(&copy))
        .collect::<Vec<_>>();
    assert_eq!(holding.len(), 1, "one content root group: {holding:?}");
    let expected = std::collections::BTreeSet::from([source_a, copy]);
    let found = holding[0]
        .iter()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(found, expected, "both copies share the group");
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

/// Blast radius of source A under a `max_work` ceiling.
fn blast_work(max_work: u64) -> serde_json::Value {
    let mut arguments = blast_arguments(SOURCE_A, "project:cedar");
    if let Some(object) = arguments.as_object_mut() {
        object.insert(
            "limits".to_owned(),
            serde_json::json!({ "max_work": max_work }),
        );
    }
    arguments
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
    assert_eq!(
        report["unknown_conclusions"]
            .as_array()
            .ok_or("unknown")?
            .len(),
        0
    );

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

/// The ids of one derived claim, its derivation and its single premise.
#[derive(Clone, Copy)]
struct Derived {
    claim: u8,
    derivation: u8,
    premise: u8,
}

/// One derived claim concluded by one complete derivation from its premise.
fn derived_claim(
    ids: &Derived,
    predicate: &str,
    base: mneme_core::WorkspaceRevisionId,
) -> TestResult<Vec<mneme_store::RecordDraft>> {
    let Derived {
        claim: id,
        derivation,
        premise,
    } = *ids;
    let claim = mneme_memory::build_proposed_assertion(
        rid(id),
        rev(id),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate,
            value: mneme_core::Value::String(format!("derived {predicate}")),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::Inference,
            asserted_by: "engine",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    let derivation = mneme_memory::build_derivation(
        rid(derivation),
        rev(derivation),
        &scope()?,
        mneme_memory::DerivationOptions {
            conclusion: rid(id),
            premises: &[mneme_core::Reference::local(
                rid(premise),
                mneme_core::RecordKind::Assertion,
            )],
            rule_id: "derive",
            rule_version: 1,
            evaluation_revision: base,
            completeness: "complete",
        },
    );
    assert_eq!(claim.kind, mneme_core::RecordKind::Assertion);
    assert_eq!(derivation.kind, mneme_core::RecordKind::Derivation);
    Ok(vec![claim, derivation])
}

/// `CLAIM_SINGLE -> CLAIM_DERIVED -> CLAIM_TWICE_DERIVED`, each accepted.
fn seed_chain(fixture: &Fixture) -> TestResult {
    let mut workspace = fixture.open()?;
    let base = workspace.current_revision()?;
    let mut records = derived_claim(
        &Derived {
            claim: CLAIM_DERIVED,
            derivation: DERIVATION_DERIVED,
            premise: CLAIM_SINGLE,
        },
        "cedar_derived",
        base,
    )?;
    records.extend(derived_claim(
        &Derived {
            claim: CLAIM_TWICE_DERIVED,
            derivation: DERIVATION_TWICE_DERIVED,
            premise: CLAIM_DERIVED,
        },
        "cedar_twice_derived",
        base,
    )?);
    assert_eq!(records.len(), 4);
    assert!(records.iter().all(|record| record.record_id != rid(0)));
    commit(
        &mut workspace,
        batch("chain", scope()?, records, Vec::new()),
    )?;
    accept(
        &mut workspace,
        Acceptance {
            claim: CLAIM_DERIVED,
            decision: 0x75,
        },
    )?;
    accept(
        &mut workspace,
        Acceptance {
            claim: CLAIM_TWICE_DERIVED,
            decision: 0x76,
        },
    )
}

/// M1: retraction follows the full dependency closure, intermediates kept.
/// In `A -> B -> C`, retracting B collapses C; retracting A's source
/// collapses all three.
#[test]
fn blast_radius_follows_intermediate_dependencies() -> TestResult {
    let fixture = Fixture::new()?;
    seed_chain(&fixture)?;
    let mut mcp = fixture.serve()?;
    let middle = mcp
        .call(
            "mneme_blast_radius",
            blast_arguments(CLAIM_DERIVED, "project:cedar"),
        )?
        .json()?;
    assert_eq!(middle["complete"], true, "{middle}");
    assert_eq!(
        conclusion_ids(&middle, "collapsing_conclusions")?,
        [rid(CLAIM_TWICE_DERIVED).to_hex()],
        "retracting B collapses C: {middle}"
    );
    let root = mcp
        .call(
            "mneme_blast_radius",
            blast_arguments(SOURCE_A, "project:cedar"),
        )?
        .json()?;
    let collapsing = conclusion_ids(&root, "collapsing_conclusions")?
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    let expected = [CLAIM_SINGLE, CLAIM_DERIVED, CLAIM_TWICE_DERIVED]
        .map(|claim| rid(claim).to_hex())
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(collapsing, expected, "{root}");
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

    // M5: pinning and belief enumeration are charged before analysis, so a
    // budget they spend refuses; one the analysis spends is never complete.
    let starved = mcp.call("mneme_blast_radius", blast_work(1))?;
    assert_eq!(starved.error_code()?, "limit");
    let full = mcp.call("mneme_blast_radius", blast_work(20_000))?.json()?;
    let used = full["work_used"].as_u64().ok_or("work_used")?;
    let short = mcp
        .call("mneme_blast_radius", blast_work(used.saturating_sub(1)))?
        .json()?;
    assert_eq!(short["complete"], false, "{short}");
    assert_eq!(short["truncation"]["work"], true, "{short}");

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
    assert_eq!(bounded["exhaustive"], false);
    assert_eq!(bounded["absence_established"], false);
    let coverage = bounded["coverage"].as_array().ok_or("coverage")?;
    assert!(
        coverage
            .iter()
            .any(|extent| extent["status"] == "incomplete"),
        "the lower row cap bounds the evaluation itself: {bounded}"
    );
    assert_eq!(bounded["limits"]["max_rows"], 1);

    let tight = mcp.call(
        "mneme_query_datalog",
        datalog_arguments(
            serde_json::json!({ "max_output_bytes": 1_024 }),
            "project:cedar",
        ),
    )?;
    assert!(tight.text.len() <= 1_024, "{} bytes", tight.text.len());
    let tight = tight.json()?;
    assert_eq!(tight["output"]["max_output_bytes"], 1_024);
    assert_eq!(tight["output"]["truncated"], true, "{tight}");
    assert_eq!(tight["exhaustive"], false, "{tight}");
    assert_eq!(tight["truncated"], true, "{tight}");
    let kept = tight["rows"].as_array().ok_or("rows")?.len();
    assert!(kept < 3, "rows were dropped to fit: {tight}");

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

/// The committed revision whose commit added records of `scope` only.
fn revision_adding_only(
    fixture: &Fixture,
    scope: &mneme_core::ScopeId,
) -> TestResult<mneme_core::WorkspaceRevisionId> {
    let workspace = fixture.open()?;
    let mut ordered = workspace
        .revision_sequences()?
        .into_iter()
        .map(|(revision, sequence)| (sequence, revision))
        .collect::<Vec<_>>();
    ordered.sort();
    for pair in ordered.windows(2) {
        let delta = workspace.revision_delta(pair[0].1, pair[1].1, None)?;
        if !delta.added.is_empty() && delta.added.iter().all(|record| record.scope == *scope) {
            return Ok(pair[1].1);
        }
    }
    Err("no revision adds only that scope".into())
}

fn datalog_at(revision: &str) -> serde_json::Value {
    let mut arguments = datalog_arguments(serde_json::json!({}), "project:cedar");
    if let Some(object) = arguments.as_object_mut() {
        object.insert("revision".to_owned(), serde_json::json!(revision));
    }
    arguments
}

/// M10: a historical revision is served only when it added a record of the
/// authorized scope; a foreign-only revision and an unknown one are refused
/// with byte-identical errors.
#[test]
fn query_datalog_hides_whether_a_foreign_revision_exists() -> TestResult {
    let fixture = Fixture::new()?;
    let foreign = revision_adding_only(&fixture, &other_scope()?)?;
    let own = revision_adding_only(&fixture, &scope()?)?;
    let mut mcp = fixture.serve()?;
    let foreign_reply = mcp.call("mneme_query_datalog", datalog_at(&foreign.to_hex()))?;
    let unknown_reply = mcp.call(
        "mneme_query_datalog",
        datalog_at("abababababababababababababababab"),
    )?;
    assert_eq!(foreign_reply.error_code()?, "unavailable");
    assert_eq!(
        foreign_reply.text, unknown_reply.text,
        "foreign-only and unknown revisions are indistinguishable"
    );
    let historical = mcp
        .call("mneme_query_datalog", datalog_at(&own.to_hex()))?
        .json()?;
    assert_eq!(historical["served_revision"], own.to_hex(), "{historical}");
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

fn atom(predicate: &str, terms: Vec<mneme_core::Value>) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("predicate"),
            mneme_core::Value::string(predicate),
        ),
        (
            mneme_core::Symbol::from("terms"),
            mneme_core::Value::sequence(terms),
        ),
    ])
}

fn goal(predicate: &str, terms: Vec<mneme_core::Value>) -> serde_json::Value {
    mneme_core::encode_value(&atom(predicate, terms))
}

/// One tagged Prolog rule `head :- body` over positive literals.
fn rule(id: &str, head: mneme_core::Value, body: Vec<mneme_core::Value>) -> serde_json::Value {
    let count = body.len();
    let body = body
        .into_iter()
        .map(|atom| {
            mneme_core::Value::symbol_dictionary([
                (
                    mneme_core::Symbol::from("kind"),
                    mneme_core::Value::symbol("positive"),
                ),
                (mneme_core::Symbol::from("atom"), atom),
            ])
        })
        .collect::<Vec<_>>();
    assert_eq!(body.len(), count);
    assert!(!id.is_empty());
    mneme_core::encode_value(&mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("id"),
            mneme_core::Value::string(id),
        ),
        (
            mneme_core::Symbol::from("version"),
            mneme_core::Value::string("1"),
        ),
        (mneme_core::Symbol::from("head"), head),
        (
            mneme_core::Symbol::from("body"),
            mneme_core::Value::sequence(body),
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

fn prolog_rule_arguments(
    goal: serde_json::Value,
    rules: Vec<serde_json::Value>,
) -> serde_json::Value {
    let mut arguments = prolog_arguments(goal, "project:cedar", serde_json::json!({}));
    if let Some(object) = arguments.as_object_mut() {
        object.insert("rules".to_owned(), serde_json::Value::Array(rules));
    }
    arguments
}

fn image_terms() -> Vec<mneme_core::Value> {
    vec![
        variable("Predicate"),
        variable("Subject"),
        variable("Value"),
    ]
}

fn image_goal() -> serde_json::Value {
    goal("assertion", image_terms())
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

/// B3/M9: the predicate profile is host-owned. Clause inspection is refused
/// as a goal and in a rule body, a caller rule head cannot populate an image
/// relation, and a name neither the image nor the request defines is refused.
#[test]
fn reason_prolog_refuses_clause_inspection_and_image_head_injection() -> TestResult {
    let fixture = Fixture::new()?;
    let mut mcp = fixture.serve()?;
    let clause_goal = mcp.call(
        "mneme_reason_prolog",
        prolog_arguments(
            goal("clause", vec![variable("Head"), variable("Body")]),
            "project:cedar",
            serde_json::json!({}),
        ),
    )?;
    assert_eq!(clause_goal.error_code()?, "denied", "clause/2 as a goal");
    let inspect = rule(
        "inspect",
        atom("inspect", vec![variable("Head"), variable("Body")]),
        vec![atom("clause", vec![variable("Head"), variable("Body")])],
    );
    let clause_body = mcp.call(
        "mneme_reason_prolog",
        prolog_rule_arguments(
            goal("inspect", vec![variable("Head"), variable("Body")]),
            vec![inspect],
        ),
    )?;
    assert_eq!(
        clause_body.error_code()?,
        "denied",
        "clause/2 in a rule body"
    );
    let forged = rule(
        "forge",
        atom("assertion", image_terms()),
        vec![atom("assertion", image_terms())],
    );
    let injected = mcp.call(
        "mneme_reason_prolog",
        prolog_rule_arguments(image_goal(), vec![forged]),
    )?;
    assert_eq!(
        injected.error_code()?,
        "denied",
        "a caller rule head cannot populate the image relation"
    );
    let undefined = rule(
        "member-of",
        atom("cedar_member", vec![variable("Item")]),
        vec![atom("member", vec![variable("Item"), variable("List")])],
    );
    let outside = mcp.call(
        "mneme_reason_prolog",
        prolog_rule_arguments(
            goal("cedar_member", vec![variable("Item")]),
            vec![undefined],
        ),
    )?;
    assert_eq!(
        outside.error_code()?,
        "denied",
        "builtin outside the profile"
    );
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
    let result = reply.json()?;
    let status = result["status"].as_str().ok_or("status")?;
    assert!(
        ["ok", "partial", "timeout"].contains(&status),
        "bounded status {status}: {result}"
    );
    assert!(reply.text.len() <= 16_384, "default output ceiling");

    let derived = rule(
        "cedar-claim",
        atom("cedar_claim", image_terms()),
        vec![atom("assertion", image_terms())],
    );
    let renamed = mcp
        .call(
            "mneme_reason_prolog",
            prolog_rule_arguments(goal("cedar_claim", image_terms()), vec![derived]),
        )?
        .json()?;
    assert_eq!(renamed["status"], "ok", "caller relation runs: {renamed}");
    assert_eq!(
        renamed["solutions"].as_array().ok_or("solutions")?.len(),
        1,
        "{renamed}"
    );
    mcp.finish()
}

/// One source of the other scope, committed as the newest revision.
fn commit_foreign_source(fixture: &Fixture) -> TestResult {
    let mut workspace = fixture.open()?;
    let (source, blob) = mneme_memory::build_source(
        rid(SOURCE_OTHER_LATER),
        rev(SOURCE_OTHER_LATER),
        &other_scope()?,
        mneme_memory::SourceOptions {
            bytes: b"later foreign notes",
            media_type: "text/plain",
            entity: None,
            path_hint: Some("source-other-later.txt"),
        },
    )?;
    commit(
        &mut workspace,
        batch(
            "source-other-later",
            other_scope()?,
            vec![source],
            vec![blob],
        ),
    )?;
    let record = workspace
        .current_record(rid(SOURCE_OTHER_LATER))?
        .ok_or("foreign source")?;
    assert_eq!(record.scope, other_scope()?);
    assert_eq!(record.kind, mneme_core::RecordKind::SourceRevision);
    Ok(())
}

/// M10: an explicit revision equal to the current head is authorized like
/// any other; a head whose commit only changed another scope is refused with
/// the byte-identical error of an unknown revision, while omitting the
/// revision still serves the current scoped state.
#[test]
fn query_datalog_refuses_an_explicit_head_that_changed_only_another_scope() -> TestResult {
    let fixture = Fixture::new()?;
    commit_foreign_source(&fixture)?;
    let (head, _) = fixture.state()?;
    let mut mcp = fixture.serve()?;
    let at_head = mcp.call("mneme_query_datalog", datalog_at(&head.to_hex()))?;
    let unknown = mcp.call(
        "mneme_query_datalog",
        datalog_at("abababababababababababababababab"),
    )?;
    assert_eq!(at_head.error_code()?, "unavailable");
    assert_eq!(
        at_head.text, unknown.text,
        "a foreign-only head and an unknown revision are indistinguishable"
    );
    let current = mcp
        .call(
            "mneme_query_datalog",
            datalog_arguments(serde_json::json!({}), "project:cedar"),
        )?
        .json()?;
    assert_eq!(current["served_revision"], head.to_hex(), "{current}");
    mcp.finish()
}

/// One `tools/call` request line for the Datalog tool under `id`.
fn datalog_call(id: &str, arguments: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": "mneme_query_datalog", "arguments": arguments },
    })
}

/// The bytes one response line occupies on the wire, its newline included.
fn wire_bytes(line: &str) -> usize {
    line.len().saturating_add(1)
}

/// Datalog limits holding a 2 KiB unknown member and `max_output_bytes`.
fn oversized_limits(name: &str, max_output_bytes: u32) -> serde_json::Value {
    let mut limits = serde_json::Map::new();
    limits.insert(name.to_owned(), serde_json::json!(1));
    limits.insert(
        "max_output_bytes".to_owned(),
        serde_json::json!(max_output_bytes),
    );
    serde_json::Value::Object(limits)
}

/// M5: success and error results share one bounded encoder, and the
/// complete JSON-RPC response line, a long string id and the newline
/// included, stays within `max_output_bytes`. An unknown limit name of
/// 2 KiB is never echoed.
#[test]
fn complete_wire_lines_stay_within_max_output_bytes() -> TestResult {
    let fixture = Fixture::new()?;
    let mut mcp = fixture.serve()?;
    let id = "i".repeat(250);
    let name = "x".repeat(2048);
    let served = mcp.raw_line(&datalog_call(
        &id,
        datalog_arguments(
            serde_json::json!({ "max_output_bytes": 4_096 }),
            "project:cedar",
        ),
    ))?;
    assert!(
        wire_bytes(&served) <= 4_096,
        "{} bytes",
        wire_bytes(&served)
    );
    let frame: serde_json::Value = serde_json::from_str(&served)?;
    assert_eq!(frame["result"]["isError"], false, "{frame}");
    assert_eq!(frame["id"], id.as_str());
    for limits in [
        oversized_limits(&name, 1_024),
        serde_json::json!({ "max_output_bytes": 1_024 }),
    ] {
        let line = mcp.raw_line(&datalog_call(
            &id,
            datalog_arguments(limits, "project:cedar"),
        ))?;
        assert!(wire_bytes(&line) <= 1_024, "{} bytes", wire_bytes(&line));
        assert!(!line.contains(&name), "the caller's name is never echoed");
    }
    let error = mcp.raw_line(&datalog_call(
        &id,
        datalog_arguments(oversized_limits(&name, 1_024), "project:cedar"),
    ))?;
    let frame: serde_json::Value = serde_json::from_str(&error)?;
    assert_eq!(frame["result"]["isError"], true, "{frame}");
    mcp.finish()
}

/// M5: an id too long for the minimal response line under the smallest
/// ceiling is refused by the transport under the null id.
#[test]
fn an_overlong_request_id_is_refused_under_the_null_id() -> TestResult {
    let fixture = Fixture::new()?;
    let mut mcp = fixture.serve()?;
    let id = "i".repeat(2_048);
    let line = mcp.raw_line(&datalog_call(
        &id,
        datalog_arguments(
            serde_json::json!({ "max_output_bytes": 1_024 }),
            "project:cedar",
        ),
    ))?;
    assert!(wire_bytes(&line) <= 1_024, "{} bytes", wire_bytes(&line));
    let frame: serde_json::Value = serde_json::from_str(&line)?;
    assert_eq!(frame["id"], serde_json::Value::Null, "{frame}");
    assert_eq!(frame["error"]["code"], -32_600, "{frame}");
    mcp.finish()
}

/// An accepted claim of this scope whose value is a typed pinned reference
/// to the foreign source.
fn seed_pointer(fixture: &Fixture) -> TestResult {
    let mut workspace = fixture.open()?;
    let value = mneme_core::Value::sequence(vec![
        mneme_core::Reference::pinned(
            rid(SOURCE_OTHER),
            rev(SOURCE_OTHER),
            mneme_core::RecordKind::SourceRevision,
        )
        .to_value(),
    ]);
    let records = vec![
        evidence(&Cite {
            id: EVIDENCE_POINTER,
            claim: CLAIM_POINTER,
            source: SOURCE_A,
        })?,
        valued_claim(
            CLAIM_POINTER,
            "cedar_pointer",
            value.clone(),
            &[EVIDENCE_POINTER],
        )?,
    ];
    commit(
        &mut workspace,
        batch("pointer", scope()?, records, Vec::new()),
    )?;
    accept(
        &mut workspace,
        Acceptance {
            claim: CLAIM_POINTER,
            decision: 0x45,
        },
    )?;
    let record = workspace
        .current_record(rid(CLAIM_POINTER))?
        .ok_or("pointer claim")?;
    assert_eq!(
        record.assertion_lifecycle(),
        Some(mneme_core::Lifecycle::Accepted)
    );
    assert_eq!(record.payload.get("value"), Some(&value));
    Ok(())
}

/// A Datalog rule bundle projecting every assertion value.
const ASSERTION_VALUES_BUNDLE: &str = r#"{
    "id": "context-compiler-values", "version": "1", "schema-version": 3,
    "base-predicates": { "assertion": 4 }, "complete-predicates": [],
    "rules": [{
        "id": "claim-value",
        "head": { "predicate": "claim_value",
                  "terms": [{ "kind": { "$symbol": "variable" }, "name": "V" }] },
        "body": [{ "kind": { "$symbol": "positive" }, "atom": {
            "predicate": "assertion",
            "terms": [{ "kind": { "$symbol": "variable" }, "name": "S" },
                      { "kind": { "$symbol": "variable" }, "name": "P" },
                      { "kind": { "$symbol": "variable" }, "name": "V" },
                      { "kind": { "$symbol": "variable" }, "name": "R" }] } }]
    }]
}"#;

/// A Datalog bundle reading the assertion extent's values.
fn assertion_datalog_arguments() -> TestResult<serde_json::Value> {
    let bundle: serde_json::Value = serde_json::from_str(ASSERTION_VALUES_BUNDLE)?;
    Ok(serde_json::json!({
        "contract_version": 1,
        "request_id": "datalog-values",
        "scope": "project:cedar",
        "relation": "claim_value",
        "bundle": bundle,
    }))
}

/// Every solution of `assertion(Predicate, Subject, Value)`, which must
/// succeed and name the readable sibling claim's predicate when the host
/// configures an engine, and be uniformly unavailable otherwise.
fn assert_prolog_sibling(mcp: &mut Mcp, foreign: &str, is_configured: bool) -> TestResult {
    let mut enumerate = prolog_arguments(
        image_goal(),
        "project:cedar",
        serde_json::json!({ "max_solutions": 64 }),
    );
    if let Some(object) = enumerate.as_object_mut() {
        object.insert("mode".to_owned(), serde_json::json!("enumerate"));
    }
    let prolog = mcp.call("mneme_reason_prolog", enumerate)?;
    assert!(!prolog.text.contains(foreign), "{}", prolog.text);
    if !is_configured {
        assert_eq!(prolog.error_code()?, "unavailable");
        return Ok(());
    }
    let solved = prolog.json()?;
    assert_eq!(solved["status"], "ok", "{solved}");
    assert!(prolog.text.contains("cedar_journal"), "{}", prolog.text);
    Ok(())
}

/// B2 and m2: a typed reference nested in an in-scope claim's value never
/// carries the foreign record into Datalog, Prolog, blast radius or the
/// compiled context, and no rule can match on it, while each tool still
/// succeeds and serves a readable sibling of the scope.
#[test]
fn nested_foreign_references_never_reach_reasoning_or_context() -> TestResult {
    let is_configured = std::env::var_os("MNEME_SCRYER_PROLOG")
        .map(std::path::PathBuf::from)
        .is_some_and(|path| path.is_file());
    let fixture = Fixture::new()?;
    seed_profile(&fixture)?;
    let foreign = rid(SOURCE_OTHER).to_hex();
    let mut mcp = fixture.serve()?;
    let control = mcp.call("mneme_query_datalog", assertion_datalog_arguments()?)?;
    assert!(
        !control.is_error,
        "assertion values are queryable: {}",
        control.text
    );
    seed_pointer(&fixture)?;
    let datalog = mcp.call("mneme_query_datalog", assertion_datalog_arguments()?)?;
    assert_eq!(datalog.error_code()?, "unavailable", "{}", datalog.text);
    assert!(!datalog.text.contains(&foreign), "{}", datalog.text);
    assert_prolog_sibling(&mut mcp, &foreign, is_configured)?;
    let blast = mcp.call(
        "mneme_blast_radius",
        blast_arguments(SOURCE_A, "project:cedar"),
    )?;
    assert!(!blast.text.contains(&foreign), "{}", blast.text);
    let collapsing = conclusion_ids(&blast.json()?, "collapsing_conclusions")?;
    assert!(
        collapsing.contains(&rid(CLAIM_SINGLE).to_hex()),
        "{}",
        blast.text
    );
    let mut pointer_task = compile_arguments(8192, None);
    if let Some(object) = pointer_task.as_object_mut() {
        object.insert("task".to_owned(), serde_json::json!("cedar pointer"));
    }
    let packet = mcp.call("mneme_compile_context", pointer_task)?;
    assert!(!packet.text.contains(&foreign), "{}", packet.text);
    let compiled = packet.json()?;
    assert_eq!(
        compiled["direction"][0]["direction"]["record"],
        rid(PROFILE).to_hex(),
        "{compiled}"
    );
    let gaps = compiled["ledger"]["coverage_gaps"]
        .as_array()
        .ok_or("coverage gaps")?;
    assert!(
        gaps.iter().any(|gap| gap == "recall:withheld_assertions"),
        "M1: recall over a scope with a withheld claim is a coverage gap: {compiled}"
    );
    mcp.finish()
}

/// One direction document: its entity type, its JSON and the actor it
/// claims when one is named.
struct DirectionDoc<'a> {
    entity_type: &'a str,
    json: &'a str,
    actor: Option<&'a str>,
}

/// The direction entity `id` carrying `doc`.
fn direction_entity(id: u8, doc: &DirectionDoc<'_>) -> TestResult<mneme_store::RecordDraft> {
    let properties = std::iter::once(("direction-json", doc.json))
        .chain(doc.actor.map(|actor| ("actor", actor)))
        .map(|(key, text)| {
            (
                mneme_core::Value::symbol(key),
                mneme_core::Value::string(text),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        properties.len(),
        usize::from(doc.actor.is_some()).saturating_add(1),
        "one property per named member"
    );
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(doc.entity_type),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(doc.entity_type),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary(properties),
        ),
    ]);
    assert!(payload.contains("properties"));
    Ok(mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: rid(id),
        revision_id: rev(id),
        predecessor: None,
        scope: scope()?,
        payload,
    })
}

/// One eligible direction profile with one open question.
fn seed_profile(fixture: &Fixture) -> TestResult {
    let mut workspace = fixture.open()?;
    let profile = direction_entity(
        PROFILE,
        &DirectionDoc {
            entity_type: "mneme-project-direction-v1",
            json: PROFILE_JSON,
            actor: None,
        },
    )?;
    commit(
        &mut workspace,
        batch("profile", scope()?, vec![profile], Vec::new()),
    )
}

/// An answer whose canonical commit attributes it to the human operator,
/// but whose answer document cannot be decoded.
fn seed_unreadable_answer(fixture: &Fixture) -> TestResult {
    let mut workspace = fixture.open()?;
    let answer = direction_entity(
        ANSWER,
        &DirectionDoc {
            entity_type: "mneme-direction-answer-v1",
            json: "not an answer document",
            actor: Some("desktop-user"),
        },
    )?;
    let mut attributed = batch("answer", scope()?, vec![answer], Vec::new());
    attributed.actor = "desktop-user".to_owned();
    commit(&mut workspace, attributed)
}

/// The compiled packet's first direction item.
fn direction_item(mcp: &mut Mcp) -> TestResult<serde_json::Value> {
    let packet = mcp
        .call("mneme_compile_context", compile_arguments(8192, None))?
        .json()?;
    Ok(packet["direction"][0].clone())
}

/// M6: an attributed answer the compiler cannot read leaves what the
/// operator answered unknown, so answer coverage is incomplete and the
/// otherwise eligible profile's question is not cued again.
#[test]
fn an_unreadable_attributed_answer_withholds_question_cues() -> TestResult {
    let fixture = Fixture::new()?;
    seed_profile(&fixture)?;
    let mut mcp = fixture.serve()?;
    let cued = direction_item(&mut mcp)?;
    assert_eq!(cued["answers_complete"], true, "{cued}");
    assert_eq!(cued["open_questions"][0]["id"], "replication", "{cued}");
    seed_unreadable_answer(&fixture)?;
    let withheld = direction_item(&mut mcp)?;
    assert_eq!(withheld["direction"]["record"], rid(PROFILE).to_hex());
    assert_eq!(withheld["answers_complete"], false, "{withheld}");
    let questions = withheld["open_questions"]
        .as_array()
        .ok_or("open questions")?;
    assert!(questions.is_empty(), "{withheld}");
    mcp.finish()
}

/// An oracle verdict episode of this scope projecting `target`.
fn commit_oracle_episode(fixture: &Fixture, id: u8, target: mneme_core::Value) -> TestResult {
    let mut episode = mneme_memory::build_episode(
        rid(id),
        rev(id),
        &scope()?,
        mneme_memory::EpisodeOptions {
            actor: "oracle",
            episode_type: "oracle_verdict",
            occurred: mneme_core::ValidTime::always(),
            summary: "cedar oracle verdict",
            source: None,
            related: &[],
        },
    );
    episode
        .payload
        .insert(mneme_core::Symbol::from("target"), target);
    episode.payload.insert(
        mneme_core::Symbol::from("verdict"),
        mneme_core::Value::symbol("passed"),
    );
    let mut workspace = fixture.open()?;
    let key = format!("oracle-{id}");
    commit(
        &mut workspace,
        batch(&key, scope()?, vec![episode], Vec::new()),
    )?;
    let committed = workspace.current_record(rid(id))?.ok_or("oracle episode")?;
    assert_eq!(committed.kind, mneme_core::RecordKind::Episode);
    assert!(committed.payload.contains("target"));
    Ok(())
}

/// A Datalog request deriving `verdict_target(T)` from the `verdict`
/// extent, or from `vault_verdict` when `is_vault`.
fn verdict_arguments(is_vault: bool) -> serde_json::Value {
    let (predicate, names): (&str, &[&str]) = if is_vault {
        ("vault_verdict", &["Alias", "V", "T", "O", "A", "Tc", "E"])
    } else {
        ("verdict", &["V", "T", "O", "A", "Tc", "E"])
    };
    assert!(names.contains(&"T"), "the projected target variable");
    assert_eq!(names.len(), if is_vault { 7 } else { 6 }, "extent arity");
    let term = |name: &str| serde_json::json!({ "kind": { "$symbol": "variable" }, "name": name });
    let mut extents = serde_json::Map::new();
    extents.insert(predicate.to_owned(), serde_json::json!(names.len()));
    serde_json::json!({
        "contract_version": 1,
        "request_id": "datalog-verdicts",
        "scope": "project:cedar",
        "relation": "verdict_target",
        "bundle": {
            "id": "context-compiler-verdicts", "version": "1", "schema-version": 3,
            "base-predicates": extents, "complete-predicates": [],
            "rules": [{
                "id": "verdict-target",
                "head": { "predicate": "verdict_target", "terms": [term("T")] },
                "body": [{ "kind": { "$symbol": "positive" }, "atom": {
                    "predicate": predicate,
                    "terms": names.iter().map(|name| term(name)).collect::<Vec<_>>(),
                } }]
            }]
        },
    })
}

/// Both verdict extents over a scope whose one oracle episode targets a
/// readable record are served; once another episode projects `target`, a
/// rule deriving from either extent is refused before Datalog runs, without
/// naming `named`. Returns the two refusal texts.
fn verdict_refusals(target: mneme_core::Value, named: &str) -> TestResult<Vec<String>> {
    let fixture = Fixture::new()?;
    commit_oracle_episode(&fixture, VERDICT_CONTROL, rid(SOURCE_A).to_value())?;
    let mut mcp = fixture.serve()?;
    for is_vault in [false, true] {
        let served = mcp
            .call("mneme_query_datalog", verdict_arguments(is_vault))?
            .json()?;
        assert_eq!(served["rows"].as_array().map(Vec::len), Some(1), "{served}");
    }
    commit_oracle_episode(&fixture, VERDICT_UNSCOPED, target)?;
    let mut refusals = Vec::with_capacity(2);
    for is_vault in [false, true] {
        let refused = mcp.call("mneme_query_datalog", verdict_arguments(is_vault))?;
        assert_eq!(refused.error_code()?, "unavailable", "{}", refused.text);
        assert!(!refused.text.contains(named), "{}", refused.text);
        refusals.push(refused.text);
    }
    mcp.finish()?;
    Ok(refusals)
}

/// B2: an in-scope oracle episode whose projected verdict target is
/// foreign (named through a nested local reference) or absent is refused
/// identically for `verdict` and `vault_verdict`.
#[test]
fn query_datalog_refuses_verdict_targets_outside_the_scope() -> TestResult {
    let foreign =
        mneme_core::Reference::local(rid(SOURCE_OTHER), mneme_core::RecordKind::SourceRevision)
            .to_value();
    let foreign_refusals = verdict_refusals(foreign, &rid(SOURCE_OTHER).to_hex())?;
    let absent = rid(ABSENT_RECORD).to_value();
    let absent_refusals = verdict_refusals(absent, &rid(ABSENT_RECORD).to_hex())?;
    assert_eq!(
        foreign_refusals, absent_refusals,
        "foreign and absent verdict targets are refused alike"
    );
    Ok(())
}

/// A readable claim concluded from the withheld pointer claim and also
/// supported by source B: the withheld claim is its only dependency path
/// from source A.
fn seed_beyond_withheld(fixture: &Fixture) -> TestResult {
    seed_beyond_withheld_citing(
        fixture,
        &Cite {
            id: EVIDENCE_BEYOND_B,
            claim: CLAIM_BEYOND,
            source: SOURCE_B,
        },
    )
}

/// The pointer fixture plus an accepted claim beyond the withheld pointer:
/// derived from it and supported by the evidence `cite` names.
fn seed_beyond_withheld_citing(fixture: &Fixture, cite: &Cite) -> TestResult {
    seed_pointer(fixture)?;
    let mut workspace = fixture.open()?;
    let base = workspace.current_revision()?;
    let derivation = mneme_memory::build_derivation(
        rid(DERIVATION_BEYOND),
        rev(DERIVATION_BEYOND),
        &scope()?,
        mneme_memory::DerivationOptions {
            conclusion: rid(CLAIM_BEYOND),
            premises: &[mneme_core::Reference::local(
                rid(CLAIM_POINTER),
                mneme_core::RecordKind::Assertion,
            )],
            rule_id: "derive",
            rule_version: 1,
            evaluation_revision: base,
            completeness: "complete",
        },
    );
    let records = vec![
        evidence(cite)?,
        valued_claim(
            CLAIM_BEYOND,
            "cedar_beyond",
            mneme_core::Value::string("cedar beyond the pointer"),
            &[cite.id],
        )?,
        derivation,
    ];
    commit(
        &mut workspace,
        batch("beyond", scope()?, records, Vec::new()),
    )?;
    accept(
        &mut workspace,
        Acceptance {
            claim: CLAIM_BEYOND,
            decision: 0x47,
        },
    )?;
    let derivation = workspace
        .current_record(rid(DERIVATION_BEYOND))?
        .ok_or("derivation")?;
    assert_eq!(derivation.kind, mneme_core::RecordKind::Derivation);
    let beyond = workspace
        .current_record(rid(CLAIM_BEYOND))?
        .ok_or("beyond claim")?;
    assert_eq!(
        beyond.assertion_lifecycle(),
        Some(mneme_core::Lifecycle::Accepted)
    );
    Ok(())
}

/// M3: a withheld assertion between the target's source and a readable
/// belief cuts the only dependency path the scoped graph could follow; the
/// belief is reported unknown, never silently unaffected, and the withheld
/// claim is never named.
#[test]
fn blast_radius_reports_a_belief_beyond_a_withheld_dependency_as_unknown() -> TestResult {
    let fixture = Fixture::new()?;
    seed_beyond_withheld(&fixture)?;
    let mut mcp = fixture.serve()?;
    let reply = mcp.call(
        "mneme_blast_radius",
        blast_arguments(SOURCE_A, "project:cedar"),
    )?;
    let report = reply.json()?;
    let unknown = conclusion_ids(&report, "unknown_conclusions")?;
    assert!(unknown.contains(&rid(CLAIM_BEYOND).to_hex()), "{report}");
    assert_eq!(report["complete"], false, "{report}");
    let flag = &report["truncation"]["dependency_coverage_incomplete"];
    assert_eq!(flag, true, "{report}");
    assert!(
        !reply.text.contains(&rid(CLAIM_POINTER).to_hex()),
        "{report}"
    );
    assert!(reconciles(&report)?, "{report}");
    mcp.finish()
}

/// M3: a missing dependency makes the result incomplete even when no
/// belief is left unreached or unknown: source A reaches every belief, the
/// one beyond the withheld assertion included, yet that belief's derivation
/// naming the withheld premise still cuts the scoped dependency graph.
#[test]
fn blast_radius_with_only_a_missing_dependency_is_incomplete() -> TestResult {
    let fixture = Fixture::new()?;
    seed_beyond_withheld_citing(
        &fixture,
        &Cite {
            id: EVIDENCE_BEYOND_A,
            claim: CLAIM_BEYOND,
            source: SOURCE_A,
        },
    )?;
    let mut mcp = fixture.serve()?;
    let reply = mcp.call(
        "mneme_blast_radius",
        blast_arguments(SOURCE_A, "project:cedar"),
    )?;
    let report = reply.json()?;
    assert_eq!(
        report["unknown_conclusions"],
        serde_json::json!([]),
        "{report}"
    );
    assert_eq!(report["unexamined_conclusions"], 0, "{report}");
    let mut decided = conclusion_ids(&report, "collapsing_conclusions")?;
    decided.extend(conclusion_ids(&report, "surviving_conclusions")?);
    assert!(decided.contains(&rid(CLAIM_BEYOND).to_hex()), "{report}");
    let flag = &report["truncation"]["dependency_coverage_incomplete"];
    assert_eq!(flag, true, "{report}");
    assert_eq!(report["complete"], false, "{report}");
    assert!(
        !reply.text.contains(&rid(CLAIM_POINTER).to_hex()),
        "{report}"
    );
    mcp.finish()
}

/// A claim supported by source B and challenged by source A, accepted.
fn seed_challenged(fixture: &Fixture) -> TestResult {
    let mut workspace = fixture.open()?;
    let records = vec![
        evidence(&Cite {
            id: EVIDENCE_SUPPORT_B,
            claim: CLAIM_CHALLENGED,
            source: SOURCE_B,
        })?,
        related_evidence(
            &Cite {
                id: EVIDENCE_CHALLENGE_A,
                claim: CLAIM_CHALLENGED,
                source: SOURCE_A,
            },
            mneme_memory::SupportRelation::Challenges,
        )?,
        valued_claim(
            CLAIM_CHALLENGED,
            "cedar_quorum",
            mneme_core::Value::string("cedar quorum replication"),
            &[EVIDENCE_SUPPORT_B, EVIDENCE_CHALLENGE_A],
        )?,
    ];
    commit(
        &mut workspace,
        batch("challenged", scope()?, records, Vec::new()),
    )?;
    accept(
        &mut workspace,
        Acceptance {
            claim: CLAIM_CHALLENGED,
            decision: 0x46,
        },
    )?;
    let challenge = workspace
        .current_record(rid(EVIDENCE_CHALLENGE_A))?
        .ok_or("challenge evidence")?;
    assert_eq!(challenge.kind, mneme_core::RecordKind::Evidence);
    let claim = workspace
        .current_record(rid(CLAIM_CHALLENGED))?
        .ok_or("challenged claim")?;
    assert_eq!(
        claim.assertion_lifecycle(),
        Some(mneme_core::Lifecycle::Accepted)
    );
    Ok(())
}

/// M3: a challenge from the retracted source puts its claim in the
/// dependency closure; independent support keeps it grounded, so it is
/// examined and reported surviving rather than omitted.
#[test]
fn blast_radius_reports_a_challenged_claim_with_independent_support_as_surviving() -> TestResult {
    let fixture = Fixture::new()?;
    seed_challenged(&fixture)?;
    let mut mcp = fixture.serve()?;
    let report = mcp
        .call(
            "mneme_blast_radius",
            blast_arguments(SOURCE_A, "project:cedar"),
        )?
        .json()?;
    let surviving = conclusion_ids(&report, "surviving_conclusions")?;
    assert!(
        surviving.contains(&rid(CLAIM_CHALLENGED).to_hex()),
        "{report}"
    );
    assert_eq!(report["complete"], true, "{report}");
    mcp.finish()
}

fn reconciles(report: &serde_json::Value) -> TestResult<bool> {
    let examined = report["examined_conclusions"].as_u64().ok_or("examined")?;
    let unexamined = report["unexamined_conclusions"]
        .as_u64()
        .ok_or("unexamined")?;
    let total = report["total_conclusions"].as_u64().ok_or("total")?;
    Ok(examined.saturating_add(unexamined) == total)
}

/// M4 and m1: a dependent beyond `max_depth` is reported unknown, never
/// silently unaffected, and the counts reconcile with the target excluded.
#[test]
fn blast_radius_reports_dependents_beyond_max_depth_as_unknown() -> TestResult {
    let fixture = Fixture::new()?;
    let mut mcp = fixture.serve()?;
    let mut shallow = blast_arguments(SOURCE_A, "project:cedar");
    if let Some(object) = shallow.as_object_mut() {
        object.insert("limits".to_owned(), serde_json::json!({ "max_depth": 1 }));
    }
    let report = mcp.call("mneme_blast_radius", shallow)?.json()?;
    let unknown = conclusion_ids(&report, "unknown_conclusions")?;
    assert!(
        unknown.contains(&rid(CLAIM_CORROBORATED).to_hex()),
        "an unreached dependent with alternate support is unknown: {report}"
    );
    assert_eq!(report["complete"], false, "{report}");
    assert_eq!(report["truncation"]["depth"], true, "{report}");
    assert!(reconciles(&report)?, "{report}");
    let premise = mcp
        .call(
            "mneme_blast_radius",
            blast_arguments(CLAIM_SINGLE, "project:cedar"),
        )?
        .json()?;
    assert_eq!(premise["excluded_targets"], 1, "{premise}");
    assert!(reconciles(&premise)?, "{premise}");
    mcp.finish()
}

/// Bytes and modification time of the ledger and its WAL, when present.
type LedgerState = Vec<Option<(Vec<u8>, std::time::SystemTime)>>;

fn ledger_state(root: &std::path::Path) -> TestResult<LedgerState> {
    let mut state = Vec::with_capacity(2);
    for name in ["ledger.sqlite3", "ledger.sqlite3-wal"] {
        let path = root.join(name);
        state.push(if path.exists() {
            Some((std::fs::read(&path)?, std::fs::metadata(&path)?.modified()?))
        } else {
            None
        });
    }
    Ok(state)
}

/// Workspace permissions made read-only, restored when dropped.
struct ReadOnly<'a>(&'a std::path::Path);

impl<'a> ReadOnly<'a> {
    fn apply(root: &'a std::path::Path) -> TestResult<Self> {
        set_read_only(root, true)?;
        Ok(ReadOnly(root))
    }
}

impl Drop for ReadOnly<'_> {
    fn drop(&mut self) {
        if let Err(error) = set_read_only(self.0, false) {
            eprintln!("cannot restore workspace permissions: {error}");
        }
    }
}

/// Make the workspace directory and its files read-only, or writable again.
fn set_read_only(root: &std::path::Path, is_read_only: bool) -> TestResult {
    use std::os::unix::fs::PermissionsExt;
    let (file, directory) = if is_read_only {
        (0o444, 0o555)
    } else {
        (0o644, 0o755)
    };
    for entry in std::fs::read_dir(root)? {
        let path = entry?.path();
        if path.is_file() {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(file))?;
        }
    }
    std::fs::set_permissions(root, std::fs::Permissions::from_mode(directory))?;
    Ok(())
}

/// M8: compiling context opens nothing writably: the ledger and WAL keep
/// their bytes and modification times, and a read-only workspace compiles
/// its seeded direction profile and open question instead of losing them.
#[test]
fn compile_context_writes_nothing_and_runs_on_a_read_only_workspace() -> TestResult {
    let fixture = Fixture::new()?;
    seed_profile(&fixture)?;
    let mut mcp = fixture.serve()?;
    // The first answer proves startup recovery has finished.
    mcp.request("tools/list", serde_json::json!({}))?;
    let before = ledger_state(&fixture.root)?;
    mcp.call("mneme_compile_context", compile_arguments(8192, None))?
        .json()?;
    assert_eq!(
        ledger_state(&fixture.root)?,
        before,
        "compile wrote to the ledger"
    );
    mcp.finish()?;
    let read_only = ReadOnly::apply(&fixture.root)?;
    let mut mcp = fixture.serve()?;
    let packet = mcp
        .call("mneme_compile_context", compile_arguments(8192, None))?
        .json()?;
    mcp.finish()?;
    drop(read_only);
    let direction = &packet["direction"][0];
    assert_eq!(
        direction["direction"]["record"],
        rid(PROFILE).to_hex(),
        "direction is compiled read-only: {packet}"
    );
    assert_eq!(
        direction["open_questions"][0]["id"], "replication",
        "{packet}"
    );
    assert_support_qualifications(&packet)
}

/// M9: every support keeps the recall engine's qualifications.
fn assert_support_qualifications(packet: &serde_json::Value) -> TestResult {
    let groups = packet["evidence"].as_array().ok_or("evidence")?;
    let supports = groups
        .iter()
        .filter_map(|group| group["supports"].as_array())
        .flatten()
        .collect::<Vec<_>>();
    assert!(!supports.is_empty(), "{packet}");
    for support in supports {
        assert!(support["support_limited"].is_boolean(), "{support}");
        assert!(support["independent_support"].is_boolean(), "{support}");
    }
    Ok(())
}

/// One source in the encrypted `project:confidential` scope, and a session
/// authorized for that scope too.
fn seed_confidential(fixture: &Fixture) -> TestResult<mneme_core::ScopeId> {
    let confidential = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "confidential")?;
    let (source, blob) = mneme_memory::build_source(
        rid(SOURCE_CONFIDENTIAL),
        rev(SOURCE_CONFIDENTIAL),
        &confidential,
        mneme_memory::SourceOptions {
            bytes: b"confidential cedar notes",
            media_type: "text/plain",
            entity: None,
            path_hint: Some("confidential.txt"),
        },
    )?;
    let mut workspace = fixture.open()?;
    let encrypted = batch(
        "confidential",
        confidential.clone(),
        vec![source],
        vec![blob],
    );
    commit(&mut workspace, encrypted)?;
    assert!(mneme_store::keytree::is_scope_encrypted(
        &fixture.root,
        &confidential
    ));
    assert!(fixture.root.join("keytree").is_dir());
    std::fs::write(
        &fixture.session,
        serde_json::to_vec(&serde_json::json!({
            "principal": "context-agent",
            "workspace_root": fixture.root,
            "scopes": ["project:cedar", "project:confidential"]
        }))?,
    )?;
    Ok(confidential)
}

/// B1: an encrypted scope whose key tree is untouched between the pin and
/// the fence is served; key reads during the call do not count as a change
/// and leave no SQLite sidecar in the key tree (M1).
#[test]
fn an_encrypted_scope_is_served_while_its_key_tree_is_unchanged() -> TestResult {
    let fixture = Fixture::new()?;
    let confidential = seed_confidential(&fixture)?;
    let keytree = fixture.root.join(mneme_store::keytree::KEYTREE_DIRECTORY);
    let before = entry_names(&keytree)?;
    let mut mcp = fixture.serve()?;
    let report = mcp
        .call(
            "mneme_blast_radius",
            blast_arguments(SOURCE_CONFIDENTIAL, &confidential.to_string()),
        )?
        .json()?;
    assert_eq!(report["target"]["kind"], "source-revision", "{report}");
    mcp.finish()?;
    assert_eq!(entry_names(&keytree)?, before, "the pin added a sidecar");
    Ok(())
}

/// M1: an encrypted scope whose key tree is read-only (`0555` directory,
/// `0444` key file) is pinned, decrypted and served, and nothing is created
/// in the key tree.
#[test]
fn an_encrypted_scope_is_served_from_a_read_only_key_tree() -> TestResult {
    let fixture = Fixture::new()?;
    let confidential = seed_confidential(&fixture)?;
    let keytree = fixture.root.join(mneme_store::keytree::KEYTREE_DIRECTORY);
    let key_file = mneme_store::keytree::db_path(&fixture.root, &confidential);
    let before = entry_names(&keytree)?;
    set_mode(&key_file, 0o444)?;
    set_mode(&keytree, 0o555)?;
    let served = (|| -> TestResult {
        let mut mcp = fixture.serve()?;
        let report = mcp
            .call(
                "mneme_blast_radius",
                blast_arguments(SOURCE_CONFIDENTIAL, &confidential.to_string()),
            )?
            .json()?;
        assert_eq!(report["target"]["kind"], "source-revision", "{report}");
        mcp.finish()?;
        assert_eq!(entry_names(&keytree)?, before, "the pin added a sidecar");
        Ok(())
    })();
    set_mode(&keytree, 0o755)?;
    set_mode(&key_file, 0o644)?;
    served
}

/// The entry names of `directory`, sorted.
fn entry_names(directory: &std::path::Path) -> TestResult<Vec<std::ffi::OsString>> {
    let mut names = std::fs::read_dir(directory)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<Result<Vec<_>, _>>()?;
    names.sort();
    Ok(names)
}

/// Set the Unix permission bits of `path` to `mode`.
fn set_mode(path: &std::path::Path, mode: u32) -> TestResult {
    std::fs::set_permissions(
        path,
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(mode),
    )?;
    Ok(())
}
