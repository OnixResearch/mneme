# markdown-notes Specification

## Purpose
Markdown as a first-class note format beside AsciiDoc: the path's extension
chooses the format, the engine reads Markdown titles, bindings, paragraphs and
previews without includes or anchors, and the app parses links, highlights,
renders, creates and renames Markdown notes in their own syntax.

## Requirements

### Requirement: The path chooses the note format

A note whose logical path has the extension `md` or `markdown`, compared
without letter case, SHALL be a Markdown note in the engine and in the app;
every other note SHALL be an AsciiDoc note. A file name that starts with its
only dot has no extension.

#### Scenario: Extensions choose the format

- **WHEN** notes are at `notes/plan.md`, `Plan.MARKDOWN`, `notes/plan.mdx` and `notes/.md`
- **THEN** the first two are Markdown and the last two are AsciiDoc

### Requirement: Markdown titles and bindings come from front matter

Front matter is the block between a first line `---` and the next `---` or
`...` line. For a Markdown source the engine SHALL take the title from a front
matter `title:` entry, otherwise from the first `# ` heading outside fenced
code, unless the import names a title, and SHALL read the literal binding from
a front matter `entity-id:` entry, refusing an invalid or repeated one.

#### Scenario: Front matter titles an imported file

- **WHEN** a Markdown working file with a front matter title and a different first heading is imported without a title
- **THEN** the note is titled by its front matter

#### Scenario: An invalid binding is refused

- **WHEN** a Markdown source declares `entity-id:` twice or with a value that is not an identifier
- **THEN** the import is refused with a binding diagnostic

### Requirement: Markdown sources have no includes or anchors

The engine SHALL NOT resolve includes or scan anchors in a Markdown source, so
`include::` lines stay text and `[[...]]` stays a wiki link; SHALL extract
paragraphs outside front matter, fenced code, headings, tables, comments and
rules; and SHALL store the source as `text/markdown`.

#### Scenario: An include line stays text

- **WHEN** a Markdown source contains `include::missing.adoc[]`
- **THEN** the import commits the exact source without resolving an include

### Requirement: Markdown binding patches only front matter

Binding a Markdown note SHALL replace, insert or remove only its front matter
`entity-id` line, adding front matter when the source has none, and SHALL
refuse a patch whose result does not bind exactly the requested entity.

#### Scenario: Binding adds front matter

- **WHEN** a Markdown note without front matter is bound to an entity
- **THEN** the committed source is a front matter block with that `entity-id` followed by the unchanged original bytes

### Requirement: Restricted Markdown preview in the engine

The engine SHALL render Markdown sources as escaped HTML for headings,
paragraphs, lists with disabled checkboxes, quotes, pipe tables, fenced code and
rules, SHALL emit links only to `http`, `https`, `mailto` or scheme-less
targets, SHALL show images as text without fetching them, SHALL NOT render
front matter, and SHALL keep its work linear in the source length.

#### Scenario: Active content is escaped

- **WHEN** a Markdown source contains a `<script>` tag and a `javascript:` link
- **THEN** the preview contains the escaped tag and no `javascript:` target

### Requirement: Wiki links follow the note's syntax

The app SHALL parse wiki links in a Markdown note outside fenced code, keeping
commas in targets and reading links between `----` rules, and SHALL parse
AsciiDoc notes with the AsciiDoc rules.

#### Scenario: A comma and a rule do not hide links

- **WHEN** a Markdown note links `[[Paris, France]]`, has a `----` rule before another link, and a link inside fenced code
- **THEN** the note's outgoing links are the first two, and the comma is part of the first target

### Requirement: Markdown reading view

The reading view SHALL render a Markdown note's headings, paragraphs with hard
breaks, nested lists with checklist boxes, fenced code, quotes, callouts as
admonitions, pipe tables with a separator row, rules and image lines, SHALL NOT
show front matter or comments, and SHALL show a checklist box only where
ticking it can toggle the line.

#### Scenario: Blocks render as Markdown

- **WHEN** a Markdown note has front matter, a heading, tasks, a numbered list, fenced code, a callout, a quote, a table, a rule and an image line
- **THEN** the reading view shows each as its block and hides the front matter

#### Scenario: A box ticks its line

- **WHEN** the user ticks an open checklist box in a Markdown note
- **THEN** the committed source differs from the old one in exactly the box character

### Requirement: Notes are created and renamed within a format

The shell SHALL create a note in the format the user picks, defaulting to
Markdown when more than half of the indexed notes are Markdown and to AsciiDoc
otherwise, with `# Title` or `= Title` as its first line, SHALL refuse a rename
that would change a note's format, and SHALL insert an attached image in the
open note's syntax.

#### Scenario: The majority picks the default

- **WHEN** a vault holds two Markdown notes and one AsciiDoc note
- **THEN** a new note defaults to Markdown

#### Scenario: A rename keeps the format

- **WHEN** the user renames a Markdown note to an `.adoc` path
- **THEN** the rename is refused and the note keeps its path
