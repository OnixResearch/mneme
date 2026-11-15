# keyboard-access Specification

## Purpose

Make pointer-only note actions available from the command palette and restore zoom, theme and sidebar settings from the user's window-settings file.

## Requirements

### Requirement: Pointer-only actions have palette commands

The palette SHALL offer a command for moving each board card of the open note
to each other lane, comparing and settling each conflicted note, removing each
of the open note's properties, and opening each note the shown graph draws, and
each command SHALL do what its button does.

#### Scenario: Moving a card from the palette

- **WHEN** the reader runs `Move card "Beds" to done` from the palette
- **THEN** Beds moves to the done lane as the card's button would move it

### Requirement: The window remembers its settings

The zoom, theme and sidebar mode SHALL be kept in the window's settings file in
the user's configuration directory, never inside a workspace, and restored at
the next start; a damaged file SHALL leave the defaults, say so, and stay
unchanged.

#### Scenario: A restart

- **WHEN** the reader zooms to 110%, picks the light theme and the folder sidebar, and starts the window again
- **THEN** it opens at 110% in the light theme with the folder sidebar
