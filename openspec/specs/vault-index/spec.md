# vault-index Specification

## Purpose
A pure, per-revision index of one authorized scope that serves the vault
listing, wiki links, exhaustive backlinks, link resolution and search from one
catalog read, with a virtualized note list and note opens that do not repeat
startup recovery, so the notes shell stays interactive at tens of thousands of
notes.

## Requirements

### Requirement: One catalog read per revision

The vault SHALL derive its listing, outgoing links, backlinks, link resolution
and content search for one authorized scope from one catalog of that scope at
one committed revision. The catalog SHALL be read through one engine session
that pins one snapshot, and it SHALL be labelled with that revision, erasure
generation and scope.

#### Scenario: Navigation reads storage once per revision

- **WHEN** the shell has indexed the current revision and the user opens a
  link, searches, or shows backlinks
- **THEN** the answer comes from the index without another storage read
- **AND** it is labelled with the revision the index was read from

#### Scenario: Scope and erasure apply before the catalog is built

- **WHEN** another scope holds notes and a note of the opened scope is forgotten
- **THEN** the catalog contains neither the other scope's notes nor the
  forgotten note
- **AND** another scope's sources are not read

### Requirement: Exhaustive, labelled backlinks and search

Backlinks and search SHALL examine every indexed note. A backlink or search
report SHALL be exhaustive unless a source was skipped, the result limit cut the
hits, or the scope held more notes than the index bound, and each of those cases
SHALL be labelled. The bounds SHALL be 100,000 notes per index, 512 KiB of
source per note and 20 hits per search.

#### Scenario: Backlinks cover the whole scope

- **WHEN** more than 500 notes link to one note
- **THEN** every linking note is listed
- **AND** the report is exhaustive

#### Scenario: A skipped source is labelled

- **WHEN** a note's source is unavailable or exceeds the per-note bound
- **THEN** backlink and search reports name the skipped note and its reason
- **AND** they are not labelled exhaustive

### Requirement: Index currency

The shell SHALL show links and search results only from an index whose
revision, erasure generation and scope equal those of the open note's view, and
SHALL drop the index when the erasure generation changes. A catalog read that
started before an erasure-generation change SHALL NOT be installed.

#### Scenario: Erasure drops the index

- **WHEN** the erasure generation changes while an index is held
- **THEN** the index is dropped with the other content caches
- **AND** a search requested before a new index arrives reports that the index
  is loading instead of answering from the dropped one

#### Scenario: A superseded catalog read is not installed

- **WHEN** a catalog read started before an erasure-generation change finishes
  after it
- **THEN** its index is discarded

#### Scenario: A commit refreshes the index

- **WHEN** a note is saved with a new wiki link
- **THEN** the index read for the new revision lists the saved note as a
  backlink of the link target

### Requirement: Functional core behind a port

Link parsing and resolution, the note index, search, the vault list filter and
list windows SHALL be implemented without storage, clock or environment access
in a crate declared as an Octet core scope. The core SHALL reach storage only
through the `CatalogSource` port that a shell adapter implements.

#### Scenario: Core purity is checked by the lint gate

- **WHEN** the Octet profiles run over the workspace
- **THEN** `crates/mneme-notes/src` is checked as a core scope

### Requirement: Uncapped, virtualized vault list

The sidebar SHALL list every indexed note in the scope, render only the rows
that intersect the scrolled viewport plus a margin, and keep the scroll extent
of the whole list.

#### Scenario: A large vault lists every note

- **WHEN** the scope holds more than 500 notes
- **THEN** the sidebar reports the full count and can scroll to the last note

#### Scenario: The window covers the viewport

- **WHEN** the list is scrolled to any offset
- **THEN** the rendered rows cover the viewport and the spacers keep the total
  height of every row

### Requirement: Note opens without repeated startup recovery

A note opened through a vault whose startup recovery succeeded SHALL resume
pending publication intents and SHALL NOT repeat the orphan sweep and the
from-disk manifest verification. A vault whose startup recovery has not
succeeded SHALL run it when it opens a note.

#### Scenario: A recovered vault resumes publications only

- **WHEN** startup recovery succeeded and a note is opened afterwards
- **THEN** pending publication intents resume
- **AND** a staging file orphaned after startup is not swept by the open

#### Scenario: An unrecovered vault recovers on open

- **WHEN** a vault that has not run startup recovery opens a note
- **THEN** startup recovery runs and sweeps orphaned staging files
