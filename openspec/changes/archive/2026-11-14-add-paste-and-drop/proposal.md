# Add paste and drop

## Why

Obsidian, Logseq and Notion take an image by pasting it or dropping it on the
window. Mneme's **Attach image…** asked for a file path, pasting inserted text
only, and dropping a file did nothing
([#23](https://github.com/OnixResearch/mneme/issues/23)).

## What Changes

- Dropping PNG or JPEG files on the window attaches them to the open note
  through the existing image import and its bounds; files dropped while a
  command runs wait and are attached together.
- Dropping a Markdown or AsciiDoc file opens it when the folder vault already
  holds it, and imports it as a new note otherwise; any other file is refused
  with a reason.
- Ctrl+V in an editor attaches a clipboard image, or files copied in a file
  manager, and pastes text otherwise.
- Attached images go, as one undoable edit, in a part of their own after the
  part that holds the caret, or at the end of a note being read; the form-free
  paths report in the status line.

## Capabilities

### New Capabilities

- `paste-and-drop`: attaching images and taking in note files by pasting and
  dropping.

### Modified Capabilities

None.

## Impact

App only: `notes::transfer` (the `arboard` clipboard crate, with `image` to
encode PNG), `outline::insert_part`, `Vault::import_note`, the batched
`ImageImport` command, the drop subscription and queue, the editors' paste
binding, and the `ui/attach` acceptance suite. The engine is unchanged.

## Dependencies

- [add-image-attachments](../2026-11-13-add-image-attachments/proposal.md)
  supplies the bounded image import and its macros.
- [add-rendered-editing](../2026-11-14-add-rendered-editing/proposal.md)
  supplies the parts that images are placed after.
