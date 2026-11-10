## Context

This is a new repository with proposals only. The application will use a shared Rust model and Preserves for typed records and snapshots. SQLite and immutable blobs will provide persistence separately. AsciiDoc retains authored prose; typed document records identify the exact source revision and its entity binding.

Before implementing overlapping kernels, assess the existing `OnixResearch/memory-ir` contracts and relevant schema/content-identity cores for compatible interfaces and reuse boundaries under [docs/reuse.md](../../../../docs/reuse.md). Mneme remains the application/integration repository. This proposal makes no compatibility claim and requires no dependency, source copying, or license assumption; record the assessment before choosing reuse or a separate implementation.

Preserves distinguishes symbols, strings, arbitrary-precision integers, floating-point values, records, sequences, sets, dictionaries, and bytes. Its annotations do not participate in value equality, and canonical binary encoding excludes them. Those semantics make an explicit application profile necessary. See the [core specification](https://preserves.dev/preserves.html), [text syntax](https://preserves.dev/preserves-text.html), [canonical binary form](https://preserves.dev/canonical-binary.html), and [Schema specification](https://preserves.dev/preserves-schema.html).

## Goals / Non-Goals

### Goals

- Give every durable datum a versioned interpretation independent of the chosen database or inference engine.
- Preserve stable identity across renames, moves, equal-content records, and schema migrations.
- Make all authoritative fields visible to validation, canonical encoding, authorization, and provenance processing.
- Support precise JSON interchange without silently narrowing values or changing equality.
- Establish shared types for references, scope, and time before dependent capabilities implement them.

### Non-Goals

- A new general-purpose language, P-expression DSL, or executable document format.
- Treating Preserves as a database, CRDT, authorization system, or proof of factual truth.
- Completing the detailed payload schemas owned by evidence, retention, document, or API capabilities.
- Assuming all Preserves values can be inserted unchanged into a chosen logic engine.

## Decisions

### 1. Versioned envelopes and explicit application references

Each durable record carries an application schema version, record kind, stable opaque record ID, record revision ID, scope, and typed payload. A record revision is immutable. A replacement keeps the record ID and creates a new revision with its predecessor reference. Workspace revision IDs are distinct from individual record revision IDs.

Application references are ordinary typed records containing a target ID and, when needed, a pinned target revision and expected kind. Persisted embedded host objects, file descriptors, or implicit pointer resolution are forbidden. References may be explicitly external or unresolved only where the owning schema permits that state; they are never silently treated as resolved local entities.

Alternative: use paths or content digests as identity. Rejected because moving a document or changing its bytes must not change the identity of a person, task, or page; identical text may describe different entities.

### 2. A defined value profile and authoritative fields

Domain record labels use schema-declared symbols. Extension payloads may contain supported core Preserves values, including typed sets and dictionaries. Durable values must be finite and must not contain live embedded objects. Schema, actor attribution, source references, lifecycle, visibility, and derivation support are ordinary fields. Optional annotations may carry comments or source-location hints, but no authorization or interpretation decision may depend on them.

Acceptance for storage means only that the record is structurally and transactionally valid. It does not set an assertion's epistemic lifecycle to accepted. Detailed evidence semantics remain in `evidence-memory`.

Alternative: put metadata in annotations. Rejected because an ordinary decoder or canonical serializer can discard it without changing the underlying value.

### 3. Canonical bytes identify content, not entities

Content hashes cover a declared value boundary under a versioned encoding profile. The profile uses canonical Preserves binary encoding, including canonical set/dictionary ordering. Hash metadata identifies the algorithm, encoding profile, and whether the hashed value is a full record envelope, a selected payload, or exact source bytes. A full-record digest includes ordinary record ID, revision ID, provenance, and other envelope fields; two distinct identities with equal payloads are not equal full-record values. Equal payload-only digests never merge entity identity. Exact AsciiDoc source bytes use a separate raw-byte digest; document formatting changes remain detectable even when a derived AST is equivalent.

Alternative: hash pretty-printed text or a database's JSON output. Rejected because presentation changes and implicit conversions are not stable semantic identity.

### 4. Tagged JSON is a codec, not ordinary JSON coercion

The bridge uses a versioned envelope and explicit tags for every value kind. Integers use decimal strings; floating-point values use an exact IEEE-754 representation; bytes use a declared base64 encoding; symbols stay distinguishable from strings. Records carry their encoded label and ordered fields. Sets carry encoded members; dictionaries carry encoded key/value pairs so non-string keys remain representable. Ordinary user dictionaries cannot collide with codec control tags because they are themselves encoded values.

The exact tag spellings will be frozen with fixtures before API implementation. A consumer incapable of representing a permitted value must return a typed unsupported-value error. It must not turn an oversized integer into an atom, merge a symbol into a string, or convert unknown into false. Interface presentation may provide a simplified view only when labelled as a view and not accepted as the lossless representation.

Alternative: serialize through untagged JSON. Rejected because it cannot preserve the selected value distinctions across JavaScript, Rust, and Prolog adapters.

### 5. Validation and migration preserve unknown information

Validation has syntax, envelope/schema, and domain stages with stable error paths. Unknown schema versions are not committed through a decoder that guesses their meaning. Unknown extension fields are retained as typed raw values when a declared compatibility rule permits them. Otherwise an edit is refused instead of overwriting information. Schema patterns accepting extra fields do not themselves prove that a generated host type will preserve them.

Migrations are explicit, versioned transformations with dry-run diagnostics. They produce new record revisions and a manifest of source/target revisions. Migration failure leaves the committed source revision readable. A later capability supplies cross-record invariants and atomic commit publication.

### 6. Shared time and scope primitives remain explicit

Valid time supports known instants, bounded or open intervals, and explicit unknown bounds. Recorded time is assigned by the workspace transaction coordinator and is accompanied by its revision order. Unknown time is neither the epoch nor an unbounded claim of validity. Scope identifiers distinguish user, workspace, project, agent, task, and hypothetical context without granting access by their mere presence.

## Risks / Trade-offs

- A fully tagged JSON codec is verbose. The benefit is predictable equality and roundtrips; UI renderings can remain concise.
- Arbitrary-precision values may exceed engine capabilities. Each projection needs checked conversion and a declared supported subset.
- Opaque IDs require explicit binding and lookup. This cost prevents path changes from corrupting entity references.
- Schema extensibility can obscure errors. Compatibility policy and unknown-field tests must accompany code generation.
- Annotation-independent content hashes are intentional; important metadata must remain in the hashed record payload.

## Migration Plan

1. Freeze version 1 envelopes, core types, and codec fixtures before accepting runtime records.
2. Introduce parsers and validators, followed by the tagged JSON bridge and canonical encoder.
3. Implement migration interfaces with a synthetic version 1-to-2 fixture; no production dataset exists to migrate yet.
4. Allow dependent capabilities to add payload variants only through explicit schema changes and roundtrip fixtures.
5. Keep unimplemented OpenSpec changes active; do not archive this proposal until its requirements are verified.
