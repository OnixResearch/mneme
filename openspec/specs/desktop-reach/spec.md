# desktop-reach Specification

## Purpose
The desktop shell beyond one Linux window size: a macOS application bundle,
an interface that zooms within the window, and text that stays readable in
both themes.

## Requirements

### Requirement: macOS has an application bundle

On macOS the package SHALL install an application bundle whose executable is
the installed desktop binary, described by a well-formed property list that a
check validates on every system.

#### Scenario: The bundle names the binary

- **WHEN** the property list is checked
- **THEN** its executable is `mneme-desktop`, its package type is an application and its identifier is `org.onixresearch.mneme`

### Requirement: The interface zooms

The shell SHALL scale its interface from 80% to 200% by keyboard and palette,
back to 100% on reset, and SHALL refuse a larger level when the window could
no longer hold the narrowest layout.

#### Scenario: Zooming in a laptop window

- **WHEN** the reader zooms in repeatedly in a 1360 by 860 window
- **THEN** the interface grows to 150% and the next step is refused with a request to enlarge the window

### Requirement: Text is readable

Every text color SHALL reach 4.5:1 contrast on every surface and badge fill it
is drawn on, in both themes.

#### Scenario: The light theme's accent

- **WHEN** accent text is drawn on an accent badge in the light theme
- **THEN** its contrast is at least 4.5:1
