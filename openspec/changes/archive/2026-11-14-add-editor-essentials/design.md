# Design: add-editor-essentials

## Context

The source editor is Iced's `text_editor` widget over a `Content` buffer. Every
edit already persisted the buffer as the note's draft and reparsed the preview;
saving was a separate, explicit command. Positions in the widget are a line and
a byte offset within the line.

## Goals

- The editing behaviors a notes user expects, without changing the ledger, the
  draft custody rules or the save command.
- Every decision testable without a window: the logic lives in the pure
  `mneme_notes::editing` core; the shell only reads the widget, applies results
  and persists text.
- No clock reads in the shell, so autosave is deterministic in tests.

## Non-goals

- A rich or WYSIWYG editor; the source stays AsciiDoc.
- Multi-cursor editing, regular-expression search, or a floating completion
  popup at the caret.
- Undo history that survives switching notes or restarting.

## Decisions

### 1. Undo over whole-source snapshots

`editing::undo::Stack` stores the source and caret from before each step. Edits
continue the open run when they start where the run left the caret: letters of
a word and the spaces or punctuation after it, or consecutive deletes. A line
break, paste, selection replacement, shell change (replace, completion,
checklist toggle), caret jump, switch between typing and deleting, or the first
letter after a space starts a new step. `starts_step` lets the shell copy the
source only when a step starts. The history keeps 500 steps and 16 MiB of
snapshots, dropping the oldest. Undo and redo load the snapshot into the widget
and persist it through the same draft path as typing, so returning to the
committed text discards the draft. Snapshots were chosen over diffs: notes are
small, the step bound caps memory, and a snapshot cannot be misapplied.

### 2. Find and replace

`editing::find` matches character by character, optionally lowercasing single
characters, never across a line break, without overlap, up to 10,000 matches
with a truncation label; queries are 1 to 1,000 characters on one line.
`replace_all` keeps `\r\n` endings. The shell selects a match by moving the
widget cursor to its end with the selection anchored at its start; replacing
one match pastes over the selection; replace all is one undo step.

### 3. Highlighting

`editing::highlight::scan` takes the state a line starts in (outside or inside a
verbatim or comment block) and returns byte ranges with categories and the next
line's state. The shell's `SourceHighlighter` implements Iced's `Highlighter`,
keeping the start state of each highlighted line so a change rehighlights from
the changed line. `source_format` maps categories to theme colors and faces.

### 4. Link completion

`editing::completion::context` finds an unclosed `[[` before the caret on its
line with no `]`, `[`, `|` or `#` after it; `candidates` ranks indexed notes by
normalized title prefix, then title and path matches, eight at most. The shell
recomputes after each edit, closes the list on a caret move, binds Tab, Enter,
Up, Down and Escape only while it is open, and replaces the prefix with
`Title]]` as one undo step.

### 5. Autosave

`editing::autosave::decide` saves a draft after 2,000 ms without an edit, and
otherwise waits or holds with a reason: unavailable note, draft based on an
older revision, a failed automatic save of the same text, or a running command.
The shell counts 500 ms ticks of a subscription that exists only while there is
a draft; an edit resets the count. A save it starts is the ordinary save
command, so conflicts and failures follow the existing rules.

### 6. Tables, checklists and comments in the preview

The preview parser builds `Block::Table` from `|===` blocks: the first row line
sets the column count, a blank line after it or a `%header` option makes it a
header, lines without a leading `|` continue the previous cell, and at most
4,096 cells are kept with a label. Bullet items starting with `[ ]`, `[x]`,
`[X]` or `[*]` carry a `Task` with the source line; the box toggles that line
through `editing::tasks::toggle`, which rewrites only the box character, as an
undoable draft edit. `//` line comments are no longer rendered.

## Risks and limits

- Snapshot undo copies the whole source per step; the byte bound limits memory,
  not the copy time of a very large note.
- Selecting a match does not scroll the editor to it.
- Autosave adds one revision per pause; at 10,000 notes each save costs about
  1.4 s in the background (issue #17) and is followed by an index reread.
- Highlighting is a subset scanner, not a full AsciiDoc parser; constructs it
  does not know stay plain.
