# theme-files Specification

## Purpose

Let readers restyle the window with per-mode theme files whose palette colors satisfy Mneme's contrast rules, and remember the selected theme per vault.

## Requirements

### Requirement: A theme file restyles the window

A theme file SHALL give `#rrggbb` colors for the six palette roles of the
dark mode, the light mode or both, the window SHALL draw that mode from them,
and a mode the file leaves out SHALL keep Mneme's palette.

#### Scenario: A dark theme

- **WHEN** the reader uses a theme file that gives a dark palette
- **THEN** the dark window draws from its colors and the light window is unchanged

### Requirement: A theme that breaks contrast is refused

A theme file SHALL be held to the contrast rules of Mneme's own palettes and
SHALL be refused, naming the rule and mode, when it breaks one or writes a
color wrongly; a refused theme SHALL leave the window's theme unchanged.

#### Scenario: Unreadable text

- **WHEN** the reader uses a theme whose text barely differs from its background
- **THEN** the theme is refused with the contrast rule it breaks

### Requirement: The theme is chosen per vault

The palette SHALL list each theme file and Mneme's own theme, and the choice
SHALL be kept in the vault's settings across restarts.

#### Scenario: A restart

- **WHEN** the reader picks a theme and starts the window again
- **THEN** the vault opens in that theme
