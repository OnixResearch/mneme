# rich-rendering Specification

## Purpose
Provide bounded native rendering of common code, footnotes, a documented TeX subset, and supported Mermaid diagrams in Markdown and AsciiDoc notes. Unsupported or malformed constructs remain visible with a reason.

## Requirements

### Requirement: Code blocks receive bounded lexical highlighting

Known Rust, Python, JavaScript/TypeScript, JSON/JSONC, TOML, YAML, shell, Markdown, C/C++ and Go blocks SHALL highlight common keywords, strings, comments and numbers; unknown languages SHALL remain plain source.

#### Scenario: An unknown language remains readable

- **WHEN** a reader opens a fenced block tagged with an unsupported language
- **THEN** Mneme shows the unchanged source without syntax colors

### Requirement: Footnotes are numbered and linked

Markdown footnote references and single-line definitions, and AsciiDoc `footnote:[text]` macros, SHALL render as numbered superscript references and a final list; each reference and list entry SHALL navigate to its counterpart.

#### Scenario: A Markdown reference opens its note

- **WHEN** a reader activates a numbered footnote reference
- **THEN** the rendered view scrolls to its numbered note and the note's anchor returns to the source reference

### Requirement: TeX formulas are laid out natively

Markdown inline `$...$` and display `$$...$$`, and AsciiDoc `stem`/`latexmath` inline and block forms, SHALL use the documented bounded TeX subset and render glyphs and fraction/root rules with Iced.

#### Scenario: A fraction and scripts are rendered

- **WHEN** a note contains a supported formula with Greek symbols, scripts, a fraction or a root
- **THEN** Mneme lays it out as math without evaluating it or changing note source

### Requirement: Supported Mermaid diagrams are drawn

Mermaid flowcharts and sequence diagrams SHALL use deterministic bounded layouts drawn on Iced canvas in Markdown fences and AsciiDoc source blocks; unsupported diagram kinds SHALL remain source with a reason.

#### Scenario: A sequence diagram is rendered

- **WHEN** a note contains participants, messages and a note in a supported sequence diagram
- **THEN** Mneme draws participants, lifelines, messages and notes in source order

### Requirement: Rendering failures retain visible source

Malformed or over-limit formulas and diagrams SHALL show their original construct and a concrete reason, never a blank rendered block; renderer work SHALL respect the documented source, line, node, depth and size limits.

#### Scenario: A malformed formula falls back

- **WHEN** a TeX formula contains an unsupported command or malformed group
- **THEN** Mneme shows its source and the parser's refusal reason

### Requirement: Formula cost is measured

The rich-rendering acceptance suite SHALL measure deterministic parser/layout steps for a note with many formulas and assert a generous fixed ceiling.

#### Scenario: Many formulas stay within the work ceiling

- **WHEN** the acceptance case parses its fixed 96-formula note
- **THEN** it records the measured step count and refuses a count above its declared ceiling
