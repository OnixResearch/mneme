# Add theme files

## Why

Obsidian has thousands of themes. Mneme had two fixed palettes and no way to
restyle the window ([#40](https://github.com/OnixResearch/mneme/issues/40)).

## What Changes

- A theme file in `<configuration directory>/themes/<name>.json` gives
  `#rrggbb` colors for the background, text, primary, success, warning and
  danger roles of the dark mode, the light mode or both; every surface, border
  and text tier is derived from them as for Mneme's own palettes.
- A theme file is held to the contrast rules Mneme's palettes keep, and one
  that breaks a rule is refused with the rule.
- The palette lists **Use theme "…"** for each theme file and **Use Mneme's
  own theme**; the choice is kept per vault.
- Fonts and spacing stay Mneme's: the layout's sizes are fixed tokens that the
  zoom scales, and the window's typeface is set when it starts.
- The plugin half of #40 is the separate proposal
  [add-plugin-host](../2026-11-15-add-plugin-host/proposal.md).

## Capabilities

### New Capabilities

- `theme-files`: restyling the window with checked theme files.

### Modified Capabilities

None.

## Impact

App only: `design::Palettes` and the shared contrast check, the shell's
`window_theme`, `scan_themes`, `use_theme` and `recall_theme`, the
`theme` section of the vault's settings, and the `ui/themes` acceptance
suite.

## Dependencies

- [add-desktop-visual-system](../2026-11-11-add-desktop-visual-system/proposal.md)
  supplies the palettes and the contrast rules.
