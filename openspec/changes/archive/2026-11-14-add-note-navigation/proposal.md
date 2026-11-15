# Add note navigation

## Why

Obsidian and Notion users move between notes without the mouse and without
losing their place: a quick switcher and a command palette, back and forward,
tabs, a folder tree, tags and an outline. They rename a note and every link to
it follows, and they delete a note for good. Mneme had a filtered list, a
title field that renamed a note while every link to it broke, and no way to
delete a note from the window.

## What Changes

- Ctrl+O opens a quick switcher that ranks notes by title, then path, with
  archived notes last; Ctrl+K (or Ctrl+Shift+P) opens a command palette over
  the shell's commands. Arrows choose a row, Enter runs it, Escape or a click
  outside closes it.
- Back and forward (Ctrl+Alt+Left and Right, and buttons) step through the
  notes visited; opening a note from the middle of the history drops the
  forward part. Up to eight opened notes stay as tabs beside the path; Ctrl+W
  or a tab's close button closes one and shows its neighbour.
- The sidebar lists notes as a list or as folders with note counts; folders
  collapse. Tags from Markdown front matter, Markdown `#tags` outside code and
  the AsciiDoc `:tags:` attribute are counted, and choosing one lists only
  its notes.
- An Outline tab lists the open note's headings; choosing one moves the caret
  to it. A Markdown link `[[Note#Heading]]` opens the note at that heading and
  `[[#Heading]]` moves within the note.
- A Markdown line that is exactly `![[Note]]` or `![[Note#Heading]]` shows
  that note, or that heading's section, in the preview, one level deep.
- Renaming a note rewrites every other note's wiki links that resolve to it,
  keeping headings and aliases, in the same revision as the move; the engine's
  `Documents::move_with_updates` commits both or neither.
- Delete forgets a note after a confirmation: its source, its working file and
  what was derived from it leave the vault, and the same bytes cannot be
  imported again.

## Capabilities

### New Capabilities

- `note-navigation`: moving between notes, renaming them with their links and
  deleting them.

### Modified Capabilities

None.

## Impact

Engine (`OnixResearch/mneme-core` `12386de34ea01b950569384aa358c5bb43f87e62`):
`mneme_doc::SourceUpdates`, `SourceUpdate` and `Documents::move_with_updates`.
App: `mneme_notes::listing::{ranking, history, tree}`,
`mneme_notes::linking::{rewrite, tags}`, `mneme_notes::editing::outline`, the
index's tags and committed sources, `mneme_desktop::preview::transclusion`, the
Markdown embed block and heading targets, `Vault::delete_note` and the
link-updating move, the desktop navigation module, and the `ui/navigation`
acceptance suite.

## Dependencies

- [add-vault-index](../2026-11-14-add-vault-index/proposal.md)
  supplies the index the switcher, tags and link rewrites read.
- [add-markdown-notes](../2026-11-14-add-markdown-notes/proposal.md)
  supplies the Markdown links, tags and embeds.
- [add-folder-vaults](../2026-11-14-add-folder-vaults/proposal.md)
  supplies the folders the tree shows and the files a deletion removes.
