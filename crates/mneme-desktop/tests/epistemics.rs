//! Bitemporal time travel and support exploration over a real workspace.

use mneme_desktop::model::views::epistemics::{Exploration, Request, explore, node_id};
use mneme_notes::direction::epistemics::support::{Standing, Survivor};

type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn scope() -> Outcome<mneme_core::ScopeId> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| format!("scope: {error:?}").into())
}

fn open(root: &std::path::Path) -> Outcome<mneme_store::Workspace> {
    Ok(mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )?)
}

fn reader(root: &std::path::Path) -> Outcome<mneme_desktop::model::views::runtime::ViewReader> {
    Ok(mneme_desktop::model::views::runtime::ViewReader::open(
        root,
        scope()?,
        mneme_store::SharedRecordCache::new(),
    ))
}

/// One imported note and its exact source revision.
struct Imported {
    source: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
}

fn import(root: &std::path::Path, path: &str, text: &str) -> Outcome<Imported> {
    mneme_store::payload::publish_working_file(root, path, text.as_bytes())?;
    let mut workspace = open(root)?;
    let base = workspace.current_revision()?;
    let document = mneme_doc::Documents::new(&mut workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-test".to_owned(),
            scope: scope()?,
            base_revision: base,
            idempotency_key: format!("import-{path}"),
            document_id: None,
            path: path.to_owned(),
            title: None,
            policy: mneme_doc::DocumentPolicy {
                allowed_roots: vec![String::new()],
                max_depth: 8,
                max_inputs: 64,
                max_total_source_bytes: 1 << 20,
                max_expanded_bytes: 1 << 21,
                max_time_ms: 1_000,
            },
            render_config: mneme_doc::RenderConfig {
                version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                include_entity_metadata: true,
                max_output_bytes: 1 << 21,
                max_time_ms: 1_000,
            },
        })?
        .document_id;
    let pin = mneme_doc::Documents::new(&mut workspace)
        .document(document)?
        .source;
    Ok(Imported {
        source: pin.source,
        revision: pin.revision,
    })
}

fn id(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn evidence(
    byte: u8,
    claim: mneme_core::RecordId,
    source: &Imported,
) -> Outcome<mneme_store::RecordDraft> {
    let span = mneme_core::SourceSpan::new(0, 4).map_err(|error| format!("span: {error:?}"))?;
    Ok(mneme_memory::build_evidence(
        id(byte),
        rev(byte),
        &scope()?,
        mneme_memory::EvidenceOptions {
            assertion: claim,
            source: source.source,
            source_revision: source.revision,
            span: Some(span),
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_memory::Origin::AuthoredStatement,
            ancestry: &[],
        },
    ))
}

fn claim(byte: u8, predicate: &str, evidence: &[u8]) -> Outcome<mneme_store::RecordDraft> {
    let references = evidence
        .iter()
        .map(|byte| mneme_core::Reference::local(id(*byte), mneme_core::RecordKind::Evidence))
        .collect::<Vec<_>>();
    Ok(mneme_memory::build_proposed_assertion(
        id(byte),
        rev(byte),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate,
            value: mneme_core::Value::string("SQLite"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_memory::Origin::AuthoredStatement,
            asserted_by: "synthetic author",
            valid_time: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(10)),
            evidence: &references,
            extraction: None,
            superseded_by: None,
        },
    ))
}

/// The workspace after: two imported notes, then claim A on the first note
/// only and claim B on both notes.
struct Fixture {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    first: Imported,
    second: Imported,
    only_first: mneme_core::RecordId,
    both: mneme_core::RecordId,
}

fn fixture() -> Outcome<Fixture> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().to_path_buf();
    mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )?;
    let first = import(&root, "notes/first.adoc", "= First\n\nCedar uses SQLite.\n")?;
    let second = import(&root, "notes/second.adoc", "= Second\n\nSQLite again.\n")?;
    let records = vec![
        mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: mneme_core::fixtures::entity_id(),
            revision_id: rev(0x0b),
            predecessor: None,
            scope: scope()?,
            payload: mneme_core::fixtures::entity().payload,
        },
        claim(0xa1, "storage-engine", &[0xe1])?,
        evidence(0xe1, id(0xa1), &first)?,
        claim(0xb1, "storage-backend", &[0xe2, 0xe3])?,
        evidence(0xe2, id(0xb1), &first)?,
        evidence(0xe3, id(0xb1), &second)?,
    ];
    let mut workspace = open(&root)?;
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).commit(
        mneme_memory::Batch {
            actor: "ui-test".to_owned(),
            scope: scope()?,
            idempotency_key: "claims".to_owned(),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        },
    )?;
    Ok(Fixture {
        _temp: temp,
        root,
        first,
        second,
        only_first: id(0xa1),
        both: id(0xb1),
    })
}

fn forget(root: &std::path::Path, source: mneme_core::RecordId) -> Outcome {
    let mut workspace = open(root)?;
    let base = workspace.current_revision()?;
    mneme_retention::Engine::new(&mut workspace).execute(mneme_retention::Request {
        actor: "ui-test".to_owned(),
        scope: scope()?,
        base_revision: base,
        idempotency_key: "forget-first".to_owned(),
        operation: mneme_retention::OperationKind::Forget,
        selector: mneme_retention::Selector::Source(source),
        effective: None,
        policy: mneme_retention::Policy {
            version: mneme_retention::POLICY_VERSION.to_owned(),
            retain_assertion_after_prune: true,
            block_content_replay: true,
            retain_withdrawn_evidence_metadata: true,
        },
    })?;
    Ok(())
}

fn at(root: &std::path::Path, revision: Option<&str>) -> Outcome<Exploration> {
    Ok(explore(
        &reader(root)?,
        &Request {
            recorded: revision.map(str::to_owned),
            valid_at: None,
        },
    )?)
}

