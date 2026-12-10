//! Pure node, grounding, and label formatting helpers for epistemic collection.

use super::*;

/// A record admitted only as a bounded description: an over-wide episode,
/// whose support exists but cannot be shown, so it is partial and no
/// dependency of it is read; or a disputed record holding one, withheld.
pub(super) fn add_cut(out: &mut Collector, cut: &CutEpisode) {
    let Some(node) = &cut.node else {
        out.disputed = out.disputed.saturating_add(1);
        return;
    };
    out.truncated = true;
    if out.add(node.clone()) {
        out.apply(Plan::cut(), &node.id);
    }
    debug_assert!(out.node_count <= out.limits.nodes);
}

/// What `record`, listed on `claim`'s evidence roster, contributes.
pub(super) fn excerpt_role(
    record: &mneme_core::RecordEnvelope,
    claim: mneme_core::RecordId,
) -> Roster {
    if record.kind != mneme_core::RecordKind::Evidence {
        return Roster::Ignored;
    }
    let Ok(evidence) = mneme_memory::EvidenceView::parse(record.clone()) else {
        return Roster::Undisclosed;
    };
    let is_supporting =
        evidence.assertion == claim && evidence.relation == mneme_memory::SupportRelation::Supports;
    if is_supporting {
        Roster::Supports
    } else {
        Roster::Ignored
    }
}

/// How a dependency on an excerpt resolves. Only a supporting excerpt is a
/// node ([`Reading::add_evidence`]); any other relation is left out of the
/// graph on purpose, so a dependency on it is counted as undisclosed rather
/// than pointing at a node that is not there, and one that cannot be read
/// is counted as unresolved.
pub(super) fn evidence_dependency(
    out: &mut Collector,
    envelope: &mneme_core::RecordEnvelope,
) -> Dependency {
    match mneme_memory::EvidenceView::parse(envelope.clone()) {
        Ok(evidence) if evidence.relation == mneme_memory::SupportRelation::Supports => {
            Dependency::Shown(node_id(envelope.record_id))
        }
        Ok(_) => {
            out.undisclose();
            Dependency::Fenced
        }
        Err(_) => {
            out.unresolved = out.unresolved.saturating_add(1);
            Dependency::Fenced
        }
    }
}

/// How many dependencies an episode names, read from its borrowed payload
/// before anything is copied or parsed: the width of its related set, and
/// one more for a source. Every member of the set counts, readable or not;
/// a related value that is not a set counts nothing here and fails the
/// parse.
pub(super) fn episode_width(record: &mneme_core::RecordEnvelope) -> usize {
    let related = record
        .payload
        .get("related")
        .and_then(mneme_core::Value::as_set)
        .map_or(0, std::collections::BTreeSet::len);
    related.saturating_add(usize::from(record.payload.get("source").is_some()))
}

pub(super) fn derived() -> mneme_notes::direction::epistemics::support::EdgeKind {
    mneme_notes::direction::epistemics::support::EdgeKind::DerivedFrom
}

/// An eligible node of `kind` that stands only through a listed
/// justification, labelled within the label bound.
pub(super) fn supported(
    kind: mneme_notes::direction::epistemics::support::NodeKind,
    id: &str,
    label: String,
) -> mneme_notes::direction::epistemics::support::Node {
    mneme_notes::direction::epistemics::support::Node {
        id: id.to_owned(),
        kind,
        label: bounded(&label),
        grounding: mneme_notes::direction::epistemics::support::Grounding::Supported,
        eligible: true,
        observation: None,
    }
}

/// How an episode may stand: an original observation when it names no
/// dependency; one that also needs its related records when it names no
/// source; otherwise supported through its source.
pub(super) fn episode_grounding(
    episode: &mneme_memory::EpisodeView,
) -> mneme_notes::direction::epistemics::support::Grounding {
    match (episode.source, episode.related.is_empty()) {
        (None, true) => mneme_notes::direction::epistemics::support::Grounding::Root,
        (None, false) => mneme_notes::direction::epistemics::support::Grounding::Observation,
        (Some(_), _) => mneme_notes::direction::epistemics::support::Grounding::Supported,
    }
}

pub(super) fn node_id(record: mneme_core::RecordId) -> String {
    super::super::node_id(record)
}

