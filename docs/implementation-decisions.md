# Implementation decisions

Status: phase 0 of the twelve-change plan. The typed-record contract is
implemented, verified, and archived; the evaluation harness scaffold is
implemented. Every other capability remains open. This file records decisions
and their rationale, not evidence that a capability is complete. Executable
results live in
[implementation-coverage.md](implementation-coverage.md) and the recurring
[progress log](implementation-progress.md).

## Reuse assessment

### OnixResearch/memory-ir

The [root reuse inventory](reuse.md) describes private memory-ir crates whose
documented boundaries keep encoding, hashing, persistence, clocks, indexes and
protected effects in caller-owned shells. This workstation has no authorized
source access for that repository, and no compatibility pilot has been run.
Nothing from memory-ir has been imported, copied or declared compatible.

| Candidate | Documented concept | Mneme work still required | Decision |
| --- | --- | --- | --- |
| `memory-ir-contracts-core` | Artifact envelopes, epistemic states, temporal contracts | Preserves schema, tagged JSON, source spans, document bindings, scope | Implement `mneme-core` independently; revisit an adapter only after a licensed, pinned pilot |
| `memory-ir-planner-core` | Dependency invalidation | Workspace manifests, projection/rule/index dependencies, evidence ancestry | Deferred with the workspace and consolidation changes |
| `memory-ir-policy-core` | Conflict and reopening policy | Human/agent promotion and dispute decisions | Deferred with evidence-memory |
| `memory-ir-store-core` | Transition, replay, rollback, recovery decisions | SQLite ledger, immutable blob publication, crash recovery effects | Deferred with canonical-workspace |
| `memory-ir-query-core` | Epoch-bound query, paging, recall, accelerator checks | Datalog/search adapters, current barriers, context assembly | Deferred with datalog-views and hybrid-recall |
| `memory-ir-image-core` | Task-memory linker and derived views | User-visible checkpoints and resumable agent context | Deferred with agent-memory-api |
| `memory-ir-derived-state-eval` | Fixture/witness and maintenance evaluation patterns | Mneme-specific schema, workspace, UI/API and task suites | Independent harness now; evaluate pattern reuse when its license status is resolved |

The documented contracts overlap in intent, not in interface: memory-ir has no
Preserves value profile, tagged JSON transport, exact source-span binding,
workspace revision manifest, or local erasure-generation contract. Implementing
those independently does not claim incompatibility, and it does not block a
later adapter.

### Identity and schema cores

`schema-identity-core` and `content-identity-core` are candidates for schema
lineage and content framing. This phase defines its own digest metadata
(algorithm, encoding profile, value boundary, 32-byte digest) because the
required distinctions are small and must be executable now. No upstream source
or license assumption is used. When the workspace change needs schema lineage
across revisions, run the pilot described in [reuse.md](reuse.md) before
duplicating a richer protocol.

### Rats UI foundation

The user-selected UI foundation remains `brittonr/rats` Ratcore and
`iced-widgets` at the pinned revision in [rats-integration.md](rats-integration.md).
Rats is a private, authorized Git dependency and has not been added to the Cargo
workspace yet. The UI phase must add it through that pinned source, preserve its
Iced dependency family, and record the actual dependency licenses. No Rats source
is copied into this repository, and no substitute toolkit is introduced.

### Evaluation references

LongMemEval and LongMemEval-V2 remain referenced benchmarks, not data or results.
No dataset, harness, reader model, embedding model or paid API is used. The
harness reports unavailable capability instead of inventing a baseline.

## Typed-record profile decisions

1. **Preserves binary and canonical bytes.** The encoder implements the
   specification's tag-byte layout, shortest varints, minimal two's-complement
   integers, and canonical set/dictionary ordering by encoded representation.
   The decoder rejects non-minimal integers and varints, duplicate set elements
   or dictionary keys, reserved tags, trailing bytes, and excessive nesting
   (`MAX_DEPTH = 256`, `MAX_ANNOTATIONS = 10_000`).
2. **Annotations are presentation-only.** The decoder skips annotations without
   exposing them in the value model; the encoder never emits them. No
   authoritative field, lifecycle state, scope or evidence reference can depend
   on an annotation. A regression fixture wraps an encoded envelope in an
   annotation and proves the restored record is byte-for-byte the same value.
3. **Value fidelity is explicit.** Integers are arbitrary-precision
   (`num-bigint`); doubles preserve exact IEEE-754 bits and use `total_cmp`
   equality; sets and dictionaries are order-independent; symbols and strings
   with equal text remain distinct; embedded markers are decoded and transported
   but refused in durable records.
4. **Identity is opaque.** Record and revision identifiers are sixteen explicit
   bytes rendered as lowercase hexadecimal. They are never derived from paths,
   titles, payloads, revisions or digests. Equal payload digests never merge
   record identities.
