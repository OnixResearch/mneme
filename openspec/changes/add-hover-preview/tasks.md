# Tasks: add-hover-preview

## 1. Desktop library

- [x] 1.1 Report the link under the pointer in a rich text; verify by hovering links in the running window.
- [x] 1.2 Resolve a card for a link target or a note from the note index, bounded, with reasons for missing, ambiguous and missing-heading targets; verify with the `ui/glance` cases.
- [x] 1.3 Keep the heading in AsciiDoc wiki link targets; verify with the `ui/glance` case over a parsed paragraph.

## 2. Desktop shell

- [x] 2.1 Open a card after the pointer rests, restart the wait when it moves on, and close it when the pointer leaves; verify through the shell's update loop, including that no read starts.
- [x] 2.2 Show cards for rendered links, Links-tab entries and graph notes; verify under Xvfb.

## 3. Acceptance and records

- [x] 3.1 Register the `ui/glance` suite and the `hover-preview` capability; verify strict acceptance passes.
- [x] 3.2 Update the documents and archive the change with its baseline.
