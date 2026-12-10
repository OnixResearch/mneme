# Epistemic Engine 2.0 (Wave 16)

Epistemic Engine 2.0 extends Mneme's local-first belief and argumentation core
(`mneme-core@7c52393e`, see [architecture.md](architecture.md) and
[epistemic-benchmarks.md](epistemic-benchmarks.md)) with eight deterministic,
read-only epistemic analysis and verification capabilities.

## Core Invariants

Every Wave 16 engine primitive and CLI command obeys three non-negotiable
invariants:

1. **Exact fixed-point rational arithmetic (zero floats):** All Subjective Logic
   opinions, effective sample sizes (`N_eff`), Brier/calibration scores,
   quantitative `MetricBound` intervals, fragility scores, and Value-of-Information
   (VOI) ratios are computed using exact integer/rational (`i128` / `u128`)
   arithmetic and cross-multiplication (`compare_rationals`) with deterministic
   tie-breaking by `RecordId` or experiment ID. No floating-point nondeterminism
   can alter rankings, verdicts, or gates.
2. **Strict non-promotion:** Every inspection, audit, contradiction synthesis,
   VOI planning, and disagreement decomposition path is strictly read-only or
   proposal-only. No automated epistemic computation can promote a `Proposed`
   claim to `Accepted` or launder a low-warrant premise into a higher-warrant
   derived conclusion.
3. **Erasure-barrier fencing:** All lineage traversals, calibration ledgers,
   regime checks, bound audits, causal audits, VOI graphs, and Aumann pooled
   re-evaluations honor workspace `RetentionSuppression` barriers, withdrawn
   records, erased sources, and caller `Access` scope grants. Suppressed or
   erased records never leak into `N_eff`, `missingForA` / `missingForB`, or
   synthesized witnesses.

## Capabilities & CLI Surface

| # | Capability | CLI Command | Wave 16 Cairn |
| - | ---------- | ----------- | ------------- |
| 1 | Read-Set `N_eff` Lineage Independence | `mneme memory lineage` | `add-read-set-lineage-independence` |
| 2 | Proper-Scoring Calibration & Trust Discounting | `mneme memory calibration` | `add-calibrated-trust-discounting` |
| 3 | Typed Validity Envelopes & DBSP Regime Drift | `mneme memory regime-status` | `add-validity-envelopes-and-regime-drift` |
| 4 | Quantitative `MetricBound` Contradiction Synthesis | `mneme memory check-bounds` | `add-quantitative-bound-contradictions` |
| 5 | Epistemic Debt & Crucial-Experiment VOI Planner | `mneme memory plan-experiments` | `add-epistemic-voi-and-crucial-experiments` |
| 6 | Pearl Rung 2–3 Causal Backdoor / d-Separation Identifiability | `mneme memory causal-audit` | `add-causal-backdoor-identifiability` |
| 7 | Executable Aumann Disagreement Decomposition | `mneme memory decompose-disagreement` | `add-aumann-disagreement-decomposition` |
| 8 | Conservation of Epistemic Warrant & Anti-Laundering Gate | `mneme agent audit-warrant` | `add-epistemic-warrant-conservation-gate` |

All eight Wave 16 Cairns are archived under `.cairn/archive/2026-12-10-<name>/`.

---

### 1. Read-Set `N_eff` Lineage Independence

Prevents LLM echo-chamber self-corroboration by recording causal `read_set`
ancestors on derived evidence and collapsing shared causal roots in the
read-set DAG before Subjective Logic cumulative fusion (`⊕`). Repeated
paraphrases of a single source collapse to effective independent sample size
`N_eff = 1` instead of artificially driving uncertainty `u -> 0`.

- **Engine exports (`mneme_memory`):** `ReadSetGraph`, `ReadSetLineage`,
  `EffectiveSampleSize`, `compute_effective_sample_size`,
  `project_assertion_lineage_opinion`, `project_lineage_adjusted_opinion`.
- **CLI command:** `mneme memory lineage`

### 2. Proper-Scoring Calibration & Trust Discounting

Tracks per-producer calibration outcomes against resolved `OracleVerdict`
ground truth using exact fixed-point proper scoring (Brier score at
`BRIER_SCALE` / `PROBABILITY_SCALE` parts-per-million) and discounts Subjective
Logic opinions from miscalibrated producers via `discount_opinion` before
fusion.

- **Engine exports (`mneme_memory`):** `CalibrationLedger`,
  `ProducerCalibration`, `CalibrationOutcome`, `OutcomeTruth`,
  `discount_opinion`, `project_calibrated_opinion`.
- **CLI command:** `mneme memory calibration`

### 3. Typed Validity Envelopes & DBSP Regime Drift