5. **Content identity names its scope.** A digest carries algorithm
   (`sha256`), encoding profile (`preserves-canonical-binary-v1` or
   `raw-bytes-v1`) and value boundary (`full-record`, `payload`, `source-bytes`).
   Full-record digests cover identity and provenance fields; source bytes are
   hashed with the raw-byte profile and never through a semantic projection.
6. **Envelope shape is versioned and positional.** A durable envelope is
   `<mneme-record schemaVersion kind recordId revisionId predecessor scope
   recordedTime payload>`; the payload is a dictionary keyed by declared field
   symbols. Version 1 is the only production schema registered by
   `SchemaRegistry::v1()`. An unknown version is refused before interpretation.
7. **Lifecycle is never inferred.** Assertion payloads declare a lifecycle
   symbol (`proposed`, `accepted`, `disputed`, `superseded`, `retracted`).
   Validation is pure and returns the same lifecycle. Promotion requires an
   explicit attributed decision owned by a later capability.
8. **Time axes are separate.** Valid time is `unknown` or an explicit interval
   with `open` bounds; intervals are inclusive and an end before the start is
   rejected. Recorded time carries a coordinator wall-clock instant and a
   separate revision order. Timestamps are signed nanoseconds since the Unix
   epoch (1677–2262) and parse/format strict RFC 3339; leap seconds are rejected.
9. **Scope is data, not authority.** A scope is a declared class plus a validated
   local name. Nothing in this phase treats a matching scope value as an access
   decision. Authorization belongs to the read/API changes.
10. **Extensions are retained, edits are checked.** Version 1 retains undeclared
    payload fields as ordinary typed data. An `EditorView` that cannot preserve a
    retained field refuses the replacement; it may carry the field through
    verbatim only when the value is unchanged.
11. **Migration is explicit and lineage-preserving.** A migration names its
    source and target versions, transforms only a payload, builds a new
    immutable revision with the source revision as predecessor, validates the
    target under its registered schema, and returns lineage. Failure never
    mutates the source. The synthetic version 2 schema and migration exist only
    in the fixture module and in evaluation fixtures; production registries
    contain version 1.

## Tagged JSON transport (version 1)

| Preserves value | JSON member shape |
| --- | --- |
| boolean | `{"t":"bool","v":true}` |
| double | `{"t":"double","bits":"<16 lowercase hex digits>"}` |
| signed integer | `{"t":"int","v":"<canonical decimal>"}` |
| string | `{"t":"string","v":"…"}` |
| byte string | `{"t":"bytes","v":"<strict padded standard Base64>"}` |
| symbol | `{"t":"symbol","v":"…"}` |
| record | `{"t":"record","label":<value>,"fields":[<value>…]}` |
| sequence | `{"t":"sequence","items":[<value>…]}` |
| set | `{"t":"set","items":[<value>…]}` |
| dictionary | `{"t":"dictionary","entries":[{"t":"entry","key":<value>,"value":<value>}…]}` |
| embedded | `{"t":"embedded","value":<value>}` |

A transport document is `{"format":"mneme.preserves-tagged-json","version":1,
"value":<tagged value>}`. Every encoded object rejects unexpected members.
Integers reject leading zeros, `+1`, and `-0`. Decoding never coerces a value
kind; unsupported tags, malformed Base64, bad float bits or duplicate members
fail before any domain mutation.

## Evaluation harness decisions

- Fixture files, the fixture manifest, the required-capability manifest and the
  report are separately versioned (`mneme.fixture-file`,
  `mneme.evaluation-fixtures`, `mneme.required-capabilities`,
  `mneme.evaluation-report`, all version 1).
- Case and suite statuses are `passed`, `failed`, `skipped`, and
  `unimplemented`. Records are never synthesized for unrun cases.
- `just acceptance` is strict: it exits non-zero while a required capability has
  no registered runner, no fixture files, a failed case, or a skipped required
  case. `just acceptance-dev` reports the same gaps but exits zero.
- Fixture support files are transport documents. Case files may reference a
  single record file, a list of record files, or inline tagged values; schema and
  identity suites validate raw values so envelope diagnostics keep their batch
  index.

## Current mismatches and limits

- Payload schemas are deliberately minimal. Evidence ancestry cycles, conflict
  policy, retention barriers, task outcomes and document semantics are owned by
  their capabilities; this phase only declares shared identity, time, reference
  and lifecycle fields.
- `SnapshotIndex` knows current records plus explicitly recorded revisions. A
  pinned reference to a historical revision is accepted only when that revision
  is registered in the index; the workspace history adapter must populate it.
- The human Preserves text writer is diagnostic-only. There is no text parser, so
  `examples/memory.pr` remains illustrative and is not a supported schema.
- The Nix application package currently contains the CLI only. The desktop UI,
  MCP service and storage adapters are not implemented, and no claim is made that
  the UI foundation compiles under this toolchain until the UI phase adds it.
- No backup, replica or external-store erasure claim is made; those behaviours
  are not implemented.
