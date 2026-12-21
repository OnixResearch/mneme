//! Deterministic MIT MeMo (`#86`) reflection & multi-turn interrogation
//! comparator adapter.
//!
//! Runs a deterministic 5-step reflection synthesis pass over scoped external
//! memory followed by a 3-stage multi-turn sub-query interrogation protocol,
//! comparing multi-turn retrieval against a single-shot lexical baseline.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    Comparator, ComparatorAdapterError, ComparatorMetric, DESCRIPTORS, Descriptor, ExecutedBinding,
    Ratio, build_executed_comparator, hash_adapter_field, is_digest, overlap_with_text, per_mille,
    tokenize_terms, usize_to_adapter_u64, validate_scope_label,
};

/// Index of the registered `"MIT MeMo"` entry in [`DESCRIPTORS`].
pub const MEMO_DESCRIPTOR_INDEX: usize = 8;
/// Immutable adapter name for the in-crate MIT MeMo comparator (`#86`).
pub const MEMO_ADAPTER_ID: &str = "mit-memo";
/// Immutable runtime name for the in-crate MIT MeMo evaluator (`#86`).
pub const MEMO_RUNTIME_ID: &str = "mneme-eval-memo";

/// Fixed count of deterministic reflection synthesis steps in MIT MeMo.
pub const REFLECTION_STEP_COUNT: u64 = 5;
/// Fixed count of deterministic multi-turn interrogation stages in MIT MeMo.
pub const INTERROGATION_STAGE_COUNT: u64 = 3;

const HARD_MAX_MEMORIES: u32 = 4_096;
const HARD_MAX_PROBES: u32 = 512;
const HARD_MAX_TOP_K: u32 = 32;
const HARD_MAX_SUB_QUERIES: u32 = 16;
const MIN_REFLECTION_BYTES: u64 = 128;
const HARD_MAX_REFLECTION_BYTES: u64 = 65_536;

/// Finite resource bounds for [`MeMoReflectionAdapter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeMoConfig {
    pub max_memories: u32,
    pub max_probes: u32,
    pub top_k_per_stage: u32,
    pub max_sub_queries: u32,
    pub max_reflection_bytes: u64,
}

impl Default for MeMoConfig {
    fn default() -> Self {
        Self {
            max_memories: 512,
            max_probes: 64,
            top_k_per_stage: 3,
            max_sub_queries: 4,
            max_reflection_bytes: 8_192,
        }
    }
}

impl MeMoConfig {
    /// Validate that all MIT MeMo protocol limits are positive and finite.
    pub fn validate(&self) -> Result<(), ComparatorAdapterError> {
        if self.max_memories == 0 || self.max_memories > HARD_MAX_MEMORIES {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_memories {} must be in 1..={HARD_MAX_MEMORIES}",
                self.max_memories
            )));
        }
        if self.max_probes == 0 || self.max_probes > HARD_MAX_PROBES {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_probes {} must be in 1..={HARD_MAX_PROBES}",
                self.max_probes
            )));
        }
        if self.top_k_per_stage == 0 || self.top_k_per_stage > HARD_MAX_TOP_K {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "top_k_per_stage {} must be in 1..={HARD_MAX_TOP_K}",
                self.top_k_per_stage
            )));
        }
        if self.max_sub_queries == 0 || self.max_sub_queries > HARD_MAX_SUB_QUERIES {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_sub_queries {} must be in 1..={HARD_MAX_SUB_QUERIES}",
                self.max_sub_queries
            )));
        }
        if self.max_reflection_bytes < MIN_REFLECTION_BYTES
            || self.max_reflection_bytes > HARD_MAX_REFLECTION_BYTES
        {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_reflection_bytes {} must be in {MIN_REFLECTION_BYTES}..={HARD_MAX_REFLECTION_BYTES}",
                self.max_reflection_bytes
            )));
        }
        debug_assert!(self.top_k_per_stage <= HARD_MAX_TOP_K);
        debug_assert!(self.max_reflection_bytes <= HARD_MAX_REFLECTION_BYTES);
        Ok(())
    }
}

/// The five ordered reflection synthesis steps of MIT MeMo (`#86`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReflectionStep {
    ClusterByEntity,
    ExtractCandidatePatterns,
    DetectContradictions,
    SynthesizeReflections,
    VerifyProvenance,
}

