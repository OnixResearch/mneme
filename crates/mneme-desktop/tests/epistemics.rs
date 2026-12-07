//! Bitemporal time travel and support exploration over a real workspace.

use mneme_desktop::model::views::epistemics::{Exploration, Request, explore, explore_on, node_id};
use mneme_notes::direction::epistemics::support::{NodeKind, Survivor};

type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn scope() -> Outcome<mneme_core::ScopeId> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| format!("scope: {error:?}").into())
}

fn config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn open(root: &std::path::Path) -> Outcome<mneme_store::Workspace> {
    Ok(mneme_store::Workspace::open(root, config())?)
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

fn claim(
    byte: u8,
    predicate: &str,
    evidence: &[u8],
    valid_time: mneme_core::ValidTime,
) -> Outcome<mneme_store::RecordDraft> {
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
            valid_time,
            evidence: &references,
            extraction: None,
            superseded_by: None,
        },
    ))
}

fn since_ten() -> mneme_core::ValidTime {
    mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(10))
}

fn commit(
    root: &std::path::Path,
    scope: mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
) -> Outcome {
    let mut workspace = open(root)?;
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).commit(
        mneme_memory::Batch {
            actor: "ui-test".to_owned(),
            scope,
            idempotency_key: key.to_owned(),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        },
    )?;
    Ok(())
}

/// The workspace after: two imported notes, then claim A on the first note
/// only and claim B on both notes.
struct Fixture {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    first: Imported,
    only_first: mneme_core::RecordId,
    both: mneme_core::RecordId,
}

fn fixture() -> Outcome<Fixture> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().to_path_buf();
    mneme_store::Workspace::create(&root, config())?;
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
        claim(0xa1, "storage-engine", &[0xe1], since_ten())?,
        evidence(0xe1, id(0xa1), &first)?,
        claim(0xb1, "storage-backend", &[0xe2, 0xe3], since_ten())?,
        evidence(0xe2, id(0xb1), &first)?,
        evidence(0xe3, id(0xb1), &second)?,
    ];
    commit(&root, scope()?, "claims", records)?;
    Ok(Fixture {
        _temp: temp,
        root,
        first,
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

fn valid_at(root: &std::path::Path, instant: i64) -> Outcome<Exploration> {
    Ok(explore(
        &reader(root)?,
        &Request {
            recorded: None,
            valid_at: Some(instant),
        },
    )?)
}

fn claims(exploration: &Exploration) -> Vec<String> {
    exploration
        .graph
        .nodes()
        .filter(|node| node.kind == NodeKind::Claim)
        .map(|node| node.id.clone())
        .collect()
}

/// The source node whose label is the note path `path`.
fn source_node(exploration: &Exploration, path: &str) -> Outcome<String> {
    let found = exploration
        .graph
        .nodes()
        .find(|node| node.kind == NodeKind::Source && node.label == path)
        .map(|node| node.id.clone());
    Ok(found.ok_or_else(|| format!("no source node for {path}"))?)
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
    assert!(live.is_complete());
    let mut expected = vec![node_id(fixture.only_first), node_id(fixture.both)];
    expected.sort();
    assert_eq!(claims(&live), expected);
    assert_eq!(live.counts.sources, 2);
    let stops = revisions(&live);
    assert_eq!(stops.len(), 3, "the two imports and the claims");
    let before_claims = stops.get(1).ok_or("revision before claims")?;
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
    assert_eq!(viewed.map(|stop| stop.sequence), Some(past.viewed_sequence));
    let one_note = stops.first().ok_or("revision with one note")?;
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
    let forgotten = source_node(&before, "notes/first.adoc")?;
    let first_import = before.stops.first().ok_or("first import")?;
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
            past.graph
                .supports()
                .iter()
                .all(|support| !support.premises.contains(&forgotten)),
            "a support rests on the forgotten source at {revision}"
        );
    }
    Ok(())
}

#[test]
fn the_retraction_preview_matches_a_real_forget() -> Outcome {
    let fixture = fixture()?;
    let live = at(&fixture.root, None)?;
    let first = source_node(&live, "notes/first.adoc")?;
    let second = source_node(&live, "notes/second.adoc")?;
    let preview = live.graph.retract_preview(&first).ok_or("preview")?;
    let mut collapsing = vec![
        node_id(fixture.only_first),
        node_id(id(0xe1)),
        node_id(id(0xe2)),
    ];
    collapsing.sort();
    assert_eq!(preview.collapsing, collapsing);
    assert_eq!(
        preview.surviving,
        vec![Survivor {
            id: node_id(fixture.both),
            roots: vec![second],
        }]
    );
    assert!(preview.unknown.is_empty());
    forget(&fixture.root, fixture.first.source)?;
    let real = at(&fixture.root, None)?;
    for collapsed in &preview.collapsing {
        let standing = real.graph.standing(collapsed);
        assert!(
            standing.is_none_or(|standing| !standing.is_standing()),
            "{collapsed} still stands as {standing:?}"
        );
    }
    for survivor in &preview.surviving {
        let roots = real.graph.upstream(&survivor.id).map(|up| up.roots);
        assert_eq!(roots, Some(survivor.roots.clone()));
    }
    Ok(())
}

