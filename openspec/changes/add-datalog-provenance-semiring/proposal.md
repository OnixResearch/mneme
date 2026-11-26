# Add algebraic epistemic provenance semiring and Why-Not explanations to mneme-datalog

## Why

`mneme-datalog` previously attached flat or truncated `supports` lists to derived
tuples without tracking algebraic epistemic strength across joins and unions,
and offered no read-only way to diagnose why an expected ground atom (such as an
ATMS `unblocked_retest_candidate` from
[#100](https://github.com/OnixResearch/mneme/issues/100)) was not derived. Issue
[#133](https://github.com/OnixResearch/mneme/issues/133) adds both Green,
Karvounarakis, and Tannen (PODS 2007) epistemic provenance semiring tracking and
bounded Why-Not provenance (`explain_missing` / `mneme memory explain-missing`).

## What Changes

- Implement `EpistemicStatus` (`Accepted > Proposed > Rejected`) as a
  commutative idempotent semiring `(K, +, ×, Rejected, Accepted)` in
  `mneme-datalog`, where `join` (`×`) takes the weakest premise (`Accepted ×
  Proposed = Proposed`, `Rejected × Accepted = Rejected`) and `union` (`+`)
  takes the strongest independent derivation (`Proposed + Accepted = Accepted`),
  propagated deterministically alongside `supports` on `Premise`, `Derivation`,
  `FactData`, and `QueryRow` (including aggregates and truncated supports).
- Implement bounded, read-only `explain_missing` (Why-Not provenance) on
  `mneme_datalog::Build` and `mneme_datalog::Service` explaining why a target
  ground atom was not derived: missing base facts, missing derived subgoals,
  missing existential matches, blocking stratified negation (with blocker
  derivations and epistemic status), unmet rule body constraints (`Compare` or
  aggregate value mismatches), or work/row/depth/coverage budget cutoffs.
- Expose `mneme memory explain-missing` in `mneme-cli` and include `epistemic`
  provenance in `mneme memory query` JSON output and `mneme-api` derivation
  serialization.
- Add semiring law tests, non-promotion integration tests, and Why-Not ATMS
  verdict fixture tests covering missing premise, active negation blocker,
  unmet constraint, and budget cutoff.

## Capabilities

### New Capabilities

- `datalog-provenance-semiring`: algebraic epistemic provenance semiring and
  bounded read-only Why-Not provenance (`explain_missing` / `mneme memory
  explain-missing`) extending `add-datalog-views` and `add-datalog-join-planning`.

### Modified Capabilities

- `datalog-views`: derived rows carry algebraic `epistemic` provenance alongside
  `supports`, and builds support bounded read-only Why-Not diagnostics.
