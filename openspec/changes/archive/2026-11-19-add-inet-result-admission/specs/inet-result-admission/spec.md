# Interaction-Net Result Admission

## Purpose

Admit a Lattice pure interaction-net result only while every Mneme binding it was computed under is current. Mneme owns the snapshot, schema, authorization and erasure facts; the worker's complete reduction never overrides them.

## ADDED Requirements

### Requirement: Optional consumer without a product path
The `inet-result-admission` capability SHALL remain an optional experiment registered in `docs/experiments.json`. It SHALL NOT add required obligations, enable an interaction-net backend, or be called by any recall, ranking or memory operation.

#### Scenario: Required completion is unchanged
- **WHEN** the required plan and its verification gates are evaluated
- **THEN** they SHALL neither include nor depend on this capability

### Requirement: Bound request
A request SHALL record, before it is sent, the workspace genesis and committed revision its features were read from, the feature and result schemas, the principal and exact authorized scope set, the eligibility generation, and the exact program, inputs, producer revision, net contract and rule table. Its consumer binding SHALL be the BLAKE3 key-derived identity of that record, in Lattice's 64-lowercase-hex identity form, and SHALL be sent to Lattice as `consumer_binding`.

#### Scenario: A request is prepared
- **WHEN** a request is prepared from the current workspace and authorization
- **THEN** its bindings SHALL equal the bindings current at that moment and its identity SHALL verify

#### Scenario: A record is altered
- **WHEN** any recorded binding or computation field changes without a new identity, or the record's format or version is unsupported
- **THEN** admission SHALL refuse it as a corrupt record

### Requirement: Authorized features
Features SHALL be extracted from one pinned snapshot, only from records in authorized scopes, and SHALL be refused rather than clamped outside `0..=1_000_000`.

#### Scenario: A record is in an unauthorized scope
- **WHEN** the snapshot holds records in a scope the caller is not authorized for
- **THEN** they SHALL NOT contribute to any feature

### Requirement: Valid result
Admission SHALL accept only a `lattice.pure-inet-result.v1` document whose evaluation is complete and authoritative, whose consumer binding, program, inputs, producer revision, net contract and rule table equal the record's, and whose result is a canonical decimal I64 string equal to the independent `i128` score oracle.

#### Scenario: A valid bound result
- **WHEN** a complete authoritative document for the record arrives and every binding is current
- **THEN** admission SHALL return its exact score

#### Scenario: A diagnostic or malformed document
- **WHEN** the document is a diagnostic, lacks a result, names another schema, or lacks a required binding field
- **THEN** admission SHALL refuse it as not authoritative, an unsupported schema or a malformed document

#### Scenario: A crossed or incorrect result
- **WHEN** the document names another consumer binding or computation, carries a JSON number or non-canonical integer, or a score other than the oracle's
- **THEN** admission SHALL refuse it with that typed reason

### Requirement: Supersession refusal
After the document is valid, admission SHALL compare the recorded bindings with the current ones and SHALL refuse an otherwise valid result with every superseded binding named, in snapshot, schema, authorization, erasure order. A record from another workspace SHALL be refused as foreign, and an unreadable current state SHALL admit nothing.

#### Scenario: The snapshot is superseded
- **WHEN** the workspace commits a newer revision after the request
- **THEN** the result SHALL be refused naming the snapshot

#### Scenario: The schema is superseded
- **WHEN** Mneme applies a different feature or result schema than the request recorded
- **THEN** the result SHALL be refused naming the schema

#### Scenario: The authorization is superseded
- **WHEN** the principal or its authorized scope set differs from the recorded one, narrowed or widened
- **THEN** the result SHALL be refused naming the authorization

#### Scenario: The erasure binding is superseded
- **WHEN** an erasure barrier advances the eligibility generation, including a retention forget
- **THEN** the result SHALL be refused naming the erasure binding, together with the snapshot when the forget also committed a revision
