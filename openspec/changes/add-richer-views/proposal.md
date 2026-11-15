# Add richer views

## Why

Mneme's structured views show tables and boards, but table properties are read-only, property kinds are inferred, and the remaining layouts, formulas and relation rollups are missing. Issue [#33](https://github.com/OnixResearch/mneme/issues/33) asks for these database behaviors in the notes shell.

## What Changes

- Edit table property cells in place. An open note changes through its source editor as one undo step; another note commits through the vault and refuses a draft.
- Add list, pinned-image gallery and date calendar month-grid layouts.
- Keep declared text, number, date, checkbox, list and link types in each vault's settings and refuse invalid property edits with a reason.
- Add bounded formula expressions and relation rollups for count, sum, minimum and maximum.
- Report when a row, scan, task or relation limit leaves a view incomplete.

## Capabilities

### New Capabilities

- `richer-views`: editable table cells, additional layouts, declared property kinds, formulas and relation rollups.

### Modified Capabilities

None.

## Impact

The pure parser and evaluator live in `mneme-notes`; view rendering, cell writes, per-vault type settings and pinned gallery image reads live in `mneme-desktop`. The `ui/views` acceptance suite runs the view core on committed vault notes. The engine and workspace schemas are unchanged.

## Dependencies

- [add-structured-views](../archive/2026-11-14-add-structured-views/proposal.md) supplies the note index, view definitions and board/property shell routes.
- [add-image-attachments](../archive/2026-11-13-add-image-attachments/proposal.md) supplies retained pinned images for gallery covers.
- [add-rendered-editing](../archive/2026-11-14-add-rendered-editing/proposal.md) supplies the source editor and undo path for an open cell edit.
