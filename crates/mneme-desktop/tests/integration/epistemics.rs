//! Bitemporal time travel and support exploration over a real workspace.

use mneme_desktop::model::views::epistemics::*;
use mneme_notes::direction::epistemics::support::*;

type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn scope() -> Outcome<mneme_core::ScopeId> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| format!("scope: {error:?}").into())
}

fn oak() -> Outcome<mneme_core::ScopeId> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "oak")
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

fn reader_for(
    root: &std::path::Path,
    scope: mneme_core::ScopeId,
) -> mneme_desktop::model::views::runtime::ViewReader {
    mneme_desktop::model::views::runtime::ViewReader::open(
        root,
        scope,
        mneme_store::SharedRecordCache::new(),
    )
}

fn reader(root: &std::path::Path) -> Outcome<mneme_desktop::model::views::runtime::ViewReader> {
    Ok(reader_for(root, scope()?))
}

/// One note to import: its path and text.
struct Note<'a> {
    path: &'a str,
    text: &'a str,
}

/// One imported note and its exact source revision.
struct Imported {
    source: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
}

impl Imported {
    /// The node of this note's exact source pin.
    fn pin(&self) -> String {
        source_node_id(self.source, self.revision)
    }
}

fn document_policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: 1 << 20,
        max_expanded_bytes: 1 << 21,
        max_time_ms: 1_000,
    }
}

fn render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 1 << 21,
        max_time_ms: 1_000,
    }
}

fn import(root: &std::path::Path, note: Note<'_>) -> Outcome<Imported> {
    mneme_store::payload::publish_working_file(root, note.path, note.text.as_bytes())?;
    let mut workspace = open(root)?;
    let request = import_request(workspace.current_revision()?, &note)?;
    let mut documents = mneme_doc::Documents::new(&mut workspace);
    let document = documents.import_working_file(request)?.document_id;
    let pin = documents.document(document)?.source;
    Ok(Imported {
        source: pin.source,
        revision: pin.revision,
    })
}

fn import_request(
    base_revision: mneme_core::WorkspaceRevisionId,
    note: &Note<'_>,
) -> Outcome<mneme_doc::ImportRequest> {
    Ok(mneme_doc::ImportRequest {
        actor: "ui-test".to_owned(),
        scope: scope()?,
        base_revision,
        idempotency_key: format!("import-{}", note.path),
        document_id: None,
        path: note.path.to_owned(),
        title: None,
        policy: document_policy(),
        render_config: render_config(),
    })
}

fn id(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn local(byte: u8, kind: mneme_core::RecordKind) -> mneme_core::Reference {
    mneme_core::Reference::local(id(byte), kind)
}

/// Supporting evidence `byte` for `claim` from `source`, restating
/// `ancestry`.
fn excerpt(
    byte: u8,
    claim: mneme_core::RecordId,
    source: &Imported,
    ancestry: &[mneme_core::Reference],
) -> Outcome<mneme_store::RecordDraft> {
    let span = mneme_core::SourceSpan::new(0, 4).map_err(|error| format!("span: {error:?}"))?;
    let options = mneme_memory::EvidenceOptions {
        assertion: claim,
        source: source.source,
        source_revision: source.revision,
        span: Some(span),
        anchor: None,
        relation: mneme_memory::SupportRelation::Supports,
        origin: mneme_memory::Origin::AuthoredStatement,
        ancestry,
    };
    Ok(mneme_memory::build_evidence(
        id(byte),
        rev(byte),
        &scope()?,
        options,
    ))
}

fn evidence(
    byte: u8,
    claim: mneme_core::RecordId,
    source: &Imported,
) -> Outcome<mneme_store::RecordDraft> {
    excerpt(byte, claim, source, &[])
}

fn claim(
    byte: u8,
    predicate: &str,
    evidence: &[u8],
    valid_time: mneme_core::ValidTime,
) -> Outcome<mneme_store::RecordDraft> {
    let references: Vec<mneme_core::Reference> = evidence
        .iter()
        .map(|byte| local(*byte, mneme_core::RecordKind::Evidence))
        .collect();
    let options = proposal(predicate, &references, valid_time);
    Ok(mneme_memory::build_proposed_assertion(
        id(byte),
        rev(byte),
        &scope()?,
        options,
    ))
}

fn proposal<'a>(
    predicate: &'a str,
    references: &'a [mneme_core::Reference],
    valid_time: mneme_core::ValidTime,
) -> mneme_memory::ProposedAssertionOptions<'a> {
    mneme_memory::ProposedAssertionOptions {
        subject: mneme_core::fixtures::entity_id(),
        predicate,
        value: mneme_core::Value::string("SQLite"),
        stance: mneme_memory::Stance::Affirm,
        origin: mneme_memory::Origin::AuthoredStatement,
        asserted_by: "synthetic author",
        valid_time,
        evidence: references,
        extraction: None,
        superseded_by: None,
    }
}

