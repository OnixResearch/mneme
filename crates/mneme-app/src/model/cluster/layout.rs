//! Cluster edge tallies, summary generation, and deterministic sector layout.

use super::*;

/// Per-cluster edge tallies gathered from one laid-out graph.
pub(super) struct EdgeCounts<'a> {
    node_counts: std::collections::BTreeMap<&'a str, u32>,
    proposed_counts: std::collections::BTreeMap<&'a str, u32>,
    accepted_counts: std::collections::BTreeMap<&'a str, u32>,
    proposed_bridges: std::collections::BTreeMap<&'a str, u32>,
    internal_pairs: std::collections::BTreeMap<&'a str, std::collections::BTreeSet<(u32, u32)>>,
}

pub(super) fn count_edges<'a>(
    nodes: &'a [surface::ExplorerNode],
    edges: &[surface::ExplorerEdge],
    epistemic: EpistemicFilter,
) -> EdgeCounts<'a> {
    let node_counts = count_nodes(nodes);
    let mut tally = EdgeTally::new();
    for edge in edges {
        tally.record(nodes, edge, epistemic);
    }
    EdgeCounts {
        node_counts,
        proposed_counts: tally.proposed_counts,
        accepted_counts: tally.accepted_counts,
        proposed_bridges: tally.proposed_bridges,
        internal_pairs: tally.internal_pairs,
    }
}

pub(super) fn count_nodes(
    nodes: &[surface::ExplorerNode],
) -> std::collections::BTreeMap<&str, u32> {
    let mut node_counts: std::collections::BTreeMap<&str, u32> = std::collections::BTreeMap::new();
    for node in nodes {
        node_counts
            .entry(node.cluster.as_str())
            .and_modify(|count| *count = count.saturating_add(1))
            .or_insert(1);
    }
    node_counts
}

/// Mutable per-cluster edge tallies accumulated from one laid-out graph.
pub(super) struct EdgeTally<'a> {
    proposed_counts: std::collections::BTreeMap<&'a str, u32>,
    accepted_counts: std::collections::BTreeMap<&'a str, u32>,
    proposed_bridges: std::collections::BTreeMap<&'a str, u32>,
    internal_pairs: std::collections::BTreeMap<&'a str, std::collections::BTreeSet<(u32, u32)>>,
}

impl<'a> EdgeTally<'a> {
    fn new() -> Self {
        Self {
            proposed_counts: std::collections::BTreeMap::new(),
            accepted_counts: std::collections::BTreeMap::new(),
            proposed_bridges: std::collections::BTreeMap::new(),
            internal_pairs: std::collections::BTreeMap::new(),
        }
    }

    fn record(
        &mut self,
        nodes: &'a [surface::ExplorerNode],
        edge: &surface::ExplorerEdge,
        epistemic: EpistemicFilter,
    ) {
        let (Ok(from_idx), Ok(to_idx)) = (
            usize::try_from(edge.from_index),
            usize::try_from(edge.to_index),
        ) else {
            return;
        };
        let (Some(from_node), Some(to_node)) = (nodes.get(from_idx), nodes.get(to_idx)) else {
            return;
        };
        let from_cluster = from_node.cluster.as_str();
        let to_cluster = to_node.cluster.as_str();
        match edge.status {
            EdgeEpistemicStatus::Proposed => {
                self.proposed_counts
                    .entry(from_cluster)
                    .and_modify(|count| *count = count.saturating_add(1))
                    .or_insert(1);
                if from_cluster != to_cluster {
                    self.proposed_bridges
                        .entry(from_cluster)
                        .and_modify(|count| *count = count.saturating_add(1))
                        .or_insert(1);
                    self.proposed_bridges
                        .entry(to_cluster)
                        .and_modify(|count| *count = count.saturating_add(1))
                        .or_insert(1);
                }
            }
            EdgeEpistemicStatus::Accepted => {
                self.accepted_counts
                    .entry(from_cluster)
                    .and_modify(|count| *count = count.saturating_add(1))
                    .or_insert(1);
            }
            EdgeEpistemicStatus::Rejected => {}
        }
        // A recorded edge lands in exactly the bucket for its epistemic status.
        if edge.status == EdgeEpistemicStatus::Proposed {
            debug_assert!(self.proposed_counts.contains_key(from_cluster));
        } else if edge.status == EdgeEpistemicStatus::Accepted {
            debug_assert!(self.accepted_counts.contains_key(from_cluster));
        }
        if from_cluster == to_cluster
            && edge.from_index != edge.to_index
            && super::super::leiden::epistemic_edge_weight(edge.status, epistemic) > 0.0
        {
            let pair = if edge.from_index < edge.to_index {
                (edge.from_index, edge.to_index)
            } else {
                (edge.to_index, edge.from_index)
            };
            // Internal pairs are stored in canonical endpoint order.
            debug_assert!(pair.0 < pair.1);
            self.internal_pairs
                .entry(from_cluster)
                .or_default()
                .insert(pair);
        }
    }
}

