# Add the desktop visual system

## Why

The notes shell works, but it still looks like a set of default Iced widgets:
flat panels, undifferentiated buttons, plain tabs, and no visual hierarchy
between navigation, editing, and context. Modern Rust desktop tooling such as
the Longbridge GPUI component set establishes a clear visual language: layered
surfaces, a restrained accent, compact typography, rounded controls, and
distinct hover/pressed/focus states. Mneme should look intentional without
weakening its textual status and provenance cues.

## What Changes

- Add a design-token module: dark and light application themes, surface and
  border tokens, accent/success/warning/danger roles, spacing, radii, and type
  sizes.
- Add component styles for primary, secondary, ghost, and quiet selectable
  controls, text inputs, the source editor, cards, segmented tabs, note rows,
  badges, and scrollbars, including hover, pressed, focused, and disabled
  states.
- Rebuild the window chrome: a brand/status header bar and three rounded,
  bordered panes (notes, writing, context) on one canvas.
- Apply the type scale and muted/accent text roles across the shell and the
  reading view while keeping every existing status label, coverage caveat, and
  keyboard shortcut visible.
- Add a runtime light/dark theme switch that changes presentation only.

## Capabilities

### New Capabilities

- `desktop-visual-system`: A coherent theme, component style set, and shell
  layout for the native desktop application.

### Modified Capabilities

None. Controls, commands, and view state keep their behavior; only presentation
and layout change.

## Impact

Changes are confined to `mneme-desktop`: a new style module and style wiring in
the shell. No storage, schema, command, or acceptance behavior changes. The
pinned Rats/Iced foundation and the accessibility limitations stay the same.

## Dependencies

- [add-workspace-ui](../2026-11-11-add-workspace-ui/proposal.md) supplies
  the native shell and panels.
- [add-notes-vault](../2026-11-11-add-notes-vault/proposal.md) supplies
  the notes layout that receives the visual system.
- [add-note-management](../2026-11-11-add-note-management/proposal.md)
  supplies the note settings and search controls that receive the same styling.
