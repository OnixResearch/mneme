# Add vault sync

## Why

Obsidian users share a vault between devices with Syncthing, git, Dropbox or
iCloud, and Notion syncs everywhere. A Mneme folder vault already imports the
files other editors change, but nothing said how to share one: the per-device
workspace inside the folder was carried along by sync tools, the copies a tool
keeps when two devices edit one note were imported as stray notes, and an
unfinished git merge sat in a note unnoticed.

## What Changes

- A sync design (`docs/sync.md`): files travel, each device keeps its own
  workspace, what stays per device, and the later slices — memory exchange,
  three-way merge and direct transport.
- Conflict copies: a folder scan recognises Syncthing, Dropbox and Nextcloud
  copies by name and reports them instead of importing them, when the note
  they belong to exists. The Inbox lists each under "Changed on two devices"
  with the lines that differ, and settles it: keep this version, use the other
  version, or keep both as separate notes.
- Unfinished merges: notes holding git conflict markers outside fenced code are
  listed in the Inbox.
- A palette command adds the workspace to the folder's `.gitignore` and
  `.stignore`.

## Capabilities

### New Capabilities

- `vault-sync`: sharing a folder vault between devices through a file-sync
  tool.

### Modified Capabilities

None.

## Impact

App only: `mneme_notes::vault::sync`, the scan plan's conflicts, the index's
unfinished merges, the folder report's comparisons,
`Vault::{settle_conflict, ignore_workspace}`, the Inbox sections and count, the
palette command, `docs/sync.md`, and the `ui/sync` acceptance suite. The
engine is unchanged.

## Dependencies

- [add-folder-vaults](../2026-11-14-add-folder-vaults/proposal.md)
  supplies the folder walk, scan plan and import.
- [add-notes-first-surface](../2026-11-14-add-notes-first-surface/proposal.md)
  supplies the Inbox.