/// The three ordered multi-turn interrogation stages of MIT MeMo (`#86`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterrogationStage {
    InitialBroadRecall,
    BridgeSubQuery,
    FocusedVerification,
}

/// One external memory record supplied to [`MeMoReflectionAdapter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeMoMemoryRecord {
    pub id: String,
    pub scope: String,
    pub entity: String,
    pub attribute: String,
    pub value: String,
    pub text: String,
    pub revision: u64,
}

/// One interrogation probe comparing single-shot recall vs MIT MeMo multi-turn
/// sub-query interrogation over reflected memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeMoInterrogationProbe {
    pub probe_id: String,
    pub scope: String,
    pub query: String,
    pub expected_memory_ids: Vec<String>,
}

/// One provenance-grounded reflection synthesized during the 5-step pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeMoReflectionNote {
    pub entity: String,
    pub bridge_targets: Vec<String>,
    pub source_ids: Vec<String>,
    pub summary: String,
    pub contradiction_count: u64,
}

/// Structured trace and verified receipt of one MIT MeMo protocol run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeMoProtocolTrace {
    pub reflection_steps_completed: Vec<ReflectionStep>,
    pub reflections: Vec<MeMoReflectionNote>,
    pub contradictions_flagged: u64,
    pub interrogation_stages_completed: Vec<InterrogationStage>,
    pub sub_queries_issued: u64,
    pub single_shot_hits: u64,
    pub multi_turn_hits: u64,
    pub comparator: Comparator,
}

/// Deterministic pure-Rust MIT MeMo comparator adapter (`#86`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeMoReflectionAdapter {
    config: MeMoConfig,
}

impl MeMoReflectionAdapter {
    /// Construct a validated MIT MeMo adapter from `config`.
    pub fn new(config: MeMoConfig) -> Result<Self, ComparatorAdapterError> {
        config.validate()?;
        Ok(Self { config })
    }

    /// Construct a MIT MeMo adapter with default finite bounds.
    pub fn with_defaults() -> Self {
        Self {
            config: MeMoConfig::default(),
        }
    }

    /// The registered `"MIT MeMo"` descriptor this adapter fulfills.
    pub const fn descriptor() -> Descriptor {
        DESCRIPTORS[MEMO_DESCRIPTOR_INDEX]
    }

    /// Immutable SemVer pin (`mit-memo@MAJOR.MINOR.PATCH`).
    pub fn adapter_version() -> String {
        format!("{MEMO_ADAPTER_ID}@{}", env!("CARGO_PKG_VERSION"))
    }

    /// Immutable engine-revision pin for this evaluator.
    pub fn runtime_version() -> String {
        format!("{MEMO_RUNTIME_ID}@{}", mneme_build_info::engine_rev())
    }

    /// Execute the 5-step reflection synthesis and 3-stage multi-turn
    /// interrogation protocol and return the receipt-bound [`Comparator`].
    pub fn evaluate(
        &self,
        allowed_scope: &str,
        memories: &[MeMoMemoryRecord],
        probes: &[MeMoInterrogationProbe],
    ) -> Result<Comparator, ComparatorAdapterError> {
        Ok(self
            .run_protocol(allowed_scope, memories, probes)?
            .comparator)
    }

    /// Execute the full MIT MeMo protocol and return both the structured trace
    /// and the receipt-bound [`Comparator`].
    pub fn run_protocol(
        &self,
        allowed_scope: &str,
        memories: &[MeMoMemoryRecord],
        probes: &[MeMoInterrogationProbe],
    ) -> Result<MeMoProtocolTrace, ComparatorAdapterError> {
        self.config.validate()?;
        validate_scope_label(allowed_scope)?;
        check_memo_budgets(self.config, memories, probes)?;
        verify_memo_probe_scopes(allowed_scope, probes)?;

        let scoped = partition_scoped_memories(allowed_scope, memories);
        let synthesis = run_five_step_reflection(&scoped.in_scope, self.config)?;
        let interrogation = run_three_stage_interrogation(
            &scoped.in_scope,
            &synthesis.reflections,
            probes,
            self.config,
        )?;
        let dataset_digest = memo_dataset_digest(allowed_scope, memories, probes)?;
        let metrics = memo_metrics(&scoped, &synthesis, &interrogation)?;
        let comparator = build_executed_comparator(ExecutedBinding {
            descriptor: Self::descriptor(),
            adapter_version: Self::adapter_version(),
            runtime_version: Self::runtime_version(),
            dataset_digest,
            metrics,
        })?;

        debug_assert_eq!(
            usize_to_adapter_u64(synthesis.steps.len())?,
            REFLECTION_STEP_COUNT
        );
        debug_assert_eq!(
            usize_to_adapter_u64(interrogation.stages.len())?,
            INTERROGATION_STAGE_COUNT
        );
        Ok(MeMoProtocolTrace {
            reflection_steps_completed: synthesis.steps,
            reflections: synthesis.reflections,
            contradictions_flagged: synthesis.contradictions_flagged,
            interrogation_stages_completed: interrogation.stages,
            sub_queries_issued: interrogation.sub_queries_issued,
            single_shot_hits: interrogation.single_shot_hits,
            multi_turn_hits: interrogation.multi_turn_hits,
            comparator,
        })
    }
}

