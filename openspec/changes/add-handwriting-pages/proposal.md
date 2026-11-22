# Recognize handwriting while retaining exact page originals

## Why

[#52](https://github.com/OnixResearch/mneme/issues/52) requires notebook photos,
scans and PDFs to enter the same retained-source, durable-job, search and review
path as other media. The existing review surface only displays a single image;
it cannot import PDFs, invoke handwriting recognition, or label structured
readings and provider telemetry.

## What Changes

- Retain exact PNG/JPEG and bounded PDF originals before recognition, with a note
  whose pinned media target names the original, never an unlabelled raster copy.
- Add optional pinned Poppler admission/on-demand rendering and an optional
  official PaddleOCR-VL v1.6 pipeline adapter behind the engine's supervised
  per-page jobs. No raw-VLM-prompt fallback or cloud upload is part of this path.
- Add native import/paste/drop, recognize, retry, cancel, reprocess, page
  navigation, exact original export and per-page outcome controls.
- Search selected recognized text and open the exact original page/region;
  preserve inverse orientation/crop/resize mappings and refuse nonlinear
  highlighting that cannot be mapped.
- Keep block identity, label, reading order and literal/structure/interpretation
  classification, model/runtime/preprocessing/configuration identity, partial
  coverage and optional telemetry through review, corrections and reprocessing.
- Add synthetic surface-contract acceptance and a separate real-model/native
  qualification protocol. Neither fixture publication nor a model card is
  performance evidence about private notebooks.

## Capabilities

### New Capabilities

- `handwriting-pages`: bounded handwritten image/PDF capture, recognition jobs,
  original-page navigation and structured reading review.

### Modified Capabilities

The existing recognized-text review and image-attachment baselines remain in
force. New page originals extend the pinned-reference vocabulary with
`mneme-pages:SOURCE/REVISION`; they do not turn recognized text into assertions.

## Dependencies

- `add-image-attachments`: image admission, exact retained image bytes and bounds.
- `add-paste-and-drop`: clipboard/files and ordinary image-attachment behavior.
- `add-recognized-text-review`: selected text, search, locations and corrections.
- `add-voice-notes`: the application's shared durable job session adapters.
- `add-evidence-memory`: immutable source revisions and attributed derivations.
- `add-retention-and-retraction`: current scope/forget barriers on historical reads.
- `add-workspace-ui` and `add-notes-vault`: native shell and note ownership.

## Impact and State

Application Rust sources, synthetic fixtures and this **active** OpenSpec change.
Engine structured-block support is consumed through the integration owner's
reviewed pin, not copied into this repository. WorkerPages owns admission,
Poppler, the Paddle worker and CLI; SurfacePages owns native controls, pure
targets, review metadata, acceptance and this change. Parent owns engine pin,
all verification, real-model/physical evidence, plan/global documents and
archive. Tasks stay unverified until that evidence exists.
