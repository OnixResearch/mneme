# Add native ink notes

## Why

Issue [#54](https://github.com/OnixResearch/mneme/issues/54) needs editable
handwritten originals, not another JSON Canvas board or a flattened OCR image.
Finalized gestures must survive recognition failure, interrupted saves and note
conflicts, and text citations must name the original strokes they read.

## What Changes

- Versioned retained ink with stable document/page/layer/stroke identities,
  coordinate frames, timed samples, authored pen style and observed optional axes.
- Native desktop and mobile writing, whole-stroke erasing, selection/move,
  navigation, zoom, undo/redo, exact revisions and explicit recovery.
- Finalized-gesture custody before immutable source publication; ordinary note
  embeds update through the existing note command, without redirecting citations.
- Deterministic selected-region raster and exact retained stroke map, consumed
  by the shared official handwriting worker through durable recognition jobs.
- Recognition/correction history, scope/forgetting and signed media exchange.
- Honest unsupported pen features and missing recognizers; no ML Kit dependency
  or inferred pen pressure.

## Capabilities

### New Capabilities

- `native-ink`: persistent editable strokes, native input and exact-stroke
  recognition over retained sources.

### Modified Capabilities

None. Existing JSON Canvas interchange remains unchanged.

## Impact

Parent-owned `mneme-notes::ink`; desktop ink persistence, shared Iced canvas and
native/mobile controllers; `mneme ink`; Android pen packet bridge; the
`ui/native-ink` acceptance suite; explicit HTML/PDF ink omission labels.
The active change is not an archived or verified baseline. The integration
owner supplies exact engine/worker pins and performs all runtime qualification.

## Dependencies

- [Recognized text review](../archive/2026-11-17-add-recognized-text-review/proposal.md).
- [Media exchange](../archive/2026-11-17-add-media-exchange/proposal.md).
- [Canvas compatibility](../archive/2026-11-15-add-canvas/proposal.md).
- [Phone reading and gesture routing](../archive/2026-11-15-add-phone-reading/proposal.md).
- `add-handwriting-pages` for the common handwriting pipeline. Its Android
  platform capture companion remains tracked separately. See issues
  [#52](https://github.com/OnixResearch/mneme/issues/52) and
  [#53](https://github.com/OnixResearch/mneme/issues/53).
