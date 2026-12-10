//! Candidate relation gathering, ranking, and community/cluster assignment.

use super::*;

/// Raw candidate relations and filter provenance gathered before ranking.
pub(super) struct CandidatePool {
    pub(super) available_types: std::collections::BTreeSet<String>,
    pub(super) raw_relations: Vec<mneme_store::RelationMetadata>,
    pub(super) matched_entity_ids: Option<std::collections::BTreeSet<mneme_core::RecordId>>,
    pub(super) candidate_entities_seen: u32,
}

/// Relations admitted for inspection plus endpoint degree ranking.
pub(super) struct RankedCandidates {
    pub(super) valid_meta: Vec<mneme_store::RelationMetadata>,
    pub(super) degree_map: std::collections::BTreeMap<mneme_core::RecordId, u32>,
    pub(super) candidate_relations_seen: u32,
    pub(super) omitted_non_entity_relations: u32,
    pub(super) rejected_relations_hidden: u32,
}

/// Mutable graph selection accumulated while admitting candidate edges.
pub(super) struct GraphSelection {
    pub(super) max_nodes: u32,
    pub(super) max_nodes_usize: usize,
    pub(super) max_edges_usize: usize,
    pub(super) available_types: std::collections::BTreeSet<String>,
    pub(super) nodes: std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    pub(super) edges: Vec<CandidateEdge>,
    pub(super) candidate_entities_seen: u32,
    pub(super) candidate_relations_seen: u32,
    pub(super) omitted_non_entity_relations: u32,
    pub(super) rejected_relations_hidden: u32,
    pub(super) node_limit_reached: bool,
    pub(super) edge_limit_reached: bool,
}

/// Read-only inputs shared by every candidate relation admission.
pub(super) struct CandidateAdmission<'a> {
    workspace: &'a mneme_store::Workspace,
    scope: &'a mneme_core::ScopeId,
    suppressions: &'a [mneme_store::RetentionSuppression],
    filter: &'a ParsedFilter,
    wanted_epistemic: EpistemicFilter,
}

pub(super) fn collect_candidate_relations(
    request: &SelectionRequest<'_>,
    max_nodes_usize: usize,
    max_edges: u32,
) -> Result<CandidatePool, super::super::UiError> {
    let SelectionRequest {
        workspace,
        scope,
        suppressions,
        query,
        filter,
        ..
    } = *request;
    let mut raw_relations = Vec::new();
    let mut matched_entity_ids = None;
    let mut candidate_entities_seen = 0_u32;

    let has_entity_filter = !filter.words.is_empty() || filter.entity_type.is_some();

    if has_entity_filter {
        let (matched, seen) =
            find_matching_entities(workspace, scope, suppressions, filter, max_nodes_usize)?;
        candidate_entities_seen = seen;
        let id_set: std::collections::BTreeSet<mneme_core::RecordId> =
            matched.iter().map(|entity| entity.record_id).collect();
        let mut dedup = std::collections::BTreeMap::new();
        let per_dir_cap = max_edges.min(OVERVIEW_RELATION_PAGE);
        // Filtered overviews retain both directions for every matched entity.
        // The single-page limit applies only to the unfiltered query.
        let per_entity_cap = usize::try_from(per_dir_cap.saturating_mul(2)).map_err(|_| {
            super::super::UiError::State(
                "incident relation limit exceeds platform range".to_owned(),
            )
        })?;
        let candidate_cap = id_set.len().saturating_mul(per_entity_cap);
        for entity_id in &id_set {
            for rel in query_incident_relations(
                workspace,
                scope,
                *entity_id,
                query.relation_type.as_deref(),
                per_dir_cap,
            )? {
                if dedup.len() >= candidate_cap {
                    return Err(super::super::UiError::State(
                        "incident relation scan exceeded its declared bound".to_owned(),
                    ));
                }
                dedup.insert(rel.record_id, rel);
            }
        }
        raw_relations.extend(dedup.into_values());
        matched_entity_ids = Some(id_set);
    } else {
        let page = workspace.query_relations(&mneme_store::RelationQuery {
            scope: Some(scope.clone()),
            relation_type: query.relation_type.clone(),
            from_id: None,
            to_id: None,
            after: None,
            limit: Some(OVERVIEW_RELATION_PAGE),
        })?;
        raw_relations.extend(page.items);
    }
    let available_types = raw_relations
        .iter()
        .map(|rel| rel.relation_type.clone())
        .collect();
    if let Some(matched) = &matched_entity_ids {
        debug_assert!(matched.len() <= max_nodes_usize);
    } else {
        debug_assert!(
            u32::try_from(raw_relations.len()).is_ok_and(|count| count <= OVERVIEW_RELATION_PAGE)
        );
    }
    Ok(CandidatePool {
        available_types,
        raw_relations,
        matched_entity_ids,
        candidate_entities_seen,
    })
}

