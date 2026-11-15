# Tasks: add-notes-first-surface

## 1. App core

- [x] 1.1 Add the inbox ordering, bounds and wording to `mneme_notes::listing::inbox`; verify order, truncation, the reader's exclusion and elapsed-time words.

## 2. Desktop

- [x] 2.1 Read proposals and events from one memory view through `Vault::inbox`; verify labels, proposers, evidence counts, scope filtering, decided claims and the reader's own records over a real workspace.
- [x] 2.2 Add the inbox read kind, the Inbox button and pane, the review card and decisions from it; verify through the shell's update loop.
- [x] 2.3 Name links by note, word coverage and refresh reasons plainly, show the image form and draft versions on demand, and rename the engine tab Memory; verify the shell renders each on demand.
- [x] 2.4 Verify the running window under Xvfb: agent records committed while the window ran raised the Inbox count, the inbox listed proposals and activity, and an accept and a reject with a reason took proposals out.

## 3. Acceptance and records

- [x] 3.1 Register the `ui/inbox` suite and the `notes-first-surface` capability; verify strict acceptance passes.
- [x] 3.2 Update the documents and archive the change with its baseline.
