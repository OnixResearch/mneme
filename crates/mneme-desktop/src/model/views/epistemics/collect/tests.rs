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
    collected_within(
        fixture,
        snapshot,
        suppressions,
        &super::super::Budget::default(),
    )
}

/// Collect `snapshot` under `suppressions` and `budget`, as a view would.
fn collected_within(
    fixture: &Fixture,
    snapshot: mneme_store::Snapshot,
    suppressions: Vec<mneme_store::RetentionSuppression>,
    budget: &super::super::Budget,
) -> Collector {
    let withheld = super::super::Withheld::of(&suppressions);
    let window = super::super::Window {
        scope: &fixture.scope,
        generation: snapshot.eligibility_generation,
        withheld: &withheld,
    };
    let admission = Admission {
        valid_at: None,
        budget,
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

/// `draft` as a committed envelope, stamped like `template`.
fn stamped_like(
    draft: mneme_store::RecordDraft,
    template: &mneme_core::RecordEnvelope,
) -> mneme_core::RecordEnvelope {
    mneme_core::RecordEnvelope {
        schema_version: draft.schema_version,
        kind: draft.kind,
        record_id: draft.record_id,
        revision_id: draft.revision_id,
        predecessor: draft.predecessor,
        scope: draft.scope,
        recorded: template.recorded,
        payload: draft.payload,
    }
}

/// Head `byte` of one episode relating `related`, stamped like `template`.
fn episode_relating(
    template: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
    byte: u8,
    related: &[mneme_core::Reference],
) -> mneme_core::RecordEnvelope {
    let options = mneme_memory::EpisodeOptions {
        actor: "ui-test",
        episode_type: "observation",
        occurred: mneme_core::ValidTime::Unknown,
        summary: "watched the storage engine start",
        source: None,
        related,
    };
    let identity = mneme_core::RecordId::from_bytes([0x5d; 16]);
    let revision = mneme_core::RevisionId::from_bytes([byte; 16]);
    let draft = mneme_memory::build_episode(identity, revision, scope, options);
    assert_eq!(draft.record_id, identity);
    assert_eq!(draft.kind, mneme_core::RecordKind::Episode);
    stamped_like(draft, template)
}

/// Head `byte` of one episode with no dependency, stamped like `template`.
fn episode_head(
    template: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
    byte: u8,
) -> mneme_core::RecordEnvelope {
    episode_relating(template, scope, byte, &[])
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

/// An envelope of the scope numbered `byte`, identity and revision alike.
fn numbered(scope: &mneme_core::ScopeId, byte: u8) -> mneme_core::RecordEnvelope {
    mneme_core::RecordEnvelope {
        record_id: mneme_core::RecordId::from_bytes([byte; 16]),
        revision_id: mneme_core::RevisionId::from_bytes([byte; 16]),
        scope: scope.clone(),
        ..mneme_core::fixtures::entity()
    }
}

/// A concurrent head of `record`, at revision `byte`.
fn another_head(record: &mneme_core::RecordEnvelope, byte: u8) -> mneme_core::RecordEnvelope {
    mneme_core::RecordEnvelope {
        revision_id: mneme_core::RevisionId::from_bytes([byte; 16]),
        ..record.clone()
    }
}

/// What the record bound `bound` admits of `records`.
fn admitted(fixture: &Fixture, records: Vec<mneme_core::RecordEnvelope>, bound: u32) -> Admitted {
    let snapshot = mneme_store::Snapshot {
        records,
        ..fixture.snapshot.clone()
    };
    let withheld = super::super::Withheld::of(&[]);
    let window = super::super::Window {
        scope: &fixture.scope,
        generation: snapshot.eligibility_generation,
        withheld: &withheld,
    };
    let budget = super::super::Budget {
        records: bound,
        ..super::super::Budget::default()
    };
    Admitted::of(&snapshot, &window, &budget)
}

#[test]
fn a_zero_record_bound_admits_nothing_and_reports_the_one_left_out() {
    let fixture = fixture();
    let none = admitted(&fixture, vec![numbered(&fixture.scope, 1)], 0);
    assert!(none.ids.is_empty());
    assert!(none.is_cut);
}

#[test]
fn records_exactly_filling_the_bound_read_complete() {
    let fixture = fixture();
    let two = vec![numbered(&fixture.scope, 1), numbered(&fixture.scope, 2)];
    let exact = admitted(&fixture, two, 2);
    assert_eq!(exact.ids.len(), 2);
    assert!(!exact.is_cut);
}

#[test]
fn exactly_one_record_over_the_bound_is_reported_cut() {
    let fixture = fixture();
    let two = vec![numbered(&fixture.scope, 1), numbered(&fixture.scope, 2)];
    let one_over = admitted(&fixture, two, 1);
    assert_eq!(one_over.ids.len(), 1);
    assert!(one_over.is_cut, "the second record was left out");
}

#[test]
fn a_record_whose_heads_straddle_the_bound_is_withheld_whole() {
    let fixture = fixture();
    let straddling = numbered(&fixture.scope, 2);
    let records = vec![
        numbered(&fixture.scope, 1),
        another_head(&straddling, 3),
        straddling,
    ];
    let cut = admitted(&fixture, records, 2);
    let ids: Vec<mneme_core::RecordId> = cut.ids.iter().copied().collect();
    assert_eq!(ids, vec![mneme_core::RecordId::from_bytes([1; 16])]);
    assert!(cut.is_cut);
}

#[test]
fn an_episode_whose_heads_straddle_the_record_bound_is_never_shown_as_undisputed() {
    let fixture = fixture();
    let template = source_of(&fixture);
    let mut frontier = fixture.snapshot.clone();
    let before = frontier
        .records
        .iter()
        .filter(|record| record.scope == fixture.scope)
        .count();
    let (one, other) = (
        episode_head(&template, &fixture.scope, 1),
        episode_head(&template, &fixture.scope, 2),
    );
    let episode = super::super::node_id(one.record_id);
    frontier.records.extend([one, other]);
    let budget = super::super::Budget {
        records: u32::try_from(before.saturating_add(1)).expect("a small bound"),
        ..super::super::Budget::default()
    };
    let out = collected_within(&fixture, frontier, Vec::new(), &budget);
    assert!(
        !out.present.contains(&episode),
        "one admitted head never speaks for the record"
    );
    assert!(out.truncated);
}

/// The demo source's scope with an episode relating 64 local records and
/// one external one: one more dependency than the standard bound.
fn over_wide_episode(fixture: &Fixture) -> mneme_core::RecordEnvelope {
    let template = source_of(fixture);
    let mut related: Vec<mneme_core::Reference> = (0..64_u8)
        .map(|index| {
            let identity = mneme_core::RecordId::from_bytes([index; 16]);
            mneme_core::Reference::local(identity, mneme_core::RecordKind::Entity)
        })
        .collect();
    let external = mneme_core::Reference::external("elsewhere", mneme_core::RecordKind::Entity);
    related.push(external.expect("an external reference"));
    episode_relating(&template, &fixture.scope, 1, &related)
}

#[test]
fn an_episode_wider_than_the_bound_is_described_at_admission_and_never_moved() {
    let fixture = fixture();
    let wide = over_wide_episode(&fixture);
    let mut snapshot = mneme_store::Snapshot {
        records: vec![numbered(&fixture.scope, 1), wide.clone()],
        ..fixture.snapshot.clone()
    };
    let admission = admitted(&fixture, snapshot.records.clone(), 4);
    assert!(!admission.ids.contains(&wide.record_id));
    let description = admission.cut.get(&wide.record_id).expect("a cut marker");
    let node = description.node.as_ref().expect("one head, so a node");
    assert_eq!(node.id, super::super::node_id(wide.record_id));
    let moved = admission.take(&mut snapshot, &fixture.scope);
    assert!(snapshot.records.is_empty(), "the snapshot was moved out of");
    let ids: Vec<mneme_core::RecordId> = moved.iter().map(|record| record.record_id).collect();
    assert_eq!(
        ids,
        vec![mneme_core::RecordId::from_bytes([1; 16])],
        "the over-wide episode's payload never entered the admitted view"
    );
}

#[test]
fn an_episode_wider_than_the_bound_is_cut_before_it_is_parsed() {
    let fixture = fixture();
    let wide = over_wide_episode(&fixture);
    let parsed = mneme_memory::EpisodeView::parse(wide.clone());
    assert!(parsed.is_err(), "a full parse refuses the external member");
    let mut snapshot = fixture.snapshot.clone();
    snapshot.records.push(wide.clone());
    let out = collected(&fixture, snapshot, Vec::new());
    assert_eq!(out.unreadable, 0, "the episode never reached the parser");
    assert!(out.truncated);
    assert!(out.present.contains(&super::super::node_id(wide.record_id)));
}

const CLAIM: [u8; 16] = [0x6a; 16];
const DECISION: [u8; 16] = [0x6d; 16];
const EPISODE: [u8; 16] = [0x6e; 16];

/// Commit `records` to the workspace at `root` in one batch.
fn commit(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
) {
    let mut workspace = mneme_store::Workspace::open(root, config()).expect("workspace");
    let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let batch = mneme_memory::Batch {
        actor: "ui-test".to_owned(),
        scope: scope.clone(),
        idempotency_key: key.to_owned(),
        records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
    };
    engine.commit(batch).expect("commit");
}

/// The claim's subject and the proposed claim itself.
fn proposal(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    let subject = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::fixtures::entity_id(),
        revision_id: mneme_core::RevisionId::from_bytes([0x0b; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::fixtures::entity().payload,
    };
    let options = mneme_memory::ProposedAssertionOptions {
        subject: mneme_core::fixtures::entity_id(),
        predicate: "storage-engine",
        value: mneme_core::Value::string("SQLite"),
        stance: mneme_memory::Stance::Affirm,
        origin: mneme_memory::Origin::AuthoredStatement,
        asserted_by: "synthetic author",
        valid_time: mneme_core::ValidTime::Unknown,
        evidence: &[],
        extraction: None,
        superseded_by: None,
    };
    let claim = mneme_memory::build_proposed_assertion(
        mneme_core::RecordId::from_bytes(CLAIM),
        mneme_core::RevisionId::from_bytes(CLAIM),
        scope,
        options,
    );
    assert_eq!(claim.kind, mneme_core::RecordKind::Assertion);
    assert_eq!(subject.kind, mneme_core::RecordKind::Entity);
    vec![subject, claim]
}

/// Revision `byte` of the acceptance decision on the claim, read at `base`,
/// with `outcome`.
fn decision(
    scope: &mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
    byte: u8,
    outcome: &str,
) -> mneme_store::RecordDraft {
    let options = mneme_memory::DecisionOptions {
        kind: mneme_memory::DecisionKind::Acceptance,
        target: mneme_core::RecordId::from_bytes(CLAIM),
        actor: "ui-test",
        policy: "ui-test",
        input_revision: base,
        outcome,
        rationale: "reviewed",
        evidence: &[],
        related: &[],
    };
    let identity = mneme_core::RecordId::from_bytes(DECISION);
    let revision = mneme_core::RevisionId::from_bytes([byte; 16]);
    mneme_memory::build_decision(identity, revision, scope, options)
}

/// The acceptance of the proposed claim, and an episode that relates only
/// that claim, so the episode transmits exactly when the claim does.
fn acceptance(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
) -> Vec<mneme_store::RecordDraft> {
    let workspace = mneme_store::Workspace::open_read_only(root, config()).expect("handle");
    let base = workspace.current_revision().expect("base");
    let snapshot = workspace.snapshot().expect("snapshot");
    let claim = mneme_core::RecordId::from_bytes(CLAIM);
    let proposed = snapshot
        .records
        .iter()
        .find(|record| record.record_id == claim);
    let accepted = mneme_memory::build_assertion_revision(
        proposed.expect("the proposal"),
        mneme_core::RevisionId::from_bytes([0x6b; 16]),
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(
            mneme_core::RecordId::from_bytes(DECISION),
            mneme_core::RecordKind::Decision,
        ),
        None,
    );
    let related = [mneme_core::Reference::local(
        claim,
        mneme_core::RecordKind::Assertion,
    )];
    let options = mneme_memory::EpisodeOptions {
        actor: "ui-test",
        episode_type: "observation",
        occurred: mneme_core::ValidTime::Unknown,
        summary: "relied on the accepted claim",
        source: None,
        related: &related,
    };
    let episode = mneme_memory::build_episode(
        mneme_core::RecordId::from_bytes(EPISODE),
        mneme_core::RevisionId::from_bytes(EPISODE),
        scope,
        options,
    );
    assert_eq!(
        accepted.predecessor,
        Some(mneme_core::RevisionId::from_bytes(CLAIM))
    );
    assert_eq!(episode.kind, mneme_core::RecordKind::Episode);
    vec![decision(scope, base, 0x6d, "accepted"), accepted, episode]
}

/// A workspace whose claim was accepted by its decision, and an episode
/// relating only that claim.
fn accepted_fixture() -> Fixture {
    let temp = tempfile::tempdir().expect("temp");
    mneme_store::Workspace::create(temp.path(), config()).expect("workspace");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
    commit(temp.path(), &scope, "proposal", proposal(&scope));
    let accepting = acceptance(temp.path(), &scope);
    commit(temp.path(), &scope, "acceptance", accepting);
    let workspace = mneme_store::Workspace::open_read_only(temp.path(), config()).expect("handle");
    let snapshot = workspace.snapshot().expect("snapshot");
    Fixture {
        _temp: temp,
        workspace,
        snapshot,
        scope,
    }
}

/// Whether the episode relating the claim may transmit support.
fn episode_transmits(out: &Collector) -> Option<bool> {
    let episode = super::super::node_id(mneme_core::RecordId::from_bytes(EPISODE));
    let node = out.nodes.iter().find(|node| node.id == episode);
    node.map(|node| node.eligible)
}

#[test]
fn a_claim_its_one_decision_accepts_transmits_through_an_episode() {
    let fixture = accepted_fixture();
    let out = collected(&fixture, fixture.snapshot.clone(), Vec::new());
    assert_eq!(out.disputed, 0);
    assert_eq!(episode_transmits(&out), Some(true));
}

#[test]
fn a_disputed_decision_authorizes_no_support_in_either_head_order() {
    let fixture = accepted_fixture();
    let decision_id = mneme_core::RecordId::from_bytes(DECISION);
    let position = fixture
        .snapshot
        .records
        .iter()
        .position(|record| record.record_id == decision_id)
        .expect("the accepting head");
    let accepting = fixture
        .snapshot
        .records
        .get(position)
        .expect("head")
        .clone();
    let base = mneme_memory::DecisionView::parse(accepting.clone())
        .expect("decision")
        .input_revision;
    let rejecting = stamped_like(decision(&fixture.scope, base, 0x6c, "rejected"), &accepting);
    for is_rejecting_first in [true, false] {
        let mut frontier = fixture.snapshot.clone();
        let at = position.saturating_add(usize::from(!is_rejecting_first));
        frontier.records.insert(at, rejecting.clone());
        let out = collected(&fixture, frontier, Vec::new());
        assert_eq!(
            out.disputed, 1,
            "rejecting head first: {is_rejecting_first}"
        );
        assert_eq!(
            episode_transmits(&out),
            Some(false),
            "rejecting head first: {is_rejecting_first}"
        );
    }
}
