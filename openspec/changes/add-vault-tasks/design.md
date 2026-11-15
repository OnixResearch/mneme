# Design: add-vault-tasks

## Context

A `mneme-view` definition runs over the committed `NoteIndex`, which already
holds bounded committed source for selected notes. The rendered note's editor
is authoritative for an open draft. Other-note edits already go through
`Vault` commands and must not replace a note that has unsaved changes.

## Goals

- List checklist items from the notes a structured view selects.
- Keep date parsing pure and deterministic, with the supported syntax stated in
  the task parser and capability spec.
- Preserve the editor's one-step undo behavior for the open note and commit a
  validated line change for another note.
- Render an agenda against the workstation's local calendar date.

## Non-goals

- Implement every Obsidian Tasks feature, recurrence, priorities, task search,
  task properties, or task-specific sorting.
- Parse tasks inside fenced/verbatim code or rewrite source date markers.
- Make task mutations to a note that has an unsaved draft.

## Decisions

### Task syntax and view data

The parser recognizes at most one `📅`, `⏳`, `🛫` and `✅` marker on a
checklist line. Each marker must be preceded by whitespace or the line start,
then one ASCII space and a valid Gregorian `YYYY-MM-DD`; it may be followed by
whitespace or the line end. These mean due, scheduled, start and completion
date. Other Obsidian Tasks syntax remains part of the visible task text. The
existing format-aware highlighting scanner supplies the block state, so task
lines inside Markdown fences, AsciiDoc listing/literal/passthrough blocks and
comments are not listed.

Task views reuse `from`, `where`, `sort` and `limit` note selection. The core
returns bounded task rows tied to their source note and line. Agenda grouping
uses the first available date in due, scheduled, start order; an open item with
no such date is undated. Completed items remain visible in a regular task view
but are excluded from an agenda.

### Editing tasks

A tick on the open note is checked against the current editor source, then
routed through `EditorMessage::ToggleTask`, preserving the existing undo
history. A tick on another note carries the parsed task as its expected value;
`Vault` checks the note has no draft and that the item still matches at the
same source line before toggling and saving. The shell reloads the note index
after the commit. A stale row or a note with unsaved changes is refused with a
reason.

### Agenda date

The shell reads `date +%Y-%m-%d` from the local system clock in one isolated
`local_today_from_system_clock` function and validates the result with the pure
task date parser. Agenda grouping accepts an explicit date in the core so tests
use a fixed value. The desktop checks the clock once per minute and rebuilds
view results if the local date changes. The integrator can replace this single
helper with the shared daily-notes clock.
