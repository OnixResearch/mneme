# export-publish Specification

## Purpose

Export committed notes from the active vault scope as self-contained HTML or bounded PDF, and publish folder- or tag-selected static sites. Exports exclude forgotten content and links to notes outside the selected set.

## Requirements

### Requirement: HTML exports contain only selected committed notes

HTML exports SHALL use committed note sources from the current vault scope,
produce one page per selected note and a local index, rewrite unambiguous wiki
links only within the selected set, copy retained pinned images, and show other
wiki links as plain text.

#### Scenario: Folder pages browse offline

- **WHEN** a folder site is exported with two notes linking to one another
- **THEN** both pages and their relative links work without a server or network

#### Scenario: Link target is outside the site

- **WHEN** an exported note links to an in-scope note not selected for the site
- **THEN** its visible label remains plain text with no page link

### Requirement: Static sites select folders or tags

A static site export SHALL accept a folder or tag selection, include an index
page and use self-contained CSS; it SHALL NOT include notes outside that
selection.

#### Scenario: Tag site omits untagged notes

- **WHEN** a site is exported for a tag
- **THEN** its index lists only committed notes carrying that tag

### Requirement: PDF exports use a bounded PDF 1.4 subset

PDF export SHALL emit a valid PDF 1.4 document with WinAnsi standard Type 1
fonts, wrapped text, headings, lists and code; unsupported characters SHALL be
replaced by `?` and reported. Raster images MAY be omitted with an in-document
notice explaining that the writer does not embed raster data.

#### Scenario: Note contains text outside WinAnsi

- **WHEN** a note with an unsupported character is exported
- **THEN** the PDF remains valid, includes supported text and reports the replacement

### Requirement: Exporting respects scope and forgetting

Exports SHALL read only committed note sources from the active vault scope and
SHALL NOT include forgotten content or private memory records.

#### Scenario: A note is forgotten before export

- **WHEN** a note is forgotten and a site is exported from the current index
- **THEN** its title and source text do not appear in the output
