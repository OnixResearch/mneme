//! End-to-end integration tests for Capabilities #4 (Living Standing-Query
//! Atlas Notes), #5 (Zoomable Glass Citations with Source Drift), and
//! #7 (Memex Trails + One-Click Crystallize).

#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::unwrap_used)]

#[path = "../src/explorecmd/atlas_note.rs"]
mod atlas_note;
#[path = "../src/explorecmd/peek.rs"]
mod peek;
#[path = "../src/explorecmd/trail.rs"]
mod trail;

use std::collections::BTreeMap;
use std::path::Path;

use mneme_core::{
    Lifecycle, Origin, Payload, RecordId, RecordKind, Reference, RevisionId, ScopeClass, ScopeId,
    Symbol, ValidTime, Value,
};
use mneme_desktop::model::research::Select;
use mneme_desktop::notes::Vault;
use mneme_desktop::notes::creation::AuthoredNote;
use mneme_doc::{DocumentPolicy, Documents, ImportRequest, RenderConfig};
use mneme_memory::{
    DecisionKind, DecisionOptions, EvidenceOptions, ProposedAssertionOptions, SourceOptions,
    Stance, SupportRelation,
};
use mneme_notes::Format;
use mneme_store::{CommitCommand, NoFaults, RecordDraft, SystemClock, Workspace, WorkspaceConfig};

fn create_test_workspace(root: &Path) -> Workspace {
    Workspace::create(
        root,
        WorkspaceConfig::new(Box::new(SystemClock), Box::new(NoFaults)),
    )
    .expect("create workspace")
}

fn open_rw(root: &Path) -> Workspace {
    Workspace::open(
        root,
        WorkspaceConfig::new(Box::new(SystemClock), Box::new(NoFaults)),
    )
    .expect("open workspace rw")
}

