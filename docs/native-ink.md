# Native ink

Source implementation for [#54](https://github.com/OnixResearch/mneme/issues/54)
and the active [change](../openspec/changes/add-native-ink/proposal.md).
No build/test/lint/format, model inference, native interaction or device action
was executed by the InkSurface source worker. Nothing here claims an archived
baseline, measured model accuracy or physical pen qualification.

## Data and controls

An ink note embeds `mneme-ink:SOURCE/REVISION`. The editable JSON is retained,
not a live file path or an OCR image. Each finalized gesture saves separately
from recognition. A new revision preserves stable page/layer/stroke IDs and
exact original sampled coordinates; movement changes offsets. Old citations
remain exact. Writing, erasing, selection/move and navigation are explicit modes;
wheel and −/+ zoom, and navigation drags pan. Undo/redo are themselves saved
original revisions. Pen/pencil/highlighter, authored colors and widths do not
infer input hardware capabilities.

Desktop: Media → New ink note, open its note, then its ink embed or **Open exact
ink revision / focused strokes**. Mobile: **Ink** creates a note; its embed
opens the same drawing surface. Ordinary ink hyperlinks open the exact pin too.
A normal JSON Canvas file card may point to the note's path; no Canvas node
kind or interchange field is changed. HTML/PDF name ink as not exported rather
than inventing a raster or reporting a missing image.

Limits come from the pure ink model: 8 MiB JSON, 32 pages, 16 layers/page,
4096 strokes/layer, 4096 samples/stroke, 32768 samples total and 32 undo entries.
The native UI bounds width to 0.25–32 page units and zoom to 0.1–8. Optional
pressure/tilt stay absent for mouse/finger input. Android accepts actual stylus
tool reports and only axes its device advertises; the portable raster uses
authored widths/colors, not guessed force.

## Pens on the desktop

On Wayland, iced's windowing layer (winit 0.30) never binds the tablet
protocol, and a compositor that does not turn tablet tools into pointer input
(niri does not) delivers no pen input to the window at all: the mouse draws,
the pen does nothing. `crates/mneme-tablet` binds `zwp_tablet_manager_v2` on a
second event queue of the window's own Wayland connection, once the first
drawing surface mounts, and reports each contact made over the window. A
contact reaches the surface through the same native pointer path as Android's
packets, as `Input::Stylus` with the pressure (0..=1 from the protocol's
0..=65535) and tilt (degrees) the tool reported in its current proximity; a
tool that never reports an axis leaves it absent. The eraser end erases while
the writing tool stays chosen. Pen, pencil, brush and airbrush tools draw;
finger, mouse and lens tools are not reported. The pen does not press iced's
buttons: niri sends tablet tools no pointer events, and only the drawing
surface reads the tablet protocol. Verified on niri 26.04 with the aspen3 ELAN
stylus; other compositors, X11 and macOS pens are untested.

`mneme-tablet` holds the application's one `unsafe` call, adopting the
window's `wl_display`; the crate denies unsafe code and allows that call alone.
The reader lives in the stream of its reports, which iced's runtime drops
before winit closes the connection.

Canvas placement at fractional scales depends on the iced renderer fix
described in [the Rats integration](rats-integration.md): before it, every
stroke rendered `(s − 1)·t` physical pixels up and left of where it was drawn,
with the mouse and the pen alike. The status and message lines sit below the
canvas, so a message that changes length resizes the canvas from the bottom
and never moves the page under the pen.

## Recovery and exact history

The existing owned `DraftStore` participant durably stages each finalized
gesture before original publication. If saving the note's new embed conflicts,
the message names the retained new pin. Reopening the old embed remains exact;
**Use saved latest ink** explicitly adopts the saved original while preserving
unrelated current prose. A divergent editor cannot replace another saved
original; **Recover as a separate ink note** retains its finalized strokes in
a separate source. Recovery never deletes another editor's artifact. Incomplete
or corrupt recovery inventory is reported without hiding a retained drawing.

History lists the newest 256 original revisions. Older exact pins remain
addressable. Historical drawing views are read-only; **Text of this revision**
inspects their recognition versions without substituting current strokes.
Moving/erasing starts a new original pin with no silently transferred old text.
The shared Media review performs text corrections and alternative selection;
engine precedence keeps human corrections ahead of later machine output.

Scope and current barriers are rechecked for exact reads, source publication,
recovery and long-lived surfaces. Forgetting the ink source reaches its
source-keyed journal and derived PNG/map/text through engine ancestry. Removing
a note reference is not itself a claim that the independent original was
forgotten. Signed media exchange uses existing authentication, transfer bounds
and forget-before-arrival behavior, not a second ink transport or synced SQLite.

## Recognition

**Recognize / retry selection** uses retained strokes intersecting the selection
of the active page/layer. It retains a deterministic noncanonical PNG and map
with exact original ancestry, crop/frame, dimensions, stroke IDs, painted paths
and pen radii. The longest side is at most 2048 pixels, at most two pixels per
page unit, with a finite 64 Mi pixel-work bound. The worker verifies that exact
raster digest and calls WorkerPages' `handwriting::recognize_png`, the same
official pinned Paddle pipeline used for images/PDFs. No alternate OCR model or
raw-VLM prompt path exists here.

Normalized inverse-oriented raster regions map to actual painted strokes.
Unplaceable blocks refuse publication rather than get nearest-ID citations.
Literal/Structure/Interpretation block classes, reading order, optional provider
scores, alternatives and detected-block coverage remain attributed. Reported
pixel dimensions and orientation describe the selected-stroke raster. The
run names the raster and map pins, and its detected and unread rectangles
are normalized to the original page, not to the crop. These rectangles are
layout observations, not text-to-stroke citations. A report without readable
text remains in the exact revision's history; it never removes ink or proves
a page blank.

**Reprocess selection** creates another durable request. Recognize and Status
find the newest `BASE-reprocess-N` request after restart, bounded to 128, using
the same convention as page UI. The engine distinguishes regions by original
page, layer, and selected stroke IDs. Human corrections retain precedence for
the same region. Even if every detected block was read, the result covers only
the selected region; it says nothing exhaustive about the original page.

The Android package has no configured local Paddle runtime. It retains/edit ink
offline and exchanges originals and desktop text/maps. ML Kit Digital Ink was
evaluated as a dependency boundary only: Java/JNI calls, reviewed SDK packaging
and explicit language-data downloads would be required under the same original,
location, scope and classification contract. It is not linked or qualified.

## Integration prerequisites

The source worker does not change engine pins or copy sibling source:

1. Integrate the parent pure ink commit and
   `Editor::observe_capabilities(Capabilities)` preserving undo/redo. Only actual
   Stylus samples promote observed flags.
2. Integrate WorkerPages' `handwriting::{Settings,recognize_png}` and the engine
   partial/coverage/page metadata protocol, including page-only empty results.
3. Integrate SurfacePages' `Segment.block`, metadata display and block-preserving
   correction path. Keep `PdfDocument.omitted_ink` alongside `omitted_pages`.
4. PhoneMedia's actual `MnemeActivity` must delegate `dispatchTouchEvent`,
   `inkConfigure` and `inkPoll` to supplied `InkInput.java`, disable it onPause,
   and include it in the Gradle-free Java/dex build. Exact method snippets are in
   the task handoff `/tmp/mneme-bench/InkSurface-interface.md`.
5. Merge both runner poll deadlines and lifecycle hooks, and retain ink's raw
   touch-before-Gesture branch. Do not overwrite the phone media shell's capture,
   playback or suspend/resume behavior.
6. Parent updates global plan/controller inventories, pins, constructor migrations,
   receipts and final documentation before closeout.

The old worktree engine pin does not supply the combined new protocol. A compile
failure before integrating those dependencies is not evidence that model/device
qualification ran. A missing pen bridge is visibly unavailable, not fake pen
input. Android `NativeActivity` InputQueue routing must be physically proven to
deliver real stylus events to the Activity hook; injected finger/mouse events
cannot establish this.

## Parent commands — not executed here

After integrating the above source and exact pins:

```sh
nix develop -c cargo test --locked -p mneme-desktop --lib model::media::ink::tests
nix develop -c cargo test --locked -p mneme-desktop --lib shell::ink::tests
nix develop -c cargo test --locked -p mneme-notes linking::media::tests
nix develop -c cargo run --locked -p mneme-cli --bin mneme -- eval run \
  --fixtures fixtures/evaluation --required acceptance/required-capabilities.json \
  --report /tmp/mneme-native-ink-acceptance.json
nix develop -c node scripts/openspec.mjs validate add-native-ink --strict --no-interactive
nix develop -c cargo run --locked -p mneme-desktop --bin mneme-desktop -- \
  --workspace /tmp/mneme-ink-native --scope project:ink
```

CLI smoke over synthetic geometry; it is not real handwriting evidence:

```sh
mneme workspace init /tmp/mneme-ink-cli
mneme ink import /tmp/mneme-ink-cli fixtures/ink/original.json \
  --scope project:ink --title 'Ink smoke' > /tmp/mneme-ink-import.json
PIN=$(jq -r .capture /tmp/mneme-ink-import.json)
NOTE=$(jq -r .document /tmp/mneme-ink-import.json)
mneme ink show /tmp/mneme-ink-cli "$PIN" --scope project:ink
mneme ink original /tmp/mneme-ink-cli "$PIN" --scope project:ink \
  --out /tmp/mneme-ink-exact-original.json
mneme ink edit /tmp/mneme-ink-cli "$PIN" fixtures/ink/edits.json \
  --scope project:ink --note "$NOTE" > /tmp/mneme-ink-edited.json
NEW=$(jq -r .capture /tmp/mneme-ink-edited.json)
mneme ink history /tmp/mneme-ink-cli "$NEW" --scope project:ink
mneme ink show /tmp/mneme-ink-cli "$PIN" --scope project:ink
mneme ink recover /tmp/mneme-ink-cli "$NEW" --scope project:ink --note "$NOTE"
mneme ink raster /tmp/mneme-ink-cli "$NEW" --scope project:ink \
  --selection fixtures/ink/selection.json --out /tmp/mneme-ink-selected.png
```

The CLI root must be initialized with `mneme workspace init` first, or use a
fresh workspace created by the desktop. Import encodes validated input into its
retained canonical JSON; compare two exact exports of the same pin byte-for-byte,
not the whitespace of the external input file. Export destinations must be new
files. Recover an inventoried artifact with `--index N`; add `--as-new-note`
only for an explicit separate-note recovery.

Real recognition uses the exact retained drawing and shared pinned worker:

```sh
mneme ink recognize /tmp/mneme-ink-cli "$NEW" --scope project:ink \
  --selection fixtures/ink/selection.json --handwriting-config /ABS/handwriting.json
mneme ink status /tmp/mneme-ink-cli "$NEW" --scope project:ink \
  --selection fixtures/ink/selection.json --handwriting-config /ABS/handwriting.json
mneme ink reprocess /tmp/mneme-ink-cli "$NEW" --scope project:ink \
  --selection fixtures/ink/selection.json --handwriting-config /ABS/handwriting.json
```

The parent-owned CPU runtime inventory is
`/tmp/mneme-bench/ocr-runtime-inventory.json`; containment is in
`/tmp/mneme-bench/ocr-runtime-containment.md`. Its ready endpoint
`http://127.0.0.1:18364` and 4 GiB cgroup are operational prerequisites, not an
ink inference result. WorkerPages owns how the configured official pipeline
uses its pinned runtime; do not start another unbounded model to bypass it.

## Required actual-surface qualification

- Desktop: write two distinct strokes; select/move one at multiple zoom/pan
  states; fast erase across it; undo/redo; close/reopen; compare stable IDs and
  old exact pins. Kill after a finalized stroke and after source commit but
  before note publication; recover with unrelated note prose preserved.
- Model: record every attempted selected-region official pipeline call,
  empty/failure/partial outcomes, exact artifacts/settings/raster/map digests,
  latency/resources and actual page/stroke search navigation. Correct wording,
  reprocess, then move/erase; verify corrected old history and unaligned new ink.
- Scope/exchange: use two trusted scoped devices; exchange originals/maps/text,
  interrupt a large transfer, apply forgetting and attempt late work/import.
- Device: distinguish the observed host ELAN stylus from the Pixel finger
  touchscreen. Capture actual tool identity, sample timestamps and supported
  optional axes from a real delivered pen gesture, then test navigation,
  pressure/tilt absence, cancel, rotation/suspend/resume and reopen. Inventory or
  injected mouse samples alone do not satisfy this acceptance.

Until these are observed at the integrated source revision, the relevant active
OpenSpec tasks and physical/model qualification remain open.

## Desktop qualification, 2026-11-18

Executed on Xvfb display `:96` with XTEST pointer input against the desktop
build of `a348e01` and a rebuilt desktop carrying this change's in-place save:
model, shell and acceptance receipts are recorded in
`openspec/changes/add-native-ink/tasks.md` (1.1–1.3, 2.1, 4.3). Drawing,
continuous whole-stroke erasing, selection/move, undo/redo, zoom/pan and
post-zoom landing were exercised through actual pointer events; the canvas now
stays mounted while a finalized gesture commits.

This Xvfb run did not exercise real selected-region recognition (see the run
below), platform recognizers and static export (3.4, 4.4), scope/forget and
signed exchange with a running worker (4.1, 4.2), or Android/physical pen
input (2.2, 2.3). The earlier limitation, a stroke
starting in the frame where a status or message line count changed, is gone:
those lines now sit below the canvas.

### Selected-stroke recognition on the integrated candidate

On app `568b7df` and engine `c0d4105`, `mneme ink raster`, `ink recognize`
and `ink status` ran against a retained drawing with an explicit page 1,
layer `layer-1` selection. The official PaddleOCR-VL path published one of
one region on its first attempt in 154 wall seconds. The local receipt is
`mneme-selected-ink.GIqogZ`; it retains the original, selected PNG and stroke
map, worker definition `sha256:7f5a11aa5ef16ccacfcdbd7ab2526ebf944b630e50091eefabcb1d1042ba54d2`,
and identical recognition/status reports (SHA-256
`04a0d2b372759bf863e8351a18227f7573f266e47dee358b5cf4eb843529bb88`).

The independent intended text was `Atlas-7`; the machine reading visible in
search was `A +102`. Searching `102` in the native desktop under Xvfb and
opening **Open exact ink revision / focused strokes** highlighted nine
contributing strokes on page 1 of the retained layer, not the rest of the
drawing. The original remained editable. This is a positive result for
source navigation and a negative result for literal transcription, not
evidence of pressure, tilt, or natural handwriting accuracy.

### Reuse of CLI and desktop raster derivatives

Opening the same retained ink revision and selection from the CLI and the
desktop uses the same raster and stroke-map pins. Mneme reuses matching,
readable derivatives without committing a second copy under the new actor.
It refuses an unavailable or mismatched derivative instead of substituting
another rendition. A different scope or a current Forget barrier still
prevents reuse.

### Native correction, reprocessing, and ink edits

An isolated Xvfb run used the actual desktop, CLI, and durable recognition
jobs with a replay of the selected-stroke worker reply, not another model
invocation. In **Media**, the literal reading `A +102` was corrected to
`Atlas Seven`. **Reprocess selection** published a separate `-reprocess-1`
job, and the human correction stayed selected on the original. Moving one
stroke and erasing another produced two new pins with no inherited text.
**History** reopened the original read-only, and CLI exports of that pin
before and after both edits were byte-identical. The strict acceptance case
`corrections-survive-reprocessing-and-ink-history` also found the corrected
wording at the original page, layer, and stroke pin.

A second run used distinguishable literal, formula, and diagram segments.
Media showed **Literal transcription**, **Recovered structure**, and
**Semantic interpretation (not verified)** with separate provider telemetry.
After a pointer move of `stroke-0`, the mounted canvas kept its selection,
Media changed immediately to **loading media**, then showed the new exact pin
and **No recognized text yet**. Retained stroke IDs and samples matched; only
the one offset changed. A shell regression also delivered a late Media read
of the old embed and verified that it could not replace the new review.

Local receipt manifests (`capture-ink-native-reuse.9pms4i/history-receipt.sha256`
and `ink-review-refresh-native.8lKPBI/review-receipt.sha256`) have SHA-256
`9bbbc8c30b6c32b071998887c5ecf72361b7b8f38f10769554aa5f58984d4d93` and
`585bc170943937a7f6c51c6a65a39e650abd146f1646ee7dd46745672af0bb6e`.
These are desktop lifecycle and classification checks, not new recognition
accuracy, Wayland pen, or Android input evidence.

### Empty and partial ink reports

Two controlled Paddle-shaped replies passed through the production `mneme ink
recognize` and `ink worker` route, the shared page parser, and the pinned
engine. The first page returned no detections; the second returned one
detected but unread formula. Each job published one report on its first
attempt, with empty text and no text segments. Neither result changed the
original's bytes. These were synthetic model responses, not accuracy trials.

After restarting the reader in an isolated Xvfb desktop, **Text of this
revision** showed unknown block coverage for the first page, `0 of 1 detected
blocks read` for the second, and an explicit warning that no readable text
does not show the page is blank. The displayed pixel dimensions were labelled
as the selected-stroke raster; the unread region was attributed to page 2.
An X11 pointer gesture then saved a new ink revision with one added stroke,
no inherited text, and all prior strokes and page 2 unchanged. The original
pin still exported byte-identically and kept both reports.

The local `ink-page-report-native.aVpDFb/native.sha256` receipt manifest
has SHA-256 `5fd7f0da6042a94558a65f2207718fe0353eea9005576fb418b33e163184d5a4`.
The `page_only_output_retains_raster_frames_and_rebases_unread_regions`
regression independently checks an asymmetric crop and a quarter turn on
the second page. These checks do not exercise Android input.

### Signed transfer and static export

The Linux package built from `769d2c1` plus the last-tab fix in `205de78`
exchanged that retained drawing, its selected raster and map, and machine
output using the signed folder transport and a fresh, separately initialized
receiver. Both stores used `project:ink-qualification`; the wrong-scope
control exported no ink records and could not read the original. Only the
note file and signed transport artifacts crossed between stores, not SQLite.
The receiver imported six records; replay added none and did not change its
workspace status. The original, raster and map matched the sender's bytes.
Agent recall for the transferred machine reading returned the exact retained
page, layer and nine stroke identities. This transfer used small sources;
the separate media-exchange suite exercises the chunk lane.

On a receiver copy, Forget removed the original, raster, map and text blobs.
Current recall returned no candidates, explicit requests for the old head
were refused, and re-importing the pre-forget bundle did not restore any record
or advance the revision. This replay did not overlap a running ink worker.

In a separate Xvfb fixture, **Export note as HTML** and **Export note as PDF**
both printed **Editable ink not exported** with the exact original pin, not a
broken-image claim. The ink original was still readable by that pin and
matched the imported drawing. This fixture did not run recognition.

The local `capture-native-closeout.TeJP0J` receipt retains the outputs and
observed dispositions. SHA-256 of its `native.sha256` manifest:
`7ebc4241c23252a68c495257bd0e10fda9896ad91a39ef5e80d5ff1f3bbe03f9`.

### Forget during selected-stroke recognition

The Linux package at `205de78` (engine `c0d4105`) ran `mneme ink recognize`
on a synthetic drawing in `project:ink-qualification`. A wrong-scope read
was refused before recognition. A fixture wrapper recorded the real pinned
PaddleOCR-VL launch and gated delivery of the worker's unmodified stdout.
`mneme memory retain … forget --source …` completed while that invocation
was running. It advanced the eligibility generation from 1 to 2 and purged
the exact original JSON, selected PNG and stroke-map blobs.

The actual worker returned one nonempty segment after the barrier. The job
reported zero publications and marked its unit `suppressed` with “the capture
is not visible to the job.” Workspace status was byte-identical immediately
after Forget, after the worker returned, and after fresh CLI opens. Exact ink
export, raster read and durable job lookup all refused. This checks late
publication, not recognition accuracy or erasure of a pending recovery draft;
the fixture had no such draft.

The loopback-only unit ran with an 8 GiB memory cap and no swap. The local
`capture-ink-inflight.qt3ACx` receipt contains the exact commands, successful
worker reply, job disposition and physical blob inventories. Receipt manifest
SHA-256: `67e516dd149122d40b28f54e6b2623c2edfbda9c707f3e4138594162d3fcf04b`.
The preserved first attempt (`capture-ink-inflight.WnffjG`) stopped before
inference because the harness looked for a nested workspace directory.

### Pending recovery journal cleanup

In `capture-ink-journal.R10TIq`, the packaged CLI at `205de78` saved a move,
then refused a different move against the old pin and left one real recovery
draft. A second, independent drawing had its own pending draft. Forget on
the first source advanced the generation and reported `physicalCleanupComplete`,
but its 8,359-byte journal remained byte-identical. The engine looked only
for drafts owned by withdrawn document IDs; the ink journal belongs to the
source ID and the enclosing note survived.

The engine regression `removing_source_bytes_purges_only_its_pending_sessions`
failed at the missing-file assertion before the fix. The corrected planner
includes affected source IDs in the existing registered-artifact inventory.
The regression passed for both Forget and source pruning, including the
unrelated-draft control, in the passing 58-test retention run. This does not
retroactively clean operations already recorded as complete by the old build.

An isolated Linux package rebuilt `205de78` with the exact local engine
commit `4b857ea4c3` and replayed the same fixture. Forget reported the pending
journal as purged and independently verified to be absent. A fresh recovery
request was refused without advancing the workspace, and the unrelated
journal and its original remained byte-identical. The application repository's
normal pin was not changed by the disposable build. Engine `5b26ead64b`
adds only pinned formatting and a regenerated lint baseline to the fix.

The local `capture-ink-journal-fixed.ONtXc1` receipt records the disposable package's
Git input, commands, exact file checks and outputs. Manifest SHA-256:
`ea0ec69c82a9e0bbc466ca6bb488708eceee7ab41ba5c0afc2bd9ad45437d8a4`.

Mneme `e275d7e` pins the published engine `5b26ead64b` in both Cargo
workspaces and the Nix input. The ordinary Linux package at that pin passed
the same two-drawing replay without a source override: wrong-scope recovery
was refused; Forget verified physical journal removal; a fresh recovery was
refused without a commit; and the control journal and original matched their
saved bytes. The `capture-pin-journal.sLcc0A` manifest SHA-256 is
`90a185ba4b0f8e6bf3110845365e2934ef15e7a5032bc509cc1b1aeac6cd2788`.

### Android stroke recognizer evaluation

[ML Kit Digital Ink (Android)](https://developers.google.com/ml-kit/vision/digital-ink-recognition/android)
accepts ordered `(x, y, time)` points from retained strokes and is compatible
with the app's API 24 minimum. Its documented output is a ranked list of
whole-input candidates, not word-to-stroke alignment. A future adapter could
cite the exact submitted stroke set as one segment, but could not infer
per-word locations or exhaustive page coverage from those candidates.

The documented `com.google.mlkit:digital-ink-recognition:19.0.0` integration
adds Google Maven dependencies and a per-language model download (about
20 MB per language). Mneme's Gradle-free build currently compiles only the
application's Java bridge against `android.jar` and dexes its bridge JAR. ML
Kit would need an explicit Java/JNI boundary and reviewed transitive classes,
resources, manifest inputs, and model consent and lifecycle. Do not add it to
this build: keep offline drawing and signed transfer independent of local
recognition. This is an API/packaging decision, not an on-device model result.

Inspection of the exact [integrated Android APK](android-media.md#integrated-candidate-apk)
at `205de78` found the `InkInput` bridge and no ML Kit classes or model entries;
`aapt2 dump permissions` showed no `INTERNET` permission. No ML Kit runtime
was loaded and no language data was downloaded. Local inspection manifest
SHA-256: `de900fd97bc5d5f3e888f39e4e6910464ad79f3fc0ff22b23ae2ef30672bed86`.