pub(super) fn rank_candidates(
    request: &SelectionRequest<'_>,
    raw_relations: Vec<mneme_store::RelationMetadata>,
) -> RankedCandidates {
    let SelectionRequest {
        suppressions,
        filter,
        ..
    } = *request;
    let mut omitted_non_entity_relations = 0_u32;
    let mut candidate_relations_seen = 0_u32;

    // First rank candidate endpoint entities by incident relation degree in SQLite metadata
    // so we stay bounded before loading individual relation blobs.
    let mut degree_map: std::collections::BTreeMap<mneme_core::RecordId, u32> =
        std::collections::BTreeMap::new();
    let raw_count = raw_relations.len();
    let mut valid_meta = Vec::with_capacity(raw_relations.len());
    for rel in raw_relations {
        candidate_relations_seen = candidate_relations_seen.saturating_add(1);
        if !filter.matches_relation_type(&rel.relation_type) {
            continue;
        }
        let (Some(from), Some(to)) = (rel.from_id, rel.to_id) else {
            omitted_non_entity_relations = omitted_non_entity_relations.saturating_add(1);
            continue;
        };
        if is_forgotten(suppressions, rel.record_id)
            || is_forgotten(suppressions, from)
            || is_forgotten(suppressions, to)
        {
            continue;
        }
        *degree_map.entry(from).or_insert(0) = degree_map
            .get(&from)
            .copied()
            .unwrap_or(0)
            .saturating_add(1);
        *degree_map.entry(to).or_insert(0) =
            degree_map.get(&to).copied().unwrap_or(0).saturating_add(1);
        valid_meta.push(rel);
    }
    // Ranking only ever filters candidates, and every admitted relation keeps
    // both endpoints.
    debug_assert!(valid_meta.len() <= raw_count);
    debug_assert!(
        valid_meta
            .iter()
            .all(|rel| rel.from_id.is_some() && rel.to_id.is_some())
    );
    RankedCandidates {
        valid_meta,
        degree_map,
        candidate_relations_seen,
        omitted_non_entity_relations,
        rejected_relations_hidden: 0,
    }
}

/// Combined endpoint degree used to rank one candidate relation.
pub(super) fn candidate_degree(
    rel: &mneme_store::RelationMetadata,
    degree_map: &std::collections::BTreeMap<mneme_core::RecordId, u32>,
) -> u32 {
    degree_map
        .get(&rel.from_id.unwrap_or(rel.record_id))
        .copied()
        .unwrap_or(0)
        .saturating_add(
            degree_map
                .get(&rel.to_id.unwrap_or(rel.record_id))
                .copied()
                .unwrap_or(0),
        )
}

pub(super) fn order_candidates(
    query: &surface::ExplorerQuery,
    mut valid_meta: Vec<mneme_store::RelationMetadata>,
    degree_map: &std::collections::BTreeMap<mneme_core::RecordId, u32>,
) -> Vec<mneme_store::RelationMetadata> {
    let candidate_count = valid_meta.len();
    // Prioritize proposal-heavy relation types when in Proposals mode so
    // `lexically_similar` / `analogical_bridge` / `retest_candidate` surface first.
    if query.mode == surface::ExplorerMode::Proposals {
        valid_meta.sort_by(|left, right| {
            proposal_priority(&right.relation_type)
                .cmp(&proposal_priority(&left.relation_type))
                .then_with(|| left.record_id.to_hex().cmp(&right.record_id.to_hex()))
        });
        debug_assert!(valid_meta.windows(2).all(|pair| {
            proposal_priority(&pair[0].relation_type) >= proposal_priority(&pair[1].relation_type)
        }));
    } else {
        valid_meta.sort_by(|left, right| {
            candidate_degree(right, degree_map)
                .cmp(&candidate_degree(left, degree_map))
                .then_with(|| left.record_id.to_hex().cmp(&right.record_id.to_hex()))
        });
        debug_assert!(valid_meta.windows(2).all(|pair| {
            candidate_degree(&pair[0], degree_map) >= candidate_degree(&pair[1], degree_map)
        }));
    }
    // Ordering only permutes candidates; it never drops one.
    debug_assert_eq!(valid_meta.len(), candidate_count);
    valid_meta
}

