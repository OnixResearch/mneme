# Tasks

## Phase 1 — Three-Valued Epistemic Negation
- [ ] Add Kleene epistemic negation (`¬Accepted = Rejected`, `¬Proposed = Proposed`, `¬Rejected = Accepted`) to `mneme_kernel::epistemic` (with Lean 4 proof update) and `mneme-datalog` rule evaluation, preserving backward compatibility.
- [ ] Add `oracle-verdict-rules.json` regression tests verifying `Proposed` vs `Rejected` vs `Accepted` falsifications on `open_hypothesis`.

## Phase 2 — K-Relation Z-Sets & Semi-Naive Free Join
- [ ] Upgrade `mneme-datalog/src/zset.rs` and `ivm.rs` to per-epistemic-level K-relation Z-sets, eliminating `populate_refreshed_component_rows` full recomputation.
- [ ] Unify `ReplSession` on incremental Free Join delta tries (`ΔR ⋈ S`) and upgrade `engine.rs:1470-1500` recursive fixpoints to semi-naive Free Join.
- [ ] Verify ≥5× work reduction on deep `blast_radius`/`dep_reach` closure and exact equivalence vs fresh `Service::build`.

## Phase 3 — Justification Hypergraph & Certified Prolog Proofs
- [ ] Implement bounded content-addressed justification DAG in `mneme-datalog` powering multi-conjunct Why-Not and $O(\Delta)$ IVM invalidation.
- [ ] Implement host-side proof certificate verification in `mneme-prolog` against the sealed `InputImage` (`Feature::CertifiedProofs`), propagating `EpistemicStatus`.
- [ ] Run full `mneme-core` (`just proofs`, `just rust-check`, `just octet`, `octet-all`) and `mneme` (`just check`, `mneme-cli` tests) gates.
