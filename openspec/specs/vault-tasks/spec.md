# vault-tasks Specification

## Purpose

`vault-tasks` lets users list checklist items across selected notes with their status and supported dates. It also groups open work into a local-date agenda and protects unsaved drafts when tasks are ticked.

## Requirements

### Requirement: Task views list checklist items

A `layout: tasks` view SHALL list checklist items from its selected notes with
their note, open or done status and supported dates; it SHALL ignore checklist
lines inside Markdown and AsciiDoc code blocks.

#### Scenario: Selected tasks

- **WHEN** a task view selects notes by its `from` and `where` clauses
- **THEN** it lists each parsed checklist item with its note, status and dates

#### Scenario: Code blocks

- **WHEN** a fenced Markdown or delimited AsciiDoc code block contains a
  checklist-looking line
- **THEN** that line does not appear in the task view

### Requirement: Task dates use a documented subset

Task views SHALL recognize one each of `📅`, `⏳`, `🛫` and `✅` in any order
before a valid Gregorian `YYYY-MM-DD` date, meaning due, scheduled, start and
done date. A
marker SHALL have whitespace or a line boundary before it, one ASCII space
before its date, and whitespace or a line boundary after it; other task syntax
remains ordinary text.

#### Scenario: Valid date markers

- **WHEN** a checklist item contains supported markers in any order
- **THEN** the view shows each valid date in its matching field

### Requirement: Task ticks preserve drafts

A task tick SHALL edit the open note through its undoable editor path. A tick
in another note SHALL commit only if that note has no unsaved changes and its
source task still matches; a successful commit SHALL reload the note index.

#### Scenario: Another note has a draft

- **WHEN** a task view ticks an item from another note with unsaved changes
- **THEN** Mneme refuses the change with a reason and keeps the draft and source

### Requirement: Agendas group open tasks by local date

A task view with `group: agenda` SHALL group open items as overdue, today,
upcoming or undated by the first available due, scheduled or start date; it
SHALL exclude completed items. The desktop's `today` SHALL use the local date.

#### Scenario: Fixed agenda date

- **WHEN** an agenda groups tasks against a fixed date
- **THEN** earlier dates are overdue, matching dates are today, later dates are
  upcoming, and items without a date are undated
