# version-history Specification

## Purpose

Version history lets readers inspect a note's retained committed versions with workspace-sourced attribution, compare an earlier source with the current text, and restore it as a new revision. Forgotten source is excluded from history and comparisons.

## Requirements

### Requirement: Committed note history is bounded and attributable

History SHALL list retained committed versions newest first with commit time
and actor read from the workspace engine, plus a source-size delta. Each page
SHALL be bounded and older pages SHALL be reachable without loading the full
history.

#### Scenario: Browse committed versions

- **WHEN** the reader opens History for a note with several commits
- **THEN** the latest version appears first with engine-sourced actor/time and size delta, and older versions are available by page

### Requirement: Historical source can be compared

The reader SHALL compare a selected retained version with the current note
using a bounded line comparison. A forgotten or unavailable source SHALL
never be shown in a comparison.

#### Scenario: Compare an earlier version

- **WHEN** the reader selects a retained earlier version
- **THEN** the comparison shows bounded changed lines against the current text

### Requirement: Restore creates a new committed version

Restore SHALL save the selected historical source through the normal note save
path as a new revision, preserving all later revisions. It SHALL refuse while
the open note has unsaved changes and explain the refusal.

#### Scenario: Restore a clean note

- **WHEN** the reader restores an earlier version while the note is clean
- **THEN** that source becomes current as a new revision and every later revision remains in history

#### Scenario: Refuse an unsaved note

- **WHEN** the reader restores while the note has unsaved edits
- **THEN** the edit remains unchanged and the reader is told to save or discard it first

### Requirement: Forgotten source is absent

History SHALL omit forgotten record source. Comparison and restore SHALL fail
closed if a source is forgotten or unavailable after it was listed.

#### Scenario: Browse after forgetting

- **WHEN** source is forgotten before the reader opens or refreshes History
- **THEN** the forgotten version is absent from the list and cannot appear in a comparison or restore
