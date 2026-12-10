# Tasks: add-android-media

Host-side verification is distinct from APK inspection and runtime evidence
on an installed physical phone.

## 1. Native intake and owned admission

- [ ] 1.1 Package the NativeActivity Java/JNI bridge without Gradle and verify the installed class/dex and pinned native runner.
  Partial: the [integrated APK](../../../docs/android-media.md#integrated-candidate-apk) contains the signed ARM64 library and all four inspected bridge classes, and the hardened Java sources passed `javac --release 8 -Xlint:all,-options -Werror`, `d8 --min-api 24`, `dexdump`, and `aapt2 link` ([host bridge receipt](../../../docs/android-media.md#host-bridge-verification-and-javadex-fixes)). Rebuilding the ARM64 `.so`/APK on `aspen3` awaits restored NDK 29.0.14206865/SDK 35 store paths, and the installed runner remains unverified without a connected phone.
- [ ] 1.2 Record foreground PCM audio, with explicit microphone permission denial, input silencing/interruption, stop and lifecycle writer-close receipts.
  Partial: `MnemeActivity.java` permission pause/resume lifecycle, writer-close fencing, and host-side `mneme-android` tests passed ([host bridge receipt](../../../docs/android-media.md#host-bridge-verification-and-javadex-fixes)); physical microphone/permission execution remains unverified.
- [ ] 1.3 Intake PNG/JPEG/PDF/audio through the system picker and capture a page with the delegated camera; report missing activity, denial/cancellation and malformed/oversized input.
  Partial: `MnemeActivity.java`, `CaptureProvider.java` canonical containment, and host-side `mneme-android` picker/camera tests passed ([host bridge receipt](../../../docs/android-media.md#host-bridge-verification-and-javadex-fixes)); physical DocumentsUI/system-camera execution remains unverified.
- [ ] 1.4 Admit exact original bytes and capture metadata through shared owned audio/pages APIs before recognition; bind native PDF extent to the exact staged digest.
  Partial: host-side `shell::mobile::capture` and `mneme-android` tests verify owned admission, SHA-256 PDF extent binding, and tamper refusal ([host bridge receipt](../../../docs/android-media.md#host-bridge-verification-and-javadex-fixes)); physical `PdfRenderer` admission remains unverified.
- [ ] 1.5 Recover interrupted and uncertain completion without duplicate originals/notes; keep denial terminal, forbid admission of a live writer, fence confirmed discard, and release saved staging.
  Partial: host-side `shell::mobile` and `mneme-android` tests verify terminal denial, live-writer refusal, two-step confirmed discard, process-death recovery (`awaitingPermission` vs active writer), and duplicate-free admission ([host bridge receipt](../../../docs/android-media.md#host-bridge-verification-and-javadex-fixes)); physical process-kill recovery remains unverified.

## 2. Phone original and recognition surface

- [ ] 2.1 View bounded retained images and actual native PDF page renders, clearly labelled as renders; qualify region/page mapping including nondefault MediaBox/CropBox and rotation.
  Partial: `MnemeActivity.renderPage` labels previews noncanonical and reports point dimensions, and `mneme-android` host tests verify `MediaBox`/`CropBox` intersection and 0/90/180/270-degree rotation transforms ([host bridge receipt](../../../docs/android-media.md#host-bridge-verification-and-javadex-fixes)); physical `PdfRenderer` runtime qualification remains open.
- [ ] 2.2 Play original audio and only a focused passage, with original-specific seeking, channel handling, exact inward time limits and explicit output failure.
  Partial: `PcmPlayback.java` and `mneme-android` host tests verify canonical WAV parsing, exact inward microsecond-to-frame slicing, four-hour and sample-rate bounds, multichannel-to-mono downmix, and original-specific seek plans ([host bridge receipt](../../../docs/android-media.md#host-bridge-verification-and-javadex-fixes)); audible physical playback remains unverified.
- [ ] 2.3 Search and reopen the exact capture/text revision and location; reject stale pages/selection/deliveries across note, scope and folder changes.
  Partial: host-side `shell::mobile::media` tests verify exact revision reopen and stale page/note/scope rejection; installed-phone verification remains open.
- [ ] 2.4 Review machine/corrected/partial/failed/empty states, classifications and telemetry; save shared stale-checked corrections and preserve alternatives/machine history.
  Partial: host-side `shell::mobile::media` and `ui/recognized-text` acceptance verify shared review/correction authority; installed-phone verification remains open.
- [ ] 2.5 Drive shared local jobs with progress, cancellation, durable status and retry; qualify the configured worker-device round trip with no recognizer required for saving.
  Partial: host-side tests verify saving originals offline without any recognizer configured; physical two-device worker round trip remains open.
- [ ] 2.6 Preserve text quick capture, Back, surface suspend/resume and shared writing-before-scroll routing; do not invent stylus facts or acquire dictation implicitly.
  Partial: `mneme-android` host tests verify raw touch-before-`Gesture` routing, `InkInput` bridge coordinate mapping, session/epoch fencing, and suspend/resume ([host bridge receipt](../../../docs/android-media.md#host-bridge-verification-and-javadex-fixes)); physical Android surface/input verification remains open.

## 3. One signed folder transport

- [x] 3.1 Extract existing CLI transport into notes::exchange and migrate every CLI/phone caller without a duplicate protocol or ambient phone configuration.
  Receipt: `crates/mneme-desktop/src/notes/exchange.rs` owns `identity`/`trust`/`export`/`import`; `crates/mneme-cli/src/exchangecmd.rs` and `crates/mneme-desktop/src/shell/mobile/transport.rs` both call it directly; `cargo test --locked -p mneme-desktop --lib notes::exchange` passed (3 passed).
- [x] 3.2 Keep device secret/trust private and persist the selected exchange folder per vault; refuse private/workspace/alias overlap.
  Receipt: verified by `notes::exchange::tests::{a_shared_root_must_not_contain_a_workspace_or_device_configuration, identities_are_stable_per_private_device_and_do_not_disclose_the_secret, trust_remains_scope_bound_and_never_reads_a_key_from_the_shared_folder}` and `mneme-android` test `signed_folder_exchange_refuses_private_storage_overlap_and_keeps_sqlite_private`.
- [ ] 3.3 Transfer recordings/pages/recognized text both directions, report arriving/refused/corrupt assets and retry without duplicates while forgetting/scope barriers win over late files.
  Partial: `ui/media-exchange` and `shell::mobile::media` host tests passed; physical phone-to-desktop two-device transfer remains unverified.
- [x] 3.4 Prove neither SQLite workspace, private staging nor device keys/trust are synchronized.
  Receipt: verified by `notes::exchange::tests`, `shell::mobile::media::tests::process_restart_keeps_an_unrecognized_original_and_releases_saved_staging`, and `mneme-android` test `signed_folder_exchange_refuses_private_storage_overlap_and_keeps_sqlite_private`.

## 4. Parent verification and closeout

- [x] 4.1 Run owned capture/mobile/exchange regression fixtures and existing companion/voice/recognized-text/media-exchange acceptance with the integrated engine/pages/ink source.
  Receipt: [candidate `205de78`](../../../docs/implementation-progress.md#capture-integration-checks) passed `shell::mobile::capture`, `shell::mobile::media` and `notes::exchange` tests for terminal denial, writer-close, exact-asset admission, process restart, stale delivery and private scope/trust. `ui/companion`, `ui/voice-notes`, `ui/recognized-text` and `ui/media-exchange` all passed in strict acceptance. These checks did not execute Android's framework or JNI.
- [ ] 4.2 Run pinned Android build and physical supported-phone permission, offline recording/picker/camera, restart, original playback/page navigation, correction and folder-transport scenarios.
  Partial: the [integrated build](../../../docs/android-media.md#integrated-candidate-apk) passed at `205de78`; no physical phone was connected to install or run it.
- [ ] 4.3 Record exact APK/source/toolchain/device/runtime/model identities, unavailable prerequisites and all attempted dispositions; run normal formatting/lint/OpenSpec/source-bound gates and update parent-owned plan/receipts.
  Partial: the [host integration gates](../../../docs/implementation-progress.md#capture-integration-checks) and [APK build receipt](../../../docs/android-media.md#integrated-candidate-apk) passed. Installed device, Android runtime and worker identities still need a physical run.
- [ ] 4.4 Archive only after relevant implementation verification and physical/transport evidence exist; otherwise retain this active change and the explicit outstanding prerequisites.
