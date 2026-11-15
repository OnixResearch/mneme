# Add note templates

## Why

Issue [#26](https://github.com/OnixResearch/mneme/issues/26) asks Mneme to
reuse note templates instead of making every note from a blank editor. The
palette needs a reliable way to create a filled note and insert a template
body without copying its file metadata into an existing note.

## What Changes

- Treat notes below `templates/` as templates, hiding them from ordinary note
  lists, structured views, search, graph and inbox projections while keeping
  them openable from the switcher and folder tree.
- Add palette commands to create a note from a selected template or insert its
  filled body into the open note as one undoable edit.
- Fill `{{title}}`, `{{date}}`, `{{time}}` and `{{date:FORMAT}}`; preserve and
  report unknown variables rather than deleting them.
- Copy a template's front matter into a new note. Insertion omits valid
  Markdown front matter.

## Capabilities

### New Capabilities

- `note-templates`: reusable, variable-filled note templates.

### Modified Capabilities

None.

## Impact

The notes core classifies template paths and fills variables; the desktop shell
adds the two palette flows; `ui/templates` exercises the production core and
vault. No engine or dependency changes.

## Dependencies

- [Note navigation](../archive/2026-11-14-add-note-navigation/proposal.md)
  provides the switcher and palette.
- [Rendered editing](../archive/2026-11-14-add-rendered-editing/proposal.md)
  provides caret-relative parts.
- [Issue #26](https://github.com/OnixResearch/mneme/issues/26).
