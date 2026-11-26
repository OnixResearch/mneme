# Why

Verification audit (`theory-verification`) found two high-leverage blind spots in Mneme's formal proof and test-oracle methodology:

1. **Formal-spec vacuity & shell↔kernel glue are unaudited (`mneme-core/scripts/verify-kernel-proofs.mjs:209-235`):** `verify-kernel-proofs.mjs` checks only syntactic presence of each `pub fn` in `inventory.json`'s `subjects` list — a trivial totality theorem satisfies coverage even if a behavioral branch of a kernel function is unconstrained by any `iff` theorem. Meanwhile imperative shell adapters (`commit.rs:107-122`, `sweep.rs:211-215`, `publishing.rs:189-211`, `recovery.rs:178-219`, `mneme-memory/src/service.rs`, `mneme-sync/src/protocol.rs`) assemble `*Facts` and dispatch `*Decision` outside Lean's sight with no mutant-kill audit.
2. **Oracle bottleneck in `mneme-eval` (`suites/recall.rs:1-6`, `suites/datalog.rs:1-14`, `codecmd.rs:17-46`):** All evaluation suites rely on hand-authored gold expectations, leaving domain-level algebraic invariants (foreign-scope non-interference, commit-order commutation, Datalog TLP predicate partitioning, federation sharding invariance, and incremental vs `--full` code-index confluence) untested on arbitrary inputs.

**Research Basis:** Y. Jia & M. Harman, *An Analysis and Survey of the Development of Mutation Testing* (IEEE TSE 37(5), 2011; DeMillo, Lipton, Sayward 1978); T. Y. Chen et al., *Metamorphic Testing: A Review of Challenges and Opportunities* (ACM CSUR 51(1), 2018); M. Rigger & Z. Su, *Finding Bugs in Database Systems via Query Partitioning (TLP)* (OOPSLA 2020).

# What Changes

- Add **Layer A (Lean formal-spec mutation audit):** `mneme-core/scripts/audit-kernel-spec-strength.mjs` injecting targeted first-order Rust mutants into `crates/mneme-kernel/src/*.rs`, re-extracting via Charon/Aeneas + `lake build`, and requiring a **100% Lean theorem-kill rate** (0 non-equivalent surviving mutants).
- Add **Layer B (shell↔kernel `cargo-mutants` lane):** scheduled/on-demand mutation testing scoped to the ~15 shell↔kernel adapter files with a ≥90% non-equivalent kill ratchet on authorization, isolation, and erasure gates.
- Add **8 oracle-free Metamorphic & TLP suites** under `mneme/crates/mneme-eval/src/suites/metamorphic/` covering `mneme-recall`, `mneme-datalog` (incl. Free Join & federation), and `mneme code index`.
