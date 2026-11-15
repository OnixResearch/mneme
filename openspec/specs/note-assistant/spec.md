# note-assistant Specification

## Purpose

The note assistant lets a reader ask questions over bounded vault search and review generated summaries or selected-text drafts. It lists retrieved note sources and keeps generated writing as an explicit, undoable, uncommitted editor proposal.

## Requirements

### Requirement: Assistant calls are opt-in and bounded

The desktop SHALL dispatch note-assistant requests only through a valid operator-configured worker, and SHALL enforce the shared input, output and wall-time limits.

#### Scenario: Assistant is not configured

- **WHEN** the reader opens Ask with no assistant profile
- **THEN** Mneme explains the configuration file and does not dispatch a worker

#### Scenario: Worker times out

- **WHEN** a configured worker exceeds its wall-time limit
- **THEN** Mneme reports the timeout and does not fabricate a result

### Requirement: Answers disclose retrieved sources and citations

Ask SHALL search a bounded number of note passages, list every retrieved note source, mark sources cited by the answer, and explicitly disclose when no sources were retrieved or the answer cites none.

#### Scenario: Answer cites a retrieved note

- **WHEN** the worker answers using a retrieved note passage
- **THEN** the answer lists that note and identifies its source marker

#### Scenario: Answer cites no source

- **WHEN** the worker returns answer text with no retrieved-source marker
- **THEN** Mneme warns that the answer cites no source and still lists retrieved notes

#### Scenario: Search retrieves no passages

- **WHEN** bounded note search returns no passages
- **THEN** Mneme says no sources were retrieved and does not call the worker

### Requirement: Generated writing remains a proposal

Summaries and selection-based drafts SHALL be shown for review before insertion; insertion SHALL be one undoable unsaved editor edit, and assistant output SHALL NOT commit notes or memory.

#### Scenario: Draft from selection

- **WHEN** the reader drafts from selected note text
- **THEN** Mneme shows the generated text with Insert and Discard and leaves the workspace unchanged until insertion

#### Scenario: Insert and undo

- **WHEN** the reader inserts a proposed summary
- **THEN** it becomes one undoable editor draft and does not advance the committed workspace revision
