use super::contract::*;
use super::decision::*;
use super::request::*;
use super::workspace::*;
use super::*;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/inet");

fn fixture_bytes(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FIXTURES}/{name}")).expect("fixture")
}

fn fixture_json(name: &str) -> serde_json::Value {
    serde_json::from_slice(&fixture_bytes(name)).expect("fixture JSON")
}

fn record() -> BindingRecord {
    BindingRecord::from_json(&fixture_bytes("consumer/binding-record.json")).expect("record")
}

fn complete() -> serde_json::Value {
    fixture_json("consumer/lattice-result-complete.json")
}

/// The Lattice-shaped complete document bound to `record` with `result`.
fn complete_for(record: &BindingRecord, result: &str) -> serde_json::Value {
    let mut document = complete();
    document["binding"]["consumer_binding"] = record.consumer_binding.clone().into();
    document["binding"]["program_identity"] = record.computation.program_identity.clone().into();
    document["binding"]["inputs_identity"] = record.computation.inputs_identity.clone().into();
    document["result"] = result.into();
    document
}

/// A change to the current bindings.
type BindingChange = fn(&mut Bindings);

/// A change to a returned document.
type DocumentChange = fn(&mut serde_json::Value);

fn refusal(document: &serde_json::Value) -> Refusal {
    let record = record();
    admit(&record, document, &record.bindings).expect_err("refused")
}

#[test]
fn the_fixture_record_identity_matches_an_independent_b3sum_derivation() {
    let record = record();
    // Derived with `b3sum --derive-key mneme.inet-consumer-binding.v1` over
    // the compact material, independently of this crate.
    assert_eq!(
        record.consumer_binding,
        "c8ff3792a97a96243321bd137d63b00bacfd30d56da2e598644101bd12aa26fb"
    );
    assert_eq!(
        binding_identity(&record.bindings, &record.computation),
        Ok(record.consumer_binding.clone())
    );
}

#[test]
fn the_score_program_and_inputs_match_their_bound_identities() {
    let record = record();
    assert_eq!(
        SCORE_PROGRAM.as_bytes(),
        fixture_bytes("score.ngraph").as_slice()
    );
    assert_eq!(
        blake3::hash(SCORE_PROGRAM.as_bytes()).to_hex().as_str(),
        record.computation.program_identity
    );
    let inputs = render_inputs(Features { x: 4, y: 2 });
    assert_eq!(
        blake3::hash(inputs.as_bytes()).to_hex().as_str(),
        record.computation.inputs_identity
    );
    assert_eq!(
        u64::try_from(inputs.len()),
        Ok(record.computation.inputs_bytes)
    );
}

#[test]
fn a_valid_bound_result_is_admitted_with_its_exact_score() {
    let record = record();
    let admitted = admit(&record, &complete(), &record.bindings).expect("admitted");
    assert_eq!(admitted.score, 34);
    assert_eq!(admitted.consumer_binding, record.consumer_binding);
}

#[test]
fn each_superseded_binding_is_named_after_the_result_was_admissible() {
    let record = record();
    let document = complete();
    assert!(admit(&record, &document, &record.bindings).is_ok());
    let changes: [(Supersession, BindingChange); 4] = [
        (Supersession::Snapshot, |current| {
            current.snapshot.revision = "7".repeat(64);
        }),
        (Supersession::Schema, |current| {
            current.schema.features = "mneme.inet-snapshot-features/2".to_owned();
        }),
        (Supersession::Authorization, |current| {
            current.authorization.scopes = vec!["project:birch".to_owned()];
        }),
        (Supersession::Erasure, |current| {
            current.erasure.eligibility_generation = 4;
        }),
    ];
    let mut everything = record.bindings.clone();
    for (binding, change) in changes {
        let mut current = record.bindings.clone();
        change(&mut current);
        change(&mut everything);
        let refused = admit(&record, &document, &current).expect_err("superseded");
        assert_eq!(refused, Refusal::Superseded(vec![binding]));
        assert_eq!(
            serde_json::to_value(&refused).expect("reason"),
            serde_json::json!({"superseded": [binding]})
        );
    }
    assert_eq!(
        admit(&record, &document, &everything),
        Err(Refusal::Superseded(vec![
            Supersession::Snapshot,
            Supersession::Schema,
            Supersession::Authorization,
            Supersession::Erasure,
        ]))
    );
}