struct ScopedMemories<'a> {
    in_scope: Vec<&'a MeMoMemoryRecord>,
    foreign_scope_isolated: u64,
}

struct ReflectionSynthesis {
    steps: Vec<ReflectionStep>,
    reflections: Vec<MeMoReflectionNote>,
    contradictions_flagged: u64,
    reflection_bytes: u64,
}

struct InterrogationTally {
    stages: Vec<InterrogationStage>,
    probes_evaluated: u64,
    single_shot_hits: u64,
    multi_turn_hits: u64,
    sub_queries_issued: u64,
}

fn check_memo_budgets(
    config: MeMoConfig,
    memories: &[MeMoMemoryRecord],
    probes: &[MeMoInterrogationProbe],
) -> Result<(), ComparatorAdapterError> {
    if usize_to_adapter_u64(memories.len())? > u64::from(config.max_memories) {
        return Err(ComparatorAdapterError::BudgetExceeded(format!(
            "memory count {} exceeds max_memories {}",
            memories.len(),
            config.max_memories
        )));
    }
    if usize_to_adapter_u64(probes.len())? > u64::from(config.max_probes) {
        return Err(ComparatorAdapterError::BudgetExceeded(format!(
            "probe count {} exceeds max_probes {}",
            probes.len(),
            config.max_probes
        )));
    }
    Ok(())
}

fn verify_memo_probe_scopes(
    allowed_scope: &str,
    probes: &[MeMoInterrogationProbe],
) -> Result<(), ComparatorAdapterError> {
    for probe in probes {
        if probe.scope != allowed_scope {
            return Err(ComparatorAdapterError::ScopeViolation(format!(
                "probe {} scope {:?} crosses allowed scope {:?}",
                probe.probe_id, probe.scope, allowed_scope
            )));
        }
    }
    Ok(())
}

fn partition_scoped_memories<'a>(
    allowed_scope: &str,
    memories: &'a [MeMoMemoryRecord],
) -> ScopedMemories<'a> {
    let mut in_scope = Vec::with_capacity(memories.len());
    let mut foreign_scope_isolated = 0_u64;
    for mem in memories {
        if mem.scope == allowed_scope {
            in_scope.push(mem);
        } else {
            foreign_scope_isolated = foreign_scope_isolated.saturating_add(1);
        }
    }
    ScopedMemories {
        in_scope,
        foreign_scope_isolated,
    }
}

/// Deterministic 5-step reflection synthesis over in-scope memory records.
fn run_five_step_reflection(
    in_scope: &[&MeMoMemoryRecord],
    config: MeMoConfig,
) -> Result<ReflectionSynthesis, ComparatorAdapterError> {
    let mut steps = Vec::with_capacity(5);
    let clusters = step1_cluster_by_entity(in_scope);
    steps.push(ReflectionStep::ClusterByEntity);

    let patterns = step2_extract_patterns(&clusters);
    steps.push(ReflectionStep::ExtractCandidatePatterns);

    let (contradictions_by_entity, total_contradictions) = step3_detect_contradictions(&clusters);
    steps.push(ReflectionStep::DetectContradictions);

    let (reflections, reflection_bytes) = step4_synthesize_reflections(
        &clusters,
        &patterns,
        &contradictions_by_entity,
        config.max_reflection_bytes,
    )?;
    steps.push(ReflectionStep::SynthesizeReflections);

    step5_verify_provenance(in_scope, &reflections)?;
    steps.push(ReflectionStep::VerifyProvenance);

    debug_assert_eq!(steps.len(), 5, "all five reflection steps execute");
    debug_assert!(reflection_bytes <= config.max_reflection_bytes);
    Ok(ReflectionSynthesis {
        steps,
        reflections,
        contradictions_flagged: total_contradictions,
        reflection_bytes,
    })
}

