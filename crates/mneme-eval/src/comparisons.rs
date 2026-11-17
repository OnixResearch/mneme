//! Controlled baseline, ablation, and optional external-benchmark contracts.
//!
//! A comparison group holds the reader, task input, corpus, split, scoring,
//! tools, seed, time bound, and context budget constant. Runs with a changed
//! condition form a separate group; they are never presented as an isolated
//! memory gain. Missing or unavailable baselines remain explicit.
#![allow(unknown_lints)]

use serde::{Deserialize, Serialize};

/// External benchmark adapter document format.
pub const EXTERNAL_ADAPTER_FORMAT: &str = "mneme.external-benchmark-adapter";
/// One baseline family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BaselineFamily {
    NoMemory,
    LexicalRawEpisode,
    Vector,
    Semantic,
    StructuredPlusSearch,
}
impl BaselineFamily {
    /// Stable label.
    pub const fn name(self) -> &'static str {
        match self {
            BaselineFamily::NoMemory => "no-memory",
            BaselineFamily::LexicalRawEpisode => "lexical-raw-episode",
            BaselineFamily::Vector => "vector",
            BaselineFamily::Semantic => "semantic",
            BaselineFamily::StructuredPlusSearch => "structured-plus-search",
        }
    }
}
/// One controlled ablation of a baseline family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ablation {
    RemoveExtraction,
    RemoveRules,
    RemoveVector,
}
impl Ablation {
    /// Stable label.
    pub const fn name(self) -> &'static str {
        match self {
            Ablation::RemoveExtraction => "remove-extraction",
            Ablation::RemoveRules => "remove-rules",
            Ablation::RemoveVector => "remove-vector",
        }
    }
}
/// One run's deterministic quality and resource observations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineMetrics {
    pub cases: usize,
    pub correct: usize,
    pub context_bytes: usize,
    pub elapsed_ms: u128,
}
impl BaselineMetrics {
    /// Fraction of scored cases with a correct answer. This is an observation,
    /// not a benchmark claim.
    pub fn score(&self) -> f64 {
        self.correct as f64 / self.cases as f64
    }
}
/// Conditions that must be identical before two runs may be compared.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ComparisonCondition {
    pub run_kind: crate::runmanifest::RunKind,
    pub reader: crate::runmanifest::ReaderDescriptor,
    pub task_input_digest: String,
    pub authorized_corpus_digest: String,
    pub context_builder: String,
    pub tokenizer: String,
    pub scoring_protocol: String,
    pub permitted_tools: Vec<String>,
    pub split: String,
    pub seed: u64,
    pub max_time_ms: u128,
}
/// One baseline or ablation run under a controlled condition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineRun {
    pub family: BaselineFamily,
    pub ablation: Option<Ablation>,
    pub manifest: crate::runmanifest::RunManifest,
    pub task_input_digest: String,
    pub authorized_corpus_digest: String,
    pub context_builder: String,
    pub tokenizer: String,
    pub scoring_protocol: String,
    pub permitted_tools: Vec<String>,
    pub metrics: BaselineMetrics,
}
impl BaselineRun {
    fn validate(&self) -> Result<(), String> {
        self.manifest.validate()?;
        if !matches!(self.manifest.split.as_str(), "development" | "held-out") {
            return Err(format!(
                "baseline {} must use development or held-out split, found {:?}",
                self.family.name(),
                self.manifest.split
            ));
        }
        if !self.task_input_digest.starts_with("sha256:")
            || !self.authorized_corpus_digest.starts_with("sha256:")
        {
            return Err("baseline task and corpus digests must use sha256:".to_owned());
        }
        if self.context_builder.trim().is_empty()
            || self.tokenizer.trim().is_empty()
            || self.scoring_protocol.trim().is_empty()
        {
            return Err("baseline context builder, tokenizer, and scoring are required".to_owned());
        }
        if self
            .permitted_tools
            .iter()
            .any(|tool| tool.trim().is_empty())
        {
            return Err("permitted tools must not contain empty names".to_owned());
        }
        if self.metrics.cases == 0 || self.metrics.correct > self.metrics.cases {
            return Err("baseline case/correct counts are invalid".to_owned());
        }
        if let Some(ablation) = self.ablation
            && self.family != BaselineFamily::StructuredPlusSearch
        {
            return Err(format!(
                "ablation {} is only defined for structured-plus-search",
                ablation.name()
            ));
        }
        // A run that used more context or time than its own declared bounds is
        // not a controlled comparison; accepting it would present a
        // more-context gain as a memory gain.
        let context_limit = self
            .manifest
            .reader
            .context_budget_bytes
            .min(self.manifest.backend.max_context_bytes);
        if self.metrics.context_bytes > context_limit {
            return Err(format!(
                "baseline {} used {} context bytes, above its declared cap of {context_limit}",
                self.family.name(),
                self.metrics.context_bytes
            ));
        }
        let time_limit = self
            .manifest
            .max_time_ms
            .min(self.manifest.backend.max_time_ms);
        if self.metrics.elapsed_ms > time_limit {
            return Err(format!(
                "baseline {} took {} ms, above its declared bound of {time_limit} ms",
                self.family.name(),
                self.metrics.elapsed_ms
            ));
        }
        Ok(())
    }