pub(super) fn summarize_clusters(
    nodes: &[surface::ExplorerNode],
    edges: &[surface::ExplorerEdge],
    epistemic: EpistemicFilter,
) -> Vec<surface::GroupSummary> {
    let EdgeCounts {
        node_counts,
        proposed_counts,
        accepted_counts,
        proposed_bridges,
        internal_pairs,
    } = count_edges(nodes, edges, epistemic);
    let mut summaries: Vec<surface::GroupSummary> = node_counts
        .into_iter()
        .map(|(name, node_count)| {
            let internal_density = if node_count < 2 {
                0.0
            } else {
                let n = f64::from(node_count);
                let possible = n * (n - 1.0);
                let internal_edges = internal_pairs
                    .get(name)
                    .map_or(0_usize, std::collections::BTreeSet::len);
                (DENSITY_NUMERATOR_FACTOR * (internal_edges as f64) / possible).min(1.0)
            };
            surface::GroupSummary {
                name: name.to_owned(),
                node_count,
                proposed_edges: proposed_counts.get(name).copied().unwrap_or(0),
                accepted_edges: accepted_counts.get(name).copied().unwrap_or(0),
                proposed_bridge_edges: proposed_bridges.get(name).copied().unwrap_or(0),
                internal_density,
            }
        })
        .collect();
    summaries.sort_by(|a, b| {
        b.node_count
            .cmp(&a.node_count)
            .then_with(|| a.name.cmp(&b.name))
    });
    // Density is a bounded ratio and the summaries partition every node.
    debug_assert!(
        summaries
            .iter()
            .all(|summary| (0.0..=1.0).contains(&summary.internal_density))
    );
    debug_assert!(u32::try_from(nodes.len()).is_ok_and(|total| {
        summaries
            .iter()
            .map(|summary| summary.node_count)
            .fold(0_u32, |acc, count| acc.saturating_add(count))
            == total
    }));
    summaries
}

/// Canonical cluster sectors and their ring anchors for the force layout.
pub(super) struct SectorLayout<'a> {
    clusters: &'a [String],
    index: std::collections::BTreeMap<&'a str, usize>,
    anchors: Vec<(f32, f32)>,
}

impl<'a> SectorLayout<'a> {
    fn new(clusters: &'a [String]) -> Self {
        let mut cluster_names: Vec<&str> = clusters.iter().map(String::as_str).collect();
        cluster_names.sort_unstable();
        cluster_names.dedup();
        let cluster_count = cluster_names.len().max(1);
        let index: std::collections::BTreeMap<&str, usize> = cluster_names
            .iter()
            .enumerate()
            .map(|(idx, name)| (*name, idx))
            .collect();

        let mut anchors = Vec::with_capacity(cluster_count);
        for idx in 0..cluster_count {
            if cluster_count == 1 {
                anchors.push((0.0_f32, 0.0_f32));
            } else {
                let angle = std::f32::consts::TAU * (idx as f32) / (cluster_count as f32);
                let ring_radius = 1.15_f32;
                anchors.push((ring_radius * angle.cos(), ring_radius * angle.sin()));
            }
        }
        // Every sector gets one anchor and every cluster resolves to a sector.
        debug_assert_eq!(anchors.len(), cluster_count);
        debug_assert!(
            clusters
                .iter()
                .all(|name| index.contains_key(name.as_str()))
        );
        Self {
            clusters,
            index,
            anchors,
        }
    }

    fn anchor(&self, idx: usize) -> (f32, f32) {
        let c_idx = self
            .clusters
            .get(idx)
            .and_then(|cluster| self.index.get(cluster.as_str()).copied())
            .unwrap_or(0);
        self.anchors[c_idx]
    }
}

pub(super) fn seeded_points(count: usize, layout: &SectorLayout<'_>) -> Vec<(f32, f32)> {
    let count_f = count as f32;
    (0..count)
        .map(|pos| {
            let step = pos as f32;
            let radius = 0.55 * ((step + 0.5) / count_f).sqrt();
            let angle = step * GOLDEN_ANGLE_RAD;
            let anchor = layout.anchor(pos);
            (
                anchor.0 + radius * angle.cos(),
                anchor.1 + radius * angle.sin(),
            )
        })
        .collect()
}

