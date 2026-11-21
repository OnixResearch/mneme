## Why

Sharing working files does not carry note history, retained attachments, or
memory records. A move to a fresh machine must not copy a live workspace database.

## What Changes

- Export one explicit scope as a checksummed archive of committed records,
  retained history, source bytes, and applicable retention decisions.
- Restore into a new workspace, or refuse without replacing the destination.
- Report omissions and rewritten history links. Keep drafts and live database
  files out of the archive.

## Capabilities

### New Capabilities

- `portable-backup`: a scope-filtered committed backup and fresh restore.

### Modified Capabilities

None.

## Impact

The CLI adds `workspace backup` and `workspace restore-backup`. The pinned
engine owns the archive format, bounded validation, and workspace rebuild.
There is no change to the folder sync or signed exchange protocols.

## Dependencies

- `add-canonical-workspace` for the committed revision and validated replay.
- `add-retention-and-retraction` for omission and replay suppression.
- `add-notes-vault` for committed note sources and revision identities.
- `add-image-attachments` for exact retained attachment bytes.
