//! Wave 16 Epistemic Engine 2.0 read-only indicators projected from a
//! scope-authorized, retention-fenced [`mneme_memory::View`].
//!
//! This projection surfaces four read-only signals without mutating workspace
//! state or promoting unaccepted claims:
//! - [`RegimeIndicator`] (`RegimeDrifted` / `Unverifiable` / `Current`) via
//!   [`mneme_datalog::evaluate_view_envelopes`],
//! - [`DebtIndicator`] (Epistemic Debt / SPOF `HardCore` and 1-based fragility
//!   rank) via [`mneme_memory::compute_epistemic_debt`],
//! - [`ProducerTrustSummary`] (Calibrated Producer Trust) via
//!   [`mneme_memory::CalibrationLedger::from_view`],
//! - [`BoundAttackIndicator`] (Quantitative Bound & stale-regime attacks) via
//!   [`mneme_datalog::extract_and_check_view_bounds`].

const MILLI_SCALE_U128: u128 = 1_000;
const MILLI_SCALE_U64: u64 = 1_000;
const BRIER_SCALE_U64: u64 = 1_000_000;
const MAX_SPOF_SUPPORT_ROOTS: u64 = 1;
const INITIAL_RANK: u32 = 1;

/// Validity-envelope evaluation state for one scoped record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegimeState {
    Current,
    Drifted { violated_keys: Vec<String> },
    Unverifiable { missing_keys: Vec<String> },
}

/// Validity-envelope status projected for one node in the epistemic view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegimeIndicator {
    pub node_id: String,
    pub state: RegimeState,
}

impl RegimeIndicator {
    /// Whether this record's validity envelope has drifted against world state.
    pub fn is_drifted(&self) -> bool {
        matches!(self.state, RegimeState::Drifted { .. })
    }

    /// Whether this record's validity envelope is missing required world facts.
    pub fn is_unverifiable(&self) -> bool {
        matches!(self.state, RegimeState::Unverifiable { .. })
    }
}

/// Structural dependency role of an assertion in the epistemic debt DAG.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DebtRole {
    HardCore,
    ProtectiveBelt,
    Leaf,
}

impl DebtRole {
    /// Stable display label for this structural role.
    pub fn label(self) -> &'static str {
        match self {
            DebtRole::HardCore => "HardCore",
            DebtRole::ProtectiveBelt => "ProtectiveBelt",
            DebtRole::Leaf => "Leaf",
        }
    }
}

/// Epistemic debt and single-point-of-failure indicator for one active assertion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebtIndicator {
    pub node_id: String,
    /// 1-based fragility rank (`1` = highest epistemic fragility in scope).
    pub fragility_rank: u32,
    pub role: DebtRole,
    /// True when this assertion is a load-bearing `HardCore` assumption with at
    /// most one independent support root (single point of failure).
    pub is_spof: bool,
    pub downstream_blast_radius: u64,
    pub independent_support_roots: u64,
    pub uncertainty_milli: u64,
    pub conflict_milli: u64,
    pub is_regime_drifted: bool,
    pub fragility_score: u128,
}

/// Proper-scoring empirical trust summary for one producer in scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProducerTrustSummary {
    pub producer_id: String,
    pub sample_count: u64,
    /// Exact Brier score scaled to parts per million (`0..=1_000_000`; lower is better).
    pub brier_ppm: u64,
    /// Mean negative log-likelihood in milli-nats (`1000 * -ln(p_hit)`).
    pub log_loss_milli: u64,
    pub false_positive_num: u64,
    pub false_positive_denom: u64,
    /// Empirical Subjective Logic trust belief in permille (`0..=1000`).
    pub trust_belief_milli: u64,
    /// Empirical Subjective Logic trust disbelief in permille (`0..=1000`).
    pub trust_disbelief_milli: u64,
    /// Empirical Subjective Logic trust uncertainty in permille (`0..=1000`).
    pub trust_uncertainty_milli: u64,
}

/// Category of synthesized quantitative bound or stale-regime attack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BoundAttackKind {
    RebutsQuantitativeBound,
    UndercutsStaleRegime,
    PairwiseIncompatibleBounds,
}

impl BoundAttackKind {
    /// Stable display label for this attack kind.
    pub fn label(self) -> &'static str {
        match self {
            BoundAttackKind::RebutsQuantitativeBound => "rebuts quantitative bound",
            BoundAttackKind::UndercutsStaleRegime => "undercuts stale regime",
            BoundAttackKind::PairwiseIncompatibleBounds => "pairwise incompatible bounds",
        }
    }
}

