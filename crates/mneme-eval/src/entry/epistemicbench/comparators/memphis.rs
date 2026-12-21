//! Deterministic Memphis (`#107`) task-seeding comparator adapter.
//!
//! Measures compact, provenance-bounded memory handoff prior to task
//! interrogation under strict scope confinement and finite byte/item budgets.

use std::collections::BTreeSet;

use super::{
    Comparator, ComparatorAdapterError, ComparatorMetric, DESCRIPTORS, Descriptor, ExecutedBinding,
    Ratio, build_executed_comparator, hash_adapter_field, is_digest, overlap_with_text, per_mille,
    tokenize_terms, usize_to_adapter_u64, validate_scope_label,
};

/// Index of the registered `"Memphis"` entry in [`DESCRIPTORS`].
pub const MEMPHIS_DESCRIPTOR_INDEX: usize = 7;
/// Immutable adapter name for the in-crate Memphis task-seeding comparator (`#107`).
pub const MEMPHIS_ADAPTER_ID: &str = "memphis";
/// Immutable runtime name for the in-crate Memphis evaluator (`#107`).
pub const MEMPHIS_RUNTIME_ID: &str = "mneme-eval-memphis";

const MIN_SEED_BYTES: u64 = 64;
const HARD_MAX_SEED_BYTES: u64 = 65_536;
const HARD_MAX_SEED_ITEMS: u32 = 256;
const HARD_MAX_MEMORIES: u32 = 4_096;
const HARD_MAX_TASKS: u32 = 512;

/// Finite resource bounds for [`MemphisSeedingAdapter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemphisConfig {
    pub max_seed_bytes: u64,
    pub max_seed_items: u32,
    pub max_memories: u32,
    pub max_tasks: u32,
}

impl Default for MemphisConfig {
    fn default() -> Self {
        Self {
            max_seed_bytes: 2_048,
            max_seed_items: 16,
            max_memories: 512,
            max_tasks: 64,
        }
    }
}

impl MemphisConfig {
    /// Validate that all Memphis task-seeding bounds are positive and finite.
    pub fn validate(&self) -> Result<(), ComparatorAdapterError> {
        if self.max_seed_bytes < MIN_SEED_BYTES || self.max_seed_bytes > HARD_MAX_SEED_BYTES {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_seed_bytes {} must be in {MIN_SEED_BYTES}..={HARD_MAX_SEED_BYTES}",
                self.max_seed_bytes
            )));
        }
        if self.max_seed_items == 0 || self.max_seed_items > HARD_MAX_SEED_ITEMS {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_seed_items {} must be in 1..={HARD_MAX_SEED_ITEMS}",
                self.max_seed_items
            )));
        }
        if self.max_memories == 0 || self.max_memories > HARD_MAX_MEMORIES {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_memories {} must be in 1..={HARD_MAX_MEMORIES}",
                self.max_memories
            )));
        }
        if self.max_tasks == 0 || self.max_tasks > HARD_MAX_TASKS {
            return Err(ComparatorAdapterError::InvalidConfig(format!(
                "max_tasks {} must be in 1..={HARD_MAX_TASKS}",
                self.max_tasks
            )));
        }
        debug_assert!(self.max_seed_bytes <= HARD_MAX_SEED_BYTES);
        debug_assert!(self.max_seed_items <= HARD_MAX_SEED_ITEMS);
        Ok(())
    }
}

/// One candidate memory item available for compact task seeding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemphisMemoryItem {
    pub id: String,
    pub scope: String,
    /// Content-addressed provenance digest (`blake3:` or `sha256:`).
    pub provenance_digest: String,
    /// Deterministic salience weight in `0..=1_000`.
    pub salience_per_mille: u64,
    pub content: String,
}

/// One task-seeding probe evaluated by [`MemphisSeedingAdapter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemphisTaskProbe {
    pub task_id: String,
    pub scope: String,
    pub task_brief: String,
    pub required_memory_ids: Vec<String>,
}

/// Compact provenance-bounded memory handoff constructed for one task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemphisSeedPack {
    pub task_id: String,
    pub selected_ids: Vec<String>,
    pub provenance_digests: Vec<String>,
    pub seed_bytes: u64,
    pub pack_digest: String,
}

/// Deterministic pure-Rust Memphis task-seeding comparator adapter (`#107`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemphisSeedingAdapter {
    config: MemphisConfig,
}

impl MemphisSeedingAdapter {
    /// Construct a validated Memphis task-seeding adapter from `config`.
    pub fn new(config: MemphisConfig) -> Result<Self, ComparatorAdapterError> {
        config.validate()?;
        Ok(Self { config })
    }