    /// Whether this run is bound to the fixture manifest the harness loaded.
    pub fn validate_against_fixture(&self, fixture_manifest_digest: &str) -> Result<(), String> {
        if self.manifest.fixture_manifest_digest != fixture_manifest_digest {
            return Err(format!(
                "baseline {} was recorded against fixture manifest {} but this harness loaded {}",
                self.family.name(),
                self.manifest.fixture_manifest_digest,
                fixture_manifest_digest
            ));
        }
        Ok(())
    }
    fn condition(&self) -> ComparisonCondition {
        let mut tools = self.permitted_tools.clone();
        tools.sort();
        tools.dedup();
        ComparisonCondition {
            run_kind: self.manifest.run_kind,
            reader: self.manifest.reader.clone(),
            task_input_digest: self.task_input_digest.clone(),
            authorized_corpus_digest: self.authorized_corpus_digest.clone(),
            context_builder: self.context_builder.clone(),
            tokenizer: self.tokenizer.clone(),
            scoring_protocol: self.scoring_protocol.clone(),
            permitted_tools: tools,
            split: self.manifest.split.clone(),
            seed: self.manifest.seed,
            max_time_ms: self.manifest.max_time_ms,
        }
    }
    fn label(&self) -> String {
        match self.ablation {
            Some(ablation) => format!("{}/{}", self.family.name(), ablation.name()),
            None => self.family.name().to_owned(),
        }
    }
}
/// One scored baseline in a comparison group.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct BaselineScore {
    pub label: String,
    pub family: BaselineFamily,
    pub ablation: Option<Ablation>,
    pub cases: usize,
    pub correct: usize,
    pub score: f64,
    pub context_bytes: usize,
    pub elapsed_ms: u128,
}
/// A comparable group with explicit missing baselines.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct BaselineGroup {
    pub condition: ComparisonCondition,
    pub available: std::collections::BTreeMap<String, BaselineScore>,
    /// Expected families with no available run and the concrete reason.
    pub missing: std::collections::BTreeMap<BaselineFamily, String>,
}
/// All comparison groups for a set of runs. Multiple groups mean the
/// conditions changed and the runs cannot be compared directly.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct BaselineComparison {
    pub groups: Vec<BaselineGroup>,
}
/// Build controlled comparison groups and report missing baselines.
#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub fn compare_baselines(
    runs: &[BaselineRun],
    expected: &[BaselineFamily],
) -> Result<BaselineComparison, String> {
    let max_baseline_entries = 1_000_000;
    if runs.len() > max_baseline_entries || expected.len() > max_baseline_entries {
        return Err("baseline comparison exceeds the 1M input bound".to_owned());
    }
    for run in runs {
        run.validate()?;
    }
    let mut groups: Vec<BaselineGroup> = Vec::with_capacity(runs.len());
    let mut unavailable: Vec<(usize, BaselineFamily, String)> = Vec::with_capacity(runs.len());
    for run in runs {
        add_comparison_run(run, &mut groups, &mut unavailable)?;
    }
    record_unavailable_runs(&mut groups, unavailable);
    let max_expected_families = expected.len();
    let mut expected_set = std::collections::BTreeSet::new();
    for family in expected.iter().copied() {
        if !expected_set.contains(&family) && expected_set.len() >= max_expected_families {
            return Err("expected baseline family set exceeds its input bound".to_owned());
        }
        expected_set.insert(family);
    }
    add_expected_baselines(&mut groups, &expected_set);
    Ok(BaselineComparison { groups })
}

fn add_comparison_run(
    run: &BaselineRun,
    groups: &mut Vec<BaselineGroup>,
    unavailable: &mut Vec<(usize, BaselineFamily, String)>,
) -> Result<(), String> {
    let group_index = comparison_group_index(groups, run.condition());
    if let Some(status) = run.manifest.backend.availability.non_pass_status() {
        unavailable.push((group_index, run.family, unavailable_reason(run, status)));
        return Ok(());
    }
    let label = run.label();
    if groups[group_index].available.contains_key(&label) {
        return Err(format!("duplicate baseline label {label} in one condition"));
    }
    groups[group_index].available.insert(
        label.clone(),
        BaselineScore {
            label,
            family: run.family,
            ablation: run.ablation,
            cases: run.metrics.cases,
            correct: run.metrics.correct,
            score: run.metrics.score(),
            context_bytes: run.metrics.context_bytes,
            elapsed_ms: run.metrics.elapsed_ms,
        },
    );
    Ok(())
}

fn comparison_group_index(
    groups: &mut Vec<BaselineGroup>,
    condition: ComparisonCondition,
) -> usize {
    groups
        .iter()
        .position(|group| group.condition == condition)
        .unwrap_or_else(|| {
            groups.push(BaselineGroup {
                condition,
                available: std::collections::BTreeMap::new(),
                missing: std::collections::BTreeMap::new(),
            });
            groups.len() - 1
        })
}