/// One deterministic quantitative bound or stale-regime attack indicator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundAttackIndicator {
    pub attacker_node_id: String,
    pub target_node_id: String,
    pub kind: BoundAttackKind,
    pub entity: String,
    pub metric: String,
    pub explanation: String,
}

/// Visual severity for projected epistemic badges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalSeverity {
    Info,
    Warning,
    Danger,
}

/// One concise UI badge descriptor derived from [`EpistemicSignals`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeBadge {
    pub label: String,
    pub severity: SignalSeverity,
}

/// Aggregate Wave 16 Epistemic Engine 2.0 indicators for one read-only view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EpistemicSignals {
    pub regime_by_node: std::collections::BTreeMap<String, RegimeIndicator>,
    pub debt_ranked: Vec<DebtIndicator>,
    pub debt_by_node: std::collections::BTreeMap<String, DebtIndicator>,
    pub producer_trust: Vec<ProducerTrustSummary>,
    pub bound_attacks: Vec<BoundAttackIndicator>,
}

impl EpistemicSignals {
    /// Whether no Wave 16 epistemic indicators are present in this view.
    pub fn is_empty(&self) -> bool {
        self.regime_by_node.is_empty()
            && self.debt_ranked.is_empty()
            && self.producer_trust.is_empty()
            && self.bound_attacks.is_empty()
    }

    /// Number of scoped records whose validity envelope is `RegimeDrifted`.
    pub fn drifted_count(&self) -> u32 {
        count_iter(
            self.regime_by_node
                .values()
                .filter(|item| item.is_drifted()),
        )
    }

    /// Number of scoped records whose validity envelope is `Unverifiable`.
    pub fn unverifiable_count(&self) -> u32 {
        count_iter(
            self.regime_by_node
                .values()
                .filter(|item| item.is_unverifiable()),
        )
    }

    /// Number of active assertions classified as load-bearing `HardCore`.
    pub fn hard_core_count(&self) -> u32 {
        count_iter(
            self.debt_ranked
                .iter()
                .filter(|item| item.role == DebtRole::HardCore),
        )
    }

    /// Number of `HardCore` assertions that are single points of failure.
    pub fn spof_hard_core_count(&self) -> u32 {
        count_iter(self.debt_ranked.iter().filter(|item| item.is_spof))
    }

    /// Number of synthesized quantitative bound or stale-regime attacks.
    pub fn bound_attack_count(&self) -> u32 {
        count_iter(self.bound_attacks.iter())
    }

    /// Number of producers with calibrated trust observations.
    pub fn calibrated_producer_count(&self) -> u32 {
        count_iter(self.producer_trust.iter())
    }

    /// Regime status for `node_id`, if it carries a structured validity envelope.
    pub fn regime_for(&self, node_id: &str) -> Option<&RegimeIndicator> {
        self.regime_by_node.get(node_id)
    }

    /// Epistemic debt and fragility rank for `node_id`, if it is an active assertion.
    pub fn debt_for(&self, node_id: &str) -> Option<&DebtIndicator> {
        self.debt_by_node.get(node_id)
    }

    /// Synthesized bound attacks targeting `node_id`.
    pub fn attacks_targeting(&self, node_id: &str) -> Vec<&BoundAttackIndicator> {
        self.bound_attacks
            .iter()
            .filter(|attack| attack.target_node_id == node_id)
            .collect()
    }

    /// Calibrated trust summary for `producer_id`, if observed in this view.
    pub fn producer_for(&self, producer_id: &str) -> Option<&ProducerTrustSummary> {
        self.producer_trust
            .iter()
            .find(|entry| entry.producer_id == producer_id)
    }

    /// Panel-level summary badges for active Wave 16 indicators.
    pub fn summary_badges(&self) -> Vec<NodeBadge> {
        let mut badges = Vec::new();
        let drifted = self.drifted_count();
        if drifted > 0 {
            badges.push(NodeBadge {
                label: format!("RegimeDrifted: {drifted}"),
                severity: SignalSeverity::Danger,
            });
        }
        let spof = self.spof_hard_core_count();
        let hard_core = self.hard_core_count();
        if spof > 0 {
            badges.push(NodeBadge {
                label: format!("SPOF HardCore: {spof}"),
                severity: SignalSeverity::Danger,
            });
        } else if hard_core > 0 {
            badges.push(NodeBadge {
                label: format!("HardCore: {hard_core}"),
                severity: SignalSeverity::Warning,
            });
        }
        let attacks = self.bound_attack_count();
        if attacks > 0 {
            badges.push(NodeBadge {
                label: format!("Bound attacks: {attacks}"),
                severity: SignalSeverity::Danger,
            });
        }
        let producers = self.calibrated_producer_count();
        if producers > 0 {
            badges.push(NodeBadge {
                label: format!("Calibrated producers: {producers}"),
                severity: SignalSeverity::Info,
            });
        }
        badges
    }

