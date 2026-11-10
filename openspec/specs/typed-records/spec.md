# typed-records Specification

## Purpose
Define identity-preserving, versioned structured records and interchange semantics for a local knowledge workspace and durable agent memory.

## Requirements

### Requirement: Versioned durable record envelopes

Every durable record MUST identify its application schema version, kind, stable record ID, immutable record revision, scope, and typed payload. A decoder SHALL reject unsupported interpretations before commitment. Storage acceptance MUST NOT implicitly promote an assertion's epistemic lifecycle.

#### Scenario: Proposed record is stored without becoming accepted belief

- **GIVEN** a structurally valid assertion whose lifecycle is proposed
- **WHEN** its envelope is validated for persistence
- **THEN** the proposed lifecycle is preserved and no accepted-belief status is inferred from validation success.

#### Scenario: Unknown schema version is encountered

- **WHEN** a record declares an unsupported schema version
- **THEN** the decoder returns a version-addressed error and does not reinterpret or overwrite the record.

### Requirement: Stable identity and explicit references

Record IDs MUST be independent of paths, names, and content hashes. References MUST explicitly identify their target and any required revision or kind. Local unresolved or mismatched references SHALL fail validation unless the owning schema explicitly permits a typed unresolved state.

#### Scenario: Document move preserves identity

- **GIVEN** a document and an unrelated document with equal content
- **WHEN** the first document is renamed or moved
- **THEN** its ID and incoming references remain stable and the two documents remain distinct entities.

### Requirement: Typed value fidelity

Supported values MUST preserve their Preserves kinds and equality distinctions through parsing, serialization, and adapters. Durable application records SHALL exclude live embedded objects. Unsupported value kinds or ranges MUST produce explicit errors rather than coercion, truncation, or substitution.

#### Scenario: An adapter cannot represent a large integer

- **GIVEN** an integer outside an adapter's declared numeric range
- **WHEN** projection is requested
- **THEN** the adapter rejects that conversion explicitly and does not replace the integer with a string, atom, float, or null.

### Requirement: Authoritative metadata is ordinary data

Identity, provenance, source references, lifecycle, scope, permissions, and derivation support MUST be ordinary fields covered by schema validation. Annotations MAY carry optional presentation metadata but MUST NOT control application truth, authorization, or required lineage.

#### Scenario: Annotation stripping leaves semantics unchanged

- **WHEN** an annotation-omitting codec processes a valid record
- **THEN** its authoritative fields, access interpretation, lifecycle, and evidence references remain unchanged.

### Requirement: Canonical content identity

Canonical digests MUST identify their hash algorithm, encoding profile, and hashed value boundary. Equivalent supported values SHALL yield identical canonical bytes. A full-record digest MUST include ordinary identity and provenance fields; equal payloads do not imply equal record digests or entity identity. Raw source bytes SHALL be hashed separately from semantic projections.

#### Scenario: Equivalent unordered collections have equal digests

- **GIVEN** two serializations of the same record envelope, including identical record and revision IDs
- **WHEN** they differ only in the serialized ordering of a set or dictionary
- **THEN** canonical encoding yields the same full-record digest; this equivalence does not apply to full records with different identity fields.

#### Scenario: Authoritative provenance changes

- **WHEN** an ordinary provenance field changes while the displayed prose remains identical
- **THEN** the record content digest changes and the prior record revision remains separately identifiable.

### Requirement: Explicit lossless JSON interchange

The JSON bridge MUST be versioned and type-tagged so supported Preserves values survive a roundtrip without kind or precision loss. Codec tags MUST be distinguishable from user data. Invalid or unsupported bridge payloads SHALL fail before domain mutation.

#### Scenario: Rich values cross a JSON-only boundary

- **GIVEN** values containing a symbol and string with equal text, a large integer, exact floating-point data, bytes, and a dictionary with non-string keys
- **WHEN** they are encoded to JSON and decoded
- **THEN** their original supported kinds, values, and equality distinctions are recovered.

### Requirement: Safe schema evolution

Schema migrations MUST be explicit, versioned transformations that retain source revision lineage. Declared compatible unknown fields SHALL be preserved; unsupported extensions SHALL cause editing to fail rather than be discarded. Failed migrations MUST leave committed source data available.

#### Scenario: Older editor cannot preserve an extension

- **GIVEN** a record containing an extension the editor cannot preserve
- **WHEN** the editor attempts a replacement
- **THEN** it returns a compatibility error and leaves the existing record revision intact.

#### Scenario: Migration fails after validation begins

- **WHEN** a migration cannot transform a source record under its target schema
- **THEN** no target revision is committed and diagnostics identify the failed source and transformation.

### Requirement: Explicit temporal and scope primitives

The shared model MUST distinguish valid time from recorded transaction time, represent unknown and open temporal bounds explicitly, and carry stable context/scope identifiers. Invalid intervals SHALL be rejected. A scope identifier alone MUST NOT constitute an authorization grant.

#### Scenario: Unknown validity is retained

- **WHEN** a claim with unknown valid time is serialized and imported
- **THEN** it remains unknown rather than becoming always valid, false, or valid since the epoch.

#### Scenario: Invalid temporal interval is rejected

- **WHEN** a known validity end precedes its known start
- **THEN** validation rejects the interval with a field-addressed diagnostic and no record mutation occurs.