pub(super) fn accumulate_repulsion(points: &[(f32, f32)], pushes: &mut [(f32, f32)], spacing: f32) {
    for first in 0..points.len() {
        for second in (first.saturating_add(1))..points.len() {
            let a = points[first];
            let b = points[second];
            let dx = a.0 - b.0;
            let dy = a.1 - b.1;
            let dist = (dx * dx + dy * dy).sqrt().max(0.02);
            let force = (spacing * spacing) / dist;
            let fx = dx / dist * force;
            let fy = dy / dist * force;
            pushes[first].0 += fx;
            pushes[first].1 += fy;
            pushes[second].0 -= fx;
            pushes[second].1 -= fy;
        }
    }
}

pub(super) fn accumulate_edge_attraction(
    points: &[(f32, f32)],
    edges: &[surface::ExplorerEdge],
    spacing: f32,
    pushes: &mut [(f32, f32)],
) {
    for edge in edges {
        let (Ok(from), Ok(to)) = (
            usize::try_from(edge.from_index),
            usize::try_from(edge.to_index),
        ) else {
            continue;
        };
        if from >= points.len() || to >= points.len() || from == to {
            continue;
        }
        let a = points[from];
        let b = points[to];
        let dx = a.0 - b.0;
        let dy = a.1 - b.1;
        let dist = (dx * dx + dy * dy).sqrt().max(0.02);
        let weight = edge.status.layout_weight();
        let force = weight * (dist * dist) / spacing;
        let fx = dx / dist * force;
        let fy = dy / dist * force;
        pushes[from].0 -= fx;
        pushes[from].1 -= fy;
        pushes[to].0 += fx;
        pushes[to].1 += fy;
    }
}

pub(super) fn apply_gravity(
    points: &mut [(f32, f32)],
    pushes: &[(f32, f32)],
    layout: &SectorLayout<'_>,
    heat: f32,
) {
    for idx in 0..points.len() {
        let point = points[idx];
        let push = pushes[idx];
        let anchor = layout.anchor(idx);
        let px = push.0 - point.0 * CENTER_GRAVITY + (anchor.0 - point.0) * CLUSTER_COHESION;
        let py = push.1 - point.1 * CENTER_GRAVITY + (anchor.1 - point.1) * CLUSTER_COHESION;
        let len = (px * px + py * py).sqrt();
        if len > f32::EPSILON {
            let moved = len.min(heat);
            points[idx] = (point.0 + px / len * moved, point.1 + py / len * moved);
        }
    }
}

/// Deterministic seeded force + cluster layout returning normalized `(x, y)` in `[0, 1]^2`.
pub(super) fn layout_graph(
    count: usize,
    clusters: &[String],
    edges: &[surface::ExplorerEdge],
) -> Vec<(f32, f32)> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![(0.5, 0.5)];
    }

    let layout = SectorLayout::new(clusters);
    let count_f = count as f32;
    let mut points = seeded_points(count, &layout);
    let spacing = (2.0 / count_f.sqrt()).max(0.25);
    for step in 0..LAYOUT_STEPS {
        let heat = 0.12 * (1.0 - step as f32 / LAYOUT_STEPS as f32);
        let mut pushes = vec![(0.0_f32, 0.0_f32); count];
        accumulate_repulsion(&points, &mut pushes, spacing);
        accumulate_edge_attraction(&points, edges, spacing, &mut pushes);
        apply_gravity(&mut points, &pushes, &layout, heat);
    }

    let normalized = normalize_unit_square(points);
    // The layout emits exactly one normalized point per node.
    debug_assert_eq!(normalized.len(), count);
    debug_assert!(
        normalized
            .iter()
            .all(|(x, y)| (0.0_f32..=1.0_f32).contains(x) && (0.0_f32..=1.0_f32).contains(y))
    );
    normalized
}

pub(super) fn normalize_unit_square(points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let count = points.len();
    let (min_x, max_x, min_y, max_y) = points.iter().fold(
        (f32::MAX, f32::MIN, f32::MAX, f32::MIN),
        |(min_x, max_x, min_y, max_y), (x, y)| {
            (min_x.min(*x), max_x.max(*x), min_y.min(*y), max_y.max(*y))
        },
    );
    let span = (max_x - min_x).max(max_y - min_y);
    if span.is_nan() || span <= f32::EPSILON {
        return points.iter().map(|_| (0.5, 0.5)).collect();
    }
    let pad_x = (span - (max_x - min_x)) / 2.0;
    let pad_y = (span - (max_y - min_y)) / 2.0;
    let margin = 0.06_f32;
    let scale = 1.0 - 2.0 * margin;
    let normalized: Vec<(f32, f32)> = points
        .into_iter()
        .map(|(x, y)| {
            (
                margin + ((x - min_x + pad_x) / span) * scale,
                margin + ((y - min_y + pad_y) / span) * scale,
            )
        })
        .collect();
    // Normalization preserves the point count and keeps every coordinate in
    // the unit square.
    debug_assert_eq!(normalized.len(), count);
    debug_assert!(
        normalized
            .iter()
            .all(|(x, y)| (0.0_f32..=1.0_f32).contains(x) && (0.0_f32..=1.0_f32).contains(y))
    );
    normalized
}

