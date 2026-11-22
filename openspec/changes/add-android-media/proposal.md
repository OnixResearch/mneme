# Capture and exchange native Android media

## Why

The Android companion can capture text into a folder vault but cannot retain a
voice recording or a photographed/scanned notebook page. Issue
[#53](https://github.com/OnixResearch/mneme/issues/53) requires capture while
offline, truthful permission/lifecycle recovery, inspection of the original,
shared recognition/correction, and signed media exchange with a desktop.

## What Changes

- Add foreground microphone acquisition, system document intake and delegated
  camera capture through a Java NativeActivity bridge, packaged with javac/d8
  without Gradle. No background recording or automatic permission grant.
- Journal each capture privately with an independent random identity, original
  SHA-256, vault/scope binding, intake/time metadata and explicit states. Admit
  original bytes through the shared audio/pages library before recognition;
  recover the same source/note after uncertain completion rather than duplicate
  it. Denial/cancellation never authorizes admission of leftover bytes.
- Add a phone Media route for retained images and native PDF page renders,
  original audio playback and passage seeking, shared selected text, preserved
  classifications/telemetry, corrections and alternatives. Search opens the
  exact capture/text revision and location rather than retargeting a stale hit.
- Extract the existing signed folder exchange from the CLI into
  `notes::exchange`; migrate the CLI and phone to the same implementation.
  Keys/trust and SQLite remain device-private. Pending/corrupt assets expose
  progress and retry through the existing engine manifest/chunk/barrier policy.
- Preserve text quick capture, native suspend/resume surface recreation, and
  InkSurface's writing-before-scroll routing. Native ink geometry and live
  dictation are separate changes, not reimplemented here.

## Capabilities

### New Capabilities

- `android-media`: foreground recording and page intake, owned offline recovery,
  phone original/review navigation, and shared signed folder media transport.

### Modified Capabilities

None. This extends the Android companion, phone reading, voice notes,
recognized-text review and media exchange baselines without rewriting them.

## Impact

`crates/mneme-android` manifest/activity/provider/player/JNI/runner,
`tools/build-mneme-android.sh`, `shell::mobile::{capture,capture_ui,media,transport}`,
owned audio intake, shared decode, `notes::exchange`, and CLI dispatch. Source
fixtures exercise production custody/navigation; physical capture, playback,
PDF coordinate and two-device qualification remain separate evidence.

## Dependencies

- `add-android-companion`, `add-phone-reading`, `add-voice-notes`,
  `add-recognized-text-review`, `add-media-exchange` and `add-record-exchange`.
- `add-handwriting-pages` supplies the shared pages admission/worker, including
  byte-bound native PDF extent admission through `import_pages_owned`.
- `add-native-ink` supplies the shared `State::ink_writing()` input mode; the
  Android runner forwards its raw touches before navigation conversion.
- Parent integration selects and verifies the exact engine revision, migrates
  recognition metadata literals and regenerates locks/receipts. No sibling
  engine dependency or recognition-runtime source is copied into this change.