pub(super) fn absorb_relations(
    request: &SelectionRequest<'_>,
    state: &mut GraphSelection,
    valid_meta: Vec<mneme_store::RelationMetadata>,
    wanted_epistemic: EpistemicFilter,
) -> Result<(), super::super::UiError> {
    let SelectionRequest {
        workspace,
        scope,
        suppressions,
        filter,
        ..
    } = *request;
    let admission = CandidateAdmission {
        workspace,
        scope,
        suppressions,
        filter,
        wanted_epistemic,
    };
    let mut inspected = 0_usize;

    for rel in valid_meta {
        if state.edges.len() >= state.max_edges_usize {
            state.edge_limit_reached = true;
            break;
        }
        if inspected >= MAX_PROPOSAL_INSPECTIONS {
            state.edge_limit_reached = true;
            break;
        }
        inspected = inspected.saturating_add(1);
        absorb_candidate(state, &admission, rel)?;
    }
    // Admission stops at the inspection budget and the edge cap.
    debug_assert!(inspected <= MAX_PROPOSAL_INSPECTIONS);
    debug_assert!(state.edges.len() <= state.max_edges_usize);
    Ok(())
}

pub(super) fn absorb_candidate(
    state: &mut GraphSelection,
    admission: &CandidateAdmission<'_>,
    rel: mneme_store::RelationMetadata,
) -> Result<(), super::super::UiError> {
    let Some(cand) = load_relation_candidate(
        admission.workspace,
        admission.scope,
        admission.suppressions,
        rel,
    )?
    else {
        state.omitted_non_entity_relations = state.omitted_non_entity_relations.saturating_add(1);
        return Ok(());
    };
    if cand.status == EdgeEpistemicStatus::Rejected
        && admission.wanted_epistemic != EpistemicFilter::IncludeRejected
        && admission.filter.status != Some(EdgeEpistemicStatus::Rejected)
    {
        state.rejected_relations_hidden = state.rejected_relations_hidden.saturating_add(1);
    }
    if !admission
        .filter
        .admits_status(cand.status, admission.wanted_epistemic)
    {
        return Ok(());
    }

    let need_from = usize::from(!state.nodes.contains_key(&cand.from));
    let need_to = usize::from(cand.to != cand.from && !state.nodes.contains_key(&cand.to));
    if state
        .nodes
        .len()
        .saturating_add(need_from)
        .saturating_add(need_to)
        > state.max_nodes_usize
    {
        state.node_limit_reached = true;
        if !(state.nodes.contains_key(&cand.from) && state.nodes.contains_key(&cand.to)) {
            return Ok(());
        }
    }

    if !absorb_endpoint(state, admission, cand.from)?
        || !absorb_endpoint(state, admission, cand.to)?
    {
        return Ok(());
    }
    // An admitted edge has both endpoints in the node map and respects the cap.
    debug_assert!(state.nodes.contains_key(&cand.from));
    debug_assert!(state.nodes.contains_key(&cand.to));
    debug_assert!(state.nodes.len() <= state.max_nodes_usize);
    state.edges.push(cand);
    Ok(())
}

pub(super) fn absorb_endpoint(
    state: &mut GraphSelection,
    admission: &CandidateAdmission<'_>,
    entity_id: mneme_core::RecordId,
) -> Result<bool, super::super::UiError> {
    if let std::collections::btree_map::Entry::Vacant(entry) = state.nodes.entry(entity_id) {
        let Some(meta) = load_entity_metadata(
            admission.workspace,
            admission.scope,
            admission.suppressions,
            entity_id,
        )?
        else {
            state.omitted_non_entity_relations =
                state.omitted_non_entity_relations.saturating_add(1);
            return Ok(false);
        };
        entry.insert(meta);
    }
    Ok(true)
}

