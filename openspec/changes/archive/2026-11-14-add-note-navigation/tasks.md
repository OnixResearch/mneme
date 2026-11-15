# Tasks: add-note-navigation

## 1. Engine

- [x] 1.1 Add `Documents::move_with_updates`, committing a move and checked source updates of other documents in one revision; verify atomicity, refusal of a stale update and of updating the moved document; pass the engine gates and pin the app to the new revision.

## 2. App core

- [x] 2.1 Add link retargeting, tags, the outline, ranking, history and tabs, and the folder rows; record tags and committed sources in the index; verify each with unit tests.

## 3. Desktop

- [x] 3.1 Rewrite inbound links when a note moves and forget a note on delete; verify both over a real workspace.
- [x] 3.2 Add the quick switcher, command palette, back and forward, tabs, the folder view, tag filtering, the Outline tab, heading links and Markdown embeds; verify them through the shell's update loop, including a deletion under background dispatch.
- [x] 3.3 Verify the running window under Xvfb on a folder vault: switcher, palette, back, tabs, outline jump, heading link, embed, folders, tag filter, a rename that rewrites links in the files, and a deletion that removes the file and the list row.

## 4. Acceptance and records

- [x] 4.1 Register the `ui/navigation` suite and the `note-navigation` capability; verify strict acceptance passes.
- [x] 4.2 Update the documents and archive the change with its baseline.
