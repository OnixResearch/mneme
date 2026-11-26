# Tasks

## Phase 1 — Async & Honest Inline `[mneme-query]` Preview
- [ ] Move `of_datalog_blocks` off the UI thread onto debounced background `LoadDispatch` using `open_read_only_with_cache` (`shell/desktop.rs:967-970`, `preview/queries.rs:48-103`).
- [ ] Align `PER_NOTE_LIMIT` to `mneme_doc::datalog::MAX_INLINE_QUERIES_PER_PREVIEW` (16) and surface explicit `truncated`, `exhaustive`, `absence_established`, `work`, and `revision` diagnostics in `views.rs:4129-4217`.

## Phase 2 — Cluster Explorer State, Theme, Performance, & Keyboard Polish
- [ ] Split `state.cluster.serial` into `graph_serial`, `inspect_serial`, and `commit_serial` (`shell/desktop/cluster.rs:155-258`) and disable Accept/Reject buttons while `commit_in_flight` (`cluster.rs:1030-1045`).
- [ ] Debounce `FilterText` (`cluster.rs:91-94`) and assign a distinct `FOCUS_CLUSTER_FILTER` widget ID (`cluster.rs:456` vs `views/engine.rs:216`).
- [ ] Fix dark-mode label colors (`theme.palette().text`) and stop idle `CursorMoved` redraw storms in `notes/cluster.rs:248, 307-316`.
- [ ] Enable keyboard edge-stepping (`Alt+J`/`Alt+K`) in Proposals mode (`cluster.rs:383-404`, `desktop.rs:3488-3503`) and add `Alt+9` / graph chords to `shortcut_legend` (`navigation/chords.rs:291-333`).

## Phase 3 — Verification
- [ ] Add unit & headless regression tests in `mneme-desktop` covering every fix above and verify `just check`, `cargo-octet check -p mneme-desktop`, and `cargo test --locked -p mneme-desktop --all-targets --all-features` pass.
