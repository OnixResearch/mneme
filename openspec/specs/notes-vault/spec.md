# notes-vault Specification

## Purpose
A local, source-first notes shell that lists, creates, opens, renders, and
links committed AsciiDoc documents inside one authorized scope while preserving
canonical identity and provenance.

## Requirements

### Requirement: Scoped vault inventory

The desktop shell SHALL list committed documents in the authorized scope with stable document identity, current revision, title, logical path, and bound entity. The list SHALL be deterministic and bounded by the vault index bound, and SHALL mark documents with a recoverable UI draft.

#### Scenario: Vault lists only authorized notes

- **WHEN** documents exist in the opened scope and in another scope
- **THEN** the vault lists only the opened scope's documents
- **AND** each entry carries its canonical document identity and path

#### Scenario: Listing order is deterministic

- **WHEN** the same committed snapshot is listed twice
- **THEN** both lists have identical order and contents

#### Scenario: Forgotten note leaves the vault

- **WHEN** a document is explicitly forgotten
- **THEN** a rebuilt vault inventory does not list it

#### Scenario: Inventory bound is reported

- **WHEN** the authorized scope holds more notes than the index bound
- **THEN** the vault reports the list as truncated instead of implying completeness

### Requirement: Note creation through the document coordinator

The shell SHALL create notes by writing an exact AsciiDoc or Markdown working file, in the format the user picks or the vault's preferred format, and committing it through the existing document import path. It SHALL validate the title, refuse an existing working file or committed path, and report the failure without leaving a committed record.

#### Scenario: Created note is committed and opened

- **WHEN** the user creates a note with a valid unique title
- **THEN** a document record with that title and derived path is committed
- **AND** the shell opens the committed note

#### Scenario: The picked format names the file

- **WHEN** the user creates a note titled `Garden plan` as Markdown
- **THEN** the note is committed at `garden-plan.md` starting with `# Garden plan`

#### Scenario: Collision is refused

- **WHEN** the derived path already exists as a working file or committed document
- **THEN** creation fails with an actionable message
- **AND** no new document record is committed

#### Scenario: Invalid title is refused before writing

- **WHEN** the requested title is empty, too long, or contains control characters
- **THEN** creation fails before any working file or record is written

### Requirement: Derived wiki links and backlinks

The shell SHALL parse `[[wiki-link]]` forms with alias and heading syntax, resolve targets deterministically against note titles and paths, and report unresolved or ambiguous targets explicitly. Backlinks SHALL be derived from the committed in-scope sources of the vault index, SHALL cover every indexed note, and SHALL NOT treat drafts as link targets.

#### Scenario: Link opens the target note

- **WHEN** a committed note contains `[[Target Note]]` and exactly one note resolves to that target
- **THEN** the link is resolved to that note's canonical identity
- **AND** activating the link opens that note

#### Scenario: Ambiguous target is not guessed

- **WHEN** two notes normalize to the same link target
- **THEN** the link is reported as ambiguous
- **AND** no target note is claimed

#### Scenario: Backlinks come from committed sources

- **WHEN** another committed note links to the open note and a third draft links to it without being saved
- **THEN** the backlink list contains the committed note
- **AND** the unsaved draft is not listed as a backlink

#### Scenario: Partial backlink scan is labeled

- **WHEN** the index bound excludes notes or a note exceeds the per-note source bound
- **THEN** the view states that backlinks may be incomplete

### Requirement: Rendered AsciiDoc-subset preview

The shell SHALL render the documented AsciiDoc subset as native reading content, including headings, paragraphs, lists with checklist boxes, listing blocks, quote blocks, admonitions, rules, tables with optional header rows, and inline emphasis, monospace, and links. It SHALL NOT render line comments, emit raw HTML or execute macros, and it SHALL disable the preview with an explicit label when the source exceeds the preview bound.

#### Scenario: Blocks render as reading content

- **WHEN** the note contains a title, a section, a bullet list, and a listing block
- **THEN** the preview renders a heading, a section, list items, and monospaced code lines

#### Scenario: Inline spans are parsed

- **WHEN** a paragraph contains strong, emphasis, monospace, and link spans
- **THEN** each span is rendered with its corresponding presentation
- **AND** a wiki link span resolves like the link view

#### Scenario: Oversized source disables preview

- **WHEN** the active source exceeds the preview byte bound
- **THEN** the preview pane states that it is disabled for size
- **AND** the editor still renders the exact source

#### Scenario: Tables and checklists render

- **WHEN** the note contains a `|===` table whose first row is marked as a header and a list of checklist items
- **THEN** the preview renders the header row, the body rows by column, and a checked or open box for each item

#### Scenario: Line comments are hidden

- **WHEN** a paragraph line is followed by a `//` comment line and another paragraph line
- **THEN** the preview renders one paragraph without the comment text

### Requirement: Three-pane notes shell

The application SHALL present a persistent notes sidebar, a main editor with rendered preview, and a context panel with Links, Properties, and Memory tabs. Opening a note SHALL replace only the document projection and SHALL keep the vault and scope loaded.

#### Scenario: Shell renders note navigation and reading content

- **WHEN** the application opens a workspace with a note
- **THEN** the sidebar lists the note
- **AND** the main pane shows the source editor and rendered preview
- **AND** the context panel shows links and properties

#### Scenario: Note switching preserves the vault

- **WHEN** the user opens a different note from the sidebar
- **THEN** the main pane shows the new note's source and preview
- **AND** the sidebar still lists the vault

#### Scenario: Unavailable note clears dependent panes

- **WHEN** the open note becomes unavailable under erasure or authorization policy
- **THEN** the editor, preview, links, and properties are cleared
- **AND** the reason remains visible

### Requirement: Vault interaction and failure states

The shell SHALL provide keyboard access to the vault filter, new-note field, save, and preview toggle, and SHALL keep draft, conflict, unresolved-link, ambiguity, and incompleteness states textual.

#### Scenario: Save conflict preserves the draft

- **WHEN** a save fails because the committed revision changed externally
- **THEN** the recoverable draft and its rendered preview remain
- **AND** the conflict is reported without overwriting canonical state

#### Scenario: Shortcuts reach vault controls

- **WHEN** the user presses the quick-filter, new-note, save, or preview shortcut
- **THEN** the corresponding control is focused or toggled

#### Scenario: Out-of-scope document is denied

- **WHEN** the shell is asked to open a document outside the authorized scope
- **THEN** the open is denied
- **AND** the previous authorized view is not replaced by unauthorized content
