## Why

Mneme needs one representation for authored knowledge and agent memory that does not lose identity, value types, provenance, or scope when moving between Rust, files, query engines, and the local agent API. Unstructured documents alone cannot distinguish a proposed belief from an observation or explain an inferred relationship. A database adapter's incidental value model must not become the application's semantics.

## What Changes

- Define a versioned Preserves application schema for entities, relationships, documents, episodes, evidence, assertions, derivations, task checkpoints, proposals, and retention directives.
- Specify stable opaque identifiers, explicit references, record revisions, scope identifiers, and temporal primitives.
- Preserve meaningful metadata as ordinary record data; reserve Preserves annotations for optional presentation and debugging information.
- Define canonical content encoding, an explicit tagged JSON bridge, validation errors, and safe schema migration behavior.
- Establish executable codec fixtures for later Rust, Datalog, Prolog, and MCP adapters. This proposal adds specifications only; no runtime exists yet.

## Capabilities

### New Capabilities

- `typed-records`: Versioned, identity-preserving structured records and lossless interchange for the workspace and memory system.

### Modified Capabilities

None. No baseline capabilities exist.

## Impact

The future Rust domain model and every persistence or interface adapter must consume this contract. Later capabilities specialize record payloads without redefining identity, time, provenance storage, or JSON conversion. Preserves supplies the data model and encoding; this change does not introduce a database, rule engine, or document editor.

## Dependencies

- No prerequisite capability.
- Consumers: [canonical workspace](../../archive/2026-11-10-add-canonical-workspace/proposal.md), [evidence memory](../../archive/2026-11-10-add-evidence-memory/proposal.md), and [document authoring](../../archive/2026-11-10-add-asciidoc-documents/proposal.md).
- Shared architecture: [architecture](../../../../docs/architecture.md).