pub(super) fn fill_isolated_entities(
    request: &SelectionRequest<'_>,
    state: &mut GraphSelection,
    matched_entity_ids: Option<std::collections::BTreeSet<mneme_core::RecordId>>,
) -> Result<(), super::super::UiError> {
    let SelectionRequest {
        workspace,
        scope,
        suppressions,
        query,
        filter,
        ..
    } = *request;

    // If a search filter matched isolated entities with no admitted edges,
    // still surface those entities up to `max_nodes` so search stays useful.
    if let Some(matched) = matched_entity_ids {
        debug_assert!(matched.len() <= state.max_nodes_usize);
        for entity_id in matched {
            if state.nodes.len() >= state.max_nodes_usize {
                state.node_limit_reached = true;
                break;
            }
            if !state.nodes.contains_key(&entity_id)
                && let Some(meta) = load_entity_metadata(workspace, scope, suppressions, entity_id)?
            {
                state.nodes.insert(entity_id, meta);
            }
        }
    } else if state.nodes.is_empty() && query.mode == surface::ExplorerMode::Clusters {
        // Vault has entities but no edges yet: show bounded first page of entities.
        let (found, seen) = find_matching_entities(
            workspace,
            scope,
            suppressions,
            filter,
            state.max_nodes_usize,
        )?;
        state.candidate_entities_seen = seen;
        if seen > state.max_nodes {
            state.node_limit_reached = true;
        }
        debug_assert!(found.len() <= state.max_nodes_usize);
        for meta in found {
            state.nodes.insert(meta.record_id, meta);
        }
    }
    debug_assert!(state.nodes.len() <= state.max_nodes_usize);
    Ok(())
}

impl GraphSelection {
    pub(super) fn into_selection(mut self, center: Option<mneme_core::RecordId>) -> WalkSelection {
        let depths: std::collections::BTreeMap<mneme_core::RecordId, u32> =
            self.nodes.keys().map(|id| (*id, 0_u32)).collect();
        // Every selected node carries one depth, and an unbounded selection
        // respects the node cap.
        debug_assert_eq!(depths.len(), self.nodes.len());
        if !self.node_limit_reached {
            debug_assert!(self.nodes.len() <= self.max_nodes_usize);
        }
        if self.candidate_entities_seen == 0 {
            self.candidate_entities_seen = self
                .nodes
                .keys()
                .fold(0_u32, |count, _| count.saturating_add(1));
        }
        WalkSelection {
            nodes: self.nodes,
            depths,
            edges: self.edges,
            available_types: self.available_types,
            center,
            coverage: surface::ExplorerCoverage {
                node_limit_reached: self.node_limit_reached,
                edge_limit_reached: self.edge_limit_reached,
                depth_limit_reached: false,
                candidate_entities_seen: self.candidate_entities_seen,
                candidate_relations_seen: self.candidate_relations_seen,
                omitted_non_entity_relations: self.omitted_non_entity_relations,
                rejected_relations_hidden: self.rejected_relations_hidden,
            },
        }
    }
}