fn since_ten() -> mneme_core::ValidTime {
    mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(10))
}

fn entity(scope: mneme_core::ScopeId, identity: [u8; 16]) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::RecordId::from_bytes(identity),
        revision_id: mneme_core::RevisionId::from_bytes(identity),
        predecessor: None,
        scope,
        payload: mneme_core::fixtures::entity().payload,
    }
}

/// Identity bytes of the family `FAMILY`, numbered `index`.
fn numbered<const FAMILY: u8>(index: u8) -> [u8; 16] {
    let mut bytes = [FAMILY; 16];
    if let Some(first) = bytes.first_mut() {
        *first = index;
    }
    bytes
}

/// One batch of records to commit, and source blobs they introduce.
struct Batch {
    key: String,
    records: Vec<mneme_store::RecordDraft>,
    blobs: Vec<mneme_store::SourceBlobDraft>,
}

fn commit(root: &std::path::Path, scope: mneme_core::ScopeId, batch: Batch) -> Outcome {
    let mut workspace = open(root)?;
    let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    engine.commit(mneme_memory::Batch {
        actor: "ui-test".to_owned(),
        scope,
        idempotency_key: batch.key,
        records: batch.records,
        source_blobs: batch.blobs,
        publications: Vec::new(),
    })?;
    Ok(())
}

fn records(key: &str, records: Vec<mneme_store::RecordDraft>) -> Batch {
    Batch {
        key: key.to_owned(),
        records,
        blobs: Vec::new(),
    }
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

const FIRST: Note<'static> = Note {
    path: "notes/first.adoc",
    text: "= First\n\nCedar uses SQLite.\n",
};

const SECOND: Note<'static> = Note {
    path: "notes/second.adoc",
    text: "= Second\n\nSQLite again.\n",
};

