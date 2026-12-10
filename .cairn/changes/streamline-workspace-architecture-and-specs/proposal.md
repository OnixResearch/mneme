# Why

After 18 waves of rapid feature expansion, Mneme spans **~832,000 lines of Rust** (`483k` in `mneme`, `349k` in `mneme-core`), `52` documentation files exceeding `1 MiB` (including `265 KiB` `implementation-coverage.md`, `260 KiB` `implementation-progress.md`, `137 KiB` `benchmarks.md`, and `62 KiB` `README.md`), **two parallel spec systems** (`openspec/` + `.cairn/`), and **~3,170 baseline Octet lint exceptions** (`2.18 MiB` `octet-baseline.json` in `mneme` plus `1,474` in `mneme-core`).

This complexity imposes a severe daily engineering tax:
- **Monolith source files** (`5,603`-line `mneme-datalog/src/engine.rs`, `5,094`-line `mneme-store/src/coordinator/mod.rs`, `5,090`-line `mneme-memory/src/service.rs`, `5,057`-line `mneme-desktop/src/shell/desktop/views.rs`, `5,007`-line `desktop.rs`, `4,882`-line `mneme-api/src/service.rs`) bottleneck parallel Rust compilation, slow agent edits, and trigger avoidable merge/Kiln claim conflicts.
- **Documentation drift:** `README.md` still reports pre-Wave-17 `0.5 s` note switches and `1.4 s` saves at 10k notes despite Wave 18's `3.46 ms` / `14.6 ms` measurements, because status/benchmark summaries are manually prose-maintained rather than generated from canonical JSON receipts.
- **Dead / permanently closed experiment weight:** Permanently `NO-GO` experiments (such as `#5` interaction nets) and unmaintained optional code paths still compile and add lint/test surface.

Paying down this structural tax multiplies developer and agent velocity across every subsequent wave.

# What Changes

- **Decompose 5,000-line monoliths (`mneme-core` + `mneme`):** Split all source files exceeding `1,500` LoC in hot-edit crates (`mneme-datalog`, `mneme-store`, `mneme-memory`, `mneme-api`, `mneme-desktop`, `mneme-cli`) into cohesive submodules with narrow Kiln claim-unit boundaries.
- **Unify change-spec authority (`mneme`):** Consolidate active change tracking cleanly onto `.cairn/` (retaining archived `openspec/` baselines as read-only historical specs) and add a repo check preventing divergent duplicate active plans.
- **Receipt-generated status & benchmark tables (`mneme`):** Generate `README.md`'s scaling/status summary block and `docs/benchmarks.md` summary header from canonical `gate.json` / `plan.json` receipts, with `scripts/check-docs.mjs` failing closed on drift.
- **Dead-code pruning & Octet baseline burn-down (`mneme-core` + `mneme`):** Remove permanently closed `NO-GO` runtime paths (keeping archived verdict receipts and regression tests only where required), and establish a monotonic Octet baseline ratchet cutting accepted exceptions by `>= 50%`.

# Kill Gate & Non-Claims

- **Pre-registered adoption gate:**
  - Zero production source files (excluding generated/test fixtures) exceed `1,500` LoC across `crates/mneme-desktop/src`, `crates/mneme-cli/src`, `mneme-datalog/src`, `mneme-store/src`, `mneme-memory/src`, and `mneme-api/src`.
  - `scripts/check-docs.mjs` verifies zero drift between `README.md` status/latency claims and canonical `gate.json` / `plan.json`.
  - Measurable `>= 25%` reduction in incremental `cargo check` / `clippy` turnaround on common edits and `>= 50%` reduction in `octet-baseline.json` finding count.
  - Zero behavioral regressions across `just check`, `just rust-test`, `just acceptance`, and `just proofs`.
- **Non-claims:** Refactoring preserves all public CLI, MCP, Preserves schema, and SDK wire contracts unchanged.
