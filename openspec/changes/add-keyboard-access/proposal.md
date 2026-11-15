# Add keyboard access and remembered window settings

## Why

[The accessibility assessment](../../../docs/accessibility.md) found actions
only a pointer reaches (board card moves, settling sync conflicts, removing a
property, opening a graph node) and a zoom and theme that reset at every start
([#43](https://github.com/OnixResearch/mneme/issues/43)).

## What Changes

- The palette offers a command for each of those actions: moving each board
  card to each other lane, comparing and settling each conflicted note,
  removing each of the open note's properties, and opening each note the
  graph draws.
- The zoom, theme and sidebar mode are kept in the window's settings file in
  the user's configuration directory and restored at the next start; a damaged
  file leaves the defaults and the window says so.
- Screen reader support stays tracked by the assessment until the pinned iced
  fork has an accessibility tree.

## Capabilities

### New Capabilities

- `keyboard-access`: palette commands for pointer-only actions and window
  settings remembered between runs.

### Modified Capabilities

None.

## Impact

App only: `navigation::pointer_commands` and the palette's rows,
`prefs::Store::window`, `Zoom::of_percent`, the shell's `recall_window` and
`remember_window`, and the `ui/remember` acceptance suite. The engine is
unchanged.

## Dependencies

- [add-desktop-reach](../archive/2026-11-14-add-desktop-reach/proposal.md)
  supplies the zoom and the accessibility assessment.
