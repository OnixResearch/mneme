//! Deterministic MemT-1.0 (`#107`) memory-native evolution comparator adapter.
//!
//! Evaluates ordered assertion revisions (`Assert`, `Supersede`, `Retract`)
//! under strict scope confinement and finite budgets, verifying point-in-time
//! belief evolution and retraction fidelity with BLAKE3 dataset and receipt
//! digests.

use std::collections::BTreeMap;

use super::{
    Comparator, ComparatorAdapterError, ComparatorMetric, DESCRIPTORS, Descriptor, ExecutedBinding,
    Ratio, build_executed_comparator, hash_adapter_field, per_mille, usize_to_adapter_u64,
    validate_scope_label,
};

/// Index of the registered `"MemT-1.0"` entry in [`DESCRIPTORS`].
pub const MEMT_DESCRIPTOR_INDEX: usize = 6;
/// Immutable adapter name for the in-crate MemT-1.0 evolution comparator (`#107`).
pub const MEMT_ADAPTER_ID: &str = "memt-1.0";
/// Immutable runtime name for the in-crate MemT-1.0 evaluator (`#107`).
pub const MEMT_RUNTIME_ID: &str = "mneme-eval-memt";

const HARD_MAX_REVISIONS: u32 = 4_096;
const HARD_MAX_PROBES: u32 = 1_024;
const HARD_MAX_ACTIVE_ASSERTIONS: u32 = 4_096;
const MIN_PAYLOAD_BYTES: u64 = 64;
const HARD_MAX_PAYLOAD_BYTES: u64 = 1_048_576;

/// Finite resource bounds for [`MemTComparatorAdapter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemTConfig {
    pub max_revisions: u32,
    pub max_probes: u32,
    pub max_active_assertions: u32,
    pub max_payload_bytes: u64,
}

impl Default for MemTConfig {
    fn default() -> Self {
        Self {
            max_revisions: 256,
            max_probes: 128,
            max_active_assertions: 512,
            max_payload_bytes: 65_536,
        }
    }
}

impl MemTConfig {
    /// Validate that all configured MemT-1.0 limits are non-zero and bounded.
    pub fn validate(&self) -> Result<(), ComparatorAdapterError> {
        if self.max_revisions == 0 || self.max_revisions > HARD_MAX_REVISIONS {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_revisions {} must be in 1..={HARD_MAX_REVISIONS}",
                self.max_revisions
            )));
        }
        if self.max_probes == 0 || self.max_probes > HARD_MAX_PROBES {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_probes {} must be in 1..={HARD_MAX_PROBES}",
                self.max_probes
            )));
        }
        if self.max_active_assertions == 0
            || self.max_active_assertions > HARD_MAX_ACTIVE_ASSERTIONS
        {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_active_assertions {} must be in 1..={HARD_MAX_ACTIVE_ASSERTIONS}",
                self.max_active_assertions
            )));
        }
        if self.max_payload_bytes < MIN_PAYLOAD_BYTES
            || self.max_payload_bytes > HARD_MAX_PAYLOAD_BYTES
        {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_payload_bytes {} must be in {MIN_PAYLOAD_BYTES}..={HARD_MAX_PAYLOAD_BYTES}",
                self.max_payload_bytes
            )));
        }
        debug_assert!(self.max_revisions <= HARD_MAX_REVISIONS);
        debug_assert!(self.max_payload_bytes <= HARD_MAX_PAYLOAD_BYTES);
        Ok(())
    }
}

/// Memory evolution transition applied at a specific revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemTOperation {
    /// Introduce or reaffirm a retained assertion.
    Assert,
    /// Supersede the prior belief for `(subject, predicate)` with a newer value.
    Supersede,
    /// Retract the active belief for `(subject, predicate)`.
    Retract,
}

impl MemTOperation {
    const fn name(self) -> &'static str {
        match self {
            Self::Assert => "assert",
            Self::Supersede => "supersede",
            Self::Retract => "retract",
        }
    }
}

/// One retained assertion revision evaluated by [`MemTComparatorAdapter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemTAssertionRevision {
    pub revision: u64,
    pub scope: String,
    pub subject: String,
    pub predicate: String,
    pub value: String,
    pub operation: MemTOperation,
    pub provenance_id: String,
}