fn claims(exploration: &Exploration) -> Vec<String> {
    exploration
        .graph
        .nodes()
        .filter(|node| node.kind == mneme_notes::direction::epistemics::support::NodeKind::Claim)
        .map(|node| node.id.clone())
        .collect()
}

/// Every revision of the timeline window, oldest first.
fn revisions(exploration: &Exploration) -> Vec<String> {
    exploration
        .stops
        .iter()
        .map(|stop| stop.revision.clone())
        .collect()
}

#[test]
fn scrubbing_across_committed_revisions_projects_each_revision_deterministically() -> Outcome {
    let fixture = fixture()?;
    let live = at(&fixture.root, None)?;
    assert!(!live.is_historical());
    let mut expected = vec![node_id(fixture.only_first), node_id(fixture.both)];
    expected.sort();
    assert_eq!(claims(&live), expected);
    assert_eq!(live.counts.sources, 2);
    let stops = revisions(&live);
    assert!(stops.len() >= 3);
    let before_claims = stops.get(stops.len() - 2).ok_or("revision before claims")?;
    let past = at(&fixture.root, Some(before_claims))?;
    assert!(past.is_historical());
    assert_eq!(past.metadata.revision, live.metadata.revision);
    assert!(claims(&past).is_empty());
    assert_eq!(past.counts.sources, 2);
    let viewed = past
        .stops
        .iter()
        .find(|stop| &stop.revision == before_claims);
    assert_eq!(viewed.and_then(|stop| stop.counts), Some(past.counts));
    let one_note = stops.get(stops.len() - 3).ok_or("revision with one note")?;
    assert_eq!(at(&fixture.root, Some(one_note))?.counts.sources, 1);
    let again = at(&fixture.root, Some(before_claims))?;
    assert_eq!(again.graph, past.graph);
    assert_eq!(again.counts, past.counts);
    Ok(())
}

#[test]
fn scrubbing_back_before_a_forget_never_exposes_the_forgotten_source() -> Outcome {
    let fixture = fixture()?;
    let before = at(&fixture.root, None)?;
    let forgotten = node_id(fixture.first.source);
    assert!(before.graph.node(&forgotten).is_some());
    let first_import = before.stops.iter().rev().nth(2).ok_or("first import")?;
    let shown = at(&fixture.root, Some(&first_import.revision))?;
    assert!(shown.graph.node(&forgotten).is_some());
    forget(&fixture.root, fixture.first.source)?;
    let after = at(&fixture.root, None)?;
    assert!(after.metadata.generation > before.metadata.generation);
    for revision in revisions(&after) {
        let past = at(&fixture.root, Some(&revision))?;
        assert_eq!(past.metadata.generation, after.metadata.generation);
        assert!(past.graph.node(&forgotten).is_none(), "at {revision}");
        assert!(
            past.graph.nodes().all(|node| !node.label.contains("first")),
            "a label names the forgotten note at {revision}"
        );
        assert!(
            past.graph.edges().iter().all(|edge| edge.from != forgotten),
            "an edge leaves the forgotten source at {revision}"
        );
    }
    Ok(())
}

#[test]
fn the_retraction_preview_matches_a_real_forget_and_writes_nothing() -> Outcome {
    let fixture = fixture()?;
    let workspace = open(&fixture.root)?;
    let revision = workspace.current_revision()?;
    let sequence = workspace.current_sequence()?;
    let generation = workspace.eligibility_generation()?;
    let live = at(&fixture.root, None)?;
    let preview = live
        .graph
        .retract_preview(&node_id(fixture.first.source))
        .ok_or("preview")?;
    assert_eq!(preview.collapsing, vec![node_id(fixture.only_first)]);
    assert_eq!(
        preview.surviving,
        vec![Survivor {
            id: node_id(fixture.both),
            roots: vec![node_id(fixture.second.source)],
        }]
    );
    assert_eq!(workspace.current_revision()?, revision);
    assert_eq!(workspace.current_sequence()?, sequence);
    assert_eq!(workspace.eligibility_generation()?, generation);
    forget(&fixture.root, fixture.first.source)?;
    let real = at(&fixture.root, None)?;
    // A collapsing claim no longer stands: the forget either withholds it
    // with its only source or leaves it with no independent root.
    for collapsed in &preview.collapsing {
        let standing = real.graph.standing(collapsed);
        assert!(
            standing.is_none_or(|standing| standing == Standing::Unsupported),
            "{collapsed} still stands as {standing:?}"
        );
    }
    for survivor in &preview.surviving {
        let roots = real.graph.upstream(&survivor.id).map(|up| up.roots);
        assert_eq!(roots, Some(survivor.roots.clone()));
    }
    Ok(())
}

#[test]
fn the_valid_time_filter_leaves_out_claims_not_yet_valid() -> Outcome {
    let fixture = fixture()?;
    let request = |valid_at| Request {
        recorded: None,
        valid_at: Some(valid_at),
    };
    let early = explore(&reader(&fixture.root)?, &request(5))?;
    assert!(claims(&early).is_empty());
    assert_eq!(early.outside_valid_time, 2);
    let later = explore(&reader(&fixture.root)?, &request(50))?;
    assert_eq!(claims(&later).len(), 2);
    assert_eq!(later.outside_valid_time, 0);
    Ok(())
}

#[test]
fn a_revision_outside_the_timeline_is_refused() -> Outcome {
    let fixture = fixture()?;
    let unknown = mneme_core::WorkspaceRevisionId::from_bytes([0x5a; 16]).to_hex();
    assert!(at(&fixture.root, Some(&unknown)).is_err());
    Ok(())
}