fn unavailable_reason(run: &BaselineRun, status: crate::summary::Status) -> String {
    match &run.manifest.backend.availability {
        crate::runmanifest::BackendAvailability::Available => "available".to_owned(),
        crate::runmanifest::BackendAvailability::Unavailable { reason } => {
            format!("{status}: {reason}")
        }
        crate::runmanifest::BackendAvailability::Unlicensed { reason } => {
            format!("unlicensed ({status}): {reason}")
        }
    }
}

fn record_unavailable_runs(
    groups: &mut [BaselineGroup],
    unavailable: Vec<(usize, BaselineFamily, String)>,
) {
    for (index, family, reason) in unavailable {
        if !groups[index]
            .available
            .values()
            .any(|score| score.family == family && score.ablation.is_none())
        {
            groups[index].missing.insert(family, reason);
        }
    }
}

fn add_expected_baselines(
    groups: &mut [BaselineGroup],
    expected: &std::collections::BTreeSet<BaselineFamily>,
) {
    for group in groups {
        for family in expected {
            // An ablation is a delta against the base run, never a stand-in for
            // it: an expected family needs a run without an ablation.
            if group
                .available
                .values()
                .any(|score| score.family == *family && score.ablation.is_none())
            {
                continue;
            }
            let has_ablation = group
                .available
                .values()
                .any(|score| score.family == *family && score.ablation.is_some());
            let reason = if has_ablation {
                "only ablation runs are available; the base run is missing"
            } else {
                "baseline not configured"
            };
            group
                .missing
                .entry(*family)
                .or_insert_with(|| reason.to_owned());
        }
    }
}
/// Supported optional external benchmark families.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExternalBenchmark {
    #[serde(rename = "longmemeval")]
    LongMemEval,
    #[serde(rename = "longmemeval-v2")]
    LongMemEvalV2,
    #[serde(rename = "lmeb")]
    Lmeb,
    #[serde(rename = "beir")]
    Beir,
    #[serde(rename = "obliq")]
    Obliq,
}
/// What an external run measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BenchmarkProtocol {
    /// A reader answers from retrieved context; the reader is part of the run.
    Answer,
    /// Rankings are scored against labelled evidence; no reader takes part.
    Retrieval,
}
fn answer_protocol() -> BenchmarkProtocol {
    BenchmarkProtocol::Answer
}
/// A pinned external benchmark adapter declaration. It records data-use
/// constraints; it never downloads a dataset or invokes a model by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExternalBenchmarkAdapter {
    pub format: String,
    pub version: u32,
    pub benchmark: ExternalBenchmark,
    /// Declarations written before retrieval runs existed are answer runs.
    #[serde(default = "answer_protocol")]
    pub protocol: BenchmarkProtocol,
    pub dataset_revision: String,
    pub harness_revision: String,
    pub preprocessing: String,
    /// Reader identity, revision, instructions digest and context limit the
    /// benchmark is run under. An answer result without it cannot be
    /// reproduced; a retrieval run has no reader.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reader: Option<crate::runmanifest::ReaderDescriptor>,
    pub data_use_constraints: Vec<String>,
    pub availability: crate::runmanifest::BackendAvailability,
}
impl ExternalBenchmarkAdapter {
    /// Validate pins, preprocessing, reader configuration, data-use constraints,
    /// and availability.
    pub fn validate(&self) -> Result<(), String> {
        if self.format != EXTERNAL_ADAPTER_FORMAT {
            return Err(format!(
                "unsupported external adapter format {:?}",
                self.format
            ));
        }
        if self.version != crate::runmanifest::RUN_SCHEMA_VERSION {
            return Err(format!(
                "unsupported external adapter version {}; this build reads {}",
                self.version,
                crate::runmanifest::RUN_SCHEMA_VERSION
            ));
        }
        if self.dataset_revision.trim().is_empty()
            || self.harness_revision.trim().is_empty()
            || self.preprocessing.trim().is_empty()
        {
            return Err(
                "external benchmark dataset/harness revisions and preprocessing are required"
                    .to_owned(),
            );
        }
        if self.data_use_constraints.is_empty()
            || self
                .data_use_constraints
                .iter()
                .any(|constraint| constraint.trim().is_empty())
        {
            return Err("external benchmark data-use constraints are required".to_owned());
        }
        match (self.protocol, &self.reader) {
            (BenchmarkProtocol::Answer, Some(reader)) => reader.validate()?,
            (BenchmarkProtocol::Answer, None) => {
                return Err("an answer-protocol adapter must pin its reader".to_owned());
            }
            (BenchmarkProtocol::Retrieval, Some(_)) => {
                return Err("a retrieval-protocol adapter has no reader".to_owned());
            }
            (BenchmarkProtocol::Retrieval, None) => {}
        }
        if let crate::runmanifest::BackendAvailability::Unavailable { reason }
        | crate::runmanifest::BackendAvailability::Unlicensed { reason } = &self.availability
            && reason.trim().is_empty()
        {
            return Err("external adapter unavailable/unlicensed state needs a reason".to_owned());
        }
        Ok(())
    }
    /// Report status when this optional adapter cannot be run.
    pub fn non_pass_status(&self) -> Option<crate::summary::Status> {
        self.availability.non_pass_status()
    }
}
