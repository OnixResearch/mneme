# Tasks: add-canvas

## 1. JSON Canvas core

- [x] 1.1 Parse and serialize the shared JSON Canvas 1.0 model while retaining unknown data; verify with model tests and `ui/canvas` round-trip acceptance.
- [x] 1.2 Bound canvas storage, write atomically, and implement hit testing and edge anchors; verify with model tests and geometry acceptance.

## 2. Desktop behavior

- [x] 2.1 Add New/Open canvas palette commands, folder and workspace storage locations, and the Iced canvas pane; verify through shell update and headless render tests.
- [x] 2.2 Draw and edit file, text and group nodes, edges, pan/zoom, movement, resizing and connections with save and undo; verify through shell tests and visual check on display :86.
- [x] 2.3 Rewrite canvas file-node paths as part of note rename/archive/restore; verify against a real folder vault in `ui/canvas`.

## 3. Acceptance and records

- [x] 3.1 Register every `ui/canvas` case and the `canvas` capability; verify strict acceptance.
- [x] 3.2 Validate this change with strict OpenSpec and `npm run check`.
- [x] 3.3 Pass the required format, Clippy, Rust tests and Octet checks on this worktree.
