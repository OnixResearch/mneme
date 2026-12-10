# Design: Epistemic Warrant Conservation Gate (Anti-Laundering)

## Conservation Law & Pure Charon-Subset Decision Function

In `crates/mneme-kernel`, define a pure, allocation-free (or bounded-slice), Charon-subset decision function `check_warrant_conservation` suitable for future Lean 4 extraction via Charon/Aeneas:

- **Epistemic Posture Lattice:** Total order `Speculative < Proposed < Provisional < Accepted` (encoded as a `u8`-repr enum).
- **Inputs:**
  - `claimed_posture: EpistemicPosture`
  - `claimed_belief_scaled: u64` (exact fixed-point in `[0, 1_000_000]`)
  - `min_premise_posture: EpistemicPosture` (computed over the non-empty `read_set` premises; if any premise is `RegimeDrifted`, its effective posture is capped at `Speculative`)
  - `fused_premise_belief_scaled: u64` (lineage-collapsed, trust-discounted Subjective Logic belief of the premise set)
  - `has_independent_oracle_verdict: bool` (true only if the write attaches a newly verified, in-regime `OracleVerdict` outside the prior `read_set`)
  - `policy: WarrantGatePolicy` (`Downgrade` | `Refuse`)
- **Conservation Invariants:**
  - Unless `has_independent_oracle_verdict == true`:
    1. `effective_posture = min(claimed_posture, min_premise_posture)`
    2. `effective_belief = min(claimed_belief_scaled, fused_premise_belief_scaled)`
  - If `claimed_posture > min_premise_posture` or `claimed_belief_scaled > fused_premise_belief_scaled`:
    - Under `WarrantGatePolicy::Refuse`: return `WarrantDecision::Refused { violation }`.
    - Under `WarrantGatePolicy::Downgrade`: return `WarrantDecision::Downgraded { posture: effective_posture, belief: effective_belief, violation }`.
  - Otherwise return `WarrantDecision::Admitted`.

## Post-Generation Anti-Laundering Gate (`audit_epistemic_warrant`)

In `crates/mneme-memory`, `audit_epistemic_warrant(snapshot, candidate_write, policy)`:
1. Resolves every `RecordId` in `candidate_write.read_set` (failing closed if a referenced premise is missing or unreadable in scope).
2. Checks `RegimeDriftWatch` status for every premise (from `add-validity-envelopes-and-regime-drift`).
3. Computes the lineage-collapsed, trust-discounted fused premise opinion (from `add-read-set-lineage-independence` and `add-calibrated-trust-discounting`).
4. Calls `mneme_kernel::warrant::check_warrant_conservation` and returns a structured `WarrantAuditReport` recording the decision, violated invariants, premise floor, and resulting capped posture/belief.

## Posture-Tagged `mneme_compile_context` & CLI (`mneme agent audit-warrant`)

- `mneme_compile_context` tags each emitted memory snippet with its canonical `[posture=...; belief=...; regime=...]` metadata alongside `context_read_set`, so LLM prompts explicitly see epistemic posture ceilings before generation.
- `mneme agent audit-warrant [--candidate <path.json>] [--record <id>] [--policy downgrade|refuse] [--json]` runs `audit_epistemic_warrant` against a candidate write or existing workspace record and exits non-zero when `Refused` (or when `--strict` is set on `Downgraded`).
