# Tasks: add-rendered-editing

## 1. App core

- [x] 1.1 Split Markdown and AsciiDoc notes into parts that keep blocks whole; verify with unit tests.

## 2. Desktop

- [x] 2.1 Parse a note part by part with checklist lines counted from the note; verify that it renders as the whole note.
- [x] 2.2 Render the note as parts and open one part as source on click, carrying its caret into the source editor and its edits through the typing path; verify through the shell's update loop.
- [x] 2.3 Move between parts with arrows, leave with Escape, write below the last part, follow find and undo, and switch to the whole source with Ctrl+E; verify through the shell's update loop and key routing.
- [x] 2.4 Verify the running window under Xvfb with a Markdown and an AsciiDoc note.

## 3. Acceptance and records

- [x] 3.1 Register the `ui/rendered` suite and the `rendered-editing` capability; verify strict acceptance passes.
- [x] 3.2 Update the documents and archive the change with its baseline.
