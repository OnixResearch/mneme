# Tasks: add-structured-views

## 1. App core

- [x] 1.1 Read, set and remove note properties from front matter and AsciiDoc headers, with kinds; record them, tags and link pairs in the index; verify with unit tests.
- [x] 1.2 Parse and run table and board views, and refuse malformed definitions; verify filters, sorts, lanes and refusals.
- [x] 1.3 Build the neighbourhood and vault graphs with a deterministic layout; verify reach, edges and determinism.

## 2. Desktop

- [x] 2.1 Show and edit properties in the Properties tab as undoable source edits; verify through the shell's update loop.
- [x] 2.2 Read `mneme-view` fences as view blocks, run them with the index, draw tables and boards, move cards on the open note or through `Vault::set_property`, and insert templates from the palette; verify over a real workspace, including the draft refusal.
- [x] 2.3 Draw the graph pane on a canvas with pan, zoom and click to open; verify the scopes through the shell's update loop.
- [x] 2.4 Verify the running window under Xvfb on a folder vault: a board and a table, a card moved to the next lane rewriting another note's file, property edits, and both graph scopes with a click and a zoom.

## 3. Acceptance and records

- [x] 3.1 Register the `ui/structured` suite and the `structured-views` capability; verify strict acceptance passes.
- [x] 3.2 Update the documents and archive the change with its baseline.
