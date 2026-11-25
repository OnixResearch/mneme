# inline-datalog-queries Specification

## Purpose
Allow AsciiDoc notes to embed bounded, read-only, revision-pinned `[mneme-query]` Datalog blocks that render deterministically in `mneme document preview` and `mneme-desktop`.

## ADDED Requirements

### Requirement: Bounded AsciiDoc `[mneme-query]` block parsing and evaluation

The system SHALL recognize `[mneme-query, ...]` blocks referencing either a named standing rule bundle or an inline read-only Datalog rule body, and evaluate them strictly read-only against the previewed workspace revision within explicit row, work, and wall-clock time bounds.

#### Scenario: Evaluate a standing `[mneme-query]` block read-only

- **GIVEN** a workspace with committed entities and relations and an AsciiDoc note containing `[mneme-query, relation=proposed_links, limit=25]`
- **WHEN** `mneme document preview` renders the note
- **THEN** the preview renders a deterministic table with clickable `mneme://record/<hex>` links and the workspace revision remains unchanged.

#### Scenario: Historical `--revision` pinning

- **GIVEN** a workspace with two committed revisions containing different relation edges
- **WHEN** `mneme document preview --revision <rev1>` renders a note with an inline `[mneme-query]` rule block
- **THEN** the query evaluates only against `<rev1>` and excludes edges committed in later revisions.

#### Scenario: Over-budget or invalid query renders non-fatal diagnostic

- **GIVEN** an AsciiDoc note containing an over-budget (`work=1`) or malformed `[mneme-query]` block followed by normal prose
- **WHEN** the preview is rendered
- **THEN** the preview surfaces a non-fatal diagnostic block for the query and continues rendering the rest of the document.
