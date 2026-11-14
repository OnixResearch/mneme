# Fix desktop draft custody and retention

## Why

The desktop persists one mutable draft path per document, so concurrent
controllers can overwrite or remove each other's recovery text. The retention
participant also overlooks temporary, quarantined, and session-specific files,
which can make a forget receipt claim complete cleanup while draft bytes remain.

## What Changes

- Give every editing session an independent, versioned draft directory and
  exclusive advisory ownership lock; use unique flushed temporary files and
  conditional version-and-content cleanup.
- Discover independent drafts without mutation, adopt abandoned sessions on
  restart, and require an explicit candidate when multiple drafts conflict.
- Migrate the legacy document-only file byte-for-byte; quarantine malformed
  finals without changing the committed source.
- Inventory and purge bounded final, temporary, quarantine, and owner-lock
  artifacts for every forgotten document; preserve other documents and fail
  closed on unknown, inaccessible, symlinked, or escaping entries.
- Fence draft writes and generation advances through the shared workspace lock
  before taking the SQLite writer lock, preserving canonical compare-and-swap.

## Capabilities

### New Capabilities

- `draft-custody`: independent desktop edit sessions, explicit recovery, and
  generation-fenced ownership of durable unsaved text.

### Modified Capabilities

- `memory-retention`: complete participant inventory and honest cleanup receipts
  include every desktop draft session and crash artifact.
- `document-authoring`: concurrent draft sessions preserve one another's text
  without bypassing revision compare-and-swap or publication conflict rules.

## Impact

Prerequisites: `add-workspace-ui`, `add-retention-and-retraction`, and
`extract-headless-engine` supply the native controller, retention contract, and
separate engine ownership boundary.

This slice changes the desktop DraftStore/controller, the existing retention
participant inventory and purge adapters, and focused production regressions.
It adds no backend source duplication, canonical-record format, or kernel
decision rule.