fn step1_cluster_by_entity<'a>(
    in_scope: &[&'a MeMoMemoryRecord],
) -> BTreeMap<&'a str, Vec<&'a MeMoMemoryRecord>> {
    let mut clusters: BTreeMap<&'a str, Vec<&'a MeMoMemoryRecord>> = BTreeMap::new();
    for record in in_scope {
        clusters
            .entry(record.entity.as_str())
            .or_default()
            .push(*record);
    }
    clusters
}

fn step2_extract_patterns<'a>(
    clusters: &BTreeMap<&'a str, Vec<&'a MeMoMemoryRecord>>,
) -> BTreeMap<&'a str, BTreeSet<String>> {
    let known_entities: BTreeSet<&str> = clusters.keys().copied().collect();
    let mut patterns: BTreeMap<&'a str, BTreeSet<String>> = BTreeMap::new();
    for (entity, records) in clusters {
        let entry = patterns.entry(*entity).or_default();
        for record in records {
            if !record.value.trim().is_empty() {
                entry.insert(record.value.clone());
            }
            for other in &known_entities {
                if *other != *entity && record.text.contains(other) {
                    entry.insert((*other).to_owned());
                }
            }
        }
    }
    patterns
}

fn step3_detect_contradictions<'a>(
    clusters: &BTreeMap<&'a str, Vec<&'a MeMoMemoryRecord>>,
) -> (BTreeMap<&'a str, u64>, u64) {
    let mut by_entity: BTreeMap<&'a str, u64> = BTreeMap::new();
    let mut total = 0_u64;
    for (entity, records) in clusters {
        let count = count_cluster_contradictions(records);
        by_entity.insert(*entity, count);
        total = total.saturating_add(count);
    }
    (by_entity, total)
}

fn step4_synthesize_reflections(
    clusters: &BTreeMap<&str, Vec<&MeMoMemoryRecord>>,
    patterns: &BTreeMap<&str, BTreeSet<String>>,
    contradictions_by_entity: &BTreeMap<&str, u64>,
    max_reflection_bytes: u64,
) -> Result<(Vec<MeMoReflectionNote>, u64), ComparatorAdapterError> {
    let mut reflections = Vec::new();
    let mut reflection_bytes = 0_u64;
    for (entity, records) in clusters {
        let mut source_ids: Vec<String> = records.iter().map(|rec| rec.id.clone()).collect();
        source_ids.sort();
        source_ids.dedup();
        let bridge_targets: Vec<String> = patterns
            .get(entity)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        let summary = format!(
            "entity={} bridges=[{}] sources=[{}]",
            entity,
            bridge_targets.join(" "),
            source_ids.join(",")
        );
        let note_bytes = usize_to_adapter_u64(summary.len())?;
        let next_bytes = reflection_bytes.saturating_add(note_bytes);
        if next_bytes > max_reflection_bytes {
            break;
        }
        reflection_bytes = next_bytes;
        reflections.push(MeMoReflectionNote {
            entity: (*entity).to_owned(),
            bridge_targets,
            source_ids,
            summary,
            contradiction_count: contradictions_by_entity.get(entity).copied().unwrap_or(0),
        });
    }
    debug_assert!(reflection_bytes <= max_reflection_bytes);
    debug_assert!(reflections.len() <= clusters.len());
    Ok((reflections, reflection_bytes))
}

fn step5_verify_provenance(
    in_scope: &[&MeMoMemoryRecord],
    reflections: &[MeMoReflectionNote],
) -> Result<(), ComparatorAdapterError> {
    let valid_ids: BTreeSet<&str> = in_scope.iter().map(|rec| rec.id.as_str()).collect();
    for note in reflections {
        if !note
            .source_ids
            .iter()
            .all(|id| valid_ids.contains(id.as_str()))
        {
            return Err(ComparatorAdapterError::ScopeViolation(format!(
                "reflection for entity {:?} cited an out-of-scope source",
                note.entity
            )));
        }
    }
    Ok(())
}

fn count_cluster_contradictions(records: &[&MeMoMemoryRecord]) -> u64 {
    let mut values_by_attr: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for rec in records {
        values_by_attr
            .entry(rec.attribute.as_str())
            .or_default()
            .insert(rec.value.as_str());
    }
    values_by_attr
        .values()
        .filter(|values| values.len() > 1)
        .fold(0_u64, |acc, _| acc.saturating_add(1))
}

