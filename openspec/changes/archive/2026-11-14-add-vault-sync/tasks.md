# Tasks: add-vault-sync

## 1. App core

- [x] 1.1 Recognise conflict copies by name, compare two texts by line, detect unfinished merges and add the workspace ignore line; verify with unit tests.
- [x] 1.2 Report copies as conflicts in the scan plan and flag unfinished merges in the index; verify the plan and index.

## 2. Desktop

- [x] 2.1 Compare reported copies after a folder sync and settle a conflict three ways, refusing drafts and paths that are not copies; verify over a real folder vault.
- [x] 2.2 List conflicts and unfinished merges in the Inbox with their count, show differences, settle through commands, and add the ignore-file palette command; verify through the shell's update loop.
- [x] 2.3 Verify the running window under Xvfb on a folder holding Syncthing and Dropbox copies and a git merge.

## 3. Design, acceptance and records

- [x] 3.1 Write the sync design with the later slices.
- [x] 3.2 Register the `ui/sync` suite and the `vault-sync` capability; verify strict acceptance passes.
- [x] 3.3 Update the documents and archive the change with its baseline.