#[test]
fn a_changed_principal_or_result_schema_supersedes_authorization_or_schema() {
    let record = record();
    let mut current = record.bindings.clone();
    current.authorization.principal = "another-agent".to_owned();
    assert_eq!(
        superseded(&record.bindings, &current),
        [Supersession::Authorization]
    );
    let mut current = record.bindings.clone();
    current.schema.result = "lattice.pure-inet-result.v2".to_owned();
    assert_eq!(
        superseded(&record.bindings, &current),
        [Supersession::Schema]
    );
}

#[test]
fn a_record_from_another_workspace_is_foreign() {
    let record = record();
    let mut current = record.bindings.clone();
    current.snapshot.workspace = "8".repeat(64);
    assert_eq!(
        admit(&record, &complete(), &current),
        Err(Refusal::ForeignWorkspace)
    );
}

#[test]
fn non_authoritative_and_malformed_documents_are_refused() {
    let cases: [(DocumentChange, Refusal); 9] = [
        (
            |document| document["schema"] = "lattice.pure-inet-result.v2".into(),
            Refusal::UnsupportedResultSchema,
        ),
        (
            |document| document["schema"] = serde_json::Value::Null,
            Refusal::UnsupportedResultSchema,
        ),
        (
            |document| document["authoritative"] = false.into(),
            Refusal::NotAuthoritative,
        ),
        (
            |document| document["evaluation"] = "partial".into(),
            Refusal::NotAuthoritative,
        ),
        (
            |document| {
                document.as_object_mut().expect("object").remove("result");
            },
            Refusal::NotAuthoritative,
        ),
        (
            |document| document["authoritative"] = "true".into(),
            Refusal::MalformedDocument,
        ),
        (
            |document| {
                document.as_object_mut().expect("object").remove("binding");
            },
            Refusal::MalformedDocument,
        ),
        (
            |document| {
                document["binding"]
                    .as_object_mut()
                    .expect("binding")
                    .remove("rule_table");
            },
            Refusal::MalformedDocument,
        ),
        (
            |document| document["binding"]["consumer_binding"] = "9".repeat(64).into(),
            Refusal::ForeignBinding,
        ),
    ];
    for (change, expected) in cases {
        let mut document = complete();
        change(&mut document);
        assert_eq!(refusal(&document), expected);
    }
    assert_eq!(
        refusal(&fixture_json("consumer/lattice-result-exhausted.json")),
        Refusal::NotAuthoritative
    );
}

#[test]
fn a_document_naming_another_computation_is_crossed() {
    for field in [
        ComputationField::ProgramIdentity,
        ComputationField::InputsIdentity,
        ComputationField::ProducerRevision,
        ComputationField::NetContract,
        ComputationField::RuleTable,
    ] {
        let key = serde_json::to_value(field).expect("field name");
        let mut document = complete();
        document["binding"][key.as_str().expect("text")] = "substituted".into();
        assert_eq!(refusal(&document), Refusal::CrossedComputation(field));
    }
}

#[test]
fn only_a_canonical_decimal_string_result_is_read() {
    let mut document = complete();
    document["result"] = 34.into();
    assert_eq!(refusal(&document), Refusal::NonCanonicalResult);
    for text in [
        "+34",
        "034",
        "-0",
        "",
        "3.4e1",
        " 34",
        "9223372036854775808",
    ] {
        document["result"] = text.into();
        assert_eq!(refusal(&document), Refusal::NonCanonicalResult, "{text:?}");
    }
    assert_eq!(
        document::parse_canonical_i64("-9223372036854775808"),
        Some(i64::MIN)
    );
    assert_eq!(document::parse_canonical_i64("0"), Some(0));
}

