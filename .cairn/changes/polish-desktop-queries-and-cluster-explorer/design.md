# Design: Polish Desktop Inline `[mneme-query]` & Cluster Graph Explorer

## 1. Non-Blocking, Epistemically Honest Inline `[mneme-query]`
- **Async Background Evaluation:** Replace synchronous `of_datalog_blocks` inside `refresh_preview()` (`shell/desktop.rs:967-970`) with a debounced (e.g. 200 ms) background task dispatched via `LoadDispatch` keyed by `(note_id, preview_serial)`, opening the vault strictly via `open_read_only_with_cache`.
- **Honest Coverage Rendering (`views.rs:4129-4217`):** Display `revision`, `work`, and explicit status pills (`Complete` vs `Truncated` vs `Partial / Non-exhaustive`). When `rows.is_empty()` and `!exhaustive` (or `!absence_established`), render `"No matching rows found within budget (incomplete/non-exhaustive — absence not established)"` instead of `"No matching rows."`.
- **Cap Alignment:** Set `PER_NOTE_LIMIT` in `preview/queries.rs:7` to `mneme_doc::datalog::MAX_INLINE_QUERIES_PER_PREVIEW` (16), and render an explicit `"Per-note query limit (16) exceeded"` diagnostic for blocks >16.

## 2. Cluster Explorer State Machine & Rendering Fixes
- **Independent Serial Counters (`shell/desktop/cluster.rs:155-258`):** Split `state.cluster.serial` into `graph_serial`, `inspect_serial`, and `commit_serial` with separate `graph_loading` / `commit_in_flight` booleans. Clicking a node bumps only `inspect_serial`, never cancelling an in-flight `Loaded` or `DecisionCommitted` reload. Disable Accept/Reject controls whenever `commit_in_flight` is true.
- **Debounced Filtering:** Debounce `FilterText` (150–200 ms) before triggering SQLite reload + 96-step force layout.
- **Theme-Aware Canvas & Redraw Hygiene (`notes/cluster.rs:248, 307-316`):** Derive node/cluster label colors from `theme.palette().text` (and muted text for secondary labels). In `CursorMoved`, request a redraw **only** when actively dragging/panning or when the hovered `CanvasTarget` actually changes.
- **Widget ID & Keyboard Accessibility:**
  - Introduce a distinct `FOCUS_CLUSTER_FILTER` ID so `cluster.rs:456` never collides with `views/engine.rs:216` (`FOCUS_GRAPH_FILTER`).
  - Teach `StepSelection` (`Alt+J`/`Alt+K`) to step `proposed` edges (`CanvasTarget::Edge`) when `mode == Proposals` (or cycle nodes + edges), enabling 100% keyboard-driven `Alt+A`/`Alt+R` review.
  - Document `Alt+9` (`open_cluster_graph`), `Alt+J`/`Alt+K`, and `Alt+A`/`Alt+R` in `navigation/chords.rs:291-333` (`shortcut_legend`).

## Verification Plan
- `mneme-desktop` unit/headless tests covering:
  - Async `[mneme-query]` stale-serial drop & non-exhaustive empty-result warning text (never `"No matching rows."` when `truncated == true`).
  - Cluster Explorer interleaving `NodeInspected` during an in-flight `Loaded` / `DecisionCommitted` (assert `busy` clears and post-commit reload completes).
  - Hovering within the same non-target region emits `None` (no redraw storm); dark-mode label color != `Color::BLACK` on dark palette.
  - Keyboard-only `StepSelection` in Proposals mode selects a `CanvasTarget::Edge` and enables `Alt+A`/`Alt+R`.
