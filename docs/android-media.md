# Android media: source and qualification handoff

Issue [#53](https://github.com/OnixResearch/mneme/issues/53), active OpenSpec
`add-android-media`. This is a source handoff, not a build, physical-device or
model qualification receipt. The source worker ran no builds, tests, linters,
formatters, inference, installs, permission/device actions, GC or pushes.

## Shared interfaces and integration order

1. Integrate the reviewed parent engine pin, WorkerPages and SurfacePages.
   Phone capture calls:

   ```rust,ignore
   Vault::import_audio_owned(bytes, title, &AudioOrigin, capture_id)
   Vault::import_pages_owned(bytes, title, filename, native_page_count, capture_id)
   Vault::note_for_capture(SourcePin) -> Result<Option<(RecordId, String)>, UiError>
   ```

   `capture_id` is 32 lowercase hex, independently random and durable. The PDF
   count is `Some(1..=32)` only after Android PdfRenderer opened the exact
   staged bytes; the capture journal checks their native SHA-256 before using
   that count. Image intake passes None. Owned pages admission must be in the
   shared WorkerPages import path, not a phone copy. Source/command identity
   and note lookup make uncertain admission retry the same original/note.

   Phone reads `Vault::{page_original,medium_bytes,audio_bytes,media_review}`,
   uses shared recognition/correction/alternative operations and shared
   `handwriting::{Settings,job}` / `Vault::{transcription_job,run_job,job_status}`.
   SurfacePages supplies `Segment.block` and `Text.{provenance,telemetry}`;
   block reading/classification/order and provider telemetry are shown without
   promoting a detection score to evidence of correctness. No engine pin or
   lock regeneration was performed by this worker.

2. Integrate InkSurface's `State::ink_writing()` and keep its lifecycle hooks.
   Android AppState delegates this query; the runner forwards raw Touch to the
   shared canvas before Gesture scroll conversion, keeping the actual cursor
   position for controls. Navigate mode retains the existing scroll gesture.
   This bridge does not classify a finger as a stylus, synthesize pressure or
   tilt, or implement ink geometry. The actual stylus ingestion API remains
   InkSurface-owned. Dictation does not start this microphone implicitly.

3. Keep one `pub mod exchange` under `notes`. The old CLI transport body has
   moved into `mneme_desktop::notes::exchange`; `exchangecmd.rs` only parses
   arguments, supplies the standard private config directory and prints its
   result. The phone supplies `files/workspaces/configuration/exchange`:

   ```rust,ignore
   exchange::identity(config, device) -> Result<serde_json::Value, Error>
   exchange::trust(config, issuer, public_key, scopes) -> Result<serde_json::Value, Error>
   exchange::export(config, workspace, folder, device, &scopes) -> Result<serde_json::Value, Error>
   exchange::import(config, workspace, folder, device, actor) -> Result<serde_json::Value, Error>
   ```

   Configuration never comes from an authenticated bundle. The phone keeps
   the device id, 0600 secret and trust in private storage; the selected public
   transport path is persisted per vault. Canonical path checks reject a
   transport folder inside/above private app storage, config or workspace.
   Signing is authentication, not encryption. No SQLite database is copied.

4. Parent regenerates the standalone Android lock for the final engine pin
   and dependency/feature graph in the pinned shell, resolves root hunks from
   the campaign, updates plan/capability/fixture/Octet receipts as required,
   then runs the commands below. Do not copy a sibling engine checkout or
   alter the user's Rats to make a build pass.

## Phone workflow

The existing folder access, text Capture, Search and Inbox routes remain.
**Voice / Page** opens private media capture:

- **Record voice memo** asks Android for microphone access and starts
  foreground mono PCM16 input at 16 kHz. **Stop** closes the writer; **Save /
  recover original** admits it independently of recognition.
- **Pick image, PDF or audio** opens Android's document picker and copies only
  the selected content URI into private bounded staging.
- **Capture page with system camera** delegates capture through one granted
  camera URI. No camera app, cancellation, denied access, invalid bytes or a
  missing digest-bound PDF extent leaves an explicit unsuccessful/recoverable
  state, not a saved note.
- Finalized/interrupted captures remain in their owned journal on restart.
  Denied/cancelled input cannot be admitted by pressing Save. JNI uncertainty
  and a still-live writer are not recoverable until a terminal receipt or
  dead-process recovery. Confirmed discard removes staging; saved originals
  must be forgotten through workspace retention rather than a staging delete.

**Media** in a saved note opens originals and shared recognized text:

- Images decode to bounded pixels. PDF pages render in Android PdfRenderer;
  the page image is labelled noncanonical and the retained PDF stays exact.
- A passage focuses its original page/region or audio interval. Playback clips
  inward to microsecond/frame boundaries; an unrelated original's seek never
  changes the recording played. Output failure is visible. Suspend stops audio
  and rebuilds the Android Surface on resume rather than reusing an invalid one.
- **Read durable job state** does not queue recognition. **Recognize / retry /
  continue** uses the configured shared worker; **Stop recognition** cancels
  it. Progress distinguishes published output, empty answers and errors. No
  output is not proof of blankness/silence. Capture does not install a model.
- **Correct focused passage** and alternative choice call shared stale-checked
  operations. Typed stale corrections retain their original target; delayed
  results never overwrite corrections or attach to another note.

**Media exchange** shows this device's public key, the configured shared
folder, explicit peer/key/scope trust, Export and Import / retry. Pair with a
trusted desktop by verifying keys outside the shared folder. Recognize on that
worker device and export its result back, or install a compatible local worker
explicitly. A host's loopback OCR URL is not the phone's loopback service and
is not silently installed/configured in the APK.

## Parent smoke commands — not run in this worker

After the dependency integration above:

```sh
nix develop -c cargo test --locked -p mneme-desktop --lib shell::mobile
nix develop -c cargo test --locked -p mneme-desktop --lib notes::exchange
nix develop -c cargo run --locked -p mneme-cli --bin mneme -- eval run \
  --fixtures fixtures/evaluation --required acceptance/required-capabilities.json \
  --report /tmp/mneme-android-media-acceptance.json
nix develop -c node scripts/openspec.mjs validate add-android-media --strict --no-interactive
```

The source fixtures cover denied-leftover/repeated-save refusal, writer-close
and uncertain JNI fencing, dead-process recovery and idempotent owned intake,
exact original bytes before recognition, original-specific playback plans,
late page/failed note-open ownership, scope-switched exchange completion,
private device key/trust and path overlap. They do not execute native hardware
or pretend to recognize handwriting. Existing `ui/media-exchange` runs the
real migrated CLI transport; `ui/recognized-text`, `ui/voice-notes` and
`ui/companion` remain required regression lanes.

Build only, or install/verify under the parent's explicit device authorization:

```sh
nix develop -c bash -c '
  export CARGO_TARGET_DIR="$HOME/.cache/mneme-android-media-target"
  export CARGO_INCREMENTAL=0
  export ANDROID_HOME="$HOME/.cache/rats-android-sdk"
  export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/29.0.14206865"
  : "${JAVA_HOME:?select the reviewed JDK 21 before invoking this shell}"
  export PATH="$HOME/.rustup/toolchains/1.99.1-x86_64-unknown-linux-gnu/bin:$JAVA_HOME/bin:$PATH"
  bash tools/build-mneme-android.sh
'
```

APK: `$CARGO_TARGET_DIR/mneme-android-apk/mneme-debug.apk`. With approval, the
same script's `--verify --device 53011FDKD000TX` installs and starts the actual
`ch.onixresearch.mneme/.MnemeActivity`. It does not grant microphone or storage
permission. Inspect the APK's dex/class and actual runtime, not just a prior
APK filename or an AndroidManifest source file. Record its digest and build
inputs; the worker did not refresh a lock or claim any APK was built.

For the desktop half, standard CLI commands still use private config selected
by `XDG_CONFIG_HOME`, never the shared folder. After substituting exact paths
and public keys independently verified by the operator:

```sh
mneme exchange export DESKTOP_WORKSPACE SHARED_EXCHANGE_FOLDER \
  --device desktop-worker --scope user:default
mneme exchange trust --issuer PHONE_DEVICE --public-key VERIFIED_PHONE_KEY \
  --scope user:default
mneme exchange import DESKTOP_WORKSPACE SHARED_EXCHANGE_FOLDER \
  --device desktop-worker
mneme audio status DESKTOP_WORKSPACE CAPTURE_TARGET --scope user:default
```

The audio/pages command forms and exact model/configuration qualification are
documented in `docs/voice-notes.md` and the integrated
`docs/handwriting-pages.md`; use the retained target from the imported note,
not a guessed source id. The parent's observed local CPU OCR service
`http://127.0.0.1:18364` is development infrastructure, not Android deployment
or a held-out recognition result. Its inventory/containment records remain
outside the repository.

## Physical and two-device qualification

Use synthetic, redistributable/private operator-approved recordings/pages;
keep private audio, photographed notebooks, keys and conversations out of Git.
Record every attempted disposition and the actual device/runtime/API level.

1. With no recognition configured and offline, deny microphone once; repeated
   Save must not create a note. Explicitly grant through Android, record a memo,
   Stop and Save. Separately interrupt input by leaving the activity, resume
   promptly, and verify partial status and writer-close fencing. Restart after
   finalized and interrupted captures; recover once, then retry the same
   capture and verify no duplicate source/note.
2. Pick PNG/JPEG, an actual multipage PDF and audio through DocumentsUI; cancel
   each picker once. Capture a synthetic notebook page using the installed
   system camera and test its cancellation/denial. An unavailable camera app
   must be reported, not simulated. Verify exact original bytes and capture
   metadata after restart; staged `original` must be released after admission.
3. Play the recording audibly and seek by a recognized interval. Retain a
   loopback/external recording proving nothing after the focused end sounds;
   a button changing text is not playback evidence. Test mono/stereo and an
   admitted multichannel sample, stop, pause/resume and output unavailable.
4. Display the exact image and page 2 of the PDF. Search a known recognized
   phrase and inspect its timestamp/region. Include a rotated and cropped PDF
   with nondefault MediaBox/CropBox to establish equivalence with WorkerPages'
   MediaBox coordinates; if Android renders a different frame, fix the mapping
   before claiming exact-region acceptance. Late page callbacks after switching
   notes/pages/scopes must not paint the new original.
5. Configure both devices' folder transport and out-of-band scope-bound trust.
   Transfer memo/page originals phone→desktop, recognize with the configured
   real shared worker, export, then import and search/correct on the phone.
   Transfer a different desktop-created original/result desktop→phone as well.
   Keep corrections selected through a later machine result and restart.
6. Delay one chunk, damage a different chunk, import and observe pending and
   rejection counts. Re-export verified chunks and retry: original/text arrive
   once. Forget in flight, then deliver all chunks and an older bundle; nothing
   reappears. Repeat with a peer scope not admitted. Confirm SQLite/lock/private
   capture staging/key/trust do not occur under the synchronized transport.
7. Verify text quick capture, Back and suspend/resume still work. Test finger
   writing separately from Navigate scrolling after InkSurface integration.
   Observed Pixel finger contact pressure is not pen/tilt proof. The host
   exposes an ELAN stylus capability, but actual tool events and frontend
   handling need their own InkSurface evidence; injected mouse input is not it.

## Pinned package receipt

Application `c49cb3c`, engine `753edaab21e30923a9eb69488075ac51a55a2b91`:
the Gradle-free `tools/build-mneme-android.sh` build produced an arm64 debug APK
with compile and target SDK 35. `apksigner` verified the v2 and v3 signatures;
`aapt2` reported `android.permission.RECORD_AUDIO`. The system-camera intent
does not request `CAMERA` for this app. APK SHA-256:
`953fe27b01112fac86d8101d0be3eac80fb6bc0fed27b5cae4a391d83ba01937`.

`adb devices -l` reported no connected device. The package was not installed;
no permission, playback, capture, restart, or phone exchange result is claimed.
No archive or physical/model acceptance is claimed until that evidence exists.

### Integrated candidate APK

`tools/build-mneme-android.sh` built `205de78` on engine `c0d4105` in the
pinned shell using Rust/Cargo 1.99.1, JDK 21, NDK 29.0.14206865, and
Android SDK/build-tools 35/35.0.0. The first transient build unit started
outside the checkout and exited before compilation; the corrected unit
named the checkout explicitly and built with no source changes.

The `arm64-v8a` debug APK includes `libmneme_android.so` and `classes.dex`.
`dexdump` found `MnemeActivity`, `CaptureProvider`, `InkInput` and
`PcmPlayback`; `aapt2` confirmed `RECORD_AUDIO`. `apksigner` verified the v2
and v3 signatures. APK SHA-256:
`38b46ef2c4164bfda406b374f2581c4328340b24c9492cf07ee20ae47afb2fdc`.
The APK, tool output, exact invocation and prior refusal binding are in the
local `capture-android-closeout.W8nwkI` receipt. Manifest SHA-256:
`19205b51538cbf046334e2f189ef65a79ebd0c4a27b6b0c113cb66dc79335d9b`.

`adb devices -l` listed no device at the end of this build. The APK was not
installed. Native runner launch, permissions, real input/output, pen axes and
phone/desktop folder transport still require the physical verification above.

### Host bridge verification and Java/dex fixes

Against engine pin `921ec40a67ec509ccc0414698b3b7be54f30716a`, `crates/mneme-android`
was audited and hardened for host-side verification without altering the
Gradle-free `NativeActivity` boundary:

- **`MnemeActivity.java`**: fixed first-time `RECORD_AUDIO` grant across
  Android's `onPause` → `onRequestPermissionsResult` → `onResume` lifecycle
  (deferring `startMicrophone` to `onResume` when granted while paused, and
  cancelling cleanly in `onStop` if the activity never resumes); distinguished
  process death during permission prompt (`cancelled`) from an active writer
  (`interrupted` with `audio/wav`); cleared `recording` and `pending` under
  `captureLock` before emitting terminal receipts to prevent immediate retry
  races; cleaned up partial `original.part` staging files on picker read/size
  errors; validated positive `PdfRenderer.Page` dimensions and emitted
  `pageWidthPt`/`pageHeightPt` alongside the noncanonical preview label.
- **`InkInput.java`**: fixed `NativeActivity` surface lookup by falling back to
  the activity's `DecorView` when no `SurfaceView` child exists (since
  `NativeActivity` uses `Window.takeSurface(this)` directly); reset `owner = -1`
  after `QUEUE_BOUND` overflow cancellation; guarded `configure`/`route` against
  non-finite or non-positive geometry.