#[test]
fn a_wrong_score_is_refused_before_any_binding_comparison() {
    let record = record();
    let mut document = complete();
    document["result"] = "35".into();
    let mut stale = record.bindings.clone();
    stale.erasure.eligibility_generation = 9;
    assert_eq!(
        admit(&record, &document, &record.bindings),
        Err(Refusal::IncorrectResult)
    );
    assert_eq!(
        admit(&record, &document, &stale),
        Err(Refusal::IncorrectResult)
    );
}

#[test]
fn a_tampered_or_unsupported_record_is_refused() {
    let mut tampered = record();
    tampered.computation.x = 5;
    assert_eq!(
        admit(&tampered, &complete(), &tampered.bindings),
        Err(Refusal::CorruptRecord)
    );
    let mut tampered = record();
    tampered.bindings.erasure.eligibility_generation = 4;
    assert_eq!(
        admit(&tampered, &complete(), &tampered.bindings),
        Err(Refusal::CorruptRecord)
    );
    let mut versioned = fixture_json("consumer/binding-record.json");
    versioned["version"] = 2.into();
    let bytes = serde_json::to_vec(&versioned).expect("encode");
    assert!(BindingRecord::from_json(&bytes).is_err());
    let mut extended = fixture_json("consumer/binding-record.json");
    extended["bindings"]["erasure"]["resume"] = true.into();
    let bytes = serde_json::to_vec(&extended).expect("encode");
    assert!(BindingRecord::from_json(&bytes).is_err());
}

#[test]
fn lattice_arguments_carry_the_exact_binding_and_profile_ceilings() {
    let record = record();
    let arguments = record.lattice_arguments(&Invocation {
        attempt: "attempt-1",
        program_file: "score.ngraph",
        inputs_file: "score.vectors",
    });
    let expected = serde_json::json!({
        "attempt": "attempt-1",
        "program": "score.ngraph",
        "program_identity": record.computation.program_identity,
        "program_bytes": 272,
        "inputs": "score.vectors",
        "inputs_identity": record.computation.inputs_identity,
        "inputs_bytes": 43,
        "consumer_binding": record.consumer_binding,
        "fuel_interactions": 2_097_152,
        "max_input_bytes": 1_048_576,
        "max_retained_bytes": 67_108_864,
        "max_output_bytes": 65_536,
    });
    assert_eq!(arguments, expected);
    let is_lattice_identity = |text: &str| {
        text.len() == 64
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    };
    assert!(is_lattice_identity(&record.consumer_binding));
}

#[test]
fn refusal_reasons_serialize_to_stable_codes() {
    let codes = [
        (Refusal::CorruptRecord, serde_json::json!("corrupt-record")),
        (
            Refusal::UnsupportedResultSchema,
            serde_json::json!("unsupported-result-schema"),
        ),
        (
            Refusal::MalformedDocument,
            serde_json::json!("malformed-document"),
        ),
        (
            Refusal::NotAuthoritative,
            serde_json::json!("not-authoritative"),
        ),
        (
            Refusal::ForeignBinding,
            serde_json::json!("foreign-binding"),
        ),
        (
            Refusal::CrossedComputation(ComputationField::InputsIdentity),
            serde_json::json!({"crossed-computation": "inputs_identity"}),
        ),
        (
            Refusal::NonCanonicalResult,
            serde_json::json!("non-canonical-result"),
        ),
        (
            Refusal::IncorrectResult,
            serde_json::json!("incorrect-result"),
        ),
        (
            Refusal::ForeignWorkspace,
            serde_json::json!("foreign-workspace"),
        ),
        (
            Refusal::StateUnavailable,
            serde_json::json!("state-unavailable"),
        ),
        (
            Refusal::Superseded(vec![
                Supersession::Snapshot,
                Supersession::Schema,
                Supersession::Authorization,
                Supersession::Erasure,
            ]),
            serde_json::json!({"superseded": ["snapshot", "schema", "authorization", "erasure"]}),
        ),
    ];
    for (refusal, code) in codes {
        assert_eq!(serde_json::to_value(&refusal).expect("reason"), code);
    }
}

