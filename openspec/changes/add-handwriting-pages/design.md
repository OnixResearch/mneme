# Design: handwriting pages

## Authority and reuse

Exact retained media bytes remain authority. A page render is disposable and
visibly noncanonical; recognized text is a derived source at its own pin.
Reuse engine sources, provenance, durable recognition units, selection,
correction CAS and current retention/scope barriers. Reuse `mneme-doc`'s bounded
PNG/JPEG decoder. Do not add an asset database, OCR selection policy or renderer
in the native shell. The app does not reimplement an engine kernel decision.

## Shared admission and worker adapters

`model::media::pages` owns `Vault::{import_pages,page_bytes,page_original}`,
`ImportedPages`, `PageImage` and optional `Renderer`. An image must fit existing
8 MiB / 8192-side / 16,777,216-pixel bounds. PDFs must fit 256 MiB / 32 pages;
Poppler inspection and rendering run under explicit memory/time/output limits.
No reduced image is substituted to make an oversized original appear admitted.
Titles are checked through the existing import/free-title path.

`notes::workers::handwriting::{Settings,job}` owns exact artifact/configuration
identity and per-page plans. The CLI's `pages paddle` drives the official
PaddleOCR doc_parser v1.6 pipeline with local llama.cpp PaddleOCR-VL-1.6 model,
multimodal projector, layout and orientation models. Executables, package/runtime
artifacts and model bytes participate in provenance; paths and version strings
alone are not identity. No recognizer is needed to retain or inspect images;
PDF admission/rendering additionally needs configured Poppler.

## Native state and request fencing

`editing::pages` owns an independent import queue, one running job, status
reads, one bounded displayed page and exact-original exports. It does not own
the original, canonical recognized text or human corrections. Import and job
delivery sequences are separate, so recognizing another original cannot drop
an import's result. Imports open their new note through the normal navigation
path, which preserves/refuses an existing unsaved draft.

PDF drop and copied-file paste use the same admission API. Ordinary image
paste/drop in an open note keeps the existing undoable image-attachment path;
its Media card gains handwriting controls. The explicit handwriting paste
action imports a new original/note. With no note open, image drop/paste imports
a handwriting note. At most 32 intake requests wait at once; overflow is named.

Each page request is fenced to document ID, scope, current eligibility
generation and a monotonic request number. Another page/note or a scope/forget
cache invalidation supersedes it. Decoding occurs outside the view with explicit
dimension, pixel and allocation bounds; the view receives an RGBA handle, not
bytes that might trigger an unbounded display-thread decode. Only one PDF page
raster is held. A failed preview keeps exact-original export accessible.

## Coordinates and navigation

Page indexes are zero-based data, one-based labels. Search and recall carry the
exact source pin and original-space region. Focusing a segment requests that
page, not page zero. The overlay is shown only when the displayed capture and
page exactly equal the region's capture/page. Manual previous/next navigation
never paints another page's region. Invalidated/unknown alignment paints none.
Manual navigation also changes the current focus target, preserving the chosen
page across review refreshes. Clicking Edit opens that passage's page. Original
images use the same EXIF-aware decoder as admission and recognition; rotation
is never inferred from aspect ratio, which would miss a half turn.

Both worker and display use Poppler MediaBox scaling. Quarter-turn orientation
is inverted before emitting original normalized regions. Pipeline crop/resize
coordinates must map back to the original frame. Nonlinear unwarping is off;
an unmappable processed source is named rather than highlighted as an original.

## Durable control and repeated recognition

The ordinary CLI/UI job has one shared actor and an identity hashing the whole
recognizer and page plan. Retry resumes its durable unfinished units. Cancel
uses `InvocationControl`, retaining published units and retryable unfinished
state. Native preparation/progress/completion messages are separately numbered;
late progress cannot stop a newer job or populate another request's outcome.
Preparation is abandoned when its note/access fence no longer matches, and
progress/completion is not installed into another note or eligibility
generation. A global cancel control remains available while a running job's
note is not open. Clipboard delivery is separately fenced to the vault lifetime.

A deliberate native reprocess is a new durable request of that exact definition,
named `BASE-reprocess-N`. Retry/status locate the last contiguous saved request,
including after restart, by bounded reads of engine job state rather than a new
UI authority file or an inferred text selection. At most 128 such requests per
definition are exposed; the bound is visible when exhausted. The base job
remains the shared CLI request. Another concurrent runner of the same request
is refused by the engine's job custody. A new recognizer definition has its own
request family. Every result remains in engine history, and selection is
engine-owned: human corrections stay preferred over later machine output.

## Structured readings and correction

`model::media::Segment::block` carries optional engine `RecognitionBlock` data.
Native labels keep literal transcription, recovered structure (tables/formulas)
and semantic interpretation (diagram descriptions) distinct, alongside block
identity, provider label and reading order. Missing classification is shown as
not supplied. Text order stays the engine's aligned output order, with the
provider's order visible rather than silently sorting text/spans independently.
Alternative comparisons expose the same reading, provenance and telemetry
labels before the reader chooses them. A text-empty result says it yielded no
readable text, not that the original is blank. A known text-empty attempt still
offers deliberate reprocessing.

Corrections re-pin each surviving segment while forwarding its exact block and
media metadata. UTF-8 span shifting and overlap/refusal are the existing pure
correction algorithm. Empty replacements lose that segment's alignment; prior
output and old citations are not rewritten. Choosing an alternative forwards
its structured metadata too. Provider scores and optional alternatives are
shown as provider telemetry, never truth confidence; absent scores remain absent.
Exact model/runtime/adapter/preprocessing/configuration identities are inspectable.

## Export and static previews

The page preview is labelled exact-image decode or noncanonical PDF page render.
Exact export calls `page_original` and writes only a new destination file; it
never overwrites an existing file and never exports a preview in its place.
Static HTML/PDF note exports truthfully name omitted retained page originals
rather than report them as broken images. This does not expand the static PDF
writer into a general PDF compositor.

## Evidence boundaries

`ui/handwriting-pages` publishes attributed synthetic records to exercise real
admission, review, search, corrections, historical pins, telemetry, scope and
forgetting. Native state fixtures cover second-page focus and superseded page
deliveries. They do not execute Paddle or qualify OCR/coordinate inversion.
Real photo/multipage-PDF, rotated/cropped-source highlights, cancel/retry/empty
and failed-page behavior, native rendering and handwriting diversity remain
separate parent-run qualifications described in `docs/handwriting-pages.md`.

## Current engine prerequisite

WorkerPages emits a `page` object retaining source/processed dimensions,
orientation, detections and unread regions, even for a text-empty partial page.
The engine run view inspected during this source pass does not yet expose that
object. Exact missing-region inspection depends on the integration owner's
durable metadata API, not on parsing output files in the surface or guessing a
new backend type. That seam is explicitly unavailable, not implemented evidence;
the worker metadata must not be stripped to pass admission. This active change
and its qualification tasks remain open until the real seam and its native
inspection are integrated and verified.
