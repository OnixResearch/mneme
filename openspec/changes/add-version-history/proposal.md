# Browse, compare and restore note history

## Why

Mneme can only recover uncommitted drafts; it cannot show or restore the
committed versions of a note ([#31](https://github.com/OnixResearch/mneme/issues/31)).
Users need to inspect how a note changed and restore an earlier version without
erasing the later commits.

## What Changes

- Add a **History** context tab and palette command that list bounded, paged
  committed note revisions newest first, with engine-sourced commit time and
  actor and a source-size delta.
- Compare a selected historical source with the current note in a bounded,
  pure line diff.
- Restore a selected version by committing its source through the existing
  draft and save path; refuse while the open note has unsaved changes.
- Keep forgotten content out of history, comparisons and restore operations.

## Capabilities

### New Capabilities

- `version-history`: browsing, comparing and restoring retained committed
  note revisions.

### Modified Capabilities

None.

## Impact

App: `mneme_notes` history diff and vault reads, the desktop read worker,
context panel, palette command and shell tests, plus the `ui/history`
acceptance suite. Engine: public, read-only commit metadata and record-history
page APIs in `mneme_store::Workspace`, with tests in `mneme-store`; no kernel
or proof changes.

## Dependencies

- [fix-draft-custody](../archive/2026-11-14-fix-draft-custody/proposal.md)
  supplies the isolated draft and save custody path.
- [add-editor-essentials](../archive/2026-11-14-add-editor-essentials/proposal.md)
  supplies note editing and the existing save command.
- [add-rendered-editing](../archive/2026-11-14-add-rendered-editing/proposal.md)
  supplies the current rendered note surface beside the context tabs.