/// One point-in-time belief probe evaluated by [`MemTComparatorAdapter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemTEvolutionProbe {
    pub scope: String,
    pub subject: String,
    pub predicate: String,
    pub as_of_revision: u64,
    /// `Some(value)` expects that active belief at `as_of_revision`; `None`
    /// expects absence or retraction.
    pub expected_value: Option<String>,
}

/// Deterministic pure-Rust MemT-1.0 comparator adapter (`#107`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemTComparatorAdapter {
    config: MemTConfig,
}

impl MemTComparatorAdapter {
    /// Construct a validated MemT-1.0 adapter from `config`.
    pub fn new(config: MemTConfig) -> Result<Self, ComparatorAdapterError> {
        config.validate()?;
        Ok(Self { config })
    }

    /// Construct a MemT-1.0 adapter with default finite bounds.
    pub fn with_defaults() -> Self {
        Self {
            config: MemTConfig::default(),
        }
    }

    /// The registered `"MemT-1.0"` descriptor this adapter fulfills.
    pub const fn descriptor() -> Descriptor {
        DESCRIPTORS[MEMT_DESCRIPTOR_INDEX]
    }

    /// Immutable SemVer pin (`memt-1.0@MAJOR.MINOR.PATCH`).
    pub fn adapter_version() -> String {
        format!("{MEMT_ADAPTER_ID}@{}", env!("CARGO_PKG_VERSION"))
    }

    /// Immutable engine-revision pin for this evaluator.
    pub fn runtime_version() -> String {
        format!("{MEMT_RUNTIME_ID}@{}", env!("MNEME_BUILD_ENGINE_REV"))
    }

    /// Evaluate memory evolution across `revisions` and `probes` confined to
    /// `allowed_scope`, returning a receipt-bound [`Comparator`].
    pub fn evaluate(
        &self,
        allowed_scope: &str,
        revisions: &[MemTAssertionRevision],
        probes: &[MemTEvolutionProbe],
    ) -> Result<Comparator, ComparatorAdapterError> {
        self.config.validate()?;
        validate_scope_label(allowed_scope)?;
        check_memt_budgets(self.config, revisions, probes)?;
        verify_probe_scopes(allowed_scope, probes)?;

        let evolution = apply_revisions(allowed_scope, revisions, self.config)?;
        let tally = score_evolution_probes(&evolution, probes)?;
        let dataset_digest = memt_dataset_digest(allowed_scope, revisions, probes)?;
        let metrics = memt_metrics(&evolution, &tally);
        debug_assert!(tally.hits <= tally.probes, "hits cannot exceed probes");
        debug_assert!(
            evolution.revisions_applied <= usize_to_adapter_u64(revisions.len())?,
            "applied revisions bounded by input"
        );
        build_executed_comparator(ExecutedBinding {
            descriptor: Self::descriptor(),
            adapter_version: Self::adapter_version(),
            runtime_version: Self::runtime_version(),
            dataset_digest,
            metrics,
        })
    }
}

type BeliefKey = (String, String);

struct EvolutionState {
    history: BTreeMap<BeliefKey, Vec<(u64, Option<String>)>>,
    revisions_applied: u64,
    supersessions_applied: u64,
    retractions_applied: u64,
    foreign_scope_isolated: u64,
    peak_active_assertions: u64,
}

struct ProbeTally {
    probes: u64,
    hits: u64,
    retraction_probes: u64,
    retraction_hits: u64,
}

fn check_memt_budgets(
    config: MemTConfig,
    revisions: &[MemTAssertionRevision],
    probes: &[MemTEvolutionProbe],
) -> Result<(), ComparatorAdapterError> {
    if usize_to_adapter_u64(revisions.len())? > u64::from(config.max_revisions) {
        return Err(ComparatorAdapterError::BudgetExceeded(format!(
            "revision count {} exceeds max_revisions {}",
            revisions.len(),
            config.max_revisions
        )));
    }
    if usize_to_adapter_u64(probes.len())? > u64::from(config.max_probes) {
        return Err(ComparatorAdapterError::BudgetExceeded(format!(
            "probe count {} exceeds max_probes {}",
            probes.len(),
            config.max_probes
        )));
    }
    let payload_bytes = revision_payload_bytes(revisions)?;
    if payload_bytes > config.max_payload_bytes {
        return Err(ComparatorAdapterError::BudgetExceeded(format!(
            "payload size {payload_bytes} exceeds max_payload_bytes {}",
            config.max_payload_bytes
        )));
    }
    debug_assert!(payload_bytes <= config.max_payload_bytes);
    debug_assert!(revisions.len() <= HARD_MAX_REVISIONS as usize);
    Ok(())
}

