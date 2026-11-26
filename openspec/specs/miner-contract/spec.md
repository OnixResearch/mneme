# miner-contract Specification

## Purpose

Define the versioned `mneme.miner-request` v1 and `mneme.miner-proposal` v1 contract and bounded `mneme miner run` execution path for external knowledge miners emitting additive, non-promoted proposals.

## Requirements

### Requirement: Versioned Miner Request and Proposal Contract

`mneme-core` SHALL define and validate `mneme.miner-request` v1 and `mneme.miner-proposal` v1 envelopes, rejecting malformed JSON, unknown fields, mismatched scope or base revision, non-additive records with predecessors, and any record attempting to promote `accepted` beliefs or delete data.

#### Scenario: Valid proposed assertion batch commits

- **WHEN** an external miner emits a valid `mneme.miner-proposal` v1 envelope containing `proposed` assertions, entities, relations, or derived documents within bounds
- **THEN** `mneme miner run` validates the envelope and commits the records atomically in one workspace revision.

#### Scenario: Auto-promoted or malformed proposals are refused

- **WHEN** an external miner emits an `accepted` assertion, a `decision` record, an untagged record, or malformed JSON
- **THEN** `mneme miner run` fails closed without mutating the workspace ledger or advancing the miner cursor.

### Requirement: Bounded Runner and Idempotent Replay

`mneme miner run` SHALL execute the configured binary directly without a shell under bounded wall-clock and byte limits, verify verbatim-quote spans when present, persist the miner cursor, and replay idempotently on unchanged revisions.

#### Scenario: Idempotent replay on unchanged revision

- **WHEN** `mneme miner run` is executed twice against the same base revision with the same `(minerId, baseRevision, newCursor)` output
- **THEN** the second run replays the prior commit idempotently without duplicating records or advancing the workspace sequence.