    /// Per-node badges surfacing regime drift, SPOF HardCore debt, and bound attacks.
    pub fn node_badges(&self, node_id: &str) -> Vec<NodeBadge> {
        let mut badges = Vec::new();
        if let Some(regime) = self.regime_for(node_id) {
            match regime.state {
                RegimeState::Drifted { .. } => badges.push(NodeBadge {
                    label: "RegimeDrifted".to_owned(),
                    severity: SignalSeverity::Danger,
                }),
                RegimeState::Unverifiable { .. } => badges.push(NodeBadge {
                    label: "RegimeUnverifiable".to_owned(),
                    severity: SignalSeverity::Warning,
                }),
                RegimeState::Current => {}
            }
        }
        if let Some(debt) = self.debt_for(node_id) {
            if debt.is_spof {
                badges.push(NodeBadge {
                    label: format!("SPOF HardCore #{}", debt.fragility_rank),
                    severity: SignalSeverity::Danger,
                });
            } else if debt.role == DebtRole::HardCore {
                badges.push(NodeBadge {
                    label: format!("HardCore #{}", debt.fragility_rank),
                    severity: SignalSeverity::Warning,
                });
            } else if debt.fragility_score > 0 {
                badges.push(NodeBadge {
                    label: format!("Debt #{}", debt.fragility_rank),
                    severity: SignalSeverity::Info,
                });
            }
        }
        let attack_count = count_iter(self.attacks_targeting(node_id).into_iter());
        if attack_count > 0 {
            badges.push(NodeBadge {
                label: format!("BoundAttack ×{attack_count}"),
                severity: SignalSeverity::Danger,
            });
        }
        badges
    }
}

/// Project all four Wave 16 Epistemic Engine 2.0 indicators read-only from `view`.
///
/// The projection never mutates workspace state, never advances any revision,
/// never promotes unaccepted claims, and honors the view's scope access and
/// retention suppression barriers.
pub fn project(view: &mneme_memory::View) -> EpistemicSignals {
    let envelope_statuses = mneme_datalog::evaluate_view_envelopes(view);
    let mut regime_by_node = std::collections::BTreeMap::new();
    let mut drifted_ids = std::collections::BTreeSet::new();

    for (record_id, status) in envelope_statuses {
        if !is_disclosed_record(view, record_id) {
            continue;
        }
        let state = match status {
            mneme_datalog::RegimeStatus::Current => RegimeState::Current,
            mneme_datalog::RegimeStatus::RegimeDrifted { violated } => {
                drifted_ids.insert(record_id);
                RegimeState::Drifted {
                    violated_keys: violated.into_iter().map(|entry| entry.fact_key).collect(),
                }
            }
            mneme_datalog::RegimeStatus::Unverifiable { missing_keys } => {
                RegimeState::Unverifiable { missing_keys }
            }
        };
        let node_id = super::node_id(record_id);
        regime_by_node.insert(node_id.clone(), RegimeIndicator { node_id, state });
    }

    let raw_debt = mneme_memory::compute_epistemic_debt(view, &drifted_ids);
    let mut debt_ranked = Vec::with_capacity(raw_debt.len());
    let mut debt_by_node = std::collections::BTreeMap::new();
    let mut next_rank = INITIAL_RANK;
    for item in raw_debt {
        if !is_disclosed_record(view, item.record_id) {
            continue;
        }
        let role = map_debt_role(item.role);
        let is_spof =
            role == DebtRole::HardCore && item.independent_support_roots <= MAX_SPOF_SUPPORT_ROOTS;
        let node_id = super::node_id(item.record_id);
        let indicator = DebtIndicator {
            node_id: node_id.clone(),
            fragility_rank: next_rank,
            role,
            is_spof,
            downstream_blast_radius: item.downstream_blast_radius,
            independent_support_roots: item.independent_support_roots,
            uncertainty_milli: item.uncertainty_milli,
            conflict_milli: item.conflict_milli,
            is_regime_drifted: item.is_regime_drifted,
            fragility_score: item.fragility_score,
        };
        next_rank = next_rank.saturating_add(1);
        debt_by_node.insert(node_id, indicator.clone());
        debt_ranked.push(indicator);
    }

    let ledger = mneme_memory::CalibrationLedger::from_view(view);
    let producer_trust = ledger
        .producers()
        .values()
        .map(map_producer_trust)
        .collect();

    let raw_attacks = mneme_datalog::extract_and_check_view_bounds(view);
    let bound_attacks = raw_attacks
        .into_iter()
        .filter(|attack| {
            is_disclosed_record(view, attack.attacker) && is_disclosed_record(view, attack.target)
        })
        .map(|attack| BoundAttackIndicator {
            attacker_node_id: super::node_id(attack.attacker),
            target_node_id: super::node_id(attack.target),
            kind: map_attack_kind(attack.kind),
            entity: attack.entity,
            metric: attack.metric,
            explanation: attack.explanation,
        })
        .collect();

    EpistemicSignals {
        regime_by_node,
        debt_ranked,
        debt_by_node,
        producer_trust,
        bound_attacks,
    }
}