    /// Construct a Memphis adapter with default finite bounds.
    pub fn with_defaults() -> Self {
        Self {
            config: MemphisConfig::default(),
        }
    }

    /// The registered `"Memphis"` descriptor this adapter fulfills.
    pub const fn descriptor() -> Descriptor {
        DESCRIPTORS[MEMPHIS_DESCRIPTOR_INDEX]
    }

    /// Immutable SemVer pin (`memphis@MAJOR.MINOR.PATCH`).
    pub fn adapter_version() -> String {
        format!("{MEMPHIS_ADAPTER_ID}@{}", env!("CARGO_PKG_VERSION"))
    }

    /// Immutable engine-revision pin for this evaluator.
    pub fn runtime_version() -> String {
        format!("{MEMPHIS_RUNTIME_ID}@{}", mneme_build_info::engine_rev())
    }

    /// Build the compact provenance-bounded seed handoff for one `task` within
    /// `allowed_scope`.
    pub fn seed_handoff(
        &self,
        allowed_scope: &str,
        memories: &[MemphisMemoryItem],
        task: &MemphisTaskProbe,
    ) -> Result<MemphisSeedPack, ComparatorAdapterError> {
        self.config.validate()?;
        validate_scope_label(allowed_scope)?;
        if task.scope != allowed_scope {
            return Err(ComparatorAdapterError::ScopeViolation(format!(
                "task {} scope {:?} crosses allowed scope {:?}",
                task.task_id, task.scope, allowed_scope
            )));
        }
        let filtered = filter_eligible_memories(allowed_scope, memories)?;
        pack_seed_for_task(self.config, &filtered.eligible, task)
    }

    /// Evaluate compact provenance-bounded task seeding across `tasks`,
    /// returning a receipt-bound [`Comparator`].
    pub fn evaluate(
        &self,
        allowed_scope: &str,
        memories: &[MemphisMemoryItem],
        tasks: &[MemphisTaskProbe],
    ) -> Result<Comparator, ComparatorAdapterError> {
        self.config.validate()?;
        validate_scope_label(allowed_scope)?;
        check_memphis_budgets(self.config, memories, tasks)?;
        verify_task_scopes(allowed_scope, tasks)?;

        let filtered = filter_eligible_memories(allowed_scope, memories)?;
        let tally = evaluate_tasks(self.config, &filtered.eligible, tasks)?;
        let dataset_digest = memphis_dataset_digest(allowed_scope, memories, tasks)?;
        let metrics = memphis_metrics(&filtered, &tally);
        debug_assert!(tally.task_hits <= tally.tasks_evaluated);
        debug_assert!(tally.required_hits <= tally.required_total);
        build_executed_comparator(ExecutedBinding {
            descriptor: Self::descriptor(),
            adapter_version: Self::adapter_version(),
            runtime_version: Self::runtime_version(),
            dataset_digest,
            metrics,
        })
    }
}

struct FilteredMemories<'a> {
    eligible: Vec<&'a MemphisMemoryItem>,
    corpus_bytes: u64,
    foreign_scope_isolated: u64,
    ungrounded_excluded: u64,
}

struct TaskTally {
    tasks_evaluated: u64,
    task_hits: u64,
    required_total: u64,
    required_hits: u64,
    seed_bytes_total: u64,
    seed_items_total: u64,
}

fn check_memphis_budgets(
    config: MemphisConfig,
    memories: &[MemphisMemoryItem],
    tasks: &[MemphisTaskProbe],
) -> Result<(), ComparatorAdapterError> {
    if usize_to_adapter_u64(memories.len())? > u64::from(config.max_memories) {
        return Err(ComparatorAdapterError::BudgetExceeded(format!(
            "memory count {} exceeds max_memories {}",
            memories.len(),
            config.max_memories
        )));
    }
    if usize_to_adapter_u64(tasks.len())? > u64::from(config.max_tasks) {
        return Err(ComparatorAdapterError::BudgetExceeded(format!(
            "task count {} exceeds max_tasks {}",
            tasks.len(),
            config.max_tasks
        )));
    }
    Ok(())
}

fn verify_task_scopes(
    allowed_scope: &str,
    tasks: &[MemphisTaskProbe],
) -> Result<(), ComparatorAdapterError> {
    for task in tasks {
        if task.scope != allowed_scope {
            return Err(ComparatorAdapterError::ScopeViolation(format!(
                "task {} scope {:?} crosses allowed scope {:?}",
                task.task_id, task.scope, allowed_scope
            )));
        }
    }
    Ok(())
}