fn commit_records(root: &Path, scope: &ScopeId, key: &str, records: Vec<RecordDraft>) {
    let mut ws = open_rw(root);
    let base = ws.current_revision().expect("base revision");
    ws.commit(CommitCommand {
        base,
        actor: "test-actor".to_owned(),
        scope: scope.clone(),
        idempotency_key: key.to_owned(),
        records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit test records");
}

fn entity_draft(id_byte: u8, scope: &ScopeId, entity_type: &str, label: &str) -> RecordDraft {
    RecordDraft {
        schema_version: 2,
        kind: RecordKind::Entity,
        record_id: RecordId::from_bytes([id_byte; 16]),
        revision_id: RevisionId::from_bytes([id_byte; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: Payload::new([
            (Symbol::from("entity-type"), Value::symbol(entity_type)),
            (Symbol::from("label"), Value::string(label)),
            (
                Symbol::from("properties"),
                Value::Dictionary(BTreeMap::new()),
            ),
        ]),
    }
}

fn relation_draft(
    id_byte: u8,
    scope: &ScopeId,
    kind: &str,
    from: RecordId,
    to: RecordId,
) -> RecordDraft {
    RecordDraft {
        schema_version: 2,
        kind: RecordKind::Relation,
        record_id: RecordId::from_bytes([id_byte; 16]),
        revision_id: RevisionId::from_bytes([id_byte; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: Payload::new([
            (Symbol::from("relation-type"), Value::symbol(kind)),
            (
                Symbol::from("from"),
                Reference::local(from, RecordKind::Entity).to_value(),
            ),
            (
                Symbol::from("to"),
                Reference::local(to, RecordKind::Entity).to_value(),
            ),
            (
                Symbol::from("properties"),
                Value::Dictionary(BTreeMap::new()),
            ),
        ]),
    }
}

fn commit_accepted_assertion(
    root: &Path,
    scope: &ScopeId,
    seed: u8,
    subject: RecordId,
    predicate: &str,
    value: &str,
    stance: Stance,
) {
    let mut ws = open_rw(root);
    let base = ws.current_revision().expect("base revision");

    let src_id = RecordId::from_bytes([seed; 16]);
    let src_rev = RevisionId::from_bytes([seed.wrapping_add(1); 16]);
    let ev_id = RecordId::from_bytes([seed.wrapping_add(2); 16]);
    let ev_rev = RevisionId::from_bytes([seed.wrapping_add(3); 16]);
    let claim_id = RecordId::from_bytes([seed.wrapping_add(4); 16]);
    let claim_rev1 = RevisionId::from_bytes([seed.wrapping_add(5); 16]);
    let claim_rev2 = RevisionId::from_bytes([seed.wrapping_add(6); 16]);
    let dec_id = RecordId::from_bytes([seed.wrapping_add(7); 16]);
    let dec_rev = RevisionId::from_bytes([seed.wrapping_add(8); 16]);

    let path_hint = format!("evidence-{seed}.txt");
    let (source_draft, source_blob) = mneme_memory::build_source(
        src_id,
        src_rev,
        scope,
        SourceOptions {
            bytes: format!("Source evidence for {predicate}={value}").as_bytes(),
            media_type: "text/plain; charset=utf-8",
            entity: Some(subject),
            path_hint: Some(&path_hint),
        },
    )
    .expect("build source");

    let evidence = mneme_memory::build_evidence(
        ev_id,
        ev_rev,
        scope,
        EvidenceOptions {
            assertion: claim_id,
            source: src_id,
            source_revision: src_rev,
            span: None,
            anchor: Some("test-anchor"),
            relation: SupportRelation::Supports,
            origin: Origin::AuthoredStatement,
            ancestry: &[],
        },
    );

    let proposed = mneme_memory::build_proposed_assertion(
        claim_id,
        claim_rev1,
        scope,
        ProposedAssertionOptions {
            subject,
            predicate,
            value: Value::string(value),
            stance,
            origin: Origin::AuthoredStatement,
            asserted_by: "test-actor",
            valid_time: ValidTime::always(),
            evidence: &[Reference::local(ev_id, RecordKind::Evidence)],
            extraction: None,
            superseded_by: None,
        },
    );

    let first_rev = ws
        .commit(CommitCommand {
            base,
            actor: "test-actor".to_owned(),
            scope: scope.clone(),
            idempotency_key: format!("propose-{seed}"),
            records: vec![source_draft, evidence, proposed],
            source_blobs: vec![source_blob],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit proposed assertion")
        .revision;

    let current_claim = ws
        .record_revisions(claim_id)
        .expect("claim revisions")
        .into_iter()
        .last()
        .expect("latest claim revision");
    let decision = mneme_memory::build_decision(
        dec_id,
        dec_rev,
        scope,
        DecisionOptions {
            kind: DecisionKind::Acceptance,
            target: claim_id,
            actor: "test-actor",
            policy: "atlas-test/v1",
            input_revision: first_rev,
            outcome: "accepted",
            rationale: "direct test evidence",
            evidence: &[],
            related: &[],
        },
    );
    let accepted = mneme_memory::build_assertion_revision(
        &current_claim,
        claim_rev2,
        Lifecycle::Accepted,
        Reference::local(dec_id, RecordKind::Decision),
        None,
    );

    ws.commit(CommitCommand {
        base: first_rev,
        actor: "test-actor".to_owned(),
        scope: scope.clone(),
        idempotency_key: format!("accept-{seed}"),
        records: vec![decision, accepted],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit accepted assertion");
}

fn update_document_bytes(
    root: &Path,
    scope: &ScopeId,
    document_id: RecordId,
    logical_path: &str,
    key: &str,
    new_bytes: &[u8],
) {
    let mut ws = open_rw(root);
    let base = ws.current_revision().expect("base rev");
    let working_file = root.join("working").join(logical_path);
    if let Some(parent) = working_file.parent() {
        std::fs::create_dir_all(parent).expect("create working parent");
    }
    std::fs::write(&working_file, new_bytes).expect("write updated working file");
    let req = ImportRequest {
        actor: "test-actor".to_owned(),
        scope: scope.clone(),
        base_revision: base,
        idempotency_key: key.to_owned(),
        document_id: Some(document_id),
        path: logical_path.to_owned(),
        title: None,
        policy: DocumentPolicy::default(),
        render_config: RenderConfig::default(),
    };
    Documents::new(&mut ws)
        .import_working_file(req)
        .expect("import updated document");
}

#[test]
fn peek_citation_unchanged_and_after_source_drift() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("vault");
    let _ws = create_test_workspace(&root);
    let scope = ScopeId::new(ScopeClass::Project, "glass").expect("scope");
    let vault = Vault::open(&root, "test-actor", scope.clone());

    let original_text = "\
= Optics Note

Line one introduces the glass lens.
Line two states the exact historical claim.
Line three closes the section.
";
    let doc_id = vault
        .create_note_at_path(
            "notes/optics.adoc",
            AuthoredNote {
                title: "Optics Note",
                format: Format::AsciiDoc,
                source: original_text,
            },
        )
        .expect("create optics note");

    let ws_before = open_rw(&root);
    let status_v1 = ws_before.status().expect("status v1");
    drop(ws_before);

    let target_quote = "Line two states the exact historical claim.";
    let start = original_text
        .find(target_quote)
        .expect("quote offset in original text");
    let end = start + target_quote.len();

    let selection = vault
        .select_passage(&Select {
            document: doc_id.to_hex(),
            view: "test-view".to_owned(),
            view_generation: 1,
            workspace_revision: status_v1.revision.to_hex(),
            generation: status_v1.eligibility_generation,
            start: u64::try_from(start).expect("start u64"),
            end: u64::try_from(end).expect("end u64"),
        })
        .expect("select passage");
    let uri = selection.citation.uri();

    // 1. Unchanged document: strictly read-only, zero drift.
    let unchanged_json = peek::run_peek(&peek::PeekArgs {
        root: root.clone(),
        scope: scope.to_string(),
        uri: uri.clone(),
        context_lines: 2,
    })
    .expect("peek unchanged citation");

    assert_eq!(unchanged_json["documentId"], doc_id.to_hex());
    assert_eq!(unchanged_json["path"], "notes/optics.adoc");
    assert_eq!(unchanged_json["citedQuote"], target_quote);
    assert_eq!(unchanged_json["start"], u64::try_from(start).expect("u64"));
    assert_eq!(unchanged_json["end"], u64::try_from(end).expect("u64"));
    assert_eq!(unchanged_json["sourceDrifted"], false);
    assert_eq!(unchanged_json["citedSpanModified"], false);
    assert_eq!(unchanged_json["driftRevisions"], 0);
    assert_eq!(
        unchanged_json["citedRevision"],
        unchanged_json["currentRevision"]
    );
    assert_eq!(unchanged_json["currentHeadSequence"], status_v1.sequence);
    assert_eq!(
        unchanged_json["diffLines"]
            .as_array()
            .expect("diffLines array")
            .len(),
        0
    );

    // 2. Edit source twice so document drifts by 2 revisions.
    let rev2_text = "\
= Optics Note

Line one introduces the glass lens.
Line two states a revised modern claim.
Line three closes the section.
";
    update_document_bytes(
        &root,
        &scope,
        doc_id,
        "notes/optics.adoc",
        "optics-edit-2",
        rev2_text.as_bytes(),
    );

    let rev3_text = "\
= Optics Note

Line one introduces the glass lens.
Line two states the final evolved claim.
Line three closes the section.
Line four adds follow-up observations.
";
    update_document_bytes(
        &root,
        &scope,
        doc_id,
        "notes/optics.adoc",
        "optics-edit-3",
        rev3_text.as_bytes(),
    );

    let ws_head = open_rw(&root);
    let status_head = ws_head.status().expect("status head");
    drop(ws_head);

    let drifted_json = peek::run_peek(&peek::PeekArgs {
        root: root.clone(),
        scope: scope.to_string(),
        uri: uri.clone(),
        context_lines: 2,
    })
    .expect("peek drifted citation");

    assert_eq!(drifted_json["citedQuote"], target_quote);
    assert_eq!(drifted_json["sourceDrifted"], true);
    assert_eq!(drifted_json["citedSpanModified"], true);
    assert_eq!(drifted_json["driftRevisions"], 2);
    assert_ne!(
        drifted_json["citedRevision"],
        drifted_json["currentRevision"]
    );
    assert_eq!(drifted_json["currentHeadSequence"], status_head.sequence);
    let current_excerpt = drifted_json["currentExcerpt"]
        .as_str()
        .expect("currentExcerpt str");
    assert!(current_excerpt.contains("Line two states the final evolved claim."));

    let diff_lines: Vec<&str> = drifted_json["diffLines"]
        .as_array()
        .expect("diffLines array")
        .iter()
        .map(|v| v.as_str().expect("diff line str"))
        .collect();
    assert!(diff_lines.iter().any(|line| line.starts_with("@@ ")));
    assert!(diff_lines.contains(&"-Line two states the exact historical claim."));
    assert!(diff_lines.contains(&"+Line two states the final evolved claim."));

    // 3. Unauthorized scope must be refused.
    let denied = peek::run_peek(&peek::PeekArgs {
        root: root.clone(),
        scope: "project:other".to_owned(),
        uri,
        context_lines: 2,
    });
    assert!(denied.is_err());

    // 4. Peek never mutated the workspace head.
    let ws_after = open_rw(&root);
    assert_eq!(
        ws_after.current_revision().expect("after rev"),
        status_head.revision
    );
}

#[test]
fn atlas_note_generates_portable_asciidoc_and_evaluates_live_preview_read_only() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("vault");
    let _ws = create_test_workspace(&root);
    let scope = ScopeId::new(ScopeClass::Project, "atlas").expect("scope");

    let alpha = RecordId::from_bytes([0x11; 16]);
    let beta = RecordId::from_bytes([0x12; 16]);
    let orphan = RecordId::from_bytes([0x13; 16]);

    commit_records(
        &root,
        &scope,
        "seed-atlas-graph",
        vec![
            entity_draft(0x11, &scope, "concept", "Alpha Concept"),
            entity_draft(0x12, &scope, "concept", "Beta Concept"),
            entity_draft(0x13, &scope, "concept", "Orphan Concept"),
            relation_draft(0x21, &scope, "links_repo", alpha, beta),
        ],
    );
    // Undefeated accepted belief on Alpha.
    commit_accepted_assertion(
        &root,
        &scope,
        0x40,
        alpha,
        "status",
        "verified",
        Stance::Affirm,
    );
    // Contradicted claim on Beta (both affirmed and denied).
    commit_accepted_assertion(
        &root,
        &scope,
        0x60,
        beta,
        "status",
        "stable",
        Stance::Affirm,
    );
    commit_accepted_assertion(&root, &scope, 0x80, beta, "status", "stable", Stance::Deny);

    // Bind documents to Alpha and Beta so only Orphan Concept remains unbound.
    let vault = Vault::open(&root, "test-actor", scope.clone());
    vault
        .create_note_at_path(
            "notes/alpha.adoc",
            AuthoredNote {
                title: "Alpha Concept",
                format: Format::AsciiDoc,
                source: &format!(
                    "= Alpha Concept\n:entity-id: {}\n\nBound note.\n",
                    alpha.to_hex()
                ),
            },
        )
        .expect("create alpha bound note");
    vault
        .create_note_at_path(
            "notes/beta.adoc",
            AuthoredNote {
                title: "Beta Concept",
                format: Format::AsciiDoc,
                source: &format!(
                    "= Beta Concept\n:entity-id: {}\n\nBound note.\n",
                    beta.to_hex()
                ),
            },
        )
        .expect("create beta bound note");

    let before_ws = open_rw(&root);
    let before_status = before_ws.status().expect("status before");
    drop(before_ws);

    let out_file = temp.path().join("out").join("living-atlas.adoc");
    let result = atlas_note::run_atlas_note(&atlas_note::AtlasNoteArgs {
        root: root.clone(),
        scope: scope.to_string(),
        title: Some("Atlas Observatory".to_owned()),
        out: Some(out_file.clone()),
        preview: true,
    })
    .expect("generate and preview atlas note");

    // Verify 0 ledger mutations.
    let after_ws = open_rw(&root);
    let after_status = after_ws.status().expect("status after");
    drop(after_ws);
    assert_eq!(after_status.revision, before_status.revision);
    assert_eq!(after_status.sequence, before_status.sequence);

    assert_eq!(result["valid"], true);
    assert_eq!(result["standingQueriesEvaluated"], 5);

    let asciidoc = result["asciidoc"].as_str().expect("asciidoc str");
    assert!(asciidoc.starts_with("= Atlas Observatory\n"));
    assert!(asciidoc.contains("[mneme-query, relation=entity"));
    assert!(asciidoc.contains("[mneme-query, relation=relation"));
    assert!(asciidoc.contains("[mneme-query, relation=undefeated_belief"));
    assert!(asciidoc.contains("[mneme-query, relation=open_conflict"));
    assert!(asciidoc.contains("[mneme-query, relation=unlinked_entities"));
    // Zero host-local paths in generated AsciiDoc.
    assert!(!asciidoc.contains(&root.display().to_string()));
    assert!(!asciidoc.contains(&out_file.display().to_string()));

    // Atomic file write matches returned AsciiDoc verbatim.
    let written = std::fs::read_to_string(&out_file).expect("read out file");
    assert_eq!(written, asciidoc);

    let preview = &result["preview"];
    let html = preview["html"].as_str().expect("preview html");
    assert!(html.contains("data-relation=\"entity\""));
    assert!(html.contains("data-relation=\"undefeated_belief\""));
    assert!(html.contains("data-relation=\"open_conflict\""));
    assert!(html.contains("data-status=\"complete\""));
    assert!(!html.contains("datalog-query-unavailable"));
    assert!(html.contains("Alpha Concept"));
    assert!(html.contains("Orphan Concept"));

    let queries = preview["queries"].as_array().expect("queries array");
    assert_eq!(queries.len(), 5);

    let find_query = |rel: &str| {
        queries
            .iter()
            .find(|q| q["relation"].as_str() == Some(rel))
            .expect("expected query relation")
    };

    let entity_q = find_query("entity");
    assert_eq!(entity_q["status"], "complete");
    assert_eq!(entity_q["rowCount"], 3);

    let relation_q = find_query("relation");
    assert_eq!(relation_q["status"], "complete");
    assert_eq!(relation_q["rowCount"], 1);

    let undefeated_q = find_query("undefeated_belief");
    assert_eq!(undefeated_q["status"], "complete");
    assert_eq!(undefeated_q["rowCount"], 1);
    let undefeated_rows = undefeated_q["rows"].as_array().expect("undefeated rows");
    assert_eq!(undefeated_rows[0][0]["display"], "Alpha Concept");
    assert_eq!(undefeated_rows[0][2]["display"], "verified");

    let conflict_q = find_query("open_conflict");
    assert_eq!(conflict_q["status"], "complete");
    assert_eq!(conflict_q["rowCount"], 1);
    let conflict_rows = conflict_q["rows"].as_array().expect("conflict rows");
    assert_eq!(conflict_rows[0][0]["display"], "Beta Concept");
    assert_eq!(conflict_rows[0][2]["display"], "stable");

    let unlinked_q = find_query("unlinked_entities");
    assert_eq!(unlinked_q["status"], "complete");
    assert_eq!(unlinked_q["rowCount"], 1);
    let unlinked_rows = unlinked_q["rows"].as_array().expect("unlinked rows");
    assert_eq!(unlinked_rows[0][2]["display"], "Orphan Concept");
    assert_eq!(
        unlinked_rows[0][0]["recordId"].as_str(),
        Some(orphan.to_hex().as_str())
    );
}

#[test]
fn memex_trail_add_show_list_and_crystallize_into_research_investigation() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("vault");
    let trails_dir = temp.path().join("trails");
    let _ws = create_test_workspace(&root);
    let scope = ScopeId::new(ScopeClass::Project, "memex").expect("scope");
    let vault = Vault::open(&root, "researcher", scope.clone());

    let doc_source = "\
= Drift Report

Section A records baseline latency at 4.2ms.
Section B explains the mitigation path.
";
    let doc_id = vault
        .create_note_at_path(
            "notes/drift.adoc",
            AuthoredNote {
                title: "Drift Report",
                format: Format::AsciiDoc,
                source: doc_source,
            },
        )
        .expect("create drift note");

    let ws = open_rw(&root);
    let status = ws.status().expect("status");
    drop(ws);

    let quote_a = "Section A records baseline latency at 4.2ms.";
    let start_a = doc_source.find(quote_a).expect("quote_a offset");
    let end_a = start_a + quote_a.len();
    let sel_a = vault
        .select_passage(&Select {
            document: doc_id.to_hex(),
            view: "trail-view".to_owned(),
            view_generation: 1,
            workspace_revision: status.revision.to_hex(),
            generation: status.eligibility_generation,
            start: u64::try_from(start_a).expect("start_a u64"),
            end: u64::try_from(end_a).expect("end_a u64"),
        })
        .expect("select passage A");

    let quote_b = "Section B explains the mitigation path.";
    let start_b = doc_source.find(quote_b).expect("quote_b offset");
    let end_b = start_b + quote_b.len();
    let sel_b = vault
        .select_passage(&Select {
            document: doc_id.to_hex(),
            view: "trail-view".to_owned(),
            view_generation: 1,
            workspace_revision: status.revision.to_hex(),
            generation: status.eligibility_generation,
            start: u64::try_from(start_b).expect("start_b u64"),
            end: u64::try_from(end_b).expect("end_b u64"),
        })
        .expect("select passage B");

    let trail_file = trails_dir.join("latency-hunt.json");

    // Hop 0: document hop.
    let add0 = trail::trail_add(&trail::TrailAddArgs {
        name: "latency-hunt".to_owned(),
        scope: scope.to_string(),
        kind: trail::TrailHopKind::Document,
        vault: "primary".to_owned(),
        target_id: doc_id.to_hex(),
        label: "Drift Report".to_owned(),
        passage_uri: None,
        note: Some("Entry note for latency trail".to_owned()),
        at: Some("2026-12-10T18:00:00Z".to_owned()),
        trail_file: Some(trail_file.clone()),
    })
    .expect("add hop 0");
    assert_eq!(add0["added"], true);
    assert_eq!(add0["hop"]["index"], 0);

    // Idempotent duplicate add must not create a second hop.
    let add0_dup = trail::trail_add(&trail::TrailAddArgs {
        name: "latency-hunt".to_owned(),
        scope: scope.to_string(),
        kind: trail::TrailHopKind::Document,
        vault: "primary".to_owned(),
        target_id: doc_id.to_hex(),
        label: "Drift Report".to_owned(),
        passage_uri: None,
        note: Some("Entry note for latency trail".to_owned()),
        at: Some("2026-12-10T18:00:05Z".to_owned()),
        trail_file: Some(trail_file.clone()),
    })
    .expect("idempotent add hop 0");
    assert_eq!(add0_dup["added"], false);
    assert_eq!(add0_dup["trail"]["hops"].as_array().expect("hops").len(), 1);

    // Hop 1: passage hop A.
    let add1 = trail::trail_add(&trail::TrailAddArgs {
        name: "latency-hunt".to_owned(),
        scope: scope.to_string(),
        kind: trail::TrailHopKind::Passage,
        vault: "primary".to_owned(),
        target_id: doc_id.to_hex(),
        label: "Baseline latency quote".to_owned(),
        passage_uri: Some(sel_a.citation.uri()),
        note: Some("Pinned baseline figure".to_owned()),
        at: Some("2026-12-10T18:01:00Z".to_owned()),
        trail_file: Some(trail_file.clone()),
    })
    .expect("add hop 1");
    assert_eq!(add1["added"], true);
    assert_eq!(add1["hop"]["index"], 1);

    // Hop 2: resonance hop with second passage citation B.
    let add2 = trail::trail_add(&trail::TrailAddArgs {
        name: "latency-hunt".to_owned(),
        scope: scope.to_string(),
        kind: trail::TrailHopKind::Resonance,
        vault: "primary".to_owned(),
        target_id: doc_id.to_hex(),
        label: "Mitigation path".to_owned(),
        passage_uri: Some(sel_b.citation.uri()),
        note: None,
        at: Some("2026-12-10T18:02:00Z".to_owned()),
        trail_file: Some(trail_file.clone()),
    })
    .expect("add hop 2");
    assert_eq!(add2["added"], true);
    assert_eq!(add2["hop"]["index"], 2);

    // Show trail through `run_trail` dispatcher.
    let shown = trail::run_trail(&trail::TrailCommand::Show(trail::TrailShowArgs {
        name: None,
        trail_file: Some(trail_file.clone()),
    }))
    .expect("show trail");
    assert_eq!(shown["name"], "latency-hunt");
    assert_eq!(shown["scope"], scope.to_string());
    assert_eq!(shown["createdAt"], "2026-12-10T18:00:00Z");
    assert_eq!(shown["hops"].as_array().expect("shown hops").len(), 3);
    assert_eq!(shown["hops"][1]["kind"], "passage");
    assert_eq!(shown["hops"][2]["kind"], "resonance");

    // List trails in trails_dir.
    let listed = trail::trail_list(&trail::TrailListArgs {
        trails_dir: Some(trails_dir),
    })
    .expect("list trails");
    let listed_trails = listed["trails"].as_array().expect("trails array");
    assert_eq!(listed_trails.len(), 1);
    assert_eq!(listed_trails[0]["name"], "latency-hunt");
    assert_eq!(listed_trails[0]["hopCount"], 3);
    assert_eq!(listed_trails[0]["passageCount"], 2);

    // Crystallize trail into a real committed `mneme research` investigation.
    let crystallized = trail::trail_crystallize(&trail::TrailCrystallizeArgs {
        root: root.clone(),
        name: None,
        trail_file: Some(trail_file),
        scope: scope.to_string(),
        actor: "researcher".to_owned(),
        question: Some("Why did baseline latency drift and how do we mitigate it?".to_owned()),
    })
    .expect("crystallize trail");

    let research_id_hex = crystallized["researchId"].as_str().expect("researchId str");
    assert_eq!(crystallized["trailName"], "latency-hunt");
    assert_eq!(crystallized["pin"]["record"], research_id_hex);
    assert!(
        crystallized["pin"]["revision"]
            .as_str()
            .is_some_and(|rev| rev.len() == 32)
    );

    let attached = crystallized["attachedPassages"]
        .as_array()
        .expect("attachedPassages");
    assert_eq!(attached.len(), 2);
    assert_eq!(attached[0]["quote"], quote_a);
    assert_eq!(attached[1]["quote"], quote_b);

    // Verify the committed investigation is live in `mneme research list` & `show`.
    let research_list = vault.research_list(0, 20).expect("research list");
    assert_eq!(research_list.total, 1);
    assert_eq!(research_list.entries[0].pin.record, research_id_hex);

    let record_id = RecordId::from_hex(research_id_hex).expect("valid research record id");
    let projection = vault
        .research_projection(record_id, None, 32)
        .expect("research projection");
    assert_eq!(
        projection.data.question,
        "Why did baseline latency drift and how do we mitigate it?"
    );
    assert_eq!(projection.data.passages.len(), 2);
    assert_eq!(projection.data.passages[0].citation, sel_a.citation);
    assert_eq!(projection.data.passages[1].citation, sel_b.citation);
    assert!(projection.data.interpretation.contains("latency-hunt"));

    // Invalid trail name and malformed passage URI are rejected.
    let bad_name = trail::trail_add(&trail::TrailAddArgs {
        name: "../escape".to_owned(),
        scope: scope.to_string(),
        kind: trail::TrailHopKind::Entity,
        vault: "primary".to_owned(),
        target_id: "x".to_owned(),
        label: "bad".to_owned(),
        passage_uri: None,
        note: None,
        at: None,
        trail_file: None,
    });
    assert!(bad_name.is_err());

    let bad_uri = trail::trail_add(&trail::TrailAddArgs {
        name: "bad-uri".to_owned(),
        scope: scope.to_string(),
        kind: trail::TrailHopKind::Passage,
        vault: "primary".to_owned(),
        target_id: "x".to_owned(),
        label: "bad".to_owned(),
        passage_uri: Some("mneme-passage:not-valid".to_owned()),
        note: None,
        at: None,
        trail_file: Some(temp.path().join("bad-uri.json")),
    });
    assert!(bad_uri.is_err());
}