fn revision_payload_bytes(
    revisions: &[MemTAssertionRevision],
) -> Result<u64, ComparatorAdapterError> {
    let mut total = 0_u64;
    for rev in revisions {
        let len = rev
            .scope
            .len()
            .saturating_add(rev.subject.len())
            .saturating_add(rev.predicate.len())
            .saturating_add(rev.value.len())
            .saturating_add(rev.provenance_id.len());
        total = total.saturating_add(usize_to_adapter_u64(len)?);
    }
    Ok(total)
}

fn verify_probe_scopes(
    allowed_scope: &str,
    probes: &[MemTEvolutionProbe],
) -> Result<(), ComparatorAdapterError> {
    for probe in probes {
        if probe.scope != allowed_scope {
            return Err(ComparatorAdapterError::ScopeViolation(format!(
                "probe scope {:?} crosses allowed scope {:?}",
                probe.scope, allowed_scope
            )));
        }
    }
    Ok(())
}

fn apply_revisions(
    allowed_scope: &str,
    revisions: &[MemTAssertionRevision],
    config: MemTConfig,
) -> Result<EvolutionState, ComparatorAdapterError> {
    let mut ordered: Vec<(usize, &MemTAssertionRevision)> = revisions.iter().enumerate().collect();
    ordered.sort_by_key(|(idx, rev)| (rev.revision, *idx));

    let mut history: BTreeMap<BeliefKey, Vec<(u64, Option<String>)>> = BTreeMap::new();
    let mut active: BTreeMap<BeliefKey, String> = BTreeMap::new();
    let mut state = EvolutionState {
        history: BTreeMap::new(),
        revisions_applied: 0,
        supersessions_applied: 0,
        retractions_applied: 0,
        foreign_scope_isolated: 0,
        peak_active_assertions: 0,
    };

    for (_, rev) in ordered {
        if rev.scope != allowed_scope {
            state.foreign_scope_isolated = state.foreign_scope_isolated.saturating_add(1);
            continue;
        }
        let key = (rev.subject.clone(), rev.predicate.clone());
        let next_value = match rev.operation {
            MemTOperation::Assert => {
                active.insert(key.clone(), rev.value.clone());
                Some(rev.value.clone())
            }
            MemTOperation::Supersede => {
                state.supersessions_applied = state.supersessions_applied.saturating_add(1);
                active.insert(key.clone(), rev.value.clone());
                Some(rev.value.clone())
            }
            MemTOperation::Retract => {
                state.retractions_applied = state.retractions_applied.saturating_add(1);
                active.remove(&key);
                None
            }
        };
        let active_count = usize_to_adapter_u64(active.len())?;
        if active_count > u64::from(config.max_active_assertions) {
            return Err(ComparatorAdapterError::BudgetExceeded(format!(
                "active assertion count {active_count} exceeds max_active_assertions {}",
                config.max_active_assertions
            )));
        }
        state.peak_active_assertions = state.peak_active_assertions.max(active_count);
        state.revisions_applied = state.revisions_applied.saturating_add(1);
        history
            .entry(key)
            .or_default()
            .push((rev.revision, next_value));
    }

    debug_assert!(
        state
            .revisions_applied
            .saturating_add(state.foreign_scope_isolated)
            == usize_to_adapter_u64(revisions.len())?,
        "every input revision is either applied or quarantined"
    );
    debug_assert!(state.peak_active_assertions <= u64::from(config.max_active_assertions));
    state.history = history;
    Ok(state)
}

