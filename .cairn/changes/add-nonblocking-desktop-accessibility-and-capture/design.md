# Design: Non-Blocking Desktop Concurrency, Native AccessKit Bridge, and Capture Closeout

## 1. Multi-Lane Non-Blocking Desktop Command Pipeline

Replace the single global "one in-flight command" lock in `crates/mneme-desktop/src/shell/desktop.rs` with three typed lanes:

1. **Interactive Read Lane (preemptible, generation-fenced):** Note opens, vault search, backlinks, hover previews, graph/cluster projection, and version-history pages run concurrently off the UI thread with monotonic `request_gen: u64`; a newer navigation cancels/supersedes older in-flight reads cleanly instead of refusing input.
2. **Serialized Commit Lane (FIFO bounded queue, never preempts mid-commit):** Draft saves, note renames, proposal accepts/dismisses, and board property edits queue deterministically against the latest committed revision with explicit stale-base conflict recovery.
3. **Long-Running Job Lane (cancellable with live progress):** Exports, Graph/Office imports, Datalog queries, voice transcription, web clipping, and sync run independently with explicit `Cancel` actions surfaced in the command palette and live-announcement status bar.

## 2. Upstream Rising-Tide `accesskit_winit` Bridge (`brittonr/iced` + `brittonr/rats`)

Per Mneme's existing semantic seam (`docs/accessibility.md`):

- **In `brittonr/iced` (`mneme/accesskit` branch -> upstream):** Wire `accesskit_winit::Adapter` into `iced_winit` window creation and event forwarding (`WindowEvent::Focused`, initial tree activation callback, `ActionRequest` routing back into shell messages).
- **In `brittonr/rats`:** Expose `iced_widgets::semantics::NativeAccessibility::Supported` and a typed bridge sink consuming `accesskit::TreeUpdate`.
- **In `mneme-desktop`:** Implement the thin 1:1 converter from `mneme_desktop::shell::accessibility::TreeUpdate` to `accesskit::TreeUpdate` inside `AccessKitBridge::apply_update`, pushing incremental diffs on every focus change, pane switch, modal open/close, and `Role::Status` / `Role::Alert` live announcement.

## 3. Phase 20 Capture Qualification Matrix

Close the 5 active OpenSpec changes systematically using retained receipts:

- **`add-native-ink`:** Qualify real ELAN stylus input, stroke persistence, undo/redo, and canvas export on `aspen3` Wayland (`niri`).
- **`add-live-dictation`:** Qualify pinned `sherpa-onnx` local WebSocket streaming server, stop/cancel/disconnect custody fencing, and commit integrity.
- **`add-handwriting-pages`:** Qualify pinned local handwriting/OCR recognizer over unseen handwritten pages with region-linked recognized-text review and erasure propagation.
- **`add-android-media`:** Build, sign, install, and verify `crates/mneme-android` Gradle-free APK on a real Android device via `tools/build-mneme-android.sh --verify` (voice/ink/image capture + Syncthing/media-exchange round-trip).
- **`evaluate-capture-workflows`:** Produce the consolidated hardware-qualified capture report in `docs/capture-evaluation.md` and archive all 5 changes cleanly.