pub(super) fn select_clusters_or_proposals(
    request: &SelectionRequest<'_>,
) -> Result<WalkSelection, super::super::UiError> {
    let SelectionRequest { query, bounds, .. } = *request;
    let GraphBounds {
        max_nodes,
        max_edges,
        ..
    } = bounds;
    let max_nodes_usize = usize::try_from(max_nodes).map_err(|_| {
        super::super::UiError::State("node cap exceeds addressable range".to_owned())
    })?;
    let max_edges_usize = usize::try_from(max_edges).map_err(|_| {
        super::super::UiError::State("edge cap exceeds addressable range".to_owned())
    })?;

    let pool = collect_candidate_relations(request, max_nodes_usize, max_edges)?;
    let ranked = rank_candidates(request, pool.raw_relations);
    let valid_meta = order_candidates(query, ranked.valid_meta, &ranked.degree_map);
    let wanted_epistemic = if query.mode == surface::ExplorerMode::Proposals {
        EpistemicFilter::ProposedOnly
    } else {
        query.epistemic
    };

    let mut state = GraphSelection {
        max_nodes,
        max_nodes_usize,
        max_edges_usize,
        available_types: pool.available_types,
        nodes: std::collections::BTreeMap::new(),
        edges: Vec::with_capacity(max_edges_usize),
        candidate_entities_seen: pool.candidate_entities_seen,
        candidate_relations_seen: ranked.candidate_relations_seen,
        omitted_non_entity_relations: ranked.omitted_non_entity_relations,
        rejected_relations_hidden: ranked.rejected_relations_hidden,
        node_limit_reached: false,
        edge_limit_reached: false,
    };
    absorb_relations(request, &mut state, valid_meta, wanted_epistemic)?;
    fill_isolated_entities(request, &mut state, pool.matched_entity_ids)?;
    // The returned selection always respects the clamped caps.
    debug_assert!(state.edges.len() <= state.max_edges_usize);
    debug_assert!(state.nodes.len() <= state.max_nodes_usize);
    Ok(state.into_selection(query.center))
}

pub(super) fn proposal_priority(relation_type: &str) -> u8 {
    match relation_type {
        "analogical_bridge" | "retest_candidate" | "unblocked_retest_candidate" => 3,
        "lexically_similar" => 2,
        _ => 1,
    }
}

/// Maximum characters taken from an anchor entity label for a cluster name.
pub(super) const ANCHOR_LABEL_CHARS: usize = 18;
pub(super) const DENSITY_NUMERATOR_FACTOR: f64 = 2.0;

/// Cluster assignment across grouping modes with deterministic cluster names.
pub(super) fn assign_clusters(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    edges: &[CandidateEdge],
    grouping: ExplorerGrouping,
    epistemic: EpistemicFilter,
    leiden_resolution: super::super::leiden::types::CpmResolution,
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    match grouping {
        ExplorerGrouping::EntityType => assign_by_entity_type(nodes),
        ExplorerGrouping::RelationKind => assign_by_relation_kind(nodes, edges),
        ExplorerGrouping::Community => {
            assign_by_community(nodes, edges, epistemic, leiden_resolution)
        }
        ExplorerGrouping::Component => assign_by_component(nodes, edges),
    }
}

pub(super) fn assign_by_entity_type(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    nodes
        .iter()
        .map(|(id, meta)| (*id, meta.entity_type.clone()))
        .collect()
}

pub(super) fn assign_by_relation_kind(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    edges: &[CandidateEdge],
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    let mut counts: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeMap<&str, u32>,
    > = std::collections::BTreeMap::new();
    for edge in edges {
        counts
            .entry(edge.from)
            .or_default()
            .entry(edge.meta.relation_type.as_str())
            .and_modify(|count| *count = count.saturating_add(1))
            .or_insert(1);
        counts
            .entry(edge.to)
            .or_default()
            .entry(edge.meta.relation_type.as_str())
            .and_modify(|count| *count = count.saturating_add(1))
            .or_insert(1);
    }
    let assignments: std::collections::BTreeMap<mneme_core::RecordId, String> = nodes
        .keys()
        .map(|id| {
            let dominant = counts
                .get(id)
                .and_then(|map| {
                    map.iter()
                        .max_by(|(k1, v1), (k2, v2)| v1.cmp(v2).then_with(|| k2.cmp(k1)))
                        .map(|(kind, _)| (*kind).to_owned())
                })
                .unwrap_or_else(|| "isolated".to_owned());
            (*id, dominant)
        })
        .collect();
    // Every node is assigned once and every label is an observed relation kind
    // or the explicit isolated bucket.
    debug_assert_eq!(assignments.len(), nodes.len());
    debug_assert!(assignments.values().all(|label| {
        label == "isolated"
            || edges
                .iter()
                .any(|edge| edge.meta.relation_type.as_str() == label.as_str())
    }));
    assignments
}

