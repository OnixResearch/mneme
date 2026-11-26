# Tasks

## Phase 1 — `mneme-lexical-bm25f-v3` (`mneme-core/crates/mneme-recall` & `mneme-eval`)
- [x] Implement typed fields (`TitleOrLabel`, `HeadingOrSymbol`, `BodyOrValue`, `Metadata`) and pre-saturation BM25F scoring in `mneme-recall/src/{model,lookup,engine}.rs`, merging `source.path-hint` into its owning source and adding camelCase/snake_case symbol sub-tokenization.
- [x] Wire BEIR `(title, text)` directly into `TitleOrLabel`/`BodyOrValue` in `mneme-eval/src/benchmark/beir.rs:159` and add multi-field + code-symbol suites in `mneme-eval/src/suites/ranking.rs`.

## Phase 2 — Deterministic CPM Leiden (`mneme-desktop`)
- [x] Implement `mneme/crates/mneme-desktop/src/model/leiden.rs` (canonical `RecordId` order, bounded iterations, CPM $\gamma \in \{0.1, 0.25, 0.5\}$, epistemic edge weights) and wire `ClusterGrouping::Community` + `proposed_bridge_edges` into `cluster.rs`.
- [x] Add connectedness, bridge-separation, non-promotion, permutation-invariance, and `< 1 ms` latency tests in `mneme-desktop/tests/cluster.rs`.

## Phase 3 — Verification
- [x] Re-pin `mneme` across all 5 pin files and verify `just rust-check`, `octet-all`, `just check`, `mneme-desktop`, and `mneme-eval` ranking/BEIR checks pass.
