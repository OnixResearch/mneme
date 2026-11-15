# Design: add-keys-and-spelling

## Context

The source editor already centralizes edits and undo history in
`crates/mneme-desktop/src/editing.rs`. Its highlighter scans each source line
and preserves block state. The desktop already has a window settings store and
a separate per-vault settings store. Application chords reach the shell before
the focused Iced text widget.

## Goals

- Find a usable host Hunspell dictionary without requiring one to be installed.
- Mark misspellings and apply corrections without changing unrelated source.
- Keep Vim sequence parsing pure and run its actions through the existing
  editor and undo path.
- Make user remaps persistent, explain conflicts, and preserve text-widget
  chords.

## Non-goals

- Shipping a production word list or downloading dictionaries.
- Implementing every Hunspell directive, Vim command, or application shortcut
  customization UI.
- Spellchecking rendered prose; spelling is shown in the source editor and
  the source editor used to edit a rendered part.

## Decisions

### 1. Dictionary discovery and subset

Search `DICPATH` directories first, then `/usr/share/hunspell`,
`$HOME/.nix-profile/share/hunspell`,
`/run/current-system/sw/share/hunspell`, and
`/etc/profiles/per-user/$USER/share/hunspell`. Inspect at most 16 directories,
4,096 directory entries per directory and 64 `.dic` candidates. Read paired
UTF-8 files up to 4 MiB each. Parse at most 50,000 words, 128 short-flag
PFX/SFX rules, 100,000 cross-product rule applications and 100,000 expanded
spellings. Support simple literal, wildcard and
character-class conditions and cross products; refuse aliases, continuation
classes, complex flags, compounds and legacy encodings. The small synthetic
dictionary in `crates/mneme-notes/tests/fixtures` is for tests only.

### 2. Spell checking

The source highlighter overlays misspelling spans on the existing syntax
spans. It skips scanner-marked code, links, comments and URLs. Suggestions are
edit-distance-at-most-two, deterministic and capped at five in the palette.
The per-vault `spelling` section stores the enabled flag and at most 2,048
user words. A source line is scanned for at most 2,048 words and 2,048 URL
ranges. A correction rechecks the captured source range before replacing it
through the ordinary undoable edit path. Without a usable dictionary, startup
turns a previously enabled setting off and reports the reason.

### 3. Vim state and actions

`mneme-notes::editing::VimState` parses bounded counts and the normal,
insert and visual-line modes. It supports `h j k l w b e 0 $ gg G`, `i a I A
o O`, `x dd yy p P u Ctrl+R`, and `v/V` with `d/y`. The desktop maps those
actions onto Iced editor movements, selections, the line register and existing
undoable source replacement. Both editor surfaces share the state; the status
line names the active mode. Vim is off by default and is stored in the window
settings.

### 4. Remappable chords

`sections.shortcuts` in `window.json` maps existing command names (for example
`open_palette`) to one chord (`Alt+Q`). The chord parser accepts ASCII single
keys and named keys with Ctrl, Alt and Shift modifiers. A conflicting command
or text-widget chord is ignored and reported; the command's built-in chord
remains active. Replaced built-in chords are suppressed rather than falling
through to a second action. The shortcut legend and header hint show active
chords. Editing `window.json` takes effect on the next application start.

### 5. Persistence

Vim and `shortcuts` use the existing window settings store. Spellcheck and
user words use the current vault's settings store. Missing sections preserve
the default-off or built-in behavior; writes remain outside the vault.