fn score_evolution_probes(
    state: &EvolutionState,
    probes: &[MemTEvolutionProbe],
) -> Result<ProbeTally, ComparatorAdapterError> {
    let mut hits = 0_u64;
    let mut retraction_probes = 0_u64;
    let mut retraction_hits = 0_u64;

    for probe in probes {
        let key = (probe.subject.clone(), probe.predicate.clone());
        let observed = state.history.get(&key).and_then(|timeline| {
            timeline
                .iter()
                .rev()
                .find(|(rev, _)| *rev <= probe.as_of_revision)
                .and_then(|(_, val)| val.clone())
        });
        let matched = observed == probe.expected_value;
        if matched {
            hits = hits.saturating_add(1);
        }
        if probe.expected_value.is_none() {
            retraction_probes = retraction_probes.saturating_add(1);
            if matched {
                retraction_hits = retraction_hits.saturating_add(1);
            }
        }
    }

    let probe_count = usize_to_adapter_u64(probes.len())?;
    debug_assert!(hits <= probe_count, "hits bounded by probes");
    debug_assert!(
        retraction_hits <= retraction_probes,
        "retraction hits bounded by retraction probes"
    );
    Ok(ProbeTally {
        probes: probe_count,
        hits,
        retraction_probes,
        retraction_hits,
    })
}

fn memt_metrics(state: &EvolutionState, tally: &ProbeTally) -> Vec<ComparatorMetric> {
    let accuracy = per_mille(Ratio {
        numerator: tally.hits,
        denominator: tally.probes,
    });
    let retraction_accuracy = per_mille(Ratio {
        numerator: tally.retraction_hits,
        denominator: tally.retraction_probes,
    });
    vec![
        ComparatorMetric {
            name: "evolution_accuracy".to_owned(),
            unit: "per_mille".to_owned(),
            value: accuracy,
        },
        ComparatorMetric {
            name: "retraction_fidelity".to_owned(),
            unit: "per_mille".to_owned(),
            value: retraction_accuracy,
        },
        ComparatorMetric {
            name: "probes_evaluated".to_owned(),
            unit: "count".to_owned(),
            value: tally.probes,
        },
        ComparatorMetric {
            name: "hits_found".to_owned(),
            unit: "count".to_owned(),
            value: tally.hits,
        },
        ComparatorMetric {
            name: "revisions_applied".to_owned(),
            unit: "count".to_owned(),
            value: state.revisions_applied,
        },
        ComparatorMetric {
            name: "supersessions_applied".to_owned(),
            unit: "count".to_owned(),
            value: state.supersessions_applied,
        },
        ComparatorMetric {
            name: "retractions_applied".to_owned(),
            unit: "count".to_owned(),
            value: state.retractions_applied,
        },
        ComparatorMetric {
            name: "foreign_scope_isolated".to_owned(),
            unit: "count".to_owned(),
            value: state.foreign_scope_isolated,
        },
        ComparatorMetric {
            name: "peak_active_assertions".to_owned(),
            unit: "count".to_owned(),
            value: state.peak_active_assertions,
        },
    ]
}

fn memt_dataset_digest(
    allowed_scope: &str,
    revisions: &[MemTAssertionRevision],
    probes: &[MemTEvolutionProbe],
) -> Result<String, ComparatorAdapterError> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"mneme-eval.memt-1.0-dataset.v1\0");
    hash_adapter_field(&mut hasher, allowed_scope)?;
    hasher.update(&usize_to_adapter_u64(revisions.len())?.to_le_bytes());
    for rev in revisions {
        hasher.update(&rev.revision.to_le_bytes());
        hash_adapter_field(&mut hasher, &rev.scope)?;
        hash_adapter_field(&mut hasher, &rev.subject)?;
        hash_adapter_field(&mut hasher, &rev.predicate)?;
        hash_adapter_field(&mut hasher, &rev.value)?;
        hash_adapter_field(&mut hasher, rev.operation.name())?;
        hash_adapter_field(&mut hasher, &rev.provenance_id)?;
    }
    hasher.update(&usize_to_adapter_u64(probes.len())?.to_le_bytes());
    for probe in probes {
        hash_adapter_field(&mut hasher, &probe.scope)?;
        hash_adapter_field(&mut hasher, &probe.subject)?;
        hash_adapter_field(&mut hasher, &probe.predicate)?;
        hasher.update(&probe.as_of_revision.to_le_bytes());
        match &probe.expected_value {
            Some(expected) => {
                hasher.update(&[1_u8]);
                hash_adapter_field(&mut hasher, expected)?;
            }
            None => {
                hasher.update(&[0_u8]);
            }
        }
    }
    let digest = format!("blake3:{}", hasher.finalize().to_hex());
    debug_assert!(super::is_digest(&digest), "dataset digest is valid blake3");
    debug_assert!(!allowed_scope.trim().is_empty(), "scope was validated");
    Ok(digest)
}