pub(super) fn referenced_document_id(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    record_id: mneme_core::RecordId,
) -> Option<mneme_core::RecordId> {
    let Ok(Some(rel_env)) = workspace.current_record(record_id) else {
        return None;
    };
    if rel_env.scope != *scope {
        return None;
    }
    let dict = rel_env
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)?;
    dict_record_id(dict, "source-document")
}

pub(super) fn inspect_node_in(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    graph: &surface::ExplorerGraph,
    node_id: mneme_core::RecordId,
) -> Result<review::NodeInspector, super::super::UiError> {
    let metadata = super::super::views::ViewMetadata::capture(workspace, scope)?;
    let node = graph
        .nodes
        .iter()
        .find(|n| n.canonical == node_id)
        .cloned()
        .ok_or(mneme_doc::DocumentError::Missing(node_id))?;
    debug_assert_eq!(node.canonical, node_id);

    let envelope = workspace
        .current_record(node_id)?
        .ok_or(mneme_doc::DocumentError::Missing(node_id))?;
    if envelope.scope != *scope {
        return Err(super::super::UiError::Denied);
    }
    let properties = super::super::entity_property_controls(&envelope);

    let incident_edges: Vec<surface::ExplorerEdge> = graph
        .edges
        .iter()
        .filter(|edge| edge.from == node_id || edge.to == node_id)
        .cloned()
        .collect();
    debug_assert!(
        incident_edges
            .iter()
            .all(|edge| edge.from == node_id || edge.to == node_id)
    );

    // Resolve bound / referenced documents from incident relations without scanning
    // all blobs in the workspace.
    let mut doc_ids = std::collections::BTreeSet::new();
    for edge in &incident_edges {
        if let Some(doc_id) = referenced_document_id(workspace, scope, edge.canonical) {
            doc_ids.insert(doc_id);
        }
    }

    let mut documents = Vec::with_capacity(doc_ids.len());
    for doc_id in doc_ids {
        if let Some(link) = load_document_link(workspace, scope, doc_id)? {
            documents.push(link);
        }
    }

    Ok(review::NodeInspector {
        metadata,
        node,
        properties,
        documents,
        incident_edges,
    })
}

pub(super) fn load_document_link(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    doc_id: mneme_core::RecordId,
) -> Result<Option<review::DocumentLink>, super::super::UiError> {
    let Some(doc_env) = (match workspace.current_record(doc_id) {
        Ok(found) => found,
        Err(mneme_store::Failure::RetentionSuppressed { .. }) => return Ok(None),
        Err(error) => return Err(error.into()),
    }) else {
        return Ok(None);
    };
    if doc_env.scope != *scope || doc_env.kind != mneme_core::RecordKind::Document {
        return Ok(None);
    }
    let title = doc_env
        .payload
        .get("title")
        .and_then(mneme_core::Value::as_string)
        .unwrap_or("<untitled document>")
        .to_owned();
    let path = doc_env
        .payload
        .get("path")
        .and_then(mneme_core::Value::as_string)
        .map(str::to_owned);
    let source_revision_id = doc_env
        .payload
        .get("source-revision")
        .and_then(super::super::reference_target);
    let link = review::DocumentLink {
        record_id: doc_env.record_id,
        title,
        path,
        source_revision_id,
    };
    // A document link identifies the record it was loaded from and always has
    // a display title.
    debug_assert_eq!(link.record_id, doc_id);
    debug_assert!(!link.title.is_empty());
    Ok(Some(link))
}

pub(super) fn inspect_edge_in(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    graph: &surface::ExplorerGraph,
    edge_id: mneme_core::RecordId,
) -> Result<review::EdgeInspector, super::super::UiError> {
    let metadata = super::super::views::ViewMetadata::capture(workspace, scope)?;
    let edge = graph
        .edges
        .iter()
        .find(|e| e.canonical == edge_id)
        .cloned()
        .ok_or(mneme_doc::DocumentError::Missing(edge_id))?;

    let envelope = workspace
        .current_record(edge_id)?
        .ok_or(mneme_doc::DocumentError::Missing(edge_id))?;
    if envelope.scope != *scope || envelope.kind != mneme_core::RecordKind::Relation {
        return Err(super::super::UiError::Denied);
    }

    let props_dict = envelope
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary);
    let properties = super::super::entity_property_controls(&envelope);
    let (from_label, to_label) = edge_labels(graph, &edge);
    let provenance = read_edge_provenance(workspace, scope, props_dict)?;
    // The inspected edge keeps its canonical identity and any recorded span
    // stays ordered.
    debug_assert_eq!(edge.canonical, edge_id);
    if let Some((start, end)) = provenance.span {
        debug_assert!(start <= end);
    }

    Ok(review::EdgeInspector {
        metadata,
        edge,
        from_label,
        to_label,
        recorded: envelope.recorded,
        scope: envelope.scope,
        source_revision: provenance.source_revision,
        source_document: provenance.source_document,
        span: provenance.span,
        quote: provenance.quote,
        cosine: provenance.cosine,
        shared_terms: provenance.shared_terms,
        datalog_supports: provenance.datalog_supports,
        blocker_id: provenance.blocker_id,
        decision_rationale: provenance.decision_rationale,
        decided_by: provenance.decided_by,
        properties,
        availability_note: provenance.availability_note,
    })
}