fn rank_memories<'a>(
    in_scope: &[&'a MeMoMemoryRecord],
    query: &str,
    limit: usize,
) -> Vec<&'a MeMoMemoryRecord> {
    let query_terms = tokenize_terms(query);
    let mut scored: Vec<(u64, u64, &MeMoMemoryRecord)> = in_scope
        .iter()
        .filter_map(|rec| {
            let combined = format!(
                "{} {} {} {}",
                rec.entity, rec.attribute, rec.value, rec.text
            );
            let overlap = overlap_with_text(&query_terms, &combined);
            (overlap > 0).then_some((overlap, rec.revision, *rec))
        })
        .collect();
    scored.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| left.2.id.cmp(&right.2.id))
    });
    scored
        .into_iter()
        .take(limit)
        .map(|(_, _, rec)| rec)
        .collect()
}

fn all_expected_present(selected_ids: &BTreeSet<&str>, expected: &[String]) -> bool {
    expected.iter().all(|id| selected_ids.contains(id.as_str()))
}

/// Deterministic 3-stage multi-turn sub-query interrogation vs single-shot recall.
fn run_three_stage_interrogation(
    in_scope: &[&MeMoMemoryRecord],
    reflections: &[MeMoReflectionNote],
    probes: &[MeMoInterrogationProbe],
    config: MeMoConfig,
) -> Result<InterrogationTally, ComparatorAdapterError> {
    let stages = vec![
        InterrogationStage::InitialBroadRecall,
        InterrogationStage::BridgeSubQuery,
        InterrogationStage::FocusedVerification,
    ];
    let top_k = usize::try_from(config.top_k_per_stage).map_err(|_| {
        ComparatorAdapterError::InvalidConfig("top_k_per_stage does not fit usize".to_owned())
    })?;
    let max_sub = usize::try_from(config.max_sub_queries).map_err(|_| {
        ComparatorAdapterError::InvalidConfig("max_sub_queries does not fit usize".to_owned())
    })?;

    let mut single_shot_hits = 0_u64;
    let mut multi_turn_hits = 0_u64;
    let mut sub_queries_issued = 0_u64;

    for probe in probes {
        // Stage 1 (also the single-shot baseline): broad direct recall.
        let stage1 = rank_memories(in_scope, &probe.query, top_k);
        let single_ids: BTreeSet<&str> = stage1.iter().map(|rec| rec.id.as_str()).collect();
        if all_expected_present(&single_ids, &probe.expected_memory_ids) {
            single_shot_hits = single_shot_hits.saturating_add(1);
        }

        // Stage 2: expand deterministic bridge sub-queries from Stage 1 + reflections.
        let sub_queries = build_bridge_sub_queries(&stage1, reflections, max_sub);
        let mut combined: BTreeSet<&str> = single_ids;
        for sub_query in &sub_queries {
            sub_queries_issued = sub_queries_issued.saturating_add(1);
            for hit in rank_memories(in_scope, sub_query, top_k) {
                combined.insert(hit.id.as_str());
            }
        }

        // Stage 3: focused verification against in-scope evidence set.
        let valid_ids: BTreeSet<&str> = in_scope.iter().map(|rec| rec.id.as_str()).collect();
        let verified: BTreeSet<&str> = combined
            .into_iter()
            .filter(|id| valid_ids.contains(id))
            .collect();
        if all_expected_present(&verified, &probe.expected_memory_ids) {
            multi_turn_hits = multi_turn_hits.saturating_add(1);
        }
    }

    let probes_evaluated = usize_to_adapter_u64(probes.len())?;
    debug_assert!(single_shot_hits <= probes_evaluated);
    debug_assert!(multi_turn_hits <= probes_evaluated);
    Ok(InterrogationTally {
        stages,
        probes_evaluated,
        single_shot_hits,
        multi_turn_hits,
        sub_queries_issued,
    })
}

fn build_bridge_sub_queries(
    stage1: &[&MeMoMemoryRecord],
    reflections: &[MeMoReflectionNote],
    max_sub_queries: usize,
) -> Vec<String> {
    let mut bridges: BTreeSet<String> = BTreeSet::new();
    let stage1_entities: BTreeSet<&str> = stage1.iter().map(|rec| rec.entity.as_str()).collect();
    for rec in stage1 {
        if !rec.value.trim().is_empty() {
            bridges.insert(rec.value.clone());
        }
    }
    for note in reflections {
        if stage1_entities.contains(note.entity.as_str()) {
            for target in &note.bridge_targets {
                bridges.insert(target.clone());
            }
        }
    }
    bridges.into_iter().take(max_sub_queries).collect()
}

