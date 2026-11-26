## Why

`source-revision` records currently distinguish canonical originals (`authored`,
`imported`, `captured`) and recognized/corrected text, but have no first-class
acquisition variant for reproducible derived artifacts (such as AsciiDoc
companions or EPUB exports generated from a retained PDF in `#88`). Without
a structured `derived` variant, retention, audit, and backend-upgrade tooling
cannot query or distinguish reproducible derivatives from irreplaceable originals
directly on the `source-revision` record.

## What Changes

- Bump the production `source-revision` schema to version 6 (`derived_v6`) in
  `mneme-core`, adding `acquisition: derived(source, backend, backend-version)`
  where `source` is a pinned `source-revision` reference, `backend` is a
  symbol, and `backend-version` is a string.
- Keep schema versions 1–5 (`authored`, `imported`, and prior closed classes)
  readable and valid without migration.
- Validate on commit that a `derived` source pins its upstream via `derived-from`
  and that the referenced `source-revision` exists in the same scope and is
  available.
- Expose `derived` acquisition in `mneme` (`mneme record validate` and
  `mneme record show`) and pin `mneme-core` to the updated engine revision.

## Capabilities

### New Capabilities

- `derived-acquisition`: first-class `derived(source, backend, backend-version)` provenance on `source-revision` records.

### Modified Capabilities

None.

## Impact

- `mneme-core` (`mneme-core`, `mneme-memory`) adds `DerivedAcquisition`,
  `RecordSchema::derived_v6()`, `build_derived_source`, and commit validation.
- `mneme` (`mneme-cli`, `mneme-desktop`) bumps the `mneme-core` pin and exposes
  `record show` / `record validate` output for `derived` source revisions.
- No kernel decision in `mneme-kernel` is affected.

## Dependencies

- `add-evidence-memory` for source-revision provenance and evidence anchors.