pub(super) fn edge_labels(
    graph: &surface::ExplorerGraph,
    edge: &surface::ExplorerEdge,
) -> (String, String) {
    let from_label = graph
        .nodes
        .iter()
        .find(|n| n.canonical == edge.from)
        .map_or_else(|| edge.from.to_string(), |n| n.label.clone());
    let to_label = graph
        .nodes
        .iter()
        .find(|n| n.canonical == edge.to)
        .map_or_else(|| edge.to.to_string(), |n| n.label.clone());
    (from_label, to_label)
}

/// Decoded provenance fields shown for one relation edge.
pub(super) struct EdgeProvenance {
    pub(super) source_revision: Option<mneme_core::RecordId>,
    pub(super) source_document: Option<review::DocumentLink>,
    pub(super) span: Option<(u64, u64)>,
    pub(super) quote: Option<String>,
    pub(super) cosine: Option<String>,
    pub(super) shared_terms: Vec<String>,
    pub(super) datalog_supports: Vec<String>,
    pub(super) blocker_id: Option<String>,
    pub(super) decision_rationale: Option<String>,
    pub(super) decided_by: Option<String>,
    pub(super) availability_note: String,
}

pub(super) fn read_edge_provenance(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    props_dict: Option<&std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>>,
) -> Result<EdgeProvenance, super::super::UiError> {
    let source_doc_id = props_dict.and_then(|d| dict_record_id(d, "source-document"));
    let source_document = match source_doc_id {
        Some(doc_id) => load_document_link(workspace, scope, doc_id)?,
        None => None,
    };

    let source_revision = props_dict
        .and_then(|d| dict_record_id(d, "source-revision"))
        .or_else(|| {
            source_document
                .as_ref()
                .and_then(|doc| doc.source_revision_id)
        });

    let span = props_dict.and_then(|d| {
        let start = dict_u64(d, "span-start")?;
        let end = dict_u64(d, "span-end")?;
        (start <= end).then_some((start, end))
    });

    let direct_quote =
        props_dict.and_then(|d| dict_text(d, "quote").or_else(|| dict_text(d, "excerpt")));
    let (quote, availability_note) = match (direct_quote, source_revision, span) {
        (Some(quote), _, _) => (Some(quote), "recorded verbatim excerpt".to_owned()),
        (None, Some(src_rev), Some((start, end))) => {
            read_retained_span_excerpt(workspace, scope, src_rev, start..end)?
        }
        (None, Some(_), None) => (
            None,
            "source revision recorded; no byte span on relation".to_owned(),
        ),
        (None, None, _) => (
            None,
            "no source revision or span recorded on this relation".to_owned(),
        ),
    };
    // Any decoded span is ordered, and every provenance answer states its
    // availability.
    if let Some((start, end)) = span {
        debug_assert!(start <= end);
    }
    debug_assert!(!availability_note.is_empty());

    let cosine = props_dict.and_then(|d| dict_text(d, "cosine"));
    let shared_terms = props_dict.map(extract_shared_terms).unwrap_or_default();
    let datalog_supports = props_dict.map(extract_datalog_supports).unwrap_or_default();
    let blocker_id = props_dict.and_then(|d| dict_text(d, "blocker-id"));
    let decision_rationale = props_dict.and_then(|d| dict_text(d, "decision-rationale"));
    let decided_by = props_dict.and_then(|d| dict_text(d, "decided-by"));

    Ok(EdgeProvenance {
        source_revision,
        source_document,
        span,
        quote,
        cosine,
        shared_terms,
        datalog_supports,
        blocker_id,
        decision_rationale,
        decided_by,
        availability_note,
    })
}

