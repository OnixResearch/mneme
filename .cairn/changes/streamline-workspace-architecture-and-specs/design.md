# Design: Workspace Decomposition, Single Spec Authority, and Doc-Freshness Gates

## 1. Monolith Decomposition & Kiln Claim-Unit Alignment

Split the top monoliths along clean domain boundaries and declare explicit claim units in `.cairn/claim-units.ncl`:

- **`mneme-core`:**
  - `crates/mneme-datalog/src/engine.rs` (`5,603` LoC) -> `interner.rs`, `relation.rs`, `seminaive.rs`, `magic.rs`, `standing.rs`, `provenance_arena.rs`, `budget.rs`.
  - `crates/mneme-store/src/coordinator/mod.rs` (`5,094` LoC) -> `commit.rs`, `recovery.rs`, `snapshot.rs`, `history.rs`, `custody.rs`, `publication.rs`.
  - `crates/mneme-memory/src/service.rs` (`5,090` LoC) -> `validate.rs`, `commit.rs`, `query.rs`, `epistemic.rs`, `retention_bridge.rs`.
  - `crates/mneme-api/src/service.rs` (`4,882` LoC) -> `dispatch.rs`, `recall_api.rs`, `write_api.rs`, `reasoning_api.rs`, `context_api.rs`.
- **`mneme`:**
  - `crates/mneme-desktop/src/shell/desktop.rs` (`5,007` LoC) & `views.rs` (`5,057` LoC) -> split by pane (`sidebar.rs`, `editor_pane.rs`, `inbox_pane.rs`, `research_pane.rs`, `graph_pane.rs`, `context_pane.rs`, `modals.rs`).
  - `crates/mneme-cli/src/codecmd.rs` (`3,824` LoC) -> `index.rs`, `query.rs`, `symbols.rs`.
- Add a lightweight structural check in `scripts/check-repo-policy.mjs` warning/failing on new production `.rs` files exceeding `1,500` LoC.

## 2. Single Active Change Authority & Auto-Generated Status Tables

- **Spec authority:** Freeze `openspec/changes/` once the 5 active Phase 20 capture changes are archived; all new capabilities and architectural changes live exclusively under `.cairn/changes/` with explicit `metadata.json` (`depends_on`) edges validated by `cairn change graph` and `scripts/openspec-slice.mjs`.
- **Generated doc blocks:** Add `scripts/sync-status-docs.mjs --check` (wired into `npm run check:docs`) that reads `docs/plan.json` + the latest admitted benchmark summary JSON and validates fenced `<!-- BEGIN GENERATED:STATUS -->` blocks in `README.md` so stale latency numbers can never persist across waves.
- **Archive compaction:** Compact historical append-only logs (`implementation-coverage.md`, `implementation-progress.md`) into dated archive snapshots so daily repo checkouts and agent context scans stay lean.

## 3. NO-GO Pruning & Octet Baseline Ratchet

- Audit `docs/experiments.json` and `crates/mneme-eval` for permanently closed `NO-GO` runtime paths (e.g., `#5` interaction-net runner beyond its archived kill-gate verdict receipt) and remove dead branches.
- Burn down the top 3 highest-frequency finding families in `octet-baseline.json` across `mneme` (`1,699` findings) and `mneme-core` (`1,474` findings), ratcheting `octet-baseline.json` strictly downward in CI.