/// A real scratch workspace with records in an authorized and an
/// unauthorized scope.
struct Space {
    _temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
}

const CEDAR_SOURCE: &[u8] = b"= Cedar\n\nThe service stores exact bytes.\n";
const BIRCH_SOURCE: &[u8] = b"= Birch\n\nAn independent source.\n";

fn scope(local: &str) -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, local).expect("scope")
}

fn cedar() -> Authorization {
    Authorization::new("fixture-agent", [scope("cedar")]).expect("authorization")
}

impl Space {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("workspace directory");
        let workspace = mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        let mut space = Space {
            _temp: temp,
            workspace,
        };
        let entity = mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: mneme_core::fixtures::entity_id(),
            revision_id: mneme_core::RevisionId::from_bytes([0x0b; 16]),
            predecessor: None,
            scope: scope("cedar"),
            payload: mneme_core::fixtures::entity().payload,
        };
        space.commit("entity", &scope("cedar"), vec![entity], Vec::new());
        space.add_source(0x20, &scope("cedar"), CEDAR_SOURCE);
        space.add_source(0x30, &scope("birch"), BIRCH_SOURCE);
        let status = space.workspace.status().expect("status");
        assert_eq!(status.record_count, 3, "an entity and two sources");
        assert_eq!(status.pending_publications, 0);
        space
    }

    fn commit(
        &mut self,
        key: &str,
        scope: &mneme_core::ScopeId,
        records: Vec<mneme_store::RecordDraft>,
        source_blobs: Vec<mneme_store::SourceBlobDraft>,
    ) {
        let base = self.workspace.current_revision().expect("revision");
        self.workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: "evaluation-runner".to_owned(),
                scope: scope.clone(),
                idempotency_key: key.to_owned(),
                records,
                source_blobs,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .expect("commit");
    }

    fn add_source(&mut self, byte: u8, scope: &mneme_core::ScopeId, bytes: &[u8]) {
        let (source, blob) = mneme_memory::build_source(
            mneme_core::RecordId::from_bytes([byte; 16]),
            mneme_core::RevisionId::from_bytes([byte.wrapping_add(1); 16]),
            scope,
            mneme_memory::SourceOptions {
                bytes,
                media_type: "text/asciidoc",
                entity: None,
                path_hint: None,
            },
        )
        .expect("source");
        self.commit(&format!("source-{byte}"), scope, vec![source], vec![blob]);
    }

    /// Prepare a request, then return it with a document Lattice would
    /// publish for it, checked admissible against the current state.
    fn admitted_request(&self) -> (Prepared, serde_json::Value) {
        let prepared = prepare(&self.workspace, &cedar()).expect("prepared");
        let computation = &prepared.record.computation;
        let score = 7 * computation.x + 3 * computation.y;
        let document = complete_for(&prepared.record, &score.to_string());
        let admitted = admit_current(&self.workspace, &cedar(), &prepared.record, &document)
            .expect("admitted before supersession");
        assert_eq!(admitted.score, score);
        (prepared, document)
    }
}

#[test]
fn prepare_binds_the_authorized_snapshot_and_filters_scope_before_extraction() {
    let space = Space::new();
    let (prepared, _) = space.admitted_request();
    let record = &prepared.record;
    assert_eq!(
        (record.computation.x, record.computation.y),
        (2, 1),
        "the birch source is outside the authorization"
    );
    assert_eq!(
        prepared.inputs,
        render_inputs(Features { x: 2, y: 1 }).into_bytes(),
        "the input artifact carries exactly the bound features"
    );
    assert_eq!(prepared.program, SCORE_PROGRAM.as_bytes());
    assert_eq!(
        current_bindings(&space.workspace, &cedar(), &SchemaBinding::current()),
        Ok(record.bindings.clone())
    );
    assert_eq!(
        record.bindings.authorization.scopes,
        ["project:cedar".to_owned()]
    );
    let session = mneme_api::LocalSession::for_scope("fixture-agent", "/unused", scope("cedar"))
        .expect("session");
    assert_eq!(Authorization::from_session(&session), Ok(cedar()));
}

