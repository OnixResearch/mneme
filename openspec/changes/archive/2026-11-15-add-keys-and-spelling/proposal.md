# Add spelling, Vim editing and remappable shortcuts

## Why

Mneme's source editor has fixed application shortcuts and no spelling aid or
Vim mode. This leaves users without common writing and navigation controls
([#44](https://github.com/OnixResearch/mneme/issues/44)).

## What Changes

- Find Hunspell dictionaries in the configured system paths, apply the
  supported UTF-8 short-flag PFX/SFX rules, and keep user words per vault.
- Mark misspellings in source editors and offer bounded corrections and a
  command to add a word to the vault's list. With no usable dictionary,
  spellcheck remains off and reports the reason.
- Add an optional source and rendered-part editor Vim subset, with a visible
  mode and persisted window preference.
- Read command chord overrides from the `shortcuts` section of
  `<configuration directory>/window.json`; reject and report conflicts.
- Register the `ui/keys` acceptance suite and the `keys-and-spelling`
  capability.

## Capabilities

### New Capabilities

- `keys-and-spelling`: optional spelling, Vim editing and remappable keyboard
  shortcuts.

### Modified Capabilities

None.

## Impact

App only: `mneme-notes::editing` supplies bounded Hunspell expansion,
misspelling spans and a pure Vim sequence state machine. The desktop shell
loads system dictionaries, applies per-vault word lists, edits source through
the existing undo path, and routes validated `window.json` chords. No external
crate or production dictionary is added.

## Dependencies

- [add-editor-essentials](../2026-11-14-add-editor-essentials/proposal.md)
  provides the source and rendered-part editor actions and undo history.
- [add-keyboard-access](../2026-11-15-add-keyboard-access/proposal.md) provides the
  application-level key layer that sees shortcuts before text widgets.
