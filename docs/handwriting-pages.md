# Handwriting pages: native surface and qualification

Issue #52, OpenSpec change
[add-handwriting-pages](../openspec/changes/add-handwriting-pages/proposal.md).
The production path was run end to end with the official PaddleOCR-VL 1.6
pipeline (see [Recorded qualification](#recorded-qualification)). Nothing here
claims OCR accuracy on a person's own notes.

### Page map

The engine retains each recognized page's map with the run (engine `753edaa`):
source and processed dimensions, quarter-turn orientation, every detection and
every unread region, including a page that yielded no text. Media shows the
page report and outlines unread regions on the original.

## Native operation

Open **Media** (Alt+7), including with no note open. **Import pages** takes a
PNG/JPEG/PDF path; **Paste image or copied files as pages** imports a new note.
PDF drop/copied-file paste uses the same shared admission API. Ordinary image
drop/paste into an open note remains an undoable image attachment; its Media
card gains **Recognize handwriting**. Images dropped or pasted (Ctrl+V) with
no note open become new handwriting notes; copied files pasted then are taken
in as if dropped, and a clipboard holding neither is reported. A focused text
field keeps its own paste. Inputs are not auto-recognized or uploaded.

An image must fit 8 MiB encoded bytes, 8192 pixels per dimension and 16,777,216
decoded pixels. A PDF must fit 256 MiB and 32 pages, with configured bounded
Poppler admission. Refusal never retains an unannounced smaller substitute.
At most 32 imports wait in the native queue. Titles and actual decoding remain
the shared admission adapter's responsibility.

Each retained page card has:

- **Recognize handwriting**, **Retry / continue unfinished pages**, **Cancel
  recognition** and deliberate **Reprocess as a new result** controls;
- per-page job disposition, including pages with no text, failures and partial
  coverage (a published page does not establish exhaustive region coverage);
- **View original page**, previous/next page navigation and the exact source
  and revision pin;
- disposable image pixels or a labelled **noncanonical PDF page render**;
- an exact-original export destination and **Export exact original (never
  overwrite)**, which writes only a new file and does not export a preview;
- literal, recovered-structure and semantic-interpretation labels, block
  identity/label/order, exact provenance and optional provider telemetry.

A page that yielded no selected text still exposes deliberate reprocessing
once its durable attempt is known. Empty recognition is not evidence of a blank
original. Cancellation remains reachable while the reader navigates elsewhere.

A search passage opens its exact capture/page/region. Alt+. and Alt+, step
through aligned passages; Alt+E corrects the focused passage. Only the matching
page's region is outlined. No location means no highlight. A failed PDF preview
does not prevent exact-original export. Images remain useful with no OCR
configuration; PDFs need a renderer even when no recognizer exists.
Manual page navigation becomes the current navigation target, so a later review
does not jump back to an older search passage; focusing or editing a passage
opens its page again. Original-image display uses the admission/worker's shared
EXIF-aware decoder exactly once, not raw JPEG orientation. Late preparation,
progress and completion cannot populate another note/access generation; late
clipboard answers cannot start an import in a newly opened vault.

## Configuration and identity

Optional `page-renderer.json` lives in the desktop's configuration directory.
It is parsed by the shared `Renderer::load`, naming absolute `pdfinfo`,
`pdftoppm` and `prlimit` executables. Worker and display both use MediaBox;
the renderer identity includes actual tool digests and finite resource bounds.

Optional `handwriting.json` is parsed by shared `handwriting::Settings::load`.
It names the official `paddleocr` executable, `llama-server`, PaddleOCR-VL-1.6
GGUF and mmproj, layout/orientation model directories, `prlimit`, runtime
artifact paths and version facts. PDF recognition includes the same renderer
definition as display. The runtime closure and actual executable/model bytes
are hashed. `worker` can name the installed `mneme` CLI explicitly when it is
not beside the desktop binary. Models and runtime dependencies are not silently
installed by the UI; missing artifacts/configurations are visible prerequisites.

`Settings::recognizer()` and shared `handwriting::job()` own these identities.
The surface does not construct a competing renderer, worker or admission policy.
It reads job state without repeatedly hashing kept definitions, but every
actual launch prepares the shared job afresh so replaced artifacts do not run
under cached identities.

The ordinary job has shared actor `mneme-handwriting` and the same base ID as
the CLI. Native deliberate reruns are retained engine jobs named
`BASE-reprocess-N`; retry/status find the latest saved request after restart.
The native repeated-request family is explicitly bounded to 128 requests per
pinned definition. A changed configuration defines a separate family. Existing
results remain in history; engine selection, not the UI, keeps human
corrections preferred. Concurrent ownership is enforced by the engine.

## Reading classes and correction

Visible writing stays **Literal transcription**. Tables and formulas are
**Recovered structure**. Diagram descriptions are **Semantic interpretation
(not verified)**. Missing reading metadata is labelled not supplied. The source
is always inspectable; spelling-looking fixes, equation repair and diagram
interpretations are not accepted assertions.

Corrections and alternative choices keep surviving block metadata and original
media locations, shifting inclusive UTF-8 spans with the existing pure algorithm.
Old output remains at its old pin. Removing a whole segment removes its
alignment rather than assigning an empty span. Reprocessing creates another
result, not an overwrite. Provider detection scores are telemetry only; absent
scores remain absent and optional unscored alternate readings stay unscored.

## Parent verification commands

Run only after integrating WorkerPages and the reviewed engine block/telemetry
pin. These are **commands to run**, not a record of execution:

```sh
# Narrow pure reference parser and native asynchronous page-state edges.
nix develop -c cargo test --locked -p mneme-notes linking::media::tests
nix develop -c cargo test --locked -p mneme-desktop --lib shell::desktop::tests::pages
nix develop -c cargo test --locked -p mneme-desktop --lib shell::desktop::editing::pages

# The existing image/paste and correction contracts also changed in surface scope.
nix develop -c cargo test --locked -p mneme-desktop --lib shell::desktop::tests::pieces
nix develop -c cargo test --locked -p mneme-desktop --lib shell::desktop::tests::keystrokes

# New and existing production-vault suites; the CLI's run command runs the manifest.
nix develop -c cargo run --locked -p mneme-cli --bin mneme -- eval run \
  --fixtures fixtures/evaluation --required acceptance/required-capabilities.json \
  --report /tmp/mneme-handwriting-acceptance.json

# Validate this active change; do not archive before qualification.
nix develop -c node scripts/openspec.mjs validate add-handwriting-pages --strict --no-interactive

# Production worker/CLI command discovery and real native launch.
nix develop -c cargo run --locked -p mneme-cli --bin mneme -- pages --help
nix develop -c cargo run --locked -p mneme-desktop --bin mneme-desktop -- \
  --workspace /tmp/mneme-handwriting-surface-vault --scope project:handwriting
```

Full app/engine lint, formatting, proof and source-bound completion checks are
the parent's integration gates. Do not run `cargo fmt --all`: it follows the
Rats symlink. No source-bound receipt or accepted-baseline digest was refreshed
in this isolated surface worktree.

After the parent has built the integrated CLI and prepared real, hash-bound
`handwriting.json` / `page-renderer.json`, this production path exercises intake,
official recognition, status and exact export (replace the three paths with the
parent's actual artifacts/configuration; do not fabricate a configuration):

```sh
MNEME=/absolute/path/to/integrated/mneme
HANDWRITING=/absolute/path/to/qualified/handwriting.json
RENDERER=/absolute/path/to/qualified/page-renderer.json
ROOT=/tmp/mneme-handwriting-qualification
"$MNEME" workspace init "$ROOT"  # must be a new workspace; never reset an existing one
"$MNEME" pages definition --handwriting "$HANDWRITING"
"$MNEME" pages import "$ROOT" /tmp/mneme-ocr/notebook-photo.jpg \
  --scope project:handwriting --title 'Notebook photo' > /tmp/mneme-photo-import.json
"$MNEME" pages import "$ROOT" /tmp/mneme-ocr/notebook.pdf \
  --scope project:handwriting --title 'Notebook PDF' --renderer "$RENDERER" > /tmp/mneme-pdf-import.json
PHOTO=$(jq -er '.capture' /tmp/mneme-photo-import.json)
PDF=$(jq -er '.capture' /tmp/mneme-pdf-import.json)
"$MNEME" pages recognize "$ROOT" "$PHOTO" --scope project:handwriting --handwriting "$HANDWRITING"
"$MNEME" pages recognize "$ROOT" "$PDF" --scope project:handwriting --handwriting "$HANDWRITING"
"$MNEME" pages status "$ROOT" "$PDF" --scope project:handwriting --handwriting "$HANDWRITING"
# Original/render outputs must not already exist.
"$MNEME" pages original "$ROOT" "$PDF" /tmp/mneme-notebook-original.pdf --scope project:handwriting
cmp /tmp/mneme-ocr/notebook.pdf /tmp/mneme-notebook-original.pdf
"$MNEME" pages render "$ROOT" "$PDF" /tmp/mneme-notebook-page2.png \
  --scope project:handwriting --page 1 --renderer "$RENDERER"
# Cancel an in-flight recognize with Ctrl-C, then explicitly resume failed/uncertain pages:
"$MNEME" pages retry "$ROOT" "$PDF" --scope project:handwriting --handwriting "$HANDWRITING"
```

### Deterministic acceptance lane

`ui/handwriting-pages` uses a synthetic 4×2 PNG and attributed synthetic
recognition records. Six cases cover retention before recognition, malformed input,
nonexistent pages, exact-region search, Unicode correction beside structure and
interpretation blocks, metadata/telemetry preservation, stale correction,
historical citations, whole-block removal, reprocessing/restart, partial coverage, absent scores,
cross-scope original reads and forgetting. Native state fixtures cover page two
focus, manual navigation, correction navigation, late job/page delivery and
cache invalidation. A generated red/blue JPEG fixture covers EXIF quarter/half
turns, including a half turn that leaves dimensions unchanged. These are contract fixtures, **not**
a substitute for official pipeline execution or real page-render evidence.

### Production/native qualification protocol

1. Record integrated app/engine revision, executable/model/runtime hashes,
   configuration and corpus manifest before invoking recognition. Keep private
   notebooks and generated results outside the repository.
2. Through production CLI/native import, retain the notebook photo and two-page
   PDF, then export originals and compare exact bytes. Leave one capture
   unrecognized and prove original display/export with no recognizer.
3. Run the configured official worker through page jobs, retaining every page's
   state, coverage, failure diagnostic and optional telemetry. Include empty,
   malformed, timeout/cancel/retry and partial/missing-region outcomes. No raw
   VLM output may stand in for the official pipeline.
4. Search distinctive text on both PDF pages and on an oriented/cropped photo;
   inspect native screenshots of the correct retained page/region. Inspect
   normalized coordinates and the inverse rotation against independent truth,
   including PDF MediaBox/CropBox differences and margin text. Nonlinear
   unwarping remains off unless an exact processed-source mapping is declared.
5. Correct a technical name and number, then reprocess and restart. Confirm
   selected search text and structured block metadata persist, old machine
   citations still resolve, and the newer machine result is an alternative.
6. Exercise every native path: image/PDF import, PDF drop/copied-file paste,
   ordinary image paste/drop, explicit handwriting paste with no note open,
   recognize/cancel/retry/reprocess, previous/next page, exact export, render
   failure and late page delivery. Confirm existing draft text is not replaced.
7. Qualify more than the synthetic sample: diverse handwriting styles, technical
   names, code, numbers, strikeouts, margins, formulas, tables, diagrams and poor
   photos. Independent expected text/regions/order must be withheld from the
   recognizer. Record all attempted pages and omissions, CER/WER/name-number
   errors, exact-region/order/source-navigation success and correction cost;
   unavailable measurements stay unknown, not zero. Model-card results are
   candidate evidence only. No private-sample performance claim exists yet.

Local qualification assets supplied to the parent include
`/tmp/mneme-ocr/notebook-photo.jpg`, `/tmp/mneme-ocr/notebook.pdf`, the official
CLI under `/tmp/mneme-ocr/venv`, model files under `/tmp/mneme-ocr/models` and
layout/runtime cache under `/tmp/mneme-ocr/paddlex`. Their presence, successful
execution and output quality are not claimed by the surface implementation.

The parent reports a healthy CPU-only development llama.cpp server at
`http://127.0.0.1:18364`, contained by a 4 GiB memory cgroup with swap disabled.
Its exact local inventory and containment observations are
`/tmp/mneme-bench/ocr-runtime-inventory.json` and
`/tmp/mneme-bench/ocr-runtime-containment.md`. They are operator-provided local
prerequisites, not shipped settings or source-bound recognition receipts. The
surface has not contacted the endpoint, run inference, changed its limits or
claimed the production worker has been qualified against it.

## Recorded qualification

Runs of 2026-11-18 on aspen3 (AMD Ryzen AI MAX+ 395, CPU only, 8 GiB memory
cgroup without swap). Run directories stay local under
`/tmp/mneme-bench/qual`, outside the repository; the inputs are the public
`ai-forever/school_notebooks_EN` test photographs (MIT) and generated pages.

**Definition.** `mneme pages definition` reports
`sha256:1400689c…abd825`: the official `doc_parser` v1.6 pipeline (PaddleOCR
3.7.0, PaddleX 3.7.2, paddlepaddle 3.3.1 CPU) with
`PaddlePaddle/PaddleOCR-VL-1.6-GGUF` weights `f3ae46ec…ba14ee8`, mmproj
`204d757d…0a058a`, layout tree `7eba65e5…`, orientation tree `76d18fa5…`, served
by llama.cpp 0.9.0, through the adapter `mneme pages paddle 0.1.0`.

| Run | App build | What it showed |
| --- | --- | --- |
| `run-52d` | `0134eda` | Photo `en_hw2022_01_3.jpg` and a two-page PDF of both test photographs: imported, originals exported byte-identical before recognition (`cmp`), page 2 rendered, every page `published` (photo 2 min 40 s, PDF 5 min 28 s; peak memory 2.9 GB) |
| `run-52rot` | `0134eda` | A generated notebook photo turned 90°: `published`; searching *Okonkwo* found "Kelp harvest at Station Okonkwo: 4,382 kg" and outlined it on the rotated original (`ui-pages/10`–`13`) |
| `run-52cancel-m` | `b510dae` | A blank ruled page `published` with no text and no claim of a blank original; SIGINT after page 1 left page 2 `cancelled`, and `pages retry` published it on attempt 2; the same recognize also completed under `nohup` |
| `run-52b` | earlier build (`qual/bin`, binary `b25ebb90…`) | A PDF page `failed` and stayed `failed` in status beside the published one; the photo stayed exportable |

Searching *unemployment situation* in the native desktop found two passages on
page 1 of the PDF and opened the second at its region on the retained page
(`ui-pages/06`–`07`).

Bounded refusals (`qual/refusals`, rerun at `0134eda`): an 8193×16 PNG, an
8192×2049 PNG (16.8 M pixels), a 3600×3000 PNG over 8 MiB, a truncated PNG, a
GIF, a 33-page PDF and a PDF with a broken xref table were each refused with
their own error, and the workspace revision was unchanged by them. A
2600×1700 noisy PNG within every bound was admitted.

**Accuracy is not claimed.** The capture evaluation's natural held-out run
(`mneme eval capture`, scorer 1) could not measure it on these photographs: its
independent COCO truth is word-level with no reading order, and scorer 1 paired
regions only one-to-one, so every page region and the two word corrections
counted as missed. Scorer 2 locates words inside recognized paragraphs (see
[capture evaluation](capture-evaluation.md)); a scored rerun is recorded there.
Natural cursive, code, formulas, strikeouts and margins still have no
independently labelled pages here.

**Qualification audit on `aspen3` (2026-12-10, engine `921ec40`).** The
`PaddleOCR-VL-1.6-GGUF`, `mmproj`, `PP-DocLayoutV3`, `PaddleOCR-VL-1.6`, and
`PP-LCNet_x1_0_doc_ori` weights remain cached under
`~/.cache/mneme-media-runtimes/ocr/` and `~/.cache/huggingface/hub/`, and
`llama-server` is present in `/nix/store`. However, held-out natural
handwriting qualification (task 3.4) remains blocked on this host because:
(1) the cached `paddleocr` venv Python symlink target
(`/nix/store/cny6mhn7k1jaj10nj9ix86mzkh6wai1g-python3-3.12.15/bin/python3.12`)
was garbage-collected from `/nix/store`, (2) `/tmp/mneme-bench/qual` and
`/tmp/mneme-ocr` were cleared, and (3) no independently authored held-out
natural handwriting corpus covering cursive, technical names, code, numbers,
strikeouts, margins, formulas, tables, diagrams, and poor photos is present
locally (only synthetic Caveat-rendered controls remain cached). The change
therefore remains unarchived with no handwriting accuracy claim.

### Recovered CPU runtime control

On app `c49cb3c`, engine `753edaab21e30923a9eb69488075ac51a55a2b91`, a
different CPU profile reproduced end-to-end admission, exact original export
and durable official PaddleOCR-VL recognition on a degraded synthetic PNG
and a two-page synthetic PDF. PaddleOCR 3.7.0, PaddleX 3.7.2, PaddlePaddle
3.2.1 and Python 3.12.14 were used with llama.cpp 0.9.0; configuration
definition `sha256:49c0f0c68c1678fc248da5d83ade5c222a0b6355ab0ac60c7cb51f763c7fa054`.
An 8 GiB, no-swap cgroup and a loopback-only network namespace contained the
production jobs. Both `cmp` checks passed. The PNG published 1/1 pages in
150 wall seconds; the PDF published 2/2 in 258 seconds, each on attempt 1.
These are synthetic execution controls, not natural handwriting quality or
native UI interaction evidence.

### Native correction, reprocessing and forgetting

The Linux package built from `769d2c1` plus the last-tab fix in `205de78`
used engine `c0d4105` and the pinned local PaddleOCR pipeline. The input was
the public notebook photo from the development pilot, not fresh held-out
material. The original exported byte-identically before recognition. The
initial job and a click on **Reprocess as a new result** each published one
page on the first attempt under different run IDs. The page report showed
five of seven detected blocks read and outlined the two unread blocks on the
original. A published page did not imply exhaustive recognition.

In Xvfb, a manually corrected passage stayed selected after reprocessing and
after reopening the workspace. Searching its replacement opened the same
focused region on page 1. Clicking **Retry / continue unfinished pages** after
restart reported the existing `-reprocess-1` job as complete. Neither job's
progress bytes nor the workspace revision changed. Forgetting the original
from another process advanced the erasure generation; the open window cleared
the original, review and search results without a restart. This run did not
switch scopes while rendering.

In the separate `mneme-ocr-failed-page.4HaD1q` control, an executable that
could not start a model server produced a durable failed page, without
inference. The native panel displayed **Failed: 0 of 1 pages published**,
the per-page error and no text. The image stayed visible and the exported
original matched the admitted bytes. Screenshot SHA-256:
`9e9ae77fac5ddbd15f6a6d4067ec13b41a15999a342a5c33f10733af1c6d1636`.

The local receipt `capture-native-closeout.TeJP0J` retains the reprocess
commands, model definition, job reports and Xvfb captures. Reprocess status
SHA-256: `3876a4407d13c14b5fcb78b4a11cd3c88668b1543aa6ef978d50939d6a1730d1`.
The restart harness reached its runtime limit after the controls were
captured; this was not a successful harness exit.

### Pending PDF renders and scope

The Linux desktop at `0a6ea0a` opened a two-page synthetic PDF on Xvfb
with Poppler 26.10.0. A bounded test wrapper ran the real page-two render
but withheld its completed output until a second process committed Forget.
The window advanced to erasure generation 2 and marked the original
unavailable. Releasing the renderer did not paint the old page. A second
window on the same vault, launched with another `--scope`, still showed
its own green page. The old original could not be exported from either
scope, and the other window's original still exported byte-identically.
The red raster control contained `#D61C29`; neither window contained that
color after release. Receipt: `pdf-fence-native.StgISF`, harness exit 0;
the post-release first-window screenshot SHA-256 is
`90efb0a1082daf293364312ce9d04496d2b24946d1c58ea66a7087cb73f626f7`.
The desktop takes its scope at launch; this is not a live desktop switch.

The mobile shell supports changing scope in place. The host test
`a_pending_pdf_raster_stays_out_of_the_new_scope` sends the production
scope and reopen messages while a PDF completion is pending. Leaving
removes the old staging directory, and the late completion neither
reopens it nor consumes or replaces the new scope's own preview.
The native completion and raster are synthetic inputs to the mobile Rust
shell; this does not qualify Android `PdfRenderer`, JNI, or a device.

### Nondefault PDF CropBox and original navigation

A synthetic PDF placed *Quartz ledger entry 6407* outside its CropBox and
*Cobalt survey log 8216* inside it. The independent glyph boxes and checks
were frozen before recognition. The MediaBox was 600 × 800 points; the
CropBox was `[78 218 528 562]`. The production CLI at `0a6ea0a` rendered a
3072 × 4096 MediaBox preview, and the exported original matched the input
byte for byte. A separate CropBox render omitted the outside phrase.

The official PaddleOCR-VL 1.6 CPU pipeline published page 0 on attempt 1
under definition `sha256:ae45f221a261e3753c014071f2ec6f87b78b6d3bf1973947e6768cc9528b9f25`.
The located agent recall result named the exact retained PDF pin and digest.
Its rectangle and the desktop outline each covered 100% of the independently
labelled Cobalt line in MediaBox coordinates and 0% in the competing CropBox
coordinates. In Xvfb the recognized search hit opened page 1 and the
outline's four edges were within two pixels of the stored region projected
onto the preview. Receipt `pdf-crop-geometry.C2Wa3Z`, screenshot SHA-256
`ec3bf2ba6ff87e69cd0738beea008b560d285cf0a5ba7b0d44969338da8c8dfe`.
One printed PDF tests coordinate mapping, not held-out handwriting quality.

### PDF originals stay out of recall excerpts

PDF serialization is not source prose, even if it decodes as UTF-8. Recall
can match PDF path metadata and the selected recognized text; it does not
return the PDF file format as a text passage. Open or export the retained
original to inspect its exact bytes.

The packaged CLI at `991dd613c` replayed the CropBox query against
the same workspace revision. The raw `source.content` result disappeared;
the selected text, its revision, and its original PDF citation and region
were unchanged. `pages original` exported bytes identical to the input
(SHA-256 `30e8709a5dcccbe409d8e77c47d3fd784e038ba0b6928f50aa11351a787c5cf8`). This replay did not rerun or score OCR.
Receipt: `pdf-recall-app.tRLLzM`; response SHA-256
`ff31cdbfd95d8c3545b1e02a9a8b85b28e9ef3873585114be8a453c86cb405f1`.
