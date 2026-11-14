# Notes vault

## MODIFIED Requirements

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