fn item_wire_bytes(item: &MemphisMemoryItem) -> Result<u64, ComparatorAdapterError> {
    let bytes = item
        .id
        .len()
        .saturating_add(item.provenance_digest.len())
        .saturating_add(item.content.len());
    usize_to_adapter_u64(bytes)
}

fn filter_eligible_memories<'a>(
    allowed_scope: &str,
    memories: &'a [MemphisMemoryItem],
) -> Result<FilteredMemories<'a>, ComparatorAdapterError> {
    let mut eligible = Vec::with_capacity(memories.len());
    let mut corpus_bytes = 0_u64;
    let mut foreign_scope_isolated = 0_u64;
    let mut ungrounded_excluded = 0_u64;

    for item in memories {
        if item.scope != allowed_scope {
            foreign_scope_isolated = foreign_scope_isolated.saturating_add(1);
            continue;
        }
        if !is_digest(&item.provenance_digest) {
            ungrounded_excluded = ungrounded_excluded.saturating_add(1);
            continue;
        }
        corpus_bytes = corpus_bytes.saturating_add(item_wire_bytes(item)?);
        eligible.push(item);
    }

    debug_assert!(
        usize_to_adapter_u64(eligible.len())?
            .saturating_add(foreign_scope_isolated)
            .saturating_add(ungrounded_excluded)
            == usize_to_adapter_u64(memories.len())?
    );
    debug_assert!(eligible.iter().all(|item| item.scope == allowed_scope));
    Ok(FilteredMemories {
        eligible,
        corpus_bytes,
        foreign_scope_isolated,
        ungrounded_excluded,
    })
}

fn pack_seed_for_task(
    config: MemphisConfig,
    eligible: &[&MemphisMemoryItem],
    task: &MemphisTaskProbe,
) -> Result<MemphisSeedPack, ComparatorAdapterError> {
    let task_terms = tokenize_terms(&task.task_brief);
    let mut scored: Vec<(u64, u64, &MemphisMemoryItem)> = eligible
        .iter()
        .map(|item| {
            let overlap = overlap_with_text(&task_terms, &item.content);
            (overlap, item.salience_per_mille.min(1_000), *item)
        })
        .collect();
    scored.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| left.2.id.cmp(&right.2.id))
    });

    let mut selected_ids = Vec::new();
    let mut provenance_digests = Vec::new();
    let mut selected_pairs: Vec<(&str, &str)> = Vec::new();
    let mut seed_bytes = 0_u64;
    let max_items = usize::try_from(config.max_seed_items).map_err(|_| {
        ComparatorAdapterError::InvalidConfig("max_seed_items does not fit usize".to_owned())
    })?;

    for (_, _, item) in scored {
        if selected_ids.len() >= max_items {
            break;
        }
        let wire = item_wire_bytes(item)?;
        let candidate_bytes = seed_bytes.saturating_add(wire);
        if candidate_bytes > config.max_seed_bytes {
            continue;
        }
        seed_bytes = candidate_bytes;
        selected_ids.push(item.id.clone());
        provenance_digests.push(item.provenance_digest.clone());
        selected_pairs.push((item.id.as_str(), item.provenance_digest.as_str()));
    }

    let pack_digest = seed_pack_digest(&task.task_id, &selected_pairs)?;
    debug_assert!(seed_bytes <= config.max_seed_bytes, "seed obeys byte bound");
    debug_assert!(
        selected_ids.len() <= max_items,
        "seed obeys item count bound"
    );
    Ok(MemphisSeedPack {
        task_id: task.task_id.clone(),
        selected_ids,
        provenance_digests,
        seed_bytes,
        pack_digest,
    })
}

fn evaluate_tasks(
    config: MemphisConfig,
    eligible: &[&MemphisMemoryItem],
    tasks: &[MemphisTaskProbe],
) -> Result<TaskTally, ComparatorAdapterError> {
    let mut tally = TaskTally {
        tasks_evaluated: usize_to_adapter_u64(tasks.len())?,
        task_hits: 0,
        required_total: 0,
        required_hits: 0,
        seed_bytes_total: 0,
        seed_items_total: 0,
    };

    for task in tasks {
        let pack = pack_seed_for_task(config, eligible, task)?;
        let selected: BTreeSet<&str> = pack.selected_ids.iter().map(String::as_str).collect();
        let mut matched_for_task = 0_u64;
        for req in &task.required_memory_ids {
            tally.required_total = tally.required_total.saturating_add(1);
            if selected.contains(req.as_str()) {
                matched_for_task = matched_for_task.saturating_add(1);
                tally.required_hits = tally.required_hits.saturating_add(1);
            }
        }
        if matched_for_task == usize_to_adapter_u64(task.required_memory_ids.len())? {
            tally.task_hits = tally.task_hits.saturating_add(1);
        }
        tally.seed_bytes_total = tally.seed_bytes_total.saturating_add(pack.seed_bytes);
        tally.seed_items_total = tally
            .seed_items_total
            .saturating_add(usize_to_adapter_u64(pack.selected_ids.len())?);
    }

    debug_assert!(tally.task_hits <= tally.tasks_evaluated);
    debug_assert!(tally.required_hits <= tally.required_total);
    Ok(tally)
}