pub(super) fn extract_shared_terms(
    dict: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
) -> Vec<String> {
    let Some(val) = dict
        .get(&mneme_core::Value::symbol("shared-terms"))
        .or_else(|| dict.get(&mneme_core::Value::string("shared-terms")))
    else {
        return Vec::new();
    };
    if let Some(seq) = val.as_sequence() {
        let terms: Vec<String> = seq
            .iter()
            .filter_map(|item| item.as_string().map(str::to_owned))
            .collect();
        debug_assert!(terms.len() <= seq.len());
        return terms;
    }
    if let Some(text) = val.as_string() {
        let terms: Vec<String> = text
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        debug_assert!(terms.iter().all(|term| !term.is_empty()));
        return terms;
    }
    Vec::new()
}

pub(super) fn extract_datalog_supports(
    dict: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
) -> Vec<String> {
    let mut supports = Vec::new();
    if let Some(rule_id) = dict_text(dict, "rule-id").or_else(|| dict_text(dict, "rule")) {
        supports.push(format!("rule: {rule_id}"));
        debug_assert!(
            supports
                .first()
                .is_some_and(|line| line.starts_with("rule: "))
        );
    }
    if let Some(val) = dict
        .get(&mneme_core::Value::symbol("supports"))
        .or_else(|| dict.get(&mneme_core::Value::string("supports")))
    {
        if let Some(seq) = val.as_sequence() {
            supports.extend(seq.iter().map(|item| {
                item.as_string()
                    .map(str::to_owned)
                    .unwrap_or_else(|| mneme_core::text::render(item))
            }));
        } else if let Some(s) = val.as_string() {
            supports.extend(
                s.split(';')
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned),
            );
            debug_assert!(supports.iter().all(|line| !line.trim().is_empty()));
        } else {
            supports.push(mneme_core::text::render(val));
        }
    }
    supports
}

pub(super) fn read_retained_span_excerpt(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    source_rev_id: mneme_core::RecordId,
    span: std::ops::Range<u64>,
) -> Result<(Option<String>, String), super::super::UiError> {
    let start = span.start;
    let end = span.end;
    let source_env = match workspace.current_record(source_rev_id) {
        Ok(Some(env)) => env,
        Ok(None) => return Ok((None, "source revision record is missing".to_owned())),
        Err(mneme_store::Failure::RetentionSuppressed { .. }) => {
            return Ok((
                None,
                "source revision was forgotten by retention".to_owned(),
            ));
        }
        Err(error) => return Err(error.into()),
    };
    if source_env.scope != *scope || source_env.kind != mneme_core::RecordKind::SourceRevision {
        return Err(super::super::UiError::Denied);
    }
    let source = mneme_memory::SourceView::parse(source_env)?;
    let (digest, byte_length) = match &source.content {
        mneme_core::SourceContent::Retained(retained)
            if source.availability == mneme_memory::SourceAvailability::Retained =>
        {
            (retained.digest(), retained.byte_length())
        }
        mneme_core::SourceContent::Retained(_) | mneme_core::SourceContent::Unavailable { .. } => {
            return Ok((
                None,
                format!("source availability: {:?}", source.availability),
            ));
        }
    };
    let clamped_end = end.min(byte_length);
    if start >= clamped_end || start >= byte_length {
        return Ok((None, "recorded byte span is out of bounds".to_owned()));
    }
    let slice_end = clamped_end.min(start.saturating_add(MAX_QUOTE_BYTES as u64));
    // The clamped span stays non-empty and never exceeds the retained bytes.
    debug_assert!(start < clamped_end);
    debug_assert!(slice_end <= clamped_end);
    let slice = workspace.verify_span_range(digest, start..slice_end)?;
    let text = String::from_utf8_lossy(&slice).into_owned();
    let note = if slice_end < clamped_end {
        "verbatim excerpt from retained source (truncated to 1024 bytes)".to_owned()
    } else {
        "verbatim excerpt from retained source".to_owned()
    };
    Ok((Some(text), note))
}

/// Validated decision intent shared by relation and proposal draft construction.
#[derive(Clone, Copy)]
pub(super) struct DecisionStamp<'a> {
    actor: &'a str,
    action_name: &'a str,
    status_symbol: &'a str,
}

pub(super) fn validate_edge_decision(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    request: &review::EdgeDecisionRequest,
) -> Result<(mneme_core::RecordEnvelope, String), super::super::UiError> {
    let current_meta = super::super::views::ViewMetadata::capture(workspace, scope)?;
    if current_meta.revision != request.base.revision
        || current_meta.generation != request.base.generation
    {
        return Err(super::super::UiError::Conflict(
            "graph revision or erasure generation changed; refresh before deciding".to_owned(),
        ));
    }

    let current = workspace
        .current_record(request.edge)?
        .ok_or(mneme_doc::DocumentError::Missing(request.edge))?;
    if current.scope != *scope || current.kind != mneme_core::RecordKind::Relation {
        return Err(super::super::UiError::Denied);
    }
    if current.revision_id != request.expected_revision {
        return Err(super::super::UiError::Conflict(
            "relation revision changed; inspect the latest edge before deciding".to_owned(),
        ));
    }
    let relation_type = current
        .payload
        .get("relation-type")
        .and_then(mneme_core::Value::as_symbol)
        .map(|sym| sym.as_str().to_owned())
        .unwrap_or_default();
    if classify_relation_status(&relation_type, &current.payload) != EdgeEpistemicStatus::Proposed {
        return Err(super::super::UiError::Conflict(
            "relation edge is no longer proposed".to_owned(),
        ));
    }
    // The validated decision targets the expected revision of a proposed edge.
    debug_assert_eq!(current.revision_id, request.expected_revision);
    debug_assert_eq!(
        classify_relation_status(&relation_type, &current.payload),
        EdgeEpistemicStatus::Proposed
    );
    Ok((current, relation_type))
}