#[test]
fn a_new_commit_supersedes_the_snapshot() {
    let mut space = Space::new();
    let (prepared, document) = space.admitted_request();
    space.add_source(0x40, &scope("cedar"), b"= Later\n\nA later source.\n");
    assert_eq!(
        admit_current(&space.workspace, &cedar(), &prepared.record, &document),
        Err(Refusal::Superseded(vec![Supersession::Snapshot]))
    );
}

#[test]
fn an_upgraded_feature_schema_supersedes_the_schema() {
    let space = Space::new();
    let (prepared, document) = space.admitted_request();
    let successor = SchemaBinding {
        features: "mneme.inet-snapshot-features/2".to_owned(),
        ..SchemaBinding::current()
    };
    assert_eq!(
        admit_against(
            &space.workspace,
            &cedar(),
            &successor,
            &prepared.record,
            &document
        ),
        Err(Refusal::Superseded(vec![Supersession::Schema]))
    );
}

#[test]
fn a_changed_authorization_supersedes_the_authorization() {
    let space = Space::new();
    let (prepared, document) = space.admitted_request();
    let revoked = Authorization::new("fixture-agent", [scope("birch")]).expect("authorization");
    let widened =
        Authorization::new("fixture-agent", [scope("cedar"), scope("birch")]).expect("widened");
    for authorization in [revoked, widened] {
        assert_eq!(
            admit_current(
                &space.workspace,
                &authorization,
                &prepared.record,
                &document
            ),
            Err(Refusal::Superseded(vec![Supersession::Authorization]))
        );
    }
}

#[test]
fn an_erasure_barrier_supersedes_the_erasure_binding() {
    let mut space = Space::new();
    let (prepared, document) = space.admitted_request();
    space
        .workspace
        .advance_eligibility_barrier()
        .expect("barrier");
    assert_eq!(
        admit_current(&space.workspace, &cedar(), &prepared.record, &document),
        Err(Refusal::Superseded(vec![Supersession::Erasure]))
    );
}

#[test]
fn forgetting_an_authorized_source_supersedes_the_result() {
    let mut space = Space::new();
    let (prepared, document) = space.admitted_request();
    let request = mneme_retention::Request {
        actor: "evaluation-runner".to_owned(),
        scope: scope("cedar"),
        base_revision: space.workspace.current_revision().expect("revision"),
        idempotency_key: "forget-cedar".to_owned(),
        operation: mneme_retention::OperationKind::Forget,
        selector: mneme_retention::Selector::Source(mneme_core::RecordId::from_bytes([0x20; 16])),
        effective: None,
        policy: mneme_retention::Policy {
            version: mneme_retention::POLICY_VERSION.to_owned(),
            retain_assertion_after_prune: true,
            block_content_replay: true,
            retain_withdrawn_evidence_metadata: true,
        },
    };
    mneme_retention::Engine::new(&mut space.workspace)
        .execute(request)
        .expect("forget");
    assert_eq!(
        admit_current(&space.workspace, &cedar(), &prepared.record, &document),
        Err(Refusal::Superseded(vec![
            Supersession::Snapshot,
            Supersession::Erasure
        ]))
    );
}

#[test]
fn a_stale_diagnostic_is_still_not_authoritative() {
    let mut space = Space::new();
    let (prepared, _) = space.admitted_request();
    let mut diagnostic = fixture_json("consumer/lattice-result-exhausted.json");
    diagnostic["binding"]["consumer_binding"] = prepared.record.consumer_binding.clone().into();
    space
        .workspace
        .advance_eligibility_barrier()
        .expect("barrier");
    assert_eq!(
        admit_current(&space.workspace, &cedar(), &prepared.record, &diagnostic),
        Err(Refusal::NotAuthoritative)
    );
}
