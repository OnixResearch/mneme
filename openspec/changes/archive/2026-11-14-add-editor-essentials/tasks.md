# Tasks: add-editor-essentials

## 1. Pure editing core

- [x] 1.1 Add `mneme_notes::editing` with the undo stack, find and replace, the AsciiDoc line scanner, link completion, checklist toggles and the autosave policy; verify grouping, limits, case handling, line endings, block state, character boundaries, ranking and every autosave hold with unit tests.
- [x] 1.2 Merge the catalog values into `ports` so the core stays within the module file limit, and keep strict Octet clean with the core scope declared.

## 2. Desktop shell

- [x] 2.1 Record edits in the undo history, bind Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y, and persist undone and redone text as the draft; verify in shell tests that undo returns to the committed text without a draft.
- [x] 2.2 Add the find and replace bar on Ctrl+F with case toggle, navigation, replace one and replace all as one undo step; verify match selection and undo in shell tests.
- [x] 2.3 Highlight the editor with a `Highlighter` over the core scanner; verify that a changed line rehighlights from its start state.
- [x] 2.4 Offer `[[` completion from the index with Tab, Enter, Up, Down and Escape; verify insertion, undo and closing on a caret move.
- [x] 2.5 Autosave drafts after two seconds without an edit by counting ticks, holding stale drafts; verify the pause and the stale hold in shell tests.
- [x] 2.6 Render tables, checklists with toggling boxes and hidden line comments in the preview; verify parsing in preview tests and a toggle as an undoable draft edit in the shell.
- [x] 2.7 Verify the running window under Xvfb: highlighting, completion list, find bar, undo and an autosaved commit.

## 3. Acceptance and records

- [x] 3.1 Register the `ui/editor` suite and the `note-editing` capability; verify strict acceptance passes.
- [x] 3.2 Update the documents and archive the change with its baseline.
