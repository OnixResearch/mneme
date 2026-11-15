# Tasks: add-vault-tasks

## 1. Core and vault

- [x] 1.1 Parse supported date markers, skip Markdown and AsciiDoc code blocks; verified calendar, reversed-marker-order, inline-tag, fence and block tests.
- [x] 1.2 Add the tasks view and fixed-date agenda grouping; verified the query unit test and real-vault listing and agenda acceptance cases.
- [x] 1.3 Commit an unchanged task from another note only without a draft; verified commit and draft-refusal acceptance cases.

## 2. Desktop

- [x] 2.1 Render tasks and agenda groups, tick open-note tasks through one undoable editor action, and reload after another-note commits; verified shell tests and screenshots of both views on :83.

## 3. Acceptance and records

- [x] 3.1 Register the `ui/tasks` suite and all six required cases; all six passed in acceptance.
- [x] 3.2 Strict OpenSpec validation, clippy and Rust tests passed; the Octet strict profile is clean. `npm run check` passed once the integration registered this change and its siblings in `docs/plan.json`; acceptance passed after the fixture-manifest digest was updated.
