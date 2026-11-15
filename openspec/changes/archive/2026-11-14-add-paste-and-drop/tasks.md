# Tasks: add-paste-and-drop

## 1. App core

- [x] 1.1 Insert text as a part of its own after the part holding a line; verify with unit tests.

## 2. Desktop

- [x] 2.1 Sort dropped and copied files and encode clipboard pixels as PNG within the bound; verify with unit tests.
- [x] 2.2 Import images in one batched command and insert them as one undoable edit after the caret's part; verify through the shell's update loop, including undo.
- [x] 2.3 Queue dropped images while a command runs, open or import dropped note files, and refuse other files; verify through the shell's update loop.
- [x] 2.4 Paste clipboard images and copied files from the editors and paste text otherwise; verify through the shell's update loop.
- [x] 2.5 Verify the running window under Xvfb: a pasted clipboard image, a pasted copied file, pasted text and a real drag-and-drop drop.

## 3. Acceptance and records

- [x] 3.1 Register the `ui/attach` suite and the `paste-and-drop` capability; verify strict acceptance passes.
- [x] 3.2 Update the documents and archive the change with its baseline.
