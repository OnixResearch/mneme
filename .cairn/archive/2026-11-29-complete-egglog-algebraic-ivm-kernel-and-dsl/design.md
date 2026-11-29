# Design: Complete Egglog Support (Kernel Proofs, Algebraic Constructors & Extraction, Incremental IVM, and DSL/CLI/MCP Surface)

## 1. Lean 4 Verified E-Graph Kernel (`mneme-core/crates/mneme-kernel/src/egraph.rs`, `proofs/kernel/MnemeKernelProofs/EGraph.lean`)
- Pure, `no_std`, Lean-translatable kernel functions governing e-graph decisions:
  - `canonical_pair_rep(left: u64, right: u64) -> u64`: deterministic smallest-key canonical selection (`min`); proved commutative, associative, idempotent, and order-invariant.
  - `classify_canonicalization_status(base: EpistemicStatus, accepted_rep: u64, proposed_rep: u64) -> EpistemicStatus`: two-tier epistemic stratification law; proved that `accepted_rep != proposed_rep` NEVER promotes to `Accepted` (`Accepted × Proposed = Proposed`), `Rejected` absorbs all, and `accepted_rep == proposed_rep` preserves `base`.
  - `union_stratum_status(rule_status: EpistemicStatus) -> EGraphStratum`: determines which union-find tiers receive a union edge (`Accepted` populates both; `Proposed` populates only the proposed overlay; `Rejected` is inactive).
  - `lattice_join_u64(op: KernelLatticeOp, left: u64, right: u64) -> u64` and `lattice_join_mask(left: u64, right: u64) -> u64`: proved commutative, associative, idempotent, and monotone.
  - `is_strictly_better_extraction(cand_cost: u64, cand_tie: u64, best_cost: u64, best_tie: u64) -> bool`: proved irreflexive, asymmetric, transitive, and deterministic under tie-breaking.

## 2. Algebraic Egglog & Cost-Based Extraction (`mneme-core/crates/mneme-datalog/src/egraph.rs`, `rules.rs`, `engine.rs`, `lib.rs`)
- **Nested Constructor Expressions (`TermExpr`) & Skolem `Action::Make`:**
  - `TermExpr::Leaf(Term)` | `TermExpr::Apply { constructor: String, args: Vec<TermExpr> }`.
  - `Action::Make { constructor: String, args: Vec<TermExpr>, into: Option<String> }` and `Action::UnionExpr { left: TermExpr, right: TermExpr }` (preserving existing `Action::Union { left: Term, right: Term }` 100% backwards-compatible).
  - Hashconsing: each canonicalized `ENode { constructor, args }` maps deterministically to a stable Skolem e-class ID (`Value::Record` `<eclass <hex>>` derived from BLAKE3 of `(constructor, canonical_args)` on first creation, and unified via `EClassTable` on congruence closure).
  - Algebraic congruence closure in `rebuild`: recanonicalize every stored `ENode` under both `accepted` and `proposed` tiers; whenever two e-nodes share the same `(constructor, canonical_args)`, merge their output e-class IDs in the appropriate epistemic tier (propagating `Proposed` if either e-node or any arg edge is `Proposed`-only).
- **Cost-Based Extraction (`CostModel`, `AstSizeCost`, `WeightedCost`, `ExtractedTerm`):**
  - Epistemic-stratified fixed-point Bellman-Ford extraction over `EClassTable`: `Accepted` stratum considers only `Accepted` e-nodes and `accepted` union-find; `Proposed` stratum considers all active e-nodes and reports whether extraction relied on any `Proposed` edge/e-node.
  - Strictly cycle-safe (bounded rounds; cyclic self-referential classes never loop and only extract finite acyclic witnesses) with deterministic cost + lexicographic tie-breaking.

## 3. Incremental E-Graph Maintenance in REPL/IVM (`mneme-core/crates/mneme-datalog/src/repl.rs`, `ivm.rs`)
- Retain live `eclasses: EClassTable` in `ReplSession` / `IvmView` and populate `Build::eclasses` on every step (`open`, `add_rule`, `retract_rule`, `advance`).
- **Incremental fast path:** When `add_rule` adds rules or `advance` delivers monotone additions (no deletions/retractions that invalidate prior unions/e-nodes), incrementally evaluate only new rules / delta tuples against existing `facts` and `eclasses`, merge new unions/e-nodes, run bounded congruence-closure `rebuild`, and update affected derived predicates while preserving untouched `reused_predicates`.
- **Exact scoped recomputation on retraction:** When `retract_rule` removes an e-graph rule or `advance` retracts facts feeding e-graph strata, recompute only affected strata while reusing unaffected non-egraph predicates, guaranteeing bit-for-bit parity with fresh `Service::build`.

## 4. `.mneme` DSL, CLI, MCP, & Skill (`mneme/crates/mneme-cli/`, `skills/mneme/SKILL.md`)
- **DSL (`dsl/{parser,compiler,check}.rs`):**
  - `rule union(LHS, RHS) :- body.` (supports variables, constants, and nested constructors like `add(X, 0)`).
  - `rule make(ctor(Args...), Var) :- body.`
  - `rule pred(K, merge(max|min|set-union, V)) :- body.`
  - `extract <expr> [stratum accepted|proposed] [cost ast_size|weighted ...]` statement evaluated in zero-write `mneme check` and emitted in `CheckReport` alongside `eclasses` summary.
- **CLI (`datalogcmd.rs`, `main.rs`):**
  - JSON rule bundle support for `actions` (`union`, `union_expr`, `make`) and `lattice_merge`.
  - `mneme memory eclasses` and `mneme memory extract` subcommands (plus optional e-class summary on query/check JSON).
- **MCP (`agentcmd/datalog_repl.rs`):**
  - Support `actions` and `lattice_merge` in `add_rule` JSON payloads.
  - Add `eclasses` and `extract` actions to `mneme_datalog_repl` (contract v1 additive).
- **Skill (`skills/mneme/SKILL.md`):** Document egglog `.mneme` authoring and `mneme_datalog_repl` `eclasses`/`extract`.
