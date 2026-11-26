# Design: Dual-Layer Mutation Testing & Oracle-Free Metamorphic / TLP Verification

## 1. Kernel Proof-Spec Mutation (`mneme-core/scripts/audit-kernel-spec-strength.mjs`)
- Systematically generate ~80–120 single-operator mutants across `crates/mneme-kernel/src/*.rs`: flip boolean literals/operators, swap enum return variants, perturb `<` ↔ `<=` boundary checks (`budget.rs`, `extent.rs`, `claim.rs`, `isolation.rs`).
- Parallelize Charon/Aeneas extraction + `lake build` per mutant in isolated temp workspaces; assert that **every non-equivalent mutant breaks at least one Lean theorem** in `MnemeKernelProofs/*.lean`. Any survivor pinpoints an under-specified kernel branch and requires strengthening the Lean spec.

## 2. Shell↔Kernel Boundary `cargo-mutants` Lane
- Configure `.cargo/mutants.toml` targeting the shell↔kernel adapter modules (`mneme-store/src/coordinator/{commit,sweep,publishing,recovery,validation}.rs`, `mneme-memory/src/{service,beliefs}.rs`, `mneme-datalog/src/lib.rs`, `mneme-sync/src/protocol.rs`).
- Wire a `just audit-mutants` command and scheduled CI workflow enforcing ≥90% non-equivalent mutant kill rate on authorization, isolation, and erasure branches.

## 3. Oracle-Free Metamorphic & TLP Suites (`mneme-eval/src/suites/metamorphic/`)
- **`mneme-recall` MRs:**
  1. *Foreign-Scope Non-Interference:* high-BM25 docs added to `project:birch` leave `project:cedar` rankings, scores, and excerpts byte-identical.
  2. *Idempotent Commutation:* committing identical sources in reversed or split batches yields identical lexical/vector/fused rankings.
  3. *Monotonic Exact-Term Boost & Retraction Exclusion:* appending exact query terms cannot demote a candidate below non-matching docs; retracting removes it without promoting others.
- **`mneme-datalog` TLP & Structural MRs:**
  4. *Conjunct/Rule Permutation & α-Renaming Invariance* across naive/semi-naive and `freejoin.rs`.
  5. *Ternary Logic Partitioning (TLP):* $Q(P) \cup Q(\neg P) \cup Q(P\text{ missing}) \equiv Q(\text{true})$ under `Complete` coverage.
  6. *Federation Sharding Invariance:* splitting one vault's scopes across primary + attached vaults yields identical derived tuples and epistemic status.
- **`mneme code index` MRs:**
  7. *Incremental/Full Confluence:* $k$-commit incremental `git diff` indexing produces identical active symbol entities, relations, and `SourceSpan`s as `--full` on HEAD.
  8. *Trivia Invariance:* whitespace/comment edits outside doc-refs preserve the extracted call/import symbol graph.

## Verification Plan
- `node mneme-core/scripts/audit-kernel-spec-strength.mjs` completes in `< 5 min` with 0 non-equivalent surviving kernel mutants.
- All 8 metamorphic suites pass across ≥100 randomized seed workspaces in `< 15s` and immediately catch injected scope-filter, Free Join column-order, or tombstone-selector faults.