pub(super) fn assign_by_community(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    edges: &[CandidateEdge],
    epistemic: EpistemicFilter,
    leiden_resolution: super::super::leiden::types::CpmResolution,
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    let ids: Vec<mneme_core::RecordId> = nodes.keys().copied().collect();
    let mut weighted_degree: std::collections::BTreeMap<mneme_core::RecordId, u32> =
        std::collections::BTreeMap::new();
    let leiden_edges: Vec<super::super::leiden::types::WeightedEdge> = edges
        .iter()
        .filter_map(|edge| {
            let weight = super::super::leiden::epistemic_edge_weight(edge.status, epistemic);
            if weight <= 0.0 {
                return None;
            }
            weighted_degree
                .entry(edge.from)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
            weighted_degree
                .entry(edge.to)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
            Some(super::super::leiden::types::WeightedEdge {
                from: edge.from,
                to: edge.to,
                weight,
            })
        })
        .collect();
    let result = super::super::leiden::detect_communities(&ids, &leiden_edges, leiden_resolution);
    // Communities are non-empty and partition the requested node set.
    debug_assert!(result.communities.iter().all(|members| !members.is_empty()));
    debug_assert_eq!(
        result.communities.iter().map(Vec::len).sum::<usize>(),
        ids.len()
    );
    let assignments: std::collections::BTreeMap<mneme_core::RecordId, String> = result
        .communities
        .into_iter()
        .enumerate()
        .flat_map(|(cluster_idx, members)| {
            let anchor_id = members
                .iter()
                .copied()
                .max_by(|a, b| {
                    let deg_a = weighted_degree.get(a).copied().unwrap_or(0);
                    let deg_b = weighted_degree.get(b).copied().unwrap_or(0);
                    deg_a.cmp(&deg_b).then_with(|| b.cmp(a))
                })
                .unwrap_or(members[0]);
            let anchor_label = nodes
                .get(&anchor_id)
                .map_or("cluster", |m| m.label.as_str());
            let short_anchor: String = anchor_label.chars().take(ANCHOR_LABEL_CHARS).collect();
            let name = format!("C{}: {}", cluster_idx.saturating_add(1), short_anchor);
            members
                .into_iter()
                .map(move |member| (member, name.clone()))
        })
        .collect();
    assignments
}

pub(super) fn assign_by_component(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    edges: &[CandidateEdge],
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    let ids: Vec<mneme_core::RecordId> = nodes.keys().copied().collect();
    let index_of: std::collections::BTreeMap<mneme_core::RecordId, usize> =
        ids.iter().enumerate().map(|(idx, id)| (*id, idx)).collect();
    let mut parent: Vec<usize> = (0..ids.len()).collect();
    let mut degrees: Vec<u32> = vec![0; ids.len()];

    for edge in edges {
        if let (Some(&a), Some(&b)) = (index_of.get(&edge.from), index_of.get(&edge.to)) {
            degrees[a] = degrees[a].saturating_add(1);
            degrees[b] = degrees[b].saturating_add(1);
            union(&mut parent, (a, b));
        }
    }

    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> =
        std::collections::BTreeMap::new();
    for idx in 0..ids.len() {
        let root = find(&mut parent, idx);
        groups.entry(root).or_default().push(idx);
    }

    let mut ordered_groups: Vec<Vec<usize>> = groups.into_values().collect();
    ordered_groups.sort_by(|a, b| {
        b.len()
            .cmp(&a.len())
            .then_with(|| ids[a[0]].to_hex().cmp(&ids[b[0]].to_hex()))
    });
    // Union-find groups are non-empty and cover every node exactly once.
    debug_assert_eq!(
        ordered_groups.iter().map(Vec::len).sum::<usize>(),
        ids.len()
    );
    debug_assert!(ordered_groups.iter().all(|members| !members.is_empty()));

    let ids_ref = &ids;
    let assignments: std::collections::BTreeMap<mneme_core::RecordId, String> = ordered_groups
        .into_iter()
        .enumerate()
        .flat_map(|(cluster_idx, members)| {
            let anchor_idx = members
                .iter()
                .copied()
                .max_by(|&a, &b| {
                    degrees[a]
                        .cmp(&degrees[b])
                        .then_with(|| ids[b].to_hex().cmp(&ids[a].to_hex()))
                })
                .unwrap_or(members[0]);
            let anchor_label = nodes
                .get(&ids[anchor_idx])
                .map_or("cluster", |m| m.label.as_str());
            let short_anchor: String = anchor_label.chars().take(ANCHOR_LABEL_CHARS).collect();
            let name = format!("C{}: {}", cluster_idx.saturating_add(1), short_anchor);
            members
                .into_iter()
                .map(move |member| (ids_ref[member], name.clone()))
        })
        .collect();
    assignments
}