- **`PcmPlayback.java` & `CaptureProvider.java`**: bounded sample rate to
  `<= 384_000` Hz, clarified inward `decode()` buffer-start framing, guarded
  cleanup against already-deleted view caches, and checked `CaptureProvider`
  containment against the canonical `workspaces/phone-media` root rather than
  raw absolute paths.
- **Host-testable Android crate**: moved Android-only crates (`android-activity`,
  `android_logger`, `jni`, `winit[android-native-activity]`) under
  `[target.'cfg(target_os = "android")'.dependencies]`, extracted shared
  `src/touch.rs` (raw touch-before-`Gesture` routing, `InkBridge` coordinate
  mapping and session fencing, pixmap row alignment, settings I/O) and
  `src/bridge.rs` (JNI capture/playback/page protocol, `CaptureProvider`
  containment, canonical WAV & inward frame slicing, multichannel downmix, and
  PDF `MediaBox`/`CropBox`/rotation coordinate mapping), and added host unit and
  integration tests exercising `mneme_desktop::shell::mobile::State`.

Java/dex/manifest verification on `aspen3`: `javac --release 8 -Xlint:all,-options -Werror`
(JDK `21.0.10`, `platforms/android-36/android.jar`), `d8 --min-api 24` and
`dexdump` (`build-tools/34.0.0`) verified all four bridge classes
(`MnemeActivity`, `CaptureProvider`, `InkInput`, `PcmPlayback`), and `aapt2 link`
validated `AndroidManifest.xml` (`sdkVersion 24`, `targetSdkVersion 35`,
`RECORD_AUDIO`, no `CAMERA`).

Remaining prerequisites on `aspen3`: `~/.cache/rats-android-sdk/{ndk/29.0.14206865,platforms/android-35,build-tools/35.0.0}`
symlinks point to garbage-collected Nix store paths, so the `aarch64-linux-android`
shared library and full signed APK could not be rebuilt on this host, and
`adb devices` listed no attached physical phone. Physical device, microphone,
camera, playback, `PdfRenderer`, stylus and two-device qualification remain open.
