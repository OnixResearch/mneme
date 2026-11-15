# Design: add-bookmarks

## Context

The desktop has a per-vault prefs `Store`, a committed `NoteIndex`, a command
palette, and an outline jump that moves the caret to a heading. Sidebar search
has two useful modes: quick note filtering and full-content search.

## Goals

- Save a note, its current heading section, or the sidebar's current query and mode.
- Open each target from an ordered sidebar section, including the existing outline jump for headings.
- Follow a renamed note by its stable document id and identify notes that are archived or no longer indexed.
- Write settings only through the existing config-directory store.

## Non-goals

- Synchronizing bookmarks between vaults or devices.
- Persisting a title or path as note identity.
- Selecting a heading in a separate picker; the palette bookmarks the heading whose section currently holds the caret.

## Decisions

1. A heading bookmark stores the document id, heading text and level, plus its occurrence among matching outline headings. The palette action chooses the nearest preceding heading at or before the caret line, the heading that owns the caret's section. Opening jumps to that exact occurrence.
2. A search bookmark stores the sidebar query and whether it is a note-list filter or a full-content search. Restoring a content search runs it against the current index instead of saving result rows.
3. Note and heading labels resolve through the newest index. A renamed note therefore shows its current title; an absent or archived note shows `Missing note` and remains removable.
4. The shell loads and writes the `bookmarks` prefs section. Without an opened store, the same ordered list remains in `State` only for that session. The workspace path is never used for settings.
5. The sidebar shows bookmarks in stored order, with row buttons to open, move up or down, and remove. Palette removal is offered for the current note, heading, and search when present.