pub(super) fn find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        let p = parent[x];
        parent[x] = parent[p];
        x = p;
    }
    x
}

pub(super) fn union(parent: &mut [usize], pair: (usize, usize)) {
    let (a, b) = pair;
    let ra = find(parent, a);
    let rb = find(parent, b);
    if ra != rb {
        if ra < rb {
            parent[rb] = ra;
        } else {
            parent[ra] = rb;
        }
    }
}

pub(super) fn edge_degrees(
    edges: &[CandidateEdge],
) -> (
    std::collections::BTreeMap<mneme_core::RecordId, u32>,
    std::collections::BTreeMap<mneme_core::RecordId, u32>,
) {
    let mut degree = std::collections::BTreeMap::<_, u32>::new();
    let mut proposed_degree = std::collections::BTreeMap::<_, u32>::new();
    for edge in edges {
        degree
            .entry(edge.from)
            .and_modify(|count| *count = count.saturating_add(1))
            .or_insert(1);
        degree
            .entry(edge.to)
            .and_modify(|count| *count = count.saturating_add(1))
            .or_insert(1);
        if edge.status == EdgeEpistemicStatus::Proposed {
            proposed_degree
                .entry(edge.from)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
            proposed_degree
                .entry(edge.to)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
        }
    }
    // An undirected degree tally counts every edge once at each endpoint.
    debug_assert!(
        usize::try_from(
            degree
                .values()
                .fold(0_u32, |acc, count| acc.saturating_add(*count))
        )
        .is_ok_and(|total| total == edges.len().saturating_mul(2))
    );
    debug_assert!(
        usize::try_from(
            proposed_degree
                .values()
                .fold(0_u32, |acc, count| acc.saturating_add(*count))
        )
        .is_ok_and(|total| {
            total
                == edges
                    .iter()
                    .filter(|edge| edge.status == EdgeEpistemicStatus::Proposed)
                    .count()
                    .saturating_mul(2)
        })
    );
    (degree, proposed_degree)
}

pub(super) fn order_node_ids(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    center: Option<mneme_core::RecordId>,
    degree: &std::collections::BTreeMap<mneme_core::RecordId, u32>,
) -> Vec<mneme_core::RecordId> {
    // Order nodes deterministically: center first (if any), then highest degree, then RecordId hex.
    let mut ordered_ids: Vec<mneme_core::RecordId> = nodes.keys().copied().collect();
    ordered_ids.sort_by(|a, b| {
        let is_a_center = center == Some(*a);
        let is_b_center = center == Some(*b);
        is_b_center
            .cmp(&is_a_center)
            .then_with(|| {
                degree
                    .get(b)
                    .copied()
                    .unwrap_or(0)
                    .cmp(&degree.get(a).copied().unwrap_or(0))
            })
            .then_with(|| a.to_hex().cmp(&b.to_hex()))
    });
    ordered_ids
}

pub(super) fn node_index(
    ordered_ids: &[mneme_core::RecordId],
) -> Result<std::collections::BTreeMap<mneme_core::RecordId, u32>, super::super::UiError> {
    ordered_ids
        .iter()
        .enumerate()
        .map(|(idx, id)| Ok((*id, u32::try_from(idx)?)))
        .collect::<Result<std::collections::BTreeMap<_, _>, std::num::TryFromIntError>>()
        .map_err(|_| super::super::UiError::State("node index overflow".to_owned()))
}

