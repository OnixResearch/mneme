# Tasks: add-android-media

Host-side verification is distinct from APK inspection and runtime evidence
on an installed physical phone.

## 1. Native intake and owned admission

- [ ] 1.1 Package the NativeActivity Java/JNI bridge without Gradle and verify the installed class/dex and pinned native runner.
  Partial: the [integrated APK](../../../docs/android-media.md#integrated-candidate-apk) contains the signed ARM64 library and all four inspected bridge classes. The installed runner remains unverified.
- [ ] 1.2 Record foreground PCM audio, with explicit microphone permission denial, input silencing/interruption, stop and lifecycle writer-close receipts.
- [ ] 1.3 Intake PNG/JPEG/PDF/audio through the system picker and capture a page with the delegated camera; report missing activity, denial/cancellation and malformed/oversized input.
- [ ] 1.4 Admit exact original bytes and capture metadata through shared owned audio/pages APIs before recognition; bind native PDF extent to the exact staged digest.
- [ ] 1.5 Recover interrupted and uncertain completion without duplicate originals/notes; keep denial terminal, forbid admission of a live writer, fence confirmed discard, and release saved staging.

## 2. Phone original and recognition surface

- [ ] 2.1 View bounded retained images and actual native PDF page renders, clearly labelled as renders; qualify region/page mapping including nondefault MediaBox/CropBox and rotation.
- [ ] 2.2 Play original audio and only a focused passage, with original-specific seeking, channel handling, exact inward time limits and explicit output failure.
- [ ] 2.3 Search and reopen the exact capture/text revision and location; reject stale pages/selection/deliveries across note, scope and folder changes.
- [ ] 2.4 Review machine/corrected/partial/failed/empty states, classifications and telemetry; save shared stale-checked corrections and preserve alternatives/machine history.
- [ ] 2.5 Drive shared local jobs with progress, cancellation, durable status and retry; qualify the configured worker-device round trip with no recognizer required for saving.
- [ ] 2.6 Preserve text quick capture, Back, surface suspend/resume and shared writing-before-scroll routing; do not invent stylus facts or acquire dictation implicitly.

## 3. One signed folder transport

- [ ] 3.1 Extract existing CLI transport into notes::exchange and migrate every CLI/phone caller without a duplicate protocol or ambient phone configuration.
- [ ] 3.2 Keep device secret/trust private and persist the selected exchange folder per vault; refuse private/workspace/alias overlap.
- [ ] 3.3 Transfer recordings/pages/recognized text both directions, report arriving/refused/corrupt assets and retry without duplicates while forgetting/scope barriers win over late files.
- [ ] 3.4 Prove neither SQLite workspace, private staging nor device keys/trust are synchronized.

## 4. Parent verification and closeout

- [x] 4.1 Run owned capture/mobile/exchange regression fixtures and existing companion/voice/recognized-text/media-exchange acceptance with the integrated engine/pages/ink source.
  Receipt: [candidate `205de78`](../../../docs/implementation-progress.md#capture-integration-checks) passed `shell::mobile::capture`, `shell::mobile::media` and `notes::exchange` tests for terminal denial, writer-close, exact-asset admission, process restart, stale delivery and private scope/trust. `ui/companion`, `ui/voice-notes`, `ui/recognized-text` and `ui/media-exchange` all passed in strict acceptance. These checks did not execute Android's framework or JNI.
- [ ] 4.2 Run pinned Android build and physical supported-phone permission, offline recording/picker/camera, restart, original playback/page navigation, correction and folder-transport scenarios.
  Partial: the [integrated build](../../../docs/android-media.md#integrated-candidate-apk) passed at `205de78`; no physical phone was connected to install or run it.
- [ ] 4.3 Record exact APK/source/toolchain/device/runtime/model identities, unavailable prerequisites and all attempted dispositions; run normal formatting/lint/OpenSpec/source-bound gates and update parent-owned plan/receipts.
  Partial: the [host integration gates](../../../docs/implementation-progress.md#capture-integration-checks) and [APK build receipt](../../../docs/android-media.md#integrated-candidate-apk) passed. Installed device, Android runtime and worker identities still need a physical run.
- [ ] 4.4 Archive only after relevant implementation verification and physical/transport evidence exist; otherwise retain this active change and the explicit outstanding prerequisites.
