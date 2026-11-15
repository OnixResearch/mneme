# graph-import Specification

## Purpose

Converts bounded Logseq graphs and Notion exports into Mneme notes with resolved local links, properties and database views. Each import opens a report note listing converted items, retained constructs, omissions and commit failures.

## Requirements

### Requirement: Logseq page and journal destinations

Logseq pages and journals SHALL be imported as Markdown notes with namespace paths and resolved wiki links.

#### Scenario: A namespaced page and journal are imported
- **WHEN** a Logseq graph contains `pages/team/plan.md`, `pages/team/next.md`, and `journals/2026_11_15.md`
- **THEN** Mneme imports `team/plan.md`, `team/next.md`, and `journal/2026-11-15.md`, and links such as `[[team/next]]` resolve

### Requirement: Logseq properties and retained syntax

Logseq properties SHALL become note properties, and retained block syntax SHALL be listed in an import report.

#### Scenario: Page and block properties are converted
- **WHEN** a page has first-block and later `key:: value` lines
- **THEN** first-block values become Markdown front matter, later and bullet-prefixed values become the `logseq_block_properties` list with source line numbers, and every `((...))` reference and `{{...}}` macro remains written and appears in the report

### Requirement: Notion page names and links

Notion Markdown pages SHALL have trailing 32-hex IDs removed, and resolved local links SHALL be rewritten to Mneme wiki links.

#### Scenario: Pages link by cleaned names
- **WHEN** an exported page links to another exported page by its filename and ID
- **THEN** the target's ID is removed from its title and path, and the local link resolves to the cleaned note

### Requirement: Notion CSV databases

Each Notion CSV database SHALL import one property note per row and a table-view note over those rows.

#### Scenario: A quoted database is imported
- **WHEN** a UTF-8 CSV has columns and quoted rows within the import bounds
- **THEN** each row becomes a note with column properties and a sibling `mneme-view` table displays the rows

### Requirement: Import reports

Every import SHALL commit and open a report listing conversions, retained constructs, omitted files and failed note commits.

#### Scenario: An export contains unsupported files or syntax
- **WHEN** the import completes
- **THEN** the report note names each converted item and each retained or omitted item instead of silently discarding it