pub(super) fn materialize_edges(
    candidates: Vec<CandidateEdge>,
    index_of: &std::collections::BTreeMap<mneme_core::RecordId, u32>,
    overlay: Option<&coverage::OverlayIndex>,
) -> Vec<surface::ExplorerEdge> {
    let candidate_count = candidates.len();
    let mut edges = Vec::with_capacity(candidates.len());
    for cand in candidates {
        let (Some(&from_index), Some(&to_index)) =
            (index_of.get(&cand.from), index_of.get(&cand.to))
        else {
            continue;
        };
        let is_anchor_edge = overlay.is_some_and(|ctx| {
            ctx.is_anchor_edge(cand.from, cand.to, &cand.meta.relation_type, cand.status)
        });
        edges.push(surface::ExplorerEdge {
            projection: super::super::views::entities::ProjectionId(format!(
                "edge.{}",
                cand.meta.record_id
            )),
            canonical: cand.meta.record_id,
            revision: cand.meta.revision_id,
            from: cand.from,
            to: cand.to,
            from_index,
            to_index,
            relation_type: cand.meta.relation_type,
            status: cand.status,
            summary: cand.summary,
            is_anchor_edge,
        });
    }
    edges.sort_by_key(|edge| edge.canonical.to_hex());
    // Materialization only drops edges with unmapped endpoints and keeps
    // canonical record ordering.
    debug_assert!(edges.len() <= candidate_count);
    debug_assert!(
        edges
            .windows(2)
            .all(|pair| pair[0].canonical.to_hex() <= pair[1].canonical.to_hex())
    );
    edges
}

pub(super) fn finalize_graph(
    metadata: super::super::views::ViewMetadata,
    query: &surface::ExplorerQuery,
    bounds: GraphBounds,
    selection: WalkSelection,
    cluster_map: &std::collections::BTreeMap<mneme_core::RecordId, String>,
    overlay: Option<coverage::OverlayIndex>,
) -> Result<surface::ExplorerGraph, super::super::UiError> {
    let GraphBounds {
        max_nodes,
        max_edges,
        max_depth,
    } = bounds;
    let (degree, proposed_degree) = edge_degrees(&selection.edges);
    let ordered_ids = order_node_ids(&selection.nodes, selection.center, &degree);
    let index_of = node_index(&ordered_ids)?;
    let edges = materialize_edges(selection.edges, &index_of, overlay.as_ref());

    let node_clusters: Vec<String> = ordered_ids
        .iter()
        .map(|id| {
            cluster_map
                .get(id)
                .cloned()
                .unwrap_or_else(|| "unclustered".to_owned())
        })
        .collect();

    let positions = layout_graph(ordered_ids.len(), &node_clusters, &edges);

    let mut nodes = Vec::with_capacity(ordered_ids.len());
    for ((id, cluster), (x, y)) in ordered_ids.iter().zip(node_clusters.iter()).zip(positions) {
        let meta = &selection.nodes[id];
        let coverage_role = overlay.as_ref().map(|ctx| ctx.classify_node(*id));
        nodes.push(surface::ExplorerNode {
            projection: super::super::views::entities::ProjectionId(format!("node.{id}")),
            canonical: *id,
            revision: meta.revision_id,
            entity_type: meta.entity_type.clone(),
            label: meta.label.clone(),
            external_id: meta.external_id.clone(),
            cluster: cluster.clone(),
            depth: selection.depths.get(id).copied().unwrap_or(0),
            degree: degree.get(id).copied().unwrap_or(0),
            proposed_degree: proposed_degree.get(id).copied().unwrap_or(0),
            x,
            y,
            coverage_role,
        });
    }

    // Every ordered node is emitted once and every edge index resolves inside
    // the node list.
    debug_assert_eq!(nodes.len(), ordered_ids.len());
    debug_assert!(edges.iter().all(|edge| {
        usize::try_from(edge.from_index).is_ok_and(|idx| idx < nodes.len())
            && usize::try_from(edge.to_index).is_ok_and(|idx| idx < nodes.len())
    }));
    let clusters = summarize_clusters(&nodes, &edges, query.epistemic);

    Ok(surface::ExplorerGraph {
        metadata,
        mode: query.mode,
        center: selection.center,
        nodes,
        edges,
        clusters,
        available_relation_types: selection.available_types.into_iter().collect(),
        max_nodes,
        max_edges,
        max_depth,
        coverage: selection.coverage,
        coverage_overlay: overlay.map(coverage::OverlayIndex::into_summary),
    })
}
