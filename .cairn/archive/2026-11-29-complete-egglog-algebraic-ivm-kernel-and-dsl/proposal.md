# Why

Wave 3 Stage 3 (`add-egglog-epistemic-egraphs`) landed a projection-local epistemic-stratified relational e-graph (`UnionFind`, `EClassTable`, `Action::Union`, `LatticeMerge`) in `mneme-datalog`, but four major gaps remain before Mneme has complete, end-to-end Egglog support:

1. **No Lean 4 formal verification of e-graph invariants:** Canonical representative determinism, `Accepted × Proposed = Proposed` non-promotion, lattice join monotonicity, and deterministic extraction tie-breaking live only in `mneme-datalog` tests rather than `mneme-kernel` + `proofs/kernel/`.
2. **Flat relational unions only (no algebraic Egglog):** `mneme-datalog` lacks nested algebraic constructors, hashconsed Skolem fresh e-class creation (`Action::Make`), algebraic congruence closure over e-nodes, and epistemic-stratified cost-based extraction (`AstSizeCost`, `WeightedCost`).
3. **Full-rebuild fallback in REPL/IVM:** `repl.rs` bypasses incremental maintenance whenever `bundle_has_rules` is true, and drops `Build::eclasses` on incremental commits.
4. **Rust-API-only surface:** `.mneme` / `[mneme]` DSL, `mneme` CLI (`memory query`, `memory eclasses`, `memory extract`, `check`), `mneme_datalog_repl` MCP tool, and `skills/mneme/SKILL.md` do not expose `union`, `make`, `merge`, e-class inspection, or cost-based extraction.

# What Changes

- **Lean 4 Kernel Formalization (`mneme-core`):** Add `mneme_kernel::egraph` and `proofs/kernel/MnemeKernelProofs/EGraph.lean` proving deterministic canonical selection, two-tier epistemic non-promotion (`Accepted × Proposed = Proposed`), union-find merge laws, lattice join semilattice laws, and extraction cost total ordering (0 `sorry`s, standard axioms only), and call `mneme_kernel::egraph` directly from `mneme_datalog::egraph`.
- **Algebraic Egglog & Incremental IVM (`mneme-core`):** Extend `mneme-datalog` with nested algebraic constructor terms (`TermExpr`), `Action::Make` hashconsed Skolem e-classes, e-node congruence closure across `rebuild`, cycle-safe epistemic-stratified cost-based extraction (`CostModel`, `AstSizeCost`, `WeightedCost`), and incremental e-graph maintenance in `ReplSession` / `ivm` preserving live `Build::eclasses`.
- **DSL, CLI, MCP, & Skill Exposure (`mneme`):** Add `union(...)`, `make(...)`, nested constructor terms, `merge(max|min|set-union, ...)`, and `extract` directives to `.mneme` / `[mneme]` DSL + `mneme check`; add `actions`, `lattice_merge`, `eclasses`, and `extract` support to CLI JSON bundles, `mneme memory eclasses` / `mneme memory extract`, `mneme_datalog_repl` MCP tool, and `skills/mneme/SKILL.md`.
