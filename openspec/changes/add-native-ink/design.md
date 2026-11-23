# Design: add-native-ink

## Original authority and identity

`mneme_notes::ink::Document` is the versioned editable JSON original. IDs are
supplied explicitly; source entity identity and immutable source revision remain
separate. The shell records `MediaExtent::InkPages`, normalized shared geometry
and an exact page/layer/stroke inventory; unequal page frames live in JSON.
Pressure/tilt are optional, finite device observations, not defaults. Finger or
mouse input cannot acquire stylus attributes merely because a touchscreen
reports contact pressure.

The pure editor owns admission and reversible deltas with its bounded undo/redo
history. The shell does not reimplement those rules. Editing keeps original
samples and timestamps; translation changes the stroke offset. JSON Canvas
parsing, serialization and storage are not extended or replaced.

## Finalized gesture transaction

Each finalized write, erase, move, undo or redo is serialized as an owned
`DraftStore` artifact keyed by the ink source, under the existing registered
retention participant. The journal contains the original base, exact embedded
pin, owning note, note digest and complete finalized drawing. It is durable
before the source revision is attempted. The source revision ID is bound to the
base and drawing digest; retrying recovery does not create another original.

Source publication and note publication are distinct. The source commits with
an expected predecessor/base. An independently saved ink revision is a conflict,
never last-writer-wins. The ordinary note controller then updates only actual
ink embeds, guarded by the previously read note digest. Bare targets, ordinary
hyperlinks and literal code remain pinned. A failed note save reports the exact
retained new ink target and leaves the recovery journal. Explicitly adopting
the newest saved ink re-reads and preserves unrelated current note prose.

Recovery never removes another session's artifact. A divergent finalized
gesture can be recovered explicitly as a separate editable ink note, with its
stroke identities and samples intact. A corrupt or incomplete recovery inventory
is reported without pretending it is empty or preventing the retained original
from opening. Scope/forget barriers are checked again before reading, staging,
publishing or recovering original content.

## Native surface

The shared Iced canvas draws page-unit originals. Viewport scale and origin map
canvas-relative pointer coordinates to the original page; zoom and navigation
never resample stored strokes. Writing, erasing, selecting/moving and navigation
are explicit modes. Erasing tests the swept pointer path, not just event points.
One pointer owns a native gesture. A second contact cannot finish it. Cancel,
suspend, resize and route changes drop unfinished samples only. A sample bound
refuses the unfinished gesture visibly rather than silently truncating it.

Desktop storage actions use background delivery/generation fences. Mobile ink
touches bypass the pre-existing touch-to-scroll `Gesture` conversion before
reaching the canvas, including its explicit pan mode. `InkInput.java` separately
preserves actual Android STYLUS/ERASER tool reports, historical samples and
supported pressure/tilt. Its coordinates use the actual SurfaceView and canvas
layout and its bounded queue is fenced by the panel session/epoch. Java/dex and
the owning Activity are integrated with the Android media shell, not with a
second activity or a second product runtime. Plain Iced mouse/touch input has
no invented axes. Idle eligibility checks remove an ineligible surface.

## Recognition and stale alignment

`ink::raster::render` selects whole intersecting strokes of the retained page
and layer, clips finite authored-width padding, rasterizes at most 2048 pixels
on the longest side and two pixels per page unit, and bounds pixel work. It
records exact crop, dimensions, original page frame, selected IDs, offsets,
painted paths and radii. PNG and map are retained derived sources with complete
ancestry to the exact ink original.

`mneme ink worker` verifies the configured shared worker definition and retained
raster digest, then calls `handwriting::recognize_png`. There is one official
Paddle pipeline, not a second recognizer. Inverse-oriented normalized raster
regions intersect actual painted paths; an unplaceable block refuses publication
instead of receiving a nearest-stroke citation. Reading classifications,
provider scores, alternatives and detected-block coverage remain attributed.
Page-report frame dimensions and orientation describe the derived raster, named
with the map in run preprocessing. Detected and unread rectangles use the
same crop transform as stroke placement, then normalize to the original page
frame. They describe layout, not text or stroke citations. A text-empty
report is durable even when there were no detections and block coverage is
unknown.

The engine's region selector is bound to the original page, layer and set of
selected stroke IDs. Different selections retain distinct jobs and run
versions. Corrections retain engine precedence for the same region. Even when
every detected raster block was read, this is not exhaustive original-page
coverage. Deliberate reprocessing uses the bounded `BASE-reprocess-N`
convention as page UI; retry/status find the newest retained request after
restart. Unselected pages are not queued.

Moving or erasing publishes another original pin; no old text or location is
transferred to it. Current note embeds refer to the new pin. Old text,
corrections and citations remain inspectable on the old exact pin. Shared Media
search/correction selection remains engine-owned; the canvas can inspect the
text/history of its exact revision. Model text never commits an accepted claim.

## Recognition unavailable and platform option

Empty/no model output cannot remove, flatten or prevent editing the original.
The phone reports its local handwriting runtime unavailable and can exchange
the exact originals for desktop recognition. The production portable route is
the shared page worker. ML Kit Digital Ink is not linked: it would require an
explicit reviewed JNI/dependency/language-model-download implementation under
the same retained-original, classification, scope and stroke-location contract.
It has not been qualified by this change.

## Verification and ownership

Synthetic contract cases exercise actual storage, correction/search, retention
and signed exchange, not model accuracy. Native geometry/ownership/cancellation,
axes refusal and recovery conflicts have targeted edge fixtures. Existing
`ui/canvas` round trips remain required. The parent runs every check, native
desktop proof, model invocation and physical-device qualification. A detected
ELAN host stylus is not evidence of delivered pen samples, and the observed
Pixel touch pressure is not evidence of an active stylus. Exact prerequisites
and smoke commands are in [native ink](../../../docs/native-ink.md).
