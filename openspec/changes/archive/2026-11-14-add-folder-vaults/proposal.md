# Add folder vaults

## Why

Obsidian and Logseq users keep their notes as plain files in a folder they
own, edit them with other tools and sync them with git or a file service. Mneme
only knew its own workspace layout, where notes live under `working/` inside
the workspace, so an existing folder of notes could not be opened, edits made
outside Mneme were never picked up, and an Obsidian vault could not be used
without copying it.

## What Changes

- `mneme-desktop --folder DIR` opens a folder of Markdown or AsciiDoc files in
  place. The workspace lives in the folder's hidden `.mneme` directory and the
  folder itself is the working tree: notes stay where they are, and notes Mneme
  creates, saves, renames or archives are files in the folder.
- The engine records this layout in the workspace (`working-tree`), refuses
  working paths through hidden directories or files (the workspace among them),
  and skips hidden directories when it cleans the working tree.
- A sync walks the folder, compares it with the committed notes and imports
  every added or changed note file: at open, then about every six seconds while
  no command runs. A committed note whose file is gone is reported and kept. A
  file that cannot be imported is reported and skipped until it changes.
  Unchanged files are not read again.
- A write Mneme has not finished publishing is never read back as an edit.
- A link may name a note by its file name without the extension, as Obsidian
  links do, when no title or path matches; an Obsidian vault opens in place
  with its `.obsidian` settings ignored.

## Capabilities

### New Capabilities

- `folder-vaults`: a folder of note files opened in place, kept in step with
  edits made outside Mneme.

### Modified Capabilities

None.

## Impact

Engine (`OnixResearch/mneme-core` `df14bc41b8fe0a50c409367b23c6f49772281acb`):
`mneme_store::payload::WorkingTree`, `working_directory`,
`Workspace::create_for_folder` and `FOLDER_WORKSPACE_DIRECTORY`. App:
`mneme_notes::vault::scan` (the pure comparison), the index's committed source
digests, file-name link resolution, the desktop folder walk and
`Vault::ensure_folder`/`sync_folder`, the `--folder` flag, the periodic sync
command and the `ui/folder-vault` acceptance suite. Workspaces with an internal
`working/` directory behave as before.

## Dependencies

- [add-markdown-notes](../2026-11-14-add-markdown-notes/proposal.md)
  supplies the Markdown format folder vaults hold.
- [add-vault-index](../2026-11-14-add-vault-index/proposal.md)
  supplies the index a sync compares against.
- [fix-draft-custody](../2026-11-14-fix-draft-custody/proposal.md)
  keeps a draft safe when its note changes outside Mneme.
