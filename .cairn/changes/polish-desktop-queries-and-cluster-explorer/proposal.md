# Why

Post-merge audit of `mneme-desktop` (`mneme@73a3e41`) uncovered UI-thread freezes, epistemic non-honesty in inline query rendering, and state/rendering/keyboard bugs in the newly merged inline `[mneme-query]` preview (`#94`) and Cluster Graph Explorer (`#108`):

1. **Synchronous UI-thread freezes & hidden truncation in `[mneme-query]` (`Integration #3`):**
   - `crates/mneme-desktop/src/shell/desktop.rs:967-970` + `preview/queries.rs:48-103` execute `of_datalog_blocks` synchronously inside `refresh_preview()` on **every editor keystroke**, opening a read-write workspace handle and running up to 8 Datalog queries (up to 1–2 s each) on the UI thread.
   - `shell/desktop/views.rs:4129-4217` (`datalog_query_block`) omits `truncated`, `exhaustive`, `absence_established`, `work`, and `revision`, printing `"No matching rows."` even when results were truncated or partial (violating Mneme's non-absence honesty invariant).
   - `preview/queries.rs:7` caps at `PER_NOTE_LIMIT = 8` vs `mneme_doc::datalog::MAX_INLINE_QUERIES_PER_PREVIEW = 16`, causing blocks 9–16 to display a misleading `"The Datalog query runs once the workspace is loaded."` message (`views.rs:4207`).
2. **Cluster Explorer `serial` race, dark-mode illegibility, redraw storm, ID collision, & keyboard navigation gap (`Integration #7`, `B4`):**
   - `shell/desktop/cluster.rs:155-258`: `Loaded`, `NodeInspected`, `EdgeInspected`, and `DecisionCommitted` share one `state.cluster.serial`. Clicking a node while a graph load or commit is in flight bumps `serial`, silently dropping `Loaded`/`DecisionCommitted`, leaving `busy = true` stuck permanently and skipping reload. Accept/Reject buttons (`cluster.rs:1030-1045`) remain clickable while `busy`.
   - `notes/cluster.rs:248, 307-316`: `label_text` hardcodes `iced::Color::BLACK` (invisible in dark mode); `CursorMoved` returns `Action::request_redraw()` on every hover pixel even when idle.
   - `cluster.rs:456` vs `views/engine.rs:216`: Both mount `text_input(...).id(FOCUS_GRAPH_FILTER)` concurrently, breaking `Ctrl+5` focus.
   - `cluster.rs:91-94`: `FilterText` triggers a full SQLite scan + 96-step force layout on every keystroke without debouncing.
   - `cluster.rs:383-404` & `desktop.rs:3488-3503`: `Alt+J`/`Alt+K` (`StepSelection`) only steps `graph.nodes`, never `CanvasTarget::Edge`, making keyboard-only `Alt+A`/`Alt+R` review in Proposals mode unreachable; `open_cluster_graph` (`Alt+9`) and `graph_next`/`graph_previous` are missing from `shortcut_legend` (`navigation/chords.rs:291-333`).

# What Changes

- Move desktop inline `[mneme-query]` evaluation off the UI thread onto debounced background `LoadDispatch` using `open_read_only_with_cache`, align the per-note cap to `MAX_INLINE_QUERIES_PER_PREVIEW = 16`, and render explicit `truncated`/`exhaustive`/`absence_established`/`work`/`revision` badges (never claiming `"No matching rows."` on non-exhaustive results).
- Split Cluster Explorer `serial` into independent `graph_serial`, `inspect_serial`, and `commit_serial` counters, disable Accept/Reject while `commit_in_flight`, and debounce `FilterText`.
- Fix dark-mode label colors (`theme.palette().text`), eliminate the `CursorMoved` hover redraw storm, assign a unique `FOCUS_CLUSTER_FILTER` widget ID, add keyboard edge-stepping (`Alt+J`/`Alt+K` in Proposals mode or dedicated chord), and register `Alt+9` / graph chords in `shortcut_legend`.
