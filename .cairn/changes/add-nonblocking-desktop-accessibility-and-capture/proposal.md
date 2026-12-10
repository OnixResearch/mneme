# Why

Three human-facing product gaps keep `mneme-desktop` and `mneme-android` from feeling effortlessly responsive and complete:

1. **Single-command blocking in the desktop shell (`README.md`):** Outside of page fetch and voice transcription cancellation, the desktop shell runs one dispatched command to completion and **refuses a second command** until the running one answers. Under heavy operations (export, graph import, Datalog query, search, backup), interactive navigation and editing stall or fail closed with busy refusals.
2. **Unbridged OS screen-reader accessibility (`docs/accessibility.md`):** `mneme-desktop` already projects, diffs, and gates a complete AccessKit-aligned semantic tree (`AccessibilityTree`, `TreeUpdate`, `AccessKitBridge`, deterministic keyboard focus traversal, WCAG 2.2 AA text & 3:1 focus-ring contrast). Yet VoiceOver, Orca, and NVDA receive nothing because the pinned `brittonr/iced` (`92cf9ec`) and `brittonr/rats` (`6be26efd`) forks lack the thin `accesskit` / `accesskit_winit` OS adapter seam (`NATIVE_ACCESSIBILITY == Unsupported`).
3. **Five unfinished Phase 20 capture changes (`docs/plan.json`):** `add-handwriting-pages`, `add-native-ink`, `add-live-dictation`, `add-android-media`, and `evaluate-capture-workflows` remain stuck `in_progress` without real-hardware / real-model qualification, leaving the product status permanently at "capture qualification in progress".

Fixing the desktop command queue & cancellation architecture, landing the upstream `accesskit_winit` bridge in `brittonr/iced` + `brittonr/rats` (Rising-Tide), and closing or formally dispositioning all five Phase 20 capture changes delivers a polished, accessible, genuinely non-blocking human workspace.

# What Changes

- **Non-blocking cancellable desktop worker pipeline (`mneme`):** Decouple read-only background tasks (note open, search, backlinks, Datalog, export, transcription, web clip, sync) from serialized write commits using per-lane cancellation tokens and generation fencing in `crates/mneme-desktop/src/shell/desktop/`, eliminating "second command refused" UX failures while keeping single-writer commit ordering intact.
- **Upstream native OS screen-reader bridge (`brittonr/iced` + `brittonr/rats` -> `mneme`):** Implement the `accesskit` + `accesskit_winit` window event-loop integration upstream in `brittonr/iced` and expose `AccessKitBridge::apply_update(TreeUpdate)` through `brittonr/rats`, flipping `NativeBridgeStatus::current().is_native_supported` to `true` on Linux (AT-SPI) and macOS (NSAccessibility) without redesigning Mneme's semantic projection.
- **Hardware qualification or explicit scope disposition for Phase 20 capture (`mneme`):** Run real-device verification on `aspen3` (ELAN stylus ink, live `sherpa-onnx` dictation, handwriting OCR, Android APK build + ADB device smoke for `mneme-android` media) for all five active Phase 20 changes, archiving qualified capabilities and explicitly scoping/deferring any hardware-blocked sub-items.

# Kill Gate & Non-Claims

- **Pre-registered adoption gate:**
  - Interactive editing, navigation, and search remain responsive (`< 50 ms` UI dispatch) while background export, transcription, Datalog query, or import runs concurrently; cancelling any background read/job cleanly drops stale completions via generation fencing with zero draft corruption.
  - `NativeBridgeStatus::current().is_native_supported == true` on Linux/macOS, verified by an automated AT-SPI tree inspection smoke test against the live `mneme-desktop` window in Xvfb/headless Wayland.
  - All 5 Phase 20 capture entries in `docs/plan.json` transition out of indefinite `in_progress` into archived `implemented` with hardware receipts (or explicit documented deferral).
- **Non-claims:** Does not introduce multi-user live CRDT co-editing or relax Mneme's draft-custody and revision-fenced save guarantees.
