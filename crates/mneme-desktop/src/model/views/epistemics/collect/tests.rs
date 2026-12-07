//! Collection checks over a real workspace snapshot, with the frontier and
//! suppressions a sync or retention merge can produce set up directly.

use super::*;

#[test]
fn a_bounded_label_fits_its_byte_limit_with_the_ellipsis() {
    let ascii = bounded(&"x".repeat(400));
    assert_eq!(ascii.len(), LABEL_BYTES);
    assert!(ascii.ends_with(ELLIPSIS));
    let wide = bounded(&"é".repeat(200));
    assert!(wide.len() <= LABEL_BYTES);
    assert!(wide.ends_with(ELLIPSIS));
    let exact = "y".repeat(LABEL_BYTES);
    assert_eq!(bounded(&exact), exact);
}

#[test]
fn valid_time_is_half_open() {
    let start = mneme_core::Timestamp::from_nanos(10);
    let end = mneme_core::Timestamp::from_nanos(20);
    let period = mneme_core::ValidTime::between(start, end);
    assert_eq!(period.map(|period| holds_at(period, 9)), Ok(false));
    assert_eq!(period.map(|period| holds_at(period, 10)), Ok(true));
    assert_eq!(period.map(|period| holds_at(period, 19)), Ok(true));
    assert_eq!(period.map(|period| holds_at(period, 20)), Ok(false));
}

/// A workspace holding one note of `project:cedar`, and its snapshot.
struct Fixture {
    _temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
    snapshot: mneme_store::Snapshot,
    scope: mneme_core::ScopeId,
}

fn config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().expect("temp");
    mneme_store::Workspace::create(temp.path(), config()).expect("workspace");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
    crate::notes::Vault::open(temp.path(), "ui-test", scope.clone())
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let workspace = mneme_store::Workspace::open_read_only(temp.path(), config()).expect("handle");
    let snapshot = workspace.snapshot().expect("snapshot");
    Fixture {
        _temp: temp,
        workspace,
        snapshot,
        scope,
    }
}

/// The note's source revision.
fn source_of(fixture: &Fixture) -> mneme_core::RecordEnvelope {
    let source = fixture.snapshot.records.iter().find(|record| {
        record.kind == mneme_core::RecordKind::SourceRevision && record.scope == fixture.scope
    });
    source.cloned().expect("the note's source")
}

/// Collect `snapshot` under `suppressions`, as a view would.
fn collected(
    fixture: &Fixture,
    snapshot: mneme_store::Snapshot,
    suppressions: Vec<mneme_store::RetentionSuppression>,
) -> Collector {
    let withheld = super::super::Withheld::of(&suppressions);
    let window = super::super::Window {
        scope: &fixture.scope,
        generation: snapshot.eligibility_generation,
        withheld: &withheld,
    };
    let budget = super::super::Budget::default();
    let admission = Admission {
        valid_at: None,
        budget: &budget,
    };
    let read = read_view(
        &fixture.workspace,
        snapshot,
        suppressions,
        &window,
        &admission,
    );
    let out = read.expect("read");
    assert!(out.node_count <= budget.limits.nodes);
    assert!(out.justification_count <= budget.limits.justifications);
    out
}

fn graph_of(out: Collector) -> mneme_notes::direction::epistemics::support::Graph {
    mneme_notes::direction::epistemics::support::Graph::new(
        out.nodes,
        out.justifications,
        out.limits,
    )
}

fn pin(record: &mneme_core::RecordEnvelope) -> String {
    super::super::source_node_id(record.record_id, record.revision_id)
}

#[test]
fn a_withdrawal_of_one_source_revision_leaves_the_other_pin_standing() {
    let fixture = fixture();
    let first = source_of(&fixture);
    let second = mneme_core::RecordEnvelope {
        revision_id: mneme_core::RevisionId::from_bytes([0x5c; 16]),
        ..first.clone()
    };
    let mut snapshot = fixture.snapshot.clone();
    snapshot.records.push(second.clone());
    let withdrawn = mneme_store::RetentionSuppression {
        operation_id: "withdraw-first".to_owned(),
        target: first.record_id,
        revision: Some(first.revision_id),
        target_kind: "source".to_owned(),
        mode: mneme_store::SuppressionMode::Withdrawn,
        content_digest: None,
        generation: snapshot.eligibility_generation,
    };
    let graph = graph_of(collected(&fixture, snapshot, vec![withdrawn]));
    assert_eq!(
        graph.standing(&pin(&first)),
        Some(mneme_notes::direction::epistemics::support::Standing::Ineligible)
    );
    assert_eq!(
        graph.standing(&pin(&second)),
        Some(mneme_notes::direction::epistemics::support::Standing::IndependentRoot)
    );
}

/// Head `byte` of one episode, stamped like `template`.
fn episode_head(
    template: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
    byte: u8,
) -> mneme_core::RecordEnvelope {
    let options = mneme_memory::EpisodeOptions {
        actor: "ui-test",
        episode_type: "observation",
        occurred: mneme_core::ValidTime::Unknown,
        summary: "watched the storage engine start",
        source: None,
        related: &[],
    };
    let identity = mneme_core::RecordId::from_bytes([0x5d; 16]);
    let revision = mneme_core::RevisionId::from_bytes([byte; 16]);
    let draft = mneme_memory::build_episode(identity, revision, scope, options);
    assert_eq!(draft.record_id, identity);
    assert_eq!(draft.kind, mneme_core::RecordKind::Episode);
    mneme_core::RecordEnvelope {
        schema_version: draft.schema_version,
        kind: draft.kind,
        record_id: draft.record_id,
        revision_id: draft.revision_id,
        predecessor: None,
        scope: draft.scope,
        recorded: template.recorded,
        payload: draft.payload,
    }
}

#[test]
fn a_record_with_two_concurrent_heads_is_withheld_never_collapsed_to_one() {
    let fixture = fixture();
    let template = source_of(&fixture);
    let (one, other) = (
        episode_head(&template, &fixture.scope, 1),
        episode_head(&template, &fixture.scope, 2),
    );
    let episode = super::super::node_id(one.record_id);
    let mut single = fixture.snapshot.clone();
    single.records.push(one.clone());
    let undisputed = collected(&fixture, single, Vec::new());
    assert_eq!(undisputed.disputed, 0);
    assert!(undisputed.present.contains(&episode));
    let mut frontier = fixture.snapshot.clone();
    frontier.records.extend([one, other]);
    let disputed = collected(&fixture, frontier, Vec::new());
    assert_eq!(disputed.disputed, 1);
    assert!(
        !disputed.present.contains(&episode),
        "no head speaks for both"
    );
    let is_supported = |node: &mneme_notes::direction::epistemics::support::Node| {
        node.grounding == mneme_notes::direction::epistemics::support::Grounding::Supported
    };
    assert!(
        !disputed.nodes.iter().any(is_supported),
        "a withheld head could support anything"
    );
}