fn fixture() -> Outcome<Fixture> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().to_path_buf();
    mneme_store::Workspace::create(&root, config())?;
    let first = import(&root, FIRST)?;
    let second = import(&root, SECOND)?;
    assert_ne!(first.source, second.source);
    assert_ne!(first.pin(), second.pin());
    commit(
        &root,
        scope()?,
        records("claims", fixture_claims(&first, &second)?),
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

/// The entity, claim A on the first note only and claim B on both notes.
fn fixture_claims(first: &Imported, second: &Imported) -> Outcome<Vec<mneme_store::RecordDraft>> {
    Ok(vec![
        mneme_store::RecordDraft {
            record_id: mneme_core::fixtures::entity_id(),
            ..entity(scope()?, [0x0b; 16])
        },
        claim(0xa1, "storage-engine", &[0xe1], since_ten())?,
        evidence(0xe1, id(0xa1), first)?,
        claim(0xb1, "storage-backend", &[0xe2, 0xe3], since_ten())?,
        evidence(0xe2, id(0xb1), first)?,
        evidence(0xe3, id(0xb1), second)?,
    ])
}

fn retention_policy() -> mneme_retention::Policy {
    mneme_retention::Policy {
        version: mneme_retention::POLICY_VERSION.to_owned(),
        retain_assertion_after_prune: true,
        block_content_replay: true,
        retain_withdrawn_evidence_metadata: true,
    }
}

fn forget(root: &std::path::Path, source: mneme_core::RecordId) -> Outcome {
    let mut workspace = open(root)?;
    let base = workspace.current_revision()?;
    mneme_retention::Engine::new(&mut workspace).execute(mneme_retention::Request {
        actor: "ui-test".to_owned(),
        scope: scope()?,
        base_revision: base,
        idempotency_key: format!("forget-{}", source.to_hex()),
        operation: mneme_retention::OperationKind::Forget,
        selector: mneme_retention::Selector::Source(source),
        effective: None,
        policy: retention_policy(),
    })?;
    Ok(())
}

fn at(root: &std::path::Path, revision: Option<&str>) -> Outcome<Exploration> {
    let request = Request {
        recorded: revision.map(str::to_owned),
        valid_at: None,
    };
    Ok(explore(&reader(root)?, &request)?)
}

fn valid_at(root: &std::path::Path, instant: i64) -> Outcome<Exploration> {
    let request = Request {
        recorded: None,
        valid_at: Some(instant),
    };
    Ok(explore(&reader(root)?, &request)?)
}

fn claims(exploration: &Exploration) -> Vec<String> {
    exploration
        .graph
        .nodes()
        .filter(|node| node.kind == NodeKind::Claim)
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

fn is_standing(exploration: &Exploration, id: &str) -> bool {
    exploration
        .graph
        .standing(id)
        .is_some_and(Standing::is_standing)
}

#[test]
fn scrubbing_across_committed_revisions_projects_each_revision_deterministically() -> Outcome {
    let fixture = fixture()?;
    let live = at(&fixture.root, None)?;
    assert!(!live.is_historical());
    assert!(live.is_complete());
    assert_eq!(live.viewed, None);
    let mut expected = vec![node_id(fixture.only_first), node_id(fixture.both)];
    expected.sort();
    assert_eq!(claims(&live), expected);
    assert_eq!(live.counts.sources, 2);
    let stops = revisions(&live);
    assert_eq!(stops.len(), 3, "the two imports and the claims");
    let before_claims = stops.get(1).ok_or("revision before claims")?;
    let past = at(&fixture.root, Some(before_claims))?;
    assert!(past.is_historical());
    assert!(claims(&past).is_empty());
    assert_eq!(past.counts.sources, 2);
    let viewed = past
        .stops
        .iter()
        .find(|stop| &stop.revision == before_claims);
    assert_eq!(viewed.and_then(|stop| stop.counts), Some(past.counts));
    assert_eq!(viewed, past.viewed.as_ref());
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
    let forgotten = fixture.first.pin();
    let first_import = before.stops.first().ok_or("first import")?;
    let shown = at(&fixture.root, Some(&first_import.revision))?;
    assert!(shown.graph.node(&forgotten).is_some());
    forget(&fixture.root, fixture.first.source)?;
    let after = at(&fixture.root, None)?;
    assert_ne!(after.custody(), before.custody());
    for revision in revisions(&after) {
        let past = at(&fixture.root, Some(&revision))?;
        assert!(past.graph.node(&forgotten).is_none(), "at {revision}");
        let is_named = past.graph.nodes().any(|node| node.label.contains("first"));
        assert!(!is_named, "a label names the forgotten note at {revision}");
        let is_resting = past
            .graph
            .justifications()
            .iter()
            .any(|justification| justification.premises.contains(&forgotten));
        assert!(
            !is_resting,
            "a justification rests on the forgotten source at {revision}"
        );
    }
    Ok(())
}

#[test]
fn the_retraction_preview_matches_a_real_forget() -> Outcome {
    let fixture = fixture()?;
    let live = at(&fixture.root, None)?;
    let preview = live
        .graph
        .retract_preview(&fixture.first.pin())
        .ok_or("preview")?;
    let mut collapsing = vec![
        node_id(fixture.only_first),
        node_id(id(0xe1)),
        node_id(id(0xe2)),
    ];
    collapsing.sort();
    assert_eq!(preview.collapsing, collapsing);
    let kept: Vec<(String, Vec<String>)> = preview
        .surviving
        .iter()
        .map(|survivor| (survivor.id.clone(), survivor.roots.clone()))
        .collect();
    assert_eq!(
        kept,
        vec![(node_id(fixture.both), vec![fixture.second.pin()])]
    );
    assert!(preview.unknown.is_empty());
    forget(&fixture.root, fixture.first.source)?;
    let real = at(&fixture.root, None)?;
    for collapsed in &preview.collapsing {
        assert!(!is_standing(&real, collapsed), "{collapsed} still stands");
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

fn ledger_state(root: &std::path::Path) -> Vec<FileState> {
    [
        mneme_store::LEDGER_FILE.to_owned(),
        format!("{}-wal", mneme_store::LEDGER_FILE),
    ]
    .into_iter()
    .map(|name| {
        let path = root.join(name);
        let bytes = std::fs::read(&path).unwrap_or_default();
        let modified = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .ok();
        (mneme_core::ContentDigest::of_source_bytes(&bytes), modified)
    })
    .collect()
}

#[test]
fn exploring_and_previewing_write_nothing_to_the_workspace() -> Outcome {
    let fixture = fixture()?;
    let before = ledger_state(&fixture.root);
    let lock = fixture.root.join("workspace.lock");
    let has_lock = lock.exists();
    let live = at(&fixture.root, None)?;
    let past = at(
        &fixture.root,
        live.stops.first().map(|stop| stop.revision.as_str()),
    )?;
    assert!(live.graph.retract_preview(&fixture.first.pin()).is_some());
    assert!(past.is_historical());
    assert_eq!(ledger_state(&fixture.root), before);
    assert_eq!(lock.exists(), has_lock);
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
    let bounded = vec![claim(0xc1, "storage-window", &[], period)?];
    commit(&fixture.root, scope()?, records("bounded", bounded))?;
    let bounded = node_id(id(0xc1));
    assert!(claims(&valid_at(&fixture.root, 10)?).contains(&bounded));
    assert!(claims(&valid_at(&fixture.root, 19)?).contains(&bounded));
    let at_end = valid_at(&fixture.root, 20)?;
    assert!(!claims(&at_end).contains(&bounded));
    assert_eq!(at_end.outside_valid_time, 1);
    Ok(())
}

/// Every scope-visible field of a view.
fn projection(exploration: &Exploration) -> String {
    format!(
        "{:?} {:?} {:?} {} {:?} {:?} {} {} {} {}",
        exploration.request,
        exploration.viewed,
        exploration.stops,
        exploration.stops_truncated,
        exploration.graph,
        exploration.counts,
        exploration.outside_valid_time,
        exploration.unreadable,
        exploration.unresolved,
        exploration.truncated,
    )
}

fn commit_elsewhere(root: &std::path::Path, byte: u8) -> Outcome {
    let elsewhere = entity(oak()?, numbered::<0x0f>(byte));
    commit(
        root,
        oak()?,
        records(&format!("oak-{byte}"), vec![elsewhere]),
    )
}

#[test]
fn another_scope_s_commits_change_nothing_the_view_projects() -> Outcome {
    let fixture = fixture()?;
    let before = at(&fixture.root, None)?;
    let newest = before.stops.last().map(|stop| stop.revision.clone());
    let exact = at(&fixture.root, newest.as_deref())?;
    for byte in 1..=70 {
        commit_elsewhere(&fixture.root, byte)?;
    }
    let after = at(&fixture.root, None)?;
    assert_eq!(projection(&after), projection(&before));
    assert_eq!(
        revisions(&after).len(),
        3,
        "70 other commits aged nothing out"
    );
    let exact_after = at(&fixture.root, newest.as_deref())?;
    assert_eq!(projection(&exact_after), projection(&exact));
    Ok(())
}

#[test]
fn the_newest_stop_is_an_exact_revision_distinct_from_live() -> Outcome {
    let fixture = fixture()?;
    commit_elsewhere(&fixture.root, 0x0a)?;
    let live = at(&fixture.root, None)?;
    let newest = live.stops.last().ok_or("newest stop")?;
    let exact = at(&fixture.root, Some(&newest.revision))?;
    assert!(exact.is_historical());
    assert_eq!(
        exact.viewed.as_ref().map(|stop| stop.ordinal),
        Some(newest.ordinal)
    );
    assert_eq!(exact.graph, live.graph);
    assert_eq!(live.viewed, None);
    Ok(())
}

#[test]
fn a_restore_marked_pending_after_a_read_fails_its_recheck() -> Outcome {
    let fixture = fixture()?;
    let reader = reader(&fixture.root)?;
    let read = explore(&reader, &Request::default())?;
    assert!(recheck(&reader, read.custody()).is_ok());
    mneme_store::Workspace::open_restored(&fixture.root, config())?;
    let error = recheck(&reader, read.custody())
        .err()
        .ok_or("a pending restore passed")?;
    assert!(
        mneme_desktop::notes::catalog::withholds_index(&error),
        "{error}"
    );
    let refused = explore(&reader, &Request::default())
        .err()
        .ok_or("a pending restore served")?;
    assert!(
        mneme_desktop::notes::catalog::withholds_index(&refused),
        "{refused}"
    );
    Ok(())
}

#[test]
fn a_view_read_before_a_forget_fails_its_recheck() -> Outcome {
    let fixture = fixture()?;
    let reader = reader(&fixture.root)?;
    let read = explore(&reader, &Request::default())?;
    forget(&fixture.root, fixture.first.source)?;
    let error = recheck(&reader, read.custody())
        .err()
        .ok_or("a view from before the forget still passed")?;
    assert!(
        mneme_desktop::notes::catalog::withholds_index(&error),
        "{error}"
    );
    Ok(())
}

#[test]
fn custody_never_crosses_workspaces_or_scopes() -> Outcome {
    let one = fixture()?;
    let other = fixture()?;
    let read = explore(&reader(&one.root)?, &Request::default())?;
    let twin = explore(&reader(&other.root)?, &Request::default())?;
    assert_eq!(read.stops.len(), twin.stops.len());
    let crossed = recheck(&reader(&other.root)?, read.custody());
    let error = crossed.err().ok_or("another vault vouched for the view")?;
    assert!(
        mneme_desktop::notes::catalog::withholds_index(&error),
        "{error}"
    );
    let scoped = recheck(&reader_for(&one.root, oak()?), read.custody());
    assert!(
        scoped.is_err(),
        "a reader of another scope vouched for the view"
    );
    assert!(recheck(&reader(&one.root)?, read.custody()).is_ok());
    Ok(())
}

#[test]
fn an_excerpt_restating_an_ancestor_needs_its_source_but_credits_only_the_ancestor() -> Outcome {
    let fixture = fixture()?;
    let ancestry = [mneme_core::Reference::local(
        fixture.first.source,
        mneme_core::RecordKind::SourceRevision,
    )];
    let restating = vec![
        claim(0xc2, "storage-restated", &[0xe4], since_ten())?,
        excerpt(0xe4, id(0xc2), &fixture.second, &ancestry)?,
    ];
    commit(&fixture.root, scope()?, records("restating", restating))?;
    let live = at(&fixture.root, None)?;
    let (claim, excerpt) = (node_id(id(0xc2)), node_id(id(0xe4)));
    let upstream = live.graph.upstream(&claim).ok_or("upstream")?;
    assert_eq!(upstream.roots, vec![fixture.first.pin()]);
    assert_eq!(upstream.observations.len(), 1);
    let preview = live
        .graph
        .retract_preview(&fixture.second.pin())
        .ok_or("preview")?;
    assert!(preview.collapsing.contains(&excerpt));
    assert!(preview.collapsing.contains(&claim));
    forget(&fixture.root, fixture.second.source)?;
    let real = at(&fixture.root, None)?;
    assert!(!is_standing(&real, &excerpt));
    assert!(!is_standing(&real, &claim));
    Ok(())
}

#[test]
fn equal_content_pins_are_separate_nodes_credited_as_one_observation() -> Outcome {
    let fixture = fixture()?;
    let twin = import(
        &fixture.root,
        Note {
            path: "notes/twin.adoc",
            text: "= First\n\nCedar uses SQLite.\n",
        },
    )?;
    let cited = vec![
        claim(0xc3, "storage-twice", &[0xe5, 0xe6], since_ten())?,
        evidence(0xe5, id(0xc3), &fixture.first)?,
        evidence(0xe6, id(0xc3), &twin)?,
    ];
    commit(&fixture.root, scope()?, records("twice", cited))?;
    let live = at(&fixture.root, None)?;
    let (first, copy) = (fixture.first.pin(), twin.pin());
    let observation = |pin: &str| {
        live.graph
            .node(pin)
            .and_then(|node| node.observation.clone())
    };
    assert_ne!(first, copy);
    assert_eq!(observation(&first), observation(&copy));
    let upstream = live.graph.upstream(&node_id(id(0xc3))).ok_or("upstream")?;
    assert_eq!(upstream.roots.len(), 2);
    assert_eq!(upstream.observations.len(), 1);
    let preview = live.graph.retract_preview(&first).ok_or("preview")?;
    let is_kept = preview
        .surviving
        .iter()
        .any(|survivor| survivor.id == node_id(id(0xc3)));
    assert!(is_kept, "the copy keeps the claim");
    assert!(preview.collapsing.contains(&node_id(id(0xe5))));
    Ok(())
}

/// An accepted-in-nothing episode `0x51` and a complete derivation of claim
/// `0xc4` from it, evaluated at the base revision.
fn episode_derivation(root: &std::path::Path) -> Outcome<Vec<mneme_store::RecordDraft>> {
    let base = open(root)?.current_revision()?;
    let options = mneme_memory::EpisodeOptions {
        actor: "ui-test",
        episode_type: "observation",
        occurred: since_ten(),
        summary: "watched the storage engine start",
        source: None,
        related: &[],
    };
    let episode = mneme_memory::build_episode(id(0x51), rev(0x51), &scope()?, options);
    Ok(vec![
        episode,
        derivation_from_episode(base)?,
        claim(0xc4, "storage-observed", &[], since_ten())?,
    ])
}

/// A complete derivation of claim `0xc4` from episode `0x51`, evaluated at
/// `base`.
fn derivation_from_episode(
    base: mneme_core::WorkspaceRevisionId,
) -> Outcome<mneme_store::RecordDraft> {
    let premises = [local(0x51, mneme_core::RecordKind::Episode)];
    let options = mneme_memory::DerivationOptions {
        conclusion: id(0xc4),
        premises: &premises,
        rule_id: "observed",
        rule_version: 1,
        evaluation_revision: base,
        completeness: "complete",
    };
    Ok(mneme_memory::build_derivation(
        id(0xd1),
        rev(0xd1),
        &scope()?,
        options,
    ))
}

#[test]
fn an_episode_premise_completes_its_derivation() -> Outcome {
    let fixture = fixture()?;
    let derived = episode_derivation(&fixture.root)?;
    commit(&fixture.root, scope()?, records("episode", derived))?;
    let live = at(&fixture.root, None)?;
    let (episode, summary) = (node_id(id(0x51)), node_id(id(0xd1)));
    assert_eq!(
        live.graph.standing(&episode),
        Some(Standing::IndependentRoot)
    );
    assert_eq!(
        live.graph.standing(&summary),
        Some(Standing::DerivedSummary)
    );
    assert!(is_standing(&live, &node_id(id(0xc4))));
    let preview = live.graph.retract_preview(&episode).ok_or("preview")?;
    assert!(preview.collapsing.contains(&summary));
    Ok(())
}

#[test]
fn an_unaccepted_claim_transmits_nothing_through_an_excerpt_s_ancestry() -> Outcome {
    let fixture = fixture()?;
    let ancestry = [local(0xa1, mneme_core::RecordKind::Assertion)];
    let restating = vec![
        claim(0xc5, "storage-hearsay", &[0xe7], since_ten())?,
        excerpt(0xe7, id(0xc5), &fixture.second, &ancestry)?,
    ];
    commit(&fixture.root, scope()?, records("hearsay", restating))?;
    let live = at(&fixture.root, None)?;
    assert!(
        is_standing(&live, &node_id(fixture.only_first)),
        "the proposal itself is shown"
    );
    assert_eq!(
        live.graph.standing(&node_id(id(0xe7))),
        Some(Standing::Ineligible)
    );
    assert!(!is_standing(&live, &node_id(id(0xc5))));
    Ok(())
}

#[test]
fn a_cut_or_partial_read_never_reports_a_collapse() -> Outcome {
    let fixture = fixture()?;
    let reader = reader(&fixture.root)?;
    let mut cuts = 0_u32;
    for nodes in 1..=12 {
        for budget_records in [2, 4, 64] {
            let limits = Limits {
                nodes,
                ..Limits::default()
            };
            let budget = Budget {
                limits,
                records: budget_records,
                ..Budget::default()
            };
            let view = explore_within(&reader, &Request::default(), &budget)?;
            if view.is_complete() {
                continue;
            }
            cuts = cuts.saturating_add(1);
            for node in view.graph.nodes() {
                let preview = view.graph.retract_preview(&node.id).ok_or("preview")?;
                assert_eq!(
                    preview.collapsing,
                    Vec::<String>::new(),
                    "{nodes} nodes, {budget_records} records"
                );
            }
        }
    }
    assert!(cuts > 0);
    Ok(())
}

/// Commit one source derived from `upstream`, numbered `step`; its pin.
/// Later steps get lower identities, so a read meets the deepest first.
fn derive_source(root: &std::path::Path, upstream: &Imported, step: u8) -> Outcome<Imported> {
    let pin = mneme_core::SourcePin::new(upstream.source, upstream.revision);
    let derivation = mneme_core::DerivedAcquisition::new(pin, "converter", "1")?;
    let text = format!("derived text {step}");
    let identity = numbered::<0x5d>(u8::MAX.saturating_sub(step));
    let (source, revision) = (
        mneme_core::RecordId::from_bytes(identity),
        mneme_core::RevisionId::from_bytes(identity),
    );
    assert_ne!(
        source, upstream.source,
        "a derived source never derives from itself"
    );
    assert_ne!(revision, upstream.revision);
    let options = derived_text(&text);
    let (record, blob) =
        mneme_memory::build_derived_source(source, revision, &scope()?, options, &derivation)?;
    let batch = Batch {
        key: format!("derived-{step}"),
        records: vec![record],
        blobs: vec![blob],
    };
    commit(root, scope()?, batch)?;
    Ok(Imported { source, revision })
}

fn derived_text(text: &str) -> mneme_memory::SourceOptions<'_> {
    mneme_memory::SourceOptions {
        bytes: text.as_bytes(),
        media_type: "text/plain",
        entity: None,
        path_hint: Some("notes/derived.txt"),
    }
}

#[test]
fn an_ancestry_chain_past_its_depth_bound_is_cut_and_never_reads_complete() -> Outcome {
    let fixture = fixture()?;
    let mut upstream = Imported {
        source: fixture.first.source,
        revision: fixture.first.revision,
    };
    for step in 0..66 {
        upstream = derive_source(&fixture.root, &upstream, step)?;
    }
    let live = at(&fixture.root, None)?;
    assert!(live.truncated);
    assert!(!live.is_complete());
    assert_eq!(
        live.graph.standing(&upstream.pin()),
        Some(Standing::Indeterminate)
    );
    let preview = live
        .graph
        .retract_preview(&fixture.first.pin())
        .ok_or("preview")?;
    assert_eq!(preview.collapsing, Vec::<String>::new());
    Ok(())
}

#[test]
fn stops_are_numbered_on_the_scope_s_own_timeline_without_gaps() -> Outcome {
    let fixture = fixture()?;
    commit_elsewhere(&fixture.root, 1)?;
    let between = vec![claim(0xc8, "storage-between", &[], since_ten())?];
    commit(&fixture.root, scope()?, records("between", between))?;
    commit_elsewhere(&fixture.root, 2)?;
    commit_elsewhere(&fixture.root, 3)?;
    let after = vec![claim(0xc9, "storage-after", &[], since_ten())?];
    commit(&fixture.root, scope()?, records("after", after))?;
    commit_elsewhere(&fixture.root, 4)?;
    let live = at(&fixture.root, None)?;
    let ordinals: Vec<u64> = live.stops.iter().map(|stop| stop.ordinal).collect();
    assert_eq!(ordinals, vec![1, 2, 3, 4, 5]);
    let newest = live.stops.last().ok_or("newest stop")?;
    let exact = at(&fixture.root, Some(&newest.revision))?;
    assert_eq!(exact.viewed.map(|stop| stop.ordinal), Some(5));
    Ok(())
}

#[test]
fn custody_is_opaque_and_its_refusals_name_no_value() -> Outcome {
    let fixture = fixture()?;
    commit_elsewhere(&fixture.root, 1)?;
    let reader = reader(&fixture.root)?;
    let live = explore(&reader, &Request::default())?;
    let (head, digest) = {
        let workspace = open(&fixture.root)?;
        (
            workspace.current_revision()?.to_hex(),
            workspace.suppression_state_digest()?.to_hex(),
        )
    };
    let shown = format!("{live:?}");
    assert!(!shown.contains(&head), "the workspace head leaked");
    assert!(!shown.contains(&digest), "the suppression digest leaked");
    assert_eq!(format!("{:?}", live.custody()), "Custody(<redacted>)");
    forget(&fixture.root, fixture.first.source)?;
    let refusal = recheck(&reader, live.custody())
        .err()
        .ok_or("a view from before the forget still passed")?
        .to_string();
    assert!(refusal.contains("erasure generation"), "{refusal}");
    assert!(!refusal.chars().any(|c| c.is_ascii_digit()), "{refusal}");
    Ok(())
}

#[test]
fn losing_the_key_tree_fails_the_recheck_of_an_encrypted_view() -> Outcome {
    let fixture = fixture()?;
    open(&fixture.root)?.enable_scope_encryption(&scope()?)?;
    let sealed = vec![claim(0xca, "storage-sealed", &[], since_ten())?];
    commit(&fixture.root, scope()?, records("sealed", sealed))?;
    let reader = reader(&fixture.root)?;
    let read = explore(&reader, &Request::default())?;
    assert!(read.graph.node(&node_id(id(0xca))).is_some());
    assert!(
        recheck(&reader, read.custody()).is_ok(),
        "an unchanged key tree keeps the view"
    );
    let keys = fixture.root.join(mneme_store::keytree::KEYTREE_DIRECTORY);
    std::fs::remove_dir_all(keys)?;
    let error = recheck(&reader, read.custody())
        .err()
        .ok_or("the view outlived its key tree")?;
    assert!(
        mneme_desktop::notes::catalog::withholds_index(&error),
        "{error}"
    );
    Ok(())
}

#[test]
fn a_hidden_ledger_is_refused_without_the_vault_path() -> Outcome {
    let fixture = fixture()?;
    let reader = reader(&fixture.root)?;
    let read = explore(&reader, &Request::default())?;
    let ledger = fixture.root.join(mneme_store::LEDGER_FILE);
    std::fs::rename(ledger, fixture.root.join("ledger-moved-away"))?;
    let refusal = "UI state: the workspace ledger is missing or has a layout this reader does \
                   not support";
    let explored = explore(&reader, &Request::default())
        .err()
        .ok_or("a vault without its ledger served a view")?;
    assert_eq!(explored.to_string(), refusal);
    let rechecked = recheck(&reader, read.custody())
        .err()
        .ok_or("a vault without its ledger vouched for a view")?;
    assert_eq!(rechecked.to_string(), refusal);
    Ok(())
}

/// Episode `byte`, from `source` when given, relating `related`.
fn episode(
    byte: u8,
    source: Option<mneme_core::Reference>,
    related: &[mneme_core::Reference],
) -> Outcome<mneme_store::RecordDraft> {
    let options = mneme_memory::EpisodeOptions {
        actor: "ui-test",
        episode_type: "observation",
        occurred: since_ten(),
        summary: "watched the storage engine start",
        source,
        related,
    };
    Ok(mneme_memory::build_episode(
        id(byte),
        rev(byte),
        &scope()?,
        options,
    ))
}

fn source_reference(imported: &Imported) -> mneme_core::Reference {
    mneme_core::Reference::local(imported.source, mneme_core::RecordKind::SourceRevision)
}

#[test]
fn an_episode_requires_its_related_records_but_is_credited_only_through_its_source() -> Outcome {
    let fixture = fixture()?;
    let observed = [source_reference(&fixture.second)];
    let hearsay = [local(0xa1, mneme_core::RecordKind::Assertion)];
    let episodes = vec![
        episode(0x52, Some(source_reference(&fixture.first)), &observed)?,
        episode(0x53, Some(source_reference(&fixture.first)), &hearsay)?,
    ];
    commit(&fixture.root, scope()?, records("episodes", episodes))?;
    let live = at(&fixture.root, None)?;
    let upstream = live.graph.upstream(&node_id(id(0x52))).ok_or("upstream")?;
    assert_eq!(upstream.roots, vec![fixture.first.pin()]);
    let is_required = upstream
        .nodes
        .iter()
        .any(|(member, _)| *member == fixture.second.pin());
    assert!(
        is_required,
        "the related source is a structural requirement"
    );
    assert_eq!(
        live.graph.standing(&node_id(id(0x53))),
        Some(Standing::Ineligible)
    );
    let preview = live
        .graph
        .retract_preview(&fixture.second.pin())
        .ok_or("preview")?;
    assert!(preview.collapsing.contains(&node_id(id(0x52))));
    Ok(())
}

/// `count` entities of the scope, and references to them.
fn related_entities(
    count: u8,
) -> Outcome<(Vec<mneme_store::RecordDraft>, Vec<mneme_core::Reference>)> {
    let identities: Vec<[u8; 16]> = (0..count).map(numbered::<0x7e>).collect();
    let drafts = identities
        .iter()
        .map(|identity| Ok(entity(scope()?, *identity)))
        .collect::<Outcome<Vec<_>>>()?;
    let references = identities
        .iter()
        .map(|identity| {
            mneme_core::Reference::local(
                mneme_core::RecordId::from_bytes(*identity),
                mneme_core::RecordKind::Entity,
            )
        })
        .collect();
    Ok((drafts, references))
}

#[test]
fn an_episode_exactly_as_wide_as_the_bound_fits_and_one_wider_is_cut() -> Outcome {
    let fixture = fixture()?;
    let (mut drafts, references) = related_entities(65)?;
    let exact = references.get(..64).ok_or("64 references")?;
    drafts.push(episode(0x54, None, exact)?);
    commit(&fixture.root, scope()?, records("exact-fit", drafts))?;
    let fits = at(&fixture.root, None)?;
    assert!(
        !fits.truncated,
        "64 related records and no source fit the bound"
    );
    assert_eq!(
        fits.undisclosed, 64,
        "each entity is a dependency not shown"
    );
    assert!(!fits.is_complete());
    let wider = vec![episode(0x55, None, &references)?];
    commit(&fixture.root, scope()?, records("one-over", wider))?;
    let cut = at(&fixture.root, None)?;
    assert!(
        cut.truncated,
        "65 related records are cut before they are read"
    );
    assert_eq!(
        cut.undisclosed, 64,
        "the cut episode's records are never read"
    );
    Ok(())
}
