# Tasks

## Phase 1 — Global-Workspace Read Port & Provisional Consolidation Interface (#83)
- [x] Author Cairn change (`proposal.md`, `design.md`, `tasks.md`) under `.cairn/changes/add-global-workspace-interface/` and comprehensive specification in `docs/global-workspace-interface.md`.
- [x] Implement bounded Global-Workspace read port (`mneme.global-workspace-bundle.v1`) with strict `max_items` and `max_bytes` enforcement, zero retracted/superseded leakage, and explicit `conflict_flags` & `recent_retraction_flags` in `crates/mneme-cli/src/globalworkspace/`.
- [x] Implement provisional consolidation write & review lifecycle (`propose -> validate -> promote | reject`) with full provenance and clean post-promotion retraction support in `crates/mneme-cli/src/globalworkspace/`.
- [x] Expose library API from `crates/mneme-cli/src/lib.rs` and wire CLI commands (`mneme memory workspace-query`, `mneme memory propose-consolidation`, `mneme memory review-consolidation`).
- [x] Add comprehensive unit and end-to-end integration tests (`crates/mneme-cli/tests/global_workspace.rs`) covering hard budgets, zero retracted leaks, conflict/retraction flags, provisional isolation, explicit promotion/rejection, and selective source/claim retraction.