Attaches machine-checkable `ValidityEnvelope` predicates (`Eq`, `Neq`, `Lte`,
`Gte`, `InSet`, `MatchesDigest`) bound to live workspace world-state facts and
tracks regime drift incrementally in `O(Delta)` per commit, flagging stale
assertions and verdicts as `RegimeDrifted` with the exact violated clause.

- **Engine exports (`mneme_datalog` / `mneme_memory`):** `ValidityEnvelope`,
  `RegimePredicate`, `RegimeDriftWatch`, `RegimeDrifted`.
- **CLI command:** `mneme memory regime-status`

### 4. Quantitative `MetricBound` Contradiction Synthesis

Represents numeric claims as exact scaled `i128` `MetricBound` intervals
(`Lt`, `Lte`, `Gt`, `Gte`, `Eq`, `Between`) with canonical units and optional
`ValidityEnvelope`s. Deterministically detects both observation violations
against `OracleVerdict` measurements and pairwise disjoint bounds on overlapping
envelopes, synthesizing ASPIC+ rebuttal/defeat attacks.

- **Engine exports (`mneme_memory` / `mneme_core`):** `MetricBound`,
  contradiction records, and synthesized ASPIC+ attack edges.
- **CLI command:** `mneme memory check-bounds`

### 5. Epistemic Debt & Crucial-Experiment VOI Planner

Classifies every active assertion in a pinned `View` into its Lakatosian
structural role — `HardCore` (load-bearing root premise with downstream
dependents), `ProtectiveBelt` (derived intermediate supporting downstream
claims), or `Leaf` (terminal claim) — and computes exact `u128` fragility scores
incorporating downstream blast radius, single-point-of-failure `N_eff`,
uncertainty, conflict, and regime drift. Candidate experiments/oracles are
ranked by exact rational Value of Information
`total_expected_reduction * (impacted_downstream_count + 1) / max(cost_units, 1)`
ordered via `compare_rationals`.

- **Engine exports (`mneme_memory`):** `AssumptionRole`, `EpistemicDebtItem`,
  `CandidateExperiment`, `RankedExperiment`, `compute_epistemic_debt`,
  `plan_crucial_experiments`, `compare_rationals`.
- **CLI command:**

```sh
mneme memory plan-experiments \
  --root <DIR> \
  --scope <SCOPE> \
  [--candidates-json <PATH>] \
  [--drifted-json <PATH>]
```

### 6. Pearl Rung 2–3 Causal Backdoor / d-Separation Identifiability

Audits causal claims against the workspace's structural causal DAG using
graphical d-separation and Pearl's backdoor criterion, distinguishing
identifiable interventional effects (Rung 2) and counterfactuals (Rung 3) from
confounded or unidentifiable observational correlations.

- **Engine exports (`mneme_datalog` / `mneme_kernel`):** causal DAG
  d-separation, backdoor adjustment-set finder, and identifiability audit
  reports.
- **CLI command:** `mneme memory causal-audit`

### 7. Executable Aumann Disagreement Decomposition

Given two pinned views, scopes, or workspaces `(V_A, V_B)` and a target
assertion ID, computes the erasure-fenced symmetric evidence delta
`(E_A \ E_B, E_B \ E_A)`, pools shareable evidence, re-evaluates the pooled
Subjective Logic / ASPIC+ stance, and classifies divergence into:

- `no-disagreement`: both views agree with zero unresolved conflict.
- `informational-resolvable`: asymmetric evidence explains the split; returns
  exact `missingForA`, `missingForB`, and `pooledStance`.
- `axiomatic-irreducible`: conflict persists even after pooling all shareable
  evidence; returns `sharedEvidenceRoots`, `stanceA`, `stanceB`, and
  `pooledConflictMilli`.
- `regime-divergent`: differing operating regimes (`--regime-a` vs `--regime-b`)
  account for the split.

- **Engine exports (`mneme_memory`):** `DisagreementKind`,
  `DisagreementReport`, `decompose_disagreement`,
  `decompose_disagreement_with_regimes`.
- **CLI command:**

```sh
mneme memory decompose-disagreement \
  --root <DIR> \
  --scope <SCOPE> \
  --assertion <ID> \
  [--root-b <DIR_B>] \
  [--scope-b <SCOPE_B>] \
  [--regime-a <STR>] \
  [--regime-b <STR>]
```

### 8. Conservation of Epistemic Warrant & Anti-Laundering Gate

Enforces epistemic warrant conservation across agent derivations and memory
writes: a derived claim cannot assert a stronger `EpistemicPosture` or higher
warrant than its weakest supporting premise lineage, blocking silent
speculation-to-fact laundering across multi-agent turns.

- **Engine exports (`mneme_memory`):** `DerivedClaimCandidate`,
  `EpistemicPosture`, `PremiseWarrant`, `WarrantDecision`, `WarrantViolation`,
  `audit_epistemic_warrant`, `check_warrant_conservation`.
- **CLI command:** `mneme agent audit-warrant`
