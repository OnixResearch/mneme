# search-operators Specification

## Purpose

Enable bounded operator search across notes and provide paged matching-line results with explicit limits. Let readers review literal replacements across matching notes and commit them as one revision.

## Requirements

### Requirement: Search queries combine terms and operators

Search SHALL match all ordinary terms in a clause, quoted phrases as contiguous text, uppercase `OR` as an alternative clause, and `-term` as an exclusion. It SHALL report malformed syntax and unsupported regular-expression features instead of panicking.

#### Scenario: AND, phrase, OR, and exclusion

- **WHEN** the reader searches `cedar "red fox" OR birch -private`
- **THEN** search returns notes satisfying one complete alternative clause and excludes notes containing `private`

### Requirement: Metadata, line, and task operators filter search

`tag:`, `path:`, and `file:` SHALL filter notes by indexed tag, relative path, and basename. `line:` SHALL require its terms on one source line. `task:open` and `task:done` SHALL select unchecked and checked checklist items; other task values SHALL be refused.

#### Scenario: Terms share a line

- **WHEN** the reader searches `line:cedar sprout`
- **THEN** a note with both terms on one line matches, while a note with the terms on separate lines does not

### Requirement: Regular-expression search is bounded

A `/pattern/` query SHALL match ASCII-case-insensitively with literals, `.`, character classes, `\d`, `\w`, `\s`, `*`, `+`, `?`, and edge anchors. Patterns SHALL be limited to 64 characters and each report SHALL stop after 8,000,000 matcher checks with an explicit incomplete result.

#### Scenario: Unsupported regex is reported

- **WHEN** a query uses a regex operator outside the supported subset
- **THEN** search returns a syntax refusal instead of panicking or claiming no matches

### Requirement: Search pages expose all bounded results and lines

Search SHALL page through every matching indexed note beyond the first 20 and expose every matching source line through bounded line pages. Choosing a line SHALL open the note at that line. Skipped sources or reached bounds SHALL be shown with reasons and SHALL NOT be reported as exhaustive.

#### Scenario: More than one note page

- **WHEN** more than 20 indexed notes match a query
- **THEN** the reader can page through every matching note and each note's matching lines

#### Scenario: A source cannot be searched

- **WHEN** an indexed note exceeds the source bound
- **THEN** the search result identifies the skipped note and reports that the search is incomplete

### Requirement: Vault-wide replacement is reviewed and atomic

Vault-wide literal replacement SHALL show each changed note, line, before text, and after text before commit. It SHALL refuse affected notes with unsaved changes and name them. A reviewed replacement SHALL commit all affected sources as one workspace revision and publish folder-vault files.

#### Scenario: Replace spans two folder notes

- **WHEN** the reader reviews and commits a replacement in two folder-vault notes
- **THEN** both notes and their files change in one revision, with each change shown before commit

#### Scenario: A replacement empties the last line

- **WHEN** an empty replacement removes all text on a final line without a line ending
- **THEN** the review shows that line's text changing to empty, including when it is the only line in the note or another note changes in the same commit

#### Scenario: A matching note has an unsaved draft

- **WHEN** the reader previews a replacement that would affect a note with an unsaved draft
- **THEN** preview refuses the replacement and names that note