pub(super) fn decision_stamp<'a>(
    request: &review::EdgeDecisionRequest,
    actor: &'a str,
) -> DecisionStamp<'a> {
    let (action_name, status_symbol) = request.decision.stamp();
    DecisionStamp {
        actor,
        action_name,
        status_symbol,
    }
}

pub(super) fn decision_payload(
    current: &mneme_core::RecordEnvelope,
    request: &review::EdgeDecisionRequest,
    stamp: &DecisionStamp<'_>,
) -> mneme_core::Payload {
    let mut props = current
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .cloned()
        .unwrap_or_default();
    props.remove(&mneme_core::Value::string("status"));
    props.insert(
        mneme_core::Value::symbol("status"),
        mneme_core::Value::symbol(stamp.status_symbol),
    );
    props.insert(
        mneme_core::Value::symbol("decided-by"),
        mneme_core::Value::string(stamp.actor.to_owned()),
    );
    if !request.rationale.trim().is_empty() {
        props.insert(
            mneme_core::Value::symbol("decision-rationale"),
            mneme_core::Value::string(request.rationale.trim().to_owned()),
        );
    }
    if request.decision == review::EdgeDecisionKind::Reject
        && let Some(blocker) = request
            .blocker_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        props.insert(
            mneme_core::Value::symbol("blocker-id"),
            mneme_core::Value::string(blocker.to_owned()),
        );
    }

    let mut next_payload = current.payload.clone();
    next_payload.insert(
        mneme_core::Symbol::from("properties"),
        mneme_core::Value::dictionary(props),
    );
    debug_assert_ne!(stamp.status_symbol, "proposed");
    // The next payload records the decision status on its properties.
    debug_assert!(
        next_payload
            .get("properties")
            .and_then(mneme_core::Value::as_dictionary)
            .is_some_and(|inserted| {
                inserted
                    .get(&mneme_core::Value::symbol("status"))
                    .and_then(mneme_core::Value::as_symbol)
                    .is_some_and(|status| status.as_str() == stamp.status_symbol)
            })
    );
    next_payload
}

pub(super) fn decision_draft(
    current: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
    request: &review::EdgeDecisionRequest,
    stamp: &DecisionStamp<'_>,
    payload: mneme_core::Payload,
) -> Result<mneme_store::RecordDraft, super::super::UiError> {
    let seed = format!(
        "edge-decision:{}:{}:{}:{}",
        stamp.action_name, request.edge, request.base.revision, stamp.actor
    );
    let next_revision = super::super::derived_revision_id(&seed)?;
    let draft = mneme_store::RecordDraft {
        schema_version: current.schema_version,
        kind: mneme_core::RecordKind::Relation,
        record_id: current.record_id,
        revision_id: next_revision,
        predecessor: Some(current.revision_id),
        scope: scope.clone(),
        payload,
    };
    Ok(draft)
}

