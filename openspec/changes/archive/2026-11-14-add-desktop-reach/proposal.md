# Add desktop reach

## Why

Obsidian and Notion run on macOS, zoom their interface, and meet basic
contrast requirements; both have phone apps. Mneme was packaged for Linux
only, drew its interface at one size, and its light theme's accent, success,
warning and danger colors fell below 4.5:1 as text. Nobody had written down
where Mneme stands on accessibility or what a phone version needs.

## What Changes

- macOS packaging: on Darwin the Nix package adds `Applications/Mneme.app`
  around the desktop binary, from `packaging/macos/Info.plist`; a flake check
  validates the property list on every system. Windows stays unsupported.
- Interface zoom: Ctrl+=, Ctrl+- and Ctrl+0 (and palette commands) scale the
  interface from 80% to 200%; zooming in stops where the window would no
  longer hold the narrowest layout.
- Contrast: the light theme's role colors are darkened so every text color
  reaches 4.5:1 on every surface and badge fill in both themes, and the design
  self-check enforces it.
- Assessments: `docs/accessibility.md` and `docs/mobile.md`, and the
  packaging guide `docs/packaging.md`.

## Capabilities

### New Capabilities

- `desktop-reach`: macOS packaging, interface zoom, readable contrast, and
  the accessibility and mobile assessments.

### Modified Capabilities

None.

## Impact

App only: `flake.nix` (Darwin bundle and the `macos-bundle` check),
`packaging/macos/Info.plist`, `design::{Zoom, ZOOM_PERCENTS}` and the light
palette, the zoom messages, shortcuts, palette commands and window-size
subscription, the design self-check, `ui/reach`, and the three documents. The
engine is unchanged.

## Dependencies

- [add-desktop-visual-system](../2026-11-11-add-desktop-visual-system/proposal.md)
  supplies the design tokens and their self-check.
- [add-desktop-launcher](../2026-11-11-add-desktop-launcher/proposal.md)
  supplies the Nix package and its Linux launcher entry.
