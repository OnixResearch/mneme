# Tasks

## Non-Blocking Desktop Shell (`OnixResearch/mneme`)
- [ ] Refactor `crates/mneme-desktop/src/shell/desktop.rs` and `commands.rs` from single-command exclusion to three typed lanes (preemptible Read lane, serialized FIFO Commit lane, cancellable Long-Running Job lane).
- [ ] Add concurrent dispatch, cancellation, and stale-generation drop integration tests in `crates/mneme-desktop/src/shell/desktop/tests.rs` verifying zero "second command refused" stalls during background jobs.

## Native Screen-Reader Bridge (`brittonr/iced` + `brittonr/rats` -> `OnixResearch/mneme`)
- [ ] Under narrow Kiln claims in `brittonr/iced` and `brittonr/rats`, integrate `accesskit` + `accesskit_winit` into the window event loop and expose the typed `TreeUpdate` sink + `ActionRequest` forwarding.
- [ ] Pin the updated `brittonr/iced` and `brittonr/rats` revisions in `mneme` and implement the 1:1 `AccessKitBridge` adapter in `crates/mneme-desktop/src/shell/desktop/accessibility.rs`.
- [ ] Add a headless/Xvfb AT-SPI smoke test verifying live landmarks, focused node updates, and polite/assertive live announcements, and update `docs/accessibility.md`.

## Phase 20 Capture Hardware Qualification (`OnixResearch/mneme`)
- [ ] Run hardware/model qualification for `add-handwriting-pages`, `add-native-ink`, `add-live-dictation`, `add-android-media`, and `evaluate-capture-workflows` (or record explicit scoped deferrals where hardware prerequisites are unavailable).
- [ ] Archive completed Phase 20 changes in `openspec/changes/archive/`, update `docs/plan.json` and `docs/capture-evaluation.md`, and pass `just check` + `just rust-test`.