/// Whether records of `kind` become graph nodes.
pub(super) fn is_epistemic(kind: mneme_core::RecordKind) -> bool {
    matches!(
        kind,
        mneme_core::RecordKind::SourceRevision
            | mneme_core::RecordKind::Evidence
            | mneme_core::RecordKind::Assertion
            | mneme_core::RecordKind::Derivation
            | mneme_core::RecordKind::Decision
            | mneme_core::RecordKind::Episode
    )
}

/// Whether `len` items fit under `bound`.
pub(super) fn fits_within(len: usize, bound: u32) -> bool {
    u32::try_from(len).is_ok_and(|len| len <= bound)
}

/// The node identity of a source's exact pin.
pub(super) fn pin_id(source: &mneme_memory::SourceView) -> String {
    super::super::source_node_id(source.record.record_id, source.record.revision_id)
}

pub(super) fn source_node(
    source: &mneme_memory::SourceView,
    id: &str,
    parent: &Parent,
    withheld: &super::super::Withheld,
) -> mneme_notes::direction::epistemics::support::Node {
    let is_grounded = !matches!(parent, Parent::Forgotten);
    debug_assert!(id == pin_id(source));
    debug_assert!(matches!(parent, Parent::Original) == source.derived_from.is_none());
    let name = source
        .path_hint
        .clone()
        .unwrap_or_else(|| format!("source {}", short(source.record.record_id)));
    mneme_notes::direction::epistemics::support::Node {
        grounding: pin_grounding(parent),
        eligible: is_grounded && !withheld.is_withdrawn(&source.record),
        observation: source
            .digest()
            .or(source.prior_digest)
            .map(|digest| format!("content:{}", digest.to_hex())),
        ..supported(
            mneme_notes::direction::epistemics::support::NodeKind::Source,
            id,
            name,
        )
    }
}

/// How a source pin stands, given how its parent resolved.
pub(super) fn pin_grounding(
    parent: &Parent,
) -> mneme_notes::direction::epistemics::support::Grounding {
    match parent {
        Parent::Original => mneme_notes::direction::epistemics::support::Grounding::Root,
        Parent::Found(_) | Parent::Forgotten => {
            mneme_notes::direction::epistemics::support::Grounding::Supported
        }
        Parent::Fenced | Parent::Failed | Parent::Cut => {
            mneme_notes::direction::epistemics::support::Grounding::Partial
        }
    }
}

pub(super) fn claim_label(claim: &mneme_memory::AssertionView, is_withdrawn: bool) -> String {
    let withdrawn = if is_withdrawn { " · withdrawn" } else { "" };
    format!(
        "{} = {} · {}{withdrawn}",
        claim.predicate,
        mneme_core::text::render(&claim.value),
        claim.lifecycle.symbol()
    )
}

pub(super) fn summary_label(summary: &mneme_memory::DerivationView, is_eligible: bool) -> String {
    let standing = if is_eligible { "" } else { " · ineligible" };
    format!(
        "{} v{} · {}{standing}",
        summary.rule_id, summary.rule_version, summary.completeness
    )
}

/// Whether a claim's valid time contains `at`. Valid time is half-open,
/// `[start, end)`, as the kernel and the engine read it; an unknown period
/// holds at no particular instant, so a valid-time filter leaves it out.
pub(super) fn holds_at(valid: mneme_core::ValidTime, at: i64) -> bool {
    match valid {
        mneme_core::ValidTime::Unknown => false,
        mneme_core::ValidTime::Bounded { start, end } => {
            start.is_none_or(|start| start.nanos() <= at) && end.is_none_or(|end| at < end.nanos())
        }
    }
}

pub(super) fn short(id: mneme_core::RecordId) -> String {
    id.to_hex().chars().take(8).collect()
}

/// `label` in at most [`LABEL_BYTES`] UTF-8 bytes, the ellipsis included.
pub(super) fn bounded(label: &str) -> String {
    if label.len() <= LABEL_BYTES {
        return label.to_owned();
    }
    let mut end = LABEL_BYTES.saturating_sub(ELLIPSIS.len());
    while !label.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    format!("{}{ELLIPSIS}", label.get(..end).unwrap_or_default())
}
