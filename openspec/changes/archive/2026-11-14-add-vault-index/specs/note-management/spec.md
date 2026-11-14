# Note management

## MODIFIED Requirements

### Requirement: Bounded committed-source search

The vault SHALL provide case-insensitive search over note titles, paths, and
committed source text of every note in the vault index, with explicit result and
source bounds. Results SHALL carry the note identity, path, match kind, match
count, and a bounded snippet, and SHALL state when the result set or the index is
bounded or when sources were skipped. Search SHALL NOT run on every keystroke.

#### Scenario: Content match returns a snippet

- **WHEN** a submitted query appears only in a note's committed source
- **THEN** the result names that note and shows a bounded snippet containing the match

#### Scenario: Bounded search is not absence

- **WHEN** the result limit or the index bound is reached
- **THEN** the result states that it is non-exhaustive
- **AND** no factual absence is claimed

#### Scenario: Search skips unavailable sources explicitly

- **WHEN** a note's retained source is unavailable or exceeds the byte bound
- **THEN** the result reports the skipped note
- **AND** it does not treat the note as having no match