fn memphis_metrics(filtered: &FilteredMemories<'_>, tally: &TaskTally) -> Vec<ComparatorMetric> {
    let handoff_recall = per_mille(Ratio {
        numerator: tally.task_hits,
        denominator: tally.tasks_evaluated,
    });
    let required_coverage = per_mille(Ratio {
        numerator: tally.required_hits,
        denominator: tally.required_total,
    });
    let full_corpus_across_tasks = filtered
        .corpus_bytes
        .saturating_mul(tally.tasks_evaluated.max(1));
    let compaction_ratio = per_mille(Ratio {
        numerator: tally.seed_bytes_total,
        denominator: full_corpus_across_tasks,
    });
    vec![
        ComparatorMetric {
            name: "task_handoff_recall".to_owned(),
            unit: "per_mille".to_owned(),
            value: handoff_recall,
        },
        ComparatorMetric {
            name: "required_item_coverage".to_owned(),
            unit: "per_mille".to_owned(),
            value: required_coverage,
        },
        ComparatorMetric {
            name: "seed_compaction_ratio".to_owned(),
            unit: "per_mille".to_owned(),
            value: compaction_ratio,
        },
        ComparatorMetric {
            name: "seed_bytes_total".to_owned(),
            unit: "bytes".to_owned(),
            value: tally.seed_bytes_total,
        },
        ComparatorMetric {
            name: "seed_items_total".to_owned(),
            unit: "count".to_owned(),
            value: tally.seed_items_total,
        },
        ComparatorMetric {
            name: "tasks_evaluated".to_owned(),
            unit: "count".to_owned(),
            value: tally.tasks_evaluated,
        },
        ComparatorMetric {
            name: "foreign_scope_isolated".to_owned(),
            unit: "count".to_owned(),
            value: filtered.foreign_scope_isolated,
        },
        ComparatorMetric {
            name: "ungrounded_excluded".to_owned(),
            unit: "count".to_owned(),
            value: filtered.ungrounded_excluded,
        },
    ]
}

fn seed_pack_digest(
    task_id: &str,
    entries: &[(&str, &str)],
) -> Result<String, ComparatorAdapterError> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"mneme-eval.memphis-seed-pack.v1\0");
    hash_adapter_field(&mut hasher, task_id)?;
    hasher.update(&usize_to_adapter_u64(entries.len())?.to_le_bytes());
    for (id, digest) in entries {
        hash_adapter_field(&mut hasher, id)?;
        hash_adapter_field(&mut hasher, digest)?;
    }
    Ok(format!("blake3:{}", hasher.finalize().to_hex()))
}

fn memphis_dataset_digest(
    allowed_scope: &str,
    memories: &[MemphisMemoryItem],
    tasks: &[MemphisTaskProbe],
) -> Result<String, ComparatorAdapterError> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"mneme-eval.memphis-dataset.v1\0");
    hash_adapter_field(&mut hasher, allowed_scope)?;
    hasher.update(&usize_to_adapter_u64(memories.len())?.to_le_bytes());
    for item in memories {
        hash_adapter_field(&mut hasher, &item.id)?;
        hash_adapter_field(&mut hasher, &item.scope)?;
        hash_adapter_field(&mut hasher, &item.provenance_digest)?;
        hasher.update(&item.salience_per_mille.to_le_bytes());
        hash_adapter_field(&mut hasher, &item.content)?;
    }
    hasher.update(&usize_to_adapter_u64(tasks.len())?.to_le_bytes());
    for task in tasks {
        hash_adapter_field(&mut hasher, &task.task_id)?;
        hash_adapter_field(&mut hasher, &task.scope)?;
        hash_adapter_field(&mut hasher, &task.task_brief)?;
        hasher.update(&usize_to_adapter_u64(task.required_memory_ids.len())?.to_le_bytes());
        for req in &task.required_memory_ids {
            hash_adapter_field(&mut hasher, req)?;
        }
    }
    let digest = format!("blake3:{}", hasher.finalize().to_hex());
    debug_assert!(is_digest(&digest), "dataset digest is valid blake3");
    debug_assert!(!allowed_scope.trim().is_empty(), "scope was validated");
    Ok(digest)
}