fn memo_metrics(
    scoped: &ScopedMemories<'_>,
    synthesis: &ReflectionSynthesis,
    interrogation: &InterrogationTally,
) -> Result<Vec<ComparatorMetric>, ComparatorAdapterError> {
    let single_shot_recall = per_mille(Ratio {
        numerator: interrogation.single_shot_hits,
        denominator: interrogation.probes_evaluated,
    });
    let multi_turn_recall = per_mille(Ratio {
        numerator: interrogation.multi_turn_hits,
        denominator: interrogation.probes_evaluated,
    });
    let reflections_count = usize_to_adapter_u64(synthesis.reflections.len())?;
    Ok(vec![
        ComparatorMetric {
            name: "single_shot_recall".to_owned(),
            unit: "per_mille".to_owned(),
            value: single_shot_recall,
        },
        ComparatorMetric {
            name: "multi_turn_recall".to_owned(),
            unit: "per_mille".to_owned(),
            value: multi_turn_recall,
        },
        ComparatorMetric {
            name: "reflection_steps".to_owned(),
            unit: "count".to_owned(),
            value: REFLECTION_STEP_COUNT,
        },
        ComparatorMetric {
            name: "interrogation_stages".to_owned(),
            unit: "count".to_owned(),
            value: INTERROGATION_STAGE_COUNT,
        },
        ComparatorMetric {
            name: "reflections_synthesized".to_owned(),
            unit: "count".to_owned(),
            value: reflections_count,
        },
        ComparatorMetric {
            name: "contradictions_flagged".to_owned(),
            unit: "count".to_owned(),
            value: synthesis.contradictions_flagged,
        },
        ComparatorMetric {
            name: "sub_queries_issued".to_owned(),
            unit: "count".to_owned(),
            value: interrogation.sub_queries_issued,
        },
        ComparatorMetric {
            name: "reflection_bytes".to_owned(),
            unit: "bytes".to_owned(),
            value: synthesis.reflection_bytes,
        },
        ComparatorMetric {
            name: "probes_evaluated".to_owned(),
            unit: "count".to_owned(),
            value: interrogation.probes_evaluated,
        },
        ComparatorMetric {
            name: "foreign_scope_isolated".to_owned(),
            unit: "count".to_owned(),
            value: scoped.foreign_scope_isolated,
        },
    ])
}

fn memo_dataset_digest(
    allowed_scope: &str,
    memories: &[MeMoMemoryRecord],
    probes: &[MeMoInterrogationProbe],
) -> Result<String, ComparatorAdapterError> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"mneme-eval.mit-memo-dataset.v1\0");
    hash_adapter_field(&mut hasher, allowed_scope)?;
    hasher.update(&usize_to_adapter_u64(memories.len())?.to_le_bytes());
    for rec in memories {
        hash_adapter_field(&mut hasher, &rec.id)?;
        hash_adapter_field(&mut hasher, &rec.scope)?;
        hash_adapter_field(&mut hasher, &rec.entity)?;
        hash_adapter_field(&mut hasher, &rec.attribute)?;
        hash_adapter_field(&mut hasher, &rec.value)?;
        hash_adapter_field(&mut hasher, &rec.text)?;
        hasher.update(&rec.revision.to_le_bytes());
    }
    hasher.update(&usize_to_adapter_u64(probes.len())?.to_le_bytes());
    for probe in probes {
        hash_adapter_field(&mut hasher, &probe.probe_id)?;
        hash_adapter_field(&mut hasher, &probe.scope)?;
        hash_adapter_field(&mut hasher, &probe.query)?;
        hasher.update(&usize_to_adapter_u64(probe.expected_memory_ids.len())?.to_le_bytes());
        for expected in &probe.expected_memory_ids {
            hash_adapter_field(&mut hasher, expected)?;
        }
    }
    let digest = format!("blake3:{}", hasher.finalize().to_hex());
    debug_assert!(is_digest(&digest), "dataset digest is valid blake3");
    debug_assert!(!allowed_scope.trim().is_empty(), "scope was validated");
    Ok(digest)
}
