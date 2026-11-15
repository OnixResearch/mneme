# Add vault task views

## Why

Mneme's rendered editor can toggle a checklist item but cannot list tasks from
other notes or group open work by date. This leaves users without the
cross-note task list and agenda available in Obsidian, Logseq and Notion.
([#32](https://github.com/OnixResearch/mneme/issues/32))

## What Changes

- Add a `layout: tasks` `mneme-view` layout that lists selected checklist items
  with their note, status, and supported date fields.
- Parse the Obsidian Tasks date markers `📅`, `⏳`, `🛫` and `✅`, ignoring
  checklist-looking lines inside Markdown and AsciiDoc code blocks.
- Toggle an open-note task through the editor's undoable edit path; commit a
  task in another note only when it has no unsaved changes, then reload the
  note index.
- Support `group: agenda` to group open tasks as overdue, today, upcoming and
  undated.

## Capabilities

- `vault-tasks`: checklist views and date-grouped agendas across a vault.

## Impact

The pure task parser and structured query live in `mneme-notes`; the vault
mutation API and desktop view live in `mneme-desktop`; the `ui/tasks`
evaluation suite proves the parser, real-vault listing, commit protection and
fixed-date agenda. No engine changes or new dependencies are required.

## Dependencies

- [add-structured-views](../archive/2026-11-14-add-structured-views/proposal.md)
  supplies the `mneme-view` table and board query contract.
- [add-rendered-editing](../archive/2026-11-14-add-rendered-editing/proposal.md)
  supplies the open note's editor and checklist toggle path.
