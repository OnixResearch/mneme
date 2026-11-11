# desktop-visual-system Specification

## Purpose
A coherent theme, component style set, and shell layout for the native desktop
application.

## Requirements

### Requirement: Coherent application themes

The desktop application SHALL provide dark and light themes from one token set.
Primary text, muted text, borders, and surfaces SHALL remain readable and
distinguishable in both themes, and the active theme SHALL be switchable at
runtime without changing workspace, note, draft, selection, or command state.

#### Scenario: Both themes render readable text

- **WHEN** the application renders in the dark theme and then the light theme
- **THEN** primary text meets a readable contrast against its surface
- **AND** surfaces, borders, and muted text remain distinguishable

#### Scenario: Theme switch preserves application state

- **WHEN** the user switches the theme with a note open and a draft present
- **THEN** the same note, draft, selection, and status remain
- **AND** only presentation changes

### Requirement: Component style variants

Buttons, text inputs, the source editor, cards, segmented tabs, note rows,
badges, and scrollbars SHALL use shared style functions with distinct hover,
pressed, focused, disabled, and selected variants. A selected note or tab SHALL
keep a textual marker in addition to its visual treatment.

#### Scenario: Actions have distinct emphasis

- **WHEN** the shell renders forward actions, secondary actions, and quiet tabs
- **THEN** forward actions use the accent treatment
- **AND** secondary and quiet actions use surface or transparent treatments
- **AND** hover and pressed states differ from the resting state

#### Scenario: Selected state is not color-only

- **WHEN** a note row or context tab is selected
- **THEN** it carries a visible marker in addition to its selected style

#### Scenario: Inputs show focus

- **WHEN** a text input or the source editor receives focus
- **THEN** its border or surface indicates focus
- **AND** the textual focus status still names the focused control

### Requirement: Layered shell layout

The window SHALL present a header bar with brand, scope, status, and theme
control above three cards for notes, writing, and context. The cards SHALL use
the design spacing, radii, and typography, and every existing control, status
label, coverage caveat, and shortcut hint SHALL remain present.

#### Scenario: Shell presents three functional cards

- **WHEN** the application opens a workspace
- **THEN** the header names the brand, scope, and status
- **AND** the notes, writing, and context cards render their existing controls

#### Scenario: Existing information is not dropped

- **WHEN** the visual system is applied
- **THEN** draft/committed/archived state, coverage and incompleteness labels, and shortcut hints remain visible
- **AND** no command is reachable only through hover

### Requirement: Reading-view typography

The rendered note preview SHALL use the application type scale and reading
surfaces: bold headings, body text at a comfortable size, monospace listing
blocks on a raised surface, accent-bordered quotes, and warning surfaces for
admonitions.

#### Scenario: Reading content has hierarchy

- **WHEN** a note with a section, paragraph, listing block, quote, and admonition is previewed
- **THEN** headings, body, and code use distinct sizes or weights
- **AND** quotes and admonitions use their role surfaces
