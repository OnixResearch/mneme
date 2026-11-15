# Design: add-theme-files

## Context

Every color the shell draws comes from an iced palette of six roles; surfaces,
borders, badges and text tiers are mixed from those roles, and
`token_self_check` holds both built-in palettes to WCAG contrast levels on
every surface. The vault's settings already live in the configuration
directory.

## Goals

- Restyle the whole shell from one small file.
- Never let a theme make text unreadable.

## Non-goals

- Fonts, spacing and sizes, which are fixed tokens the zoom scales.
- Styling individual widgets, or theme files inside a vault folder.

## Decisions

### 1. Six roles per mode

A theme file gives the six palette roles for one or both modes. A mode it
leaves out keeps Mneme's palette, so a dark-only theme still has a light mode.
Unknown fields and colors not written `#rrggbb` are refused, naming the field.

### 2. One contrast check for every palette

The built-in palettes and theme files go through the same `check_theme`:
text and every text tier at 4.5:1 on canvas, card and raised surfaces, role
colors at 4.5:1 on every surface and their badge fill, and visibly separated
surfaces. A file that fails is refused with the rule and mode it breaks, and
the window keeps its theme.

### 3. Files beside the settings, choice per vault

Theme files live in the configuration directory's `themes` folder and are
listed when the palette opens. The vault's settings keep the chosen name; a
name with a path separator is refused, and a theme that no longer reads is
reported when the vault opens and Mneme's theme is used.