/// The content digest and modification time of the ledger and its
/// write-ahead log.
type FileState = (mneme_core::ContentDigest, Option<std::time::SystemTime>);

fn ledger_state(root: &std::path::Path) -> Outcome<Vec<FileState>> {
    let mut files = Vec::new();
    for name in [
        mneme_store::LEDGER_FILE.to_owned(),
        format!("{}-wal", mneme_store::LEDGER_FILE),
    ] {
        let path = root.join(name);
        let bytes = std::fs::read(&path).unwrap_or_default();
        let modified = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .ok();
        files.push((mneme_core::ContentDigest::of_source_bytes(&bytes), modified));
    }
    Ok(files)
}

#[test]
fn exploring_and_previewing_write_nothing_to_the_workspace() -> Outcome {
    let fixture = fixture()?;
    let before = ledger_state(&fixture.root)?;
    let lock = fixture.root.join("workspace.lock");
    let had_lock = lock.exists();
    let live = at(&fixture.root, None)?;
    let past = at(
        &fixture.root,
        live.stops.first().map(|stop| stop.revision.as_str()),
    )?;
    let first = source_node(&live, "notes/first.adoc")?;
    assert!(live.graph.retract_preview(&first).is_some());
    assert!(past.is_historical());
    assert_eq!(ledger_state(&fixture.root)?, before);
    assert_eq!(lock.exists(), had_lock);
    Ok(())
}

#[test]
fn the_valid_time_filter_leaves_out_claims_not_yet_valid() -> Outcome {
    let fixture = fixture()?;
    let early = valid_at(&fixture.root, 5)?;
    assert!(claims(&early).is_empty());
    assert_eq!(early.outside_valid_time, 2);
    let later = valid_at(&fixture.root, 50)?;
    assert_eq!(claims(&later).len(), 2);
    assert_eq!(later.outside_valid_time, 0);
    Ok(())
}

#[test]
fn valid_time_excludes_its_end_instant() -> Outcome {
    let fixture = fixture()?;
    let period = mneme_core::ValidTime::between(
        mneme_core::Timestamp::from_nanos(10),
        mneme_core::Timestamp::from_nanos(20),
    )?;
    commit(
        &fixture.root,
        scope()?,
        "bounded",
        vec![claim(0xc1, "storage-window", &[], period)?],
    )?;
    let bounded = node_id(id(0xc1));
    assert!(claims(&valid_at(&fixture.root, 10)?).contains(&bounded));
    assert!(claims(&valid_at(&fixture.root, 19)?).contains(&bounded));
    let at_end = valid_at(&fixture.root, 20)?;
    assert!(!claims(&at_end).contains(&bounded));
    assert_eq!(at_end.outside_valid_time, 1);
    Ok(())
}

#[test]
fn the_timeline_never_lists_another_scope_s_commits() -> Outcome {
    let fixture = fixture()?;
    let before = at(&fixture.root, None)?;
    let oak = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "oak")
        .map_err(|error| format!("scope: {error:?}"))?;
    let entity = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: id(0x0a),
        revision_id: rev(0x0a),
        predecessor: None,
        scope: oak.clone(),
        payload: mneme_core::fixtures::entity().payload,
    };
    commit(&fixture.root, oak, "other-scope", vec![entity])?;
    let after = at(&fixture.root, None)?;
    assert_ne!(after.metadata.revision, before.metadata.revision);
    assert_eq!(revisions(&after), revisions(&before));
    Ok(())
}

#[test]
fn a_restore_marked_pending_after_the_handle_opened_is_refused() -> Outcome {
    let fixture = fixture()?;
    let reader = reader(&fixture.root)?;
    let handle = mneme_store::Workspace::open_read_only(&fixture.root, config())?;
    assert!(explore_on(&handle, &reader, &Request::default()).is_ok());
    mneme_store::Workspace::open_restored(&fixture.root, config())?;
    // The handle read the restore marker before it was set: on its own it
    // still serves, so only the fresh-handle recheck can refuse.
    assert!(handle.snapshot().is_ok());
    let refused = explore_on(&handle, &reader, &Request::default());
    let error = refused.err().ok_or("a pending restore served the view")?;
    assert!(
        mneme_desktop::notes::catalog::withholds_index(&error),
        "{error}"
    );
    assert!(explore(&reader, &Request::default()).is_err());
    Ok(())
}

#[test]
fn a_view_read_before_a_forget_fails_its_recheck() -> Outcome {
    let fixture = fixture()?;
    let reader = reader(&fixture.root)?;
    let read = explore(&reader, &Request::default())?;
    assert!(mneme_desktop::model::views::epistemics::recheck(&reader, &read).is_ok());
    forget(&fixture.root, fixture.first.source)?;
    let error = mneme_desktop::model::views::epistemics::recheck(&reader, &read)
        .err()
        .ok_or("a view from before the forget still passed")?;
    assert!(
        mneme_desktop::notes::catalog::withholds_index(&error),
        "{error}"
    );
    Ok(())
}
