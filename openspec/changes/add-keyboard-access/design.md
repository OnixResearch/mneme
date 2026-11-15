# Design: add-keyboard-access

## Context

Only text fields and the editor take keyboard focus in the pinned iced, so a
button without a command needs a pointer. The palette ranks command labels the
reader types against. Per-vault settings already live in the user's
configuration directory.

## Goals

- Every action the assessment lists as pointer-only has a palette command.
- The window starts as it was left.

## Non-goals

- Keyboard focus for buttons, which the pinned iced does not offer.
- Screen reader support.

## Decisions

### 1. Commands built from what is on screen

The palette's static commands keep their fixed labels. The pointer-only
actions add labelled commands built from the window's state: every card of the
open note's boards to every other lane (`Move card "Beds" to done`), each
conflicted note's comparison and three settlements, each of the open note's
properties, and, while the graph is shown, each of its notes. They send the
messages the buttons send, so they behave the same.

### 2. Window settings for every vault

Zoom, theme and sidebar mode belong to the window, not to a vault, so they are
kept in `window.json` beside the per-vault files and read before the first
frame. The zoom is stored by percent and restored only when the percent is a
zoom level. A file that is not a settings file leaves the defaults; the message
is shown once the vault has opened and the file is left as it was.
