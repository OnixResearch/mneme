# Design: Egglog Relational E-Graphs & Epistemic Equality Saturation over Free Join

## 1. Epistemic-Stratified `EClassTable` (`mneme-core/crates/mneme-datalog/src/egraph.rs`)
- **Deterministic Canonicalization:** Union-Find chooses the lexicographically smallest `RecordId` (or `Value` key) as canonical representative regardless of insertion or rule firing order.
- **Two-Tier Epistemic Stratification (Zero Silent Promotion):**
  - `accepted_uf`: populated strictly from `Accepted` rules/unions (e.g., identical verified `external-id`, accepted `same_as` relations).
  - `proposed_uf`: clones/overlays `accepted_uf` with `Proposed` equivalences (`ast_clone_of`, heuristic aliases). Any fact canonicalized using an edge present only in `proposed_uf` has its epistemic tag joined with `EpistemicStatus::Proposed`, guaranteeing `Accepted × Proposed = Proposed`.
- **Congruence Closure & Free Join Integration:** On each `rebuild` pass, recanonicalize `FactTrie` (`freejoin.rs:10-26`) and merge lattice-valued functional head columns via monotonic join, charging every union/rebuild step to `Budget::charge`.

## 2. Rule Syntax & Bounds
- Extend `mneme-datalog` rule head AST with `Action::Union { left: Term, right: Term }` (and optional functional lattice merge column) validated in `rules.rs` for range restriction and stratification.
- Bound maximum e-graph rebuild rounds and total unions under `Limits`.

## Verification Plan
- **Scale & Determinism:** On a 1,000-entity / 50-cluster federated alias + `ast_clone_of` graph, `Action::Union` converges in $\le 3$ rebuild rounds with $\ge 20\times$ fewer work units and materialized rows than transitive-symmetric `same_as` rules, invariant to record insertion order.
- **Non-Promotion:** Joining `Accepted` `calls(A, B)` with `Proposed` `union(A, A')` yields `EpistemicStatus::Proposed` and 0 canonical mutations.
