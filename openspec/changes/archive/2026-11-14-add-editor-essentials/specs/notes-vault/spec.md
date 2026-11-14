# Notes vault

## MODIFIED Requirements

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
