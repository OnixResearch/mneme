# keys-and-spelling Specification

## Purpose
Provide bounded Hunspell spelling support in source editing, including correction suggestions and per-vault user words. Add optional Vim editing and remappable application shortcuts with conflict reporting.

## Requirements

### Requirement: Dictionary-backed spelling

Mneme SHALL search configured Hunspell locations for bounded UTF-8 `.dic`/`.aff` pairs, apply the supported short-flag PFX/SFX subset and per-vault word list, and mark misspellings in source editors while skipping code, links and URLs. The palette SHALL offer at most five bounded corrections and **Add to dictionary**. Without a usable dictionary, spellcheck SHALL remain off and explain why.

#### Scenario: Correct a misspelled source word

- **WHEN** a usable dictionary marks a word at the source caret as misspelled
- **THEN** the editor highlights it and the palette offers corrections and a user-word action

#### Scenario: No Hunspell dictionary is available

- **WHEN** startup finds no usable `.dic`/`.aff` pair
- **THEN** spellcheck stays off and the shell reports that no dictionary was found

### Requirement: Optional Vim editor mode

Vim bindings SHALL be off by default and available in source and rendered-part editors. When enabled, normal, insert and visual-line modes SHALL support `h j k l w b e 0 $ gg G`, `i a I A o O`, `x dd yy p P u Ctrl+R`, counts, and `v/V` with `d/y`; the editor status SHALL show the current mode.

#### Scenario: Counted motion and insert mode

- **WHEN** Vim mode is on and the user enters `3j`, then `i`
- **THEN** the caret moves three lines where possible, enters insert mode, and Escape returns to normal mode

### Requirement: Remappable application shortcuts

Mneme SHALL load command chord overrides from `sections.shortcuts` in the configuration directory's `window.json`. A remap that conflicts with another command or a text-widget chord SHALL be ignored and reported; the built-in binding SHALL remain active. Missing overrides SHALL use built-in shortcuts.

#### Scenario: A shortcut remap conflicts

- **WHEN** two commands are assigned the same chord or a remap takes a text-widget chord
- **THEN** the shell reports the conflict and keeps the conflicting command's built-in chord

#### Scenario: A shortcut is remapped

- **WHEN** a valid chord is saved for a command and Mneme restarts
- **THEN** the command uses the remapped chord and the shortcut legend shows it