fn is_disclosed_record(view: &mneme_memory::View, record_id: mneme_core::RecordId) -> bool {
    view.record(record_id).is_ok_and(|envelope| {
        if !view.access().allows(&envelope.scope) || view.suppression_for(envelope).is_some() {
            return false;
        }
        if envelope.kind == mneme_core::RecordKind::Assertion
            && let Ok(assertion) = mneme_memory::AssertionView::parse(envelope.clone())
        {
            return !matches!(
                assertion.lifecycle,
                mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded
            );
        }
        true
    })
}

fn map_debt_role(role: mneme_memory::AssumptionRole) -> DebtRole {
    match role {
        mneme_memory::AssumptionRole::HardCore => DebtRole::HardCore,
        mneme_memory::AssumptionRole::ProtectiveBelt => DebtRole::ProtectiveBelt,
        mneme_memory::AssumptionRole::Leaf => DebtRole::Leaf,
    }
}

fn map_attack_kind(kind: mneme_datalog::SynthesizedAttackKind) -> BoundAttackKind {
    match kind {
        mneme_datalog::SynthesizedAttackKind::RebutsQuantitativeBound => {
            BoundAttackKind::RebutsQuantitativeBound
        }
        mneme_datalog::SynthesizedAttackKind::UndercutsStaleRegime => {
            BoundAttackKind::UndercutsStaleRegime
        }
        mneme_datalog::SynthesizedAttackKind::PairwiseIncompatibleBounds => {
            BoundAttackKind::PairwiseIncompatibleBounds
        }
    }
}

fn map_producer_trust(entry: &mneme_memory::ProducerCalibration) -> ProducerTrustSummary {
    let brier_capped = entry.brier_scaled_ppm().min(u128::from(BRIER_SCALE_U64));
    let brier_ppm = match u64::try_from(brier_capped) {
        Ok(value) => value,
        Err(_) => BRIER_SCALE_U64,
    };
    ProducerTrustSummary {
        producer_id: entry.producer_id.clone(),
        sample_count: entry.sample_count,
        brier_ppm,
        log_loss_milli: entry.log_loss_milli,
        false_positive_num: entry.false_positive_num,
        false_positive_denom: entry.false_positive_denom,
        trust_belief_milli: ratio_milli(entry.trust_opinion.b_num, entry.trust_opinion.denom),
        trust_disbelief_milli: ratio_milli(entry.trust_opinion.d_num, entry.trust_opinion.denom),
        trust_uncertainty_milli: ratio_milli(entry.trust_opinion.u_num, entry.trust_opinion.denom),
    }
}

fn ratio_milli(numerator: u128, denominator: u128) -> u64 {
    if denominator == 0 {
        return 0;
    }
    let scaled = numerator.saturating_mul(MILLI_SCALE_U128);
    let quotient = scaled.checked_div(denominator).unwrap_or(0);
    let capped = quotient.min(MILLI_SCALE_U128);
    match u64::try_from(capped) {
        Ok(value) => value,
        Err(_) => MILLI_SCALE_U64,
    }
}

fn count_iter<T>(iter: impl Iterator<Item = T>) -> u32 {
    iter.fold(0_u32, |total, _| total.saturating_add(1))
}