pub(super) fn companion_proposal_drafts(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    request: &review::EdgeDecisionRequest,
    stamp: &DecisionStamp<'_>,
) -> Result<Vec<mneme_store::RecordDraft>, super::super::UiError> {
    let companion_proposals = collect_companion_proposals(workspace, scope, request.edge)?;
    let proposal_count = companion_proposals.len();
    let mut drafts = Vec::with_capacity(proposal_count);
    let decided_by_value = mneme_core::Value::string(stamp.actor.to_owned());
    let rationale_value = (!request.rationale.trim().is_empty())
        .then(|| mneme_core::Value::string(request.rationale.trim().to_owned()));
    let blocker_value = request
        .blocker_id
        .as_deref()
        .map(str::trim)
        .filter(|blocker| !blocker.is_empty())
        .map(|blocker| mneme_core::Value::string(blocker.to_owned()));
    for proposal in companion_proposals {
        let mut proposal_payload = proposal.payload.clone();
        proposal_payload.insert(
            mneme_core::Symbol::from("status"),
            mneme_core::Value::symbol(stamp.status_symbol),
        );
        proposal_payload.insert(
            mneme_core::Symbol::from("decided-by"),
            decided_by_value.clone(),
        );
        if let Some(rationale) = rationale_value.as_ref() {
            proposal_payload.insert(
                mneme_core::Symbol::from("decision-rationale"),
                rationale.clone(),
            );
        }
        if request.decision == review::EdgeDecisionKind::Reject
            && let Some(blocker) = blocker_value.as_ref()
        {
            proposal_payload.insert(mneme_core::Symbol::from("blocker-id"), blocker.clone());
        }
        let proposal_seed = format!(
            "proposal-decision:{}:{}:{}:{}",
            stamp.action_name, proposal.record_id, request.base.revision, stamp.actor
        );
        let proposal_next_rev = super::super::derived_revision_id(&proposal_seed)?;
        drafts.push(mneme_store::RecordDraft {
            schema_version: proposal.schema_version,
            kind: mneme_core::RecordKind::Proposal,
            record_id: proposal.record_id,
            revision_id: proposal_next_rev,
            predecessor: Some(proposal.revision_id),
            scope: scope.clone(),
            payload: proposal_payload,
        });
    }
    // Every companion proposal contributes exactly one successor draft.
    debug_assert_eq!(drafts.len(), proposal_count);
    debug_assert!(
        drafts
            .iter()
            .all(|draft| draft.kind == mneme_core::RecordKind::Proposal)
    );
    Ok(drafts)
}

pub(super) fn decision_status_message(
    request: &review::EdgeDecisionRequest,
    relation_type: &str,
) -> String {
    match request.decision {
        review::EdgeDecisionKind::Accept => {
            format!("Accepted relation {relation_type} ({})", request.edge)
        }
        review::EdgeDecisionKind::Reject => match request
            .blocker_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(blocker) => {
                format!(
                    "Rejected relation {relation_type} ({}) with blocker {blocker}",
                    request.edge
                )
            }
            None => format!("Rejected relation {relation_type} ({})", request.edge),
        },
    }
}

pub(super) fn decide_edge_in(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    actor: &str,
    request: &review::EdgeDecisionRequest,
) -> Result<review::EdgeDecisionOutcome, super::super::UiError> {
    let (current, relation_type) = validate_edge_decision(workspace, scope, request)?;
    let stamp = decision_stamp(request, actor);
    let payload = decision_payload(&current, request, &stamp);
    let mut drafts = vec![decision_draft(&current, scope, request, &stamp, payload)?];
    drafts.extend(companion_proposal_drafts(
        workspace, scope, request, &stamp,
    )?);
    // The batch starts with the relation revision being decided and contains
    // only relation/proposal successors.
    debug_assert!(
        drafts
            .first()
            .is_some_and(|draft| draft.record_id == request.edge)
    );
    debug_assert!(drafts.iter().all(|draft| {
        draft.kind == mneme_core::RecordKind::Relation
            || draft.kind == mneme_core::RecordKind::Proposal
    }));

    let outcome = workspace.commit(mneme_store::CommitCommand {
        base: request.base.revision,
        actor: actor.to_owned(),
        scope: scope.clone(),
        idempotency_key: format!(
            "ui-edge-{}-{}-{}",
            stamp.action_name, request.edge, request.base.revision
        ),
        records: drafts,
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;

    Ok(review::EdgeDecisionOutcome {
        revision: outcome.revision,
        generation: outcome.eligibility_generation,
        status_message: decision_status_message(request, &relation_type),
    })
}

pub(super) fn is_proposed_proposal(
    record: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) -> bool {
    if record.scope != *scope || record.kind != mneme_core::RecordKind::Proposal {
        return false;
    }
    let status = record
        .payload
        .get("status")
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str);
    status == Some("proposed")
}

pub(super) fn proposal_targets_relation(
    record: &mneme_core::RecordEnvelope,
    relation_id: mneme_core::RecordId,
) -> bool {
    let Some(candidate) = record.payload.get("candidate") else {
        return false;
    };
    match mneme_core::Reference::from_value(candidate, &mneme_core::Path::root()) {
        Ok(mneme_core::Reference::Local { target, .. }) => target == relation_id,
        Ok(_) | Err(_) => mneme_core::RecordId::from_value(candidate, &mneme_core::Path::root())
            .ok()
            .is_some_and(|target| target == relation_id),
    }
}

pub(super) fn collect_companion_proposals(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    relation_id: mneme_core::RecordId,
) -> Result<Vec<mneme_core::RecordEnvelope>, super::super::UiError> {
    let snapshot = workspace.snapshot()?;
    Ok(snapshot
        .records
        .into_iter()
        .filter(|record| {
            is_proposed_proposal(record, scope) && proposal_targets_relation(record, relation_id)
        })
        .collect())
}
