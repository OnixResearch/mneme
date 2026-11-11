# Implementation decisions

Status: phase 1 of the twelve-change plan. The typed-record contract, canonical
workspace coordinator, evidence memory policy, memory retention policy, and
source-first document authoring are implemented, verified, and archived; the
evaluation harness scaffold is implemented. Every other capability remains open.
This file records decisions and their rationale, not evidence that a capability
is complete. Executable results live in
[implementation-coverage.md](implementation-coverage.md) and the recurring
[progress log](implementation-progress.md).

## Reuse assessment

### OnixResearch/octet

Octet is pinned as a Nix flake input at
`2bdd581980eef7f6ec8363ffa20ab9f3c798c9ee` and used only through its
`cargo-octet` runner. It is `AGPL-3.0-or-later` development/CI tooling: no Octet
source or crate is copied into Mneme, linked into an application artifact, or
distributed as part of the desktop/CLI packages. `dylint.toml` is
consumer-owned; its lint names and disabled set follow Octet's documented
configuration surface rather than copied implementation code. The required scope is
the full workspace with all targets and features; the lint catalog remains a
reviewed rollout with explicit disabled families.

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

## Canonical workspace decisions

### Reuse assessment

No memory-ir store or content-identity source is available in this workspace and
no compatibility pilot has run. `memory-ir-store-core` describes transition,
replay, rollback and recovery decisions; `content-identity-core` describes
content framing. Their documented interfaces remain candidate adapters, not
adopted dependencies. `mneme-store` therefore implements its own SQLite ledger,
manifest, blob and publication protocol with no copied source and no
compatibility claim. A later adapter must pin the upstream revision, run its
checks, and translate results through Mneme's validation and barrier rules rather
than duplicating or overriding them.

### Storage layout and authority

- One workspace directory contains `ledger.sqlite3`, immutable
  `blobs/sha256/<first-two-hex>/<hex>` files, `staging/`, and `working/`.
- SQLite is the transaction ledger and manifest authority. Content bytes never
  live in SQLite rows: record envelopes, source bytes, import candidates, and
  desired publication payloads are content-addressed blobs. The ledger stores
  their digest metadata, length, and which revision requires them.
- A committed revision row names the workspace revision, parent, sequence,
  recorded time, actor, scope, command identity, request digest, eligibility
  generation, canonical manifest bytes, and manifest digest.
- A manifest is `<workspace-manifest revision parent records blobs>` with
  manifest-record entries `<manifest-record record-id revision-id kind>` and a
  set of digest records. It includes every current record envelope digest, every
  retained source-byte digest currently required, and publication payloads
  introduced by that revision. Canonical manifest bytes are stored and verified;
  the digest uses the `payload` boundary.
- `revision_records` is the current record set for each revision, so a historical
  snapshot is one complete manifest rather than a mixture of live files and
  newer records.

### Commit protocol

1. Validate command basics, actor/key shape, record scopes, duplicate publication
   paths, and record scopes against the command scope.
2. Resolve an existing scoped idempotency key first. An identical normalized
   request returns its recorded revision and current publication outcomes; a
   different digest is an idempotency conflict.
3. Check the base revision against the current revision. A stale base fails
   before any record or file mutation.
4. Assign recorded time from the coordinator clock. Every record in a commit
   shares the next workspace sequence as its revision order; caller-supplied
   recorded values in drafts are not trusted.
5. Validate the complete batch with `mneme-core` against the current snapshot
   index, reject reused record revision identities, enforce source binding
   consistency, and match declared source lengths/media types.
6. Stage every immutable blob: write and flush a staging file, verify its
   SHA-256, rename into the blob tree, and flush the directory.
7. Verify every blob the new manifest requires. Missing or corrupt blobs fail the
   commit before visibility.
8. In one immediate SQLite transaction, recheck base revision and eligibility
   generation, recheck idempotency, insert revisions, records, blob metadata,
   manifest membership, publication intents, and the durable command outcome,
   then advance the current revision. A partial manifest is never visible.
9. Return commitment separately from publication. Publish new working-file
   intents afterward; publication failures are recorded, not reported as
   commitment failures. Injected fault points simulate a stop after staging,
   before the transaction, after the transaction, and before/after file
   replacement.

### Idempotency and concurrency

- Idempotency keys are primary-keyed by `(actor, scope, key)`. The normalized
  request digest covers base revision, actor, scope, draft record identities and
  payloads, source blob digests, publication path/expected/desired identities,
  and import candidate path/digest. Recorded time is excluded because the
  coordinator assigns it.
- One mutable `Workspace` handle is the serialized writer; commits use SQLite
  `BEGIN IMMEDIATE`, a five-second busy timeout, and compare-and-swap on the
  current revision. Multiple processes would resolve through SQLite locking and
  the CAS, but the documented product scope is one local coordinator.

### Publication and divergence

- A publication intent records target path relative to `working/`, expected
  previous raw digest, desired blob digest, revision, and generation.
- Publication reads the actual file. If it already equals the desired bytes the
  intent is marked published. If the expected previous digest does not match, it
  is marked diverged and the user bytes are preserved. A missing file when a
  previous digest was expected is also divergence.
- Replacement writes a temporary file in the same directory, flushes it, renames
  it over the target, and flushes the directory. Paths must be relative, contain
  only normal components, and canonicalize inside `working/`; symlinked parents
  or targets that escape the workspace are refused.
- Recovery removes staging temporaries, blob files without ledger rows, and
  `working/.mneme-tmp-*` files; verifies the current snapshot; and resumes
  pending intents. An intent is suppressed when it belongs to a non-current
  revision or its eligibility generation no longer matches.

### Barriers, projections, and source bindings

- The ledger holds a monotonic `eligibility_generation`. A pinned snapshot
  carries the generation read under it; `snapshot_at`, `recheck`, publication,
  and commit recheck that generation. A newer barrier therefore suppresses an
  affected historical read, pending publication, or background commit. This is
  only the fencing hook: retention owns which evidence a barrier targets.
- A projection registration names its revision/sequence, schema version, rule
  version, index version, authorized scope string, and generation. Resolution is
  explicit: compatible, behind, scope mismatch, barrier advanced, or missing.
  Reading records never requires a projection.
- Source-revision records bind a `path-hint` to an entity reference. A commit
  rejects two bindings for one path, an implicit entity reassignment of a source
  record, and an import candidate whose bytes do not match the current file, the
  new record's retained digest/length, or its entity binding. Candidate bytes are
  supplied by the importing adapter; AsciiDoc marker extraction and preview
  remain the document capability's work.
- External-edit import preserves the candidate bytes as committed source
  content and never mutates the working file itself. A stale or malformed
  candidate leaves the last-known-good snapshot authoritative.

## Evidence memory decisions

### Reuse assessment

No memory-ir assertion, provenance, policy, or evaluation source is available in
this workspace, and no compatibility pilot has run. The documented
`memory-ir-contracts-core`, `memory-ir-policy-core`, and planner contracts remain
candidate adapters with unresolved licensing and semantic mapping. `mneme-memory`
implements evidence policy independently; it does not copy or claim compatibility
with those crates. A later adapter must pin a source revision, run that core's
checks, and translate results through Mneme's decision, scope, time, ancestry and
retention rules rather than owning a second policy.

### Schema version 2

`add-evidence-memory` introduces a production schema version 2 while retaining
version 1 interpretation:

- a `decision` record kind with decision kind, target, actor, named
  policy/version, input revision, outcome, rationale, evidence, and optional
  related records;
- assertion fields `decision` (reference to the attributed decision),
  `extraction` (`<extraction model prompt>`), and `completeness` (a declared
  basis such as `declared-complete`);
- source-revision `availability` (`retained`, `pruned`, `erased`,
  `inaccessible`);
- episode `related` references and checkpoint `revision`.

Existing version 1 records remain readable. The store and CLI validate against a
production registry containing versions 1 and 2; the synthetic migration schema
used by typed-record tests remains a distinct fixture-only version 2.

### Assertions, decisions, and time

- Every new assertion starts proposed. Accepted, disputed, retracted, and
  superseded revisions require a matching decision record in the same batch, and
  the decision and assertion link to each other. Decision input revision must be
  the current base; decisions cannot be reused to promote later content.
- Acceptance requires kind `acceptance` and outcome `accepted`; retraction,
  supersession, and conflict resolution have their own kinds and outcomes.
  Storing, retrieving, explaining, or summarizing a proposed assertion never
  changes its lifecycle.
- Model-extracted assertions carry extraction model/prompt lineage. Accepted
  negative claims require a declared-complete basis; partial evidence cannot be
  committed as accepted absence.
- Current-belief views pin a workspace revision, scope, and instant. Accepted
  claims are eligible only when valid time applies at that instant; unknown
  validity does not answer a known-time view, future-effective claims are
  excluded today, and hypothetical-scope claims stay outside ordinary project
  memory unless a separate accepted revision promotes them into that scope.
- Recorded time/order come from the store; prior assertion revisions remain in
  the ledger and are returned by `record_revisions`.

### Evidence and ancestry

- New evidence requires retained source bytes, a validated span or anchor, and a
  pinned source revision. Spans are inclusive byte offsets checked against the
  retained bytes. A changed source revision does not move an old citation:
  explanation resolves the pinned historical revision.
- Current source availability overlays historical citations, so a later pruning
  or erasure state suppresses excerpts without rewriting the historical record.
- Evidence ancestry references are resolved in the committed snapshot. Cyclic
  evidence ancestry is rejected before commit.
- Corroboration roots are `(source record, source revision)` identities. Copies
  and summaries that share one root count once; three summaries of one source are
  not three independent observations.

### Derivations and conflicts

- Each derivation records one complete premise set. Alternative justifications
  are separate derivation records. Eligibility requires an accepted conclusion,
  a valid acceptance decision, and either grounded evidence or a complete
  derivation whose premises are assertions/episodes or derivations that are
  themselves eligible. Derivation evaluation revisions must be committed
  ancestors; cycles with no grounded premise never qualify.
- Retraction withdraws eligibility without creating an opposite assertion.
  Independent derivations survive a withdrawn premise.
- Conflicts are detected for accepted/disputed claims with the same
  subject/predicate in one scope and overlapping validity when stances oppose or
  functional values differ. Resolution is an explicit `conflict-resolution`
  decision and disputed assertion revisions; incompatible claims remain visible
  rather than being deleted or last-write-won.

### Actions, explanation, and interfaces

- Episode types distinguish intent, attempt, observation, and outcome. A
  completed-action assertion needs an observed outcome episode in its evidence
  ancestry; an intent or an attempt with unknown result cannot become a completed
  action. Checkpoints name episodes, verified outcomes, and the workspace
  revision used for resumption.
- Explanations are bounded by node and excerpt limits. They report assertion,
  decision, scope, evidence, derivations, roots, and the evaluation revision.
  Retained spans yield exact bytes; pruned, erased, inaccessible, or corrupt
  support yields no excerpt and an explicit availability. A corrupt committed
  snapshot fails the store's integrity check before any explanation is produced.
- `mneme memory explain|beliefs|conflicts|corroboration|revisions` exposes the
  same policy through the CLI.

## Memory retention decisions

### Reuse assessment: memory-ir retention and recovery

Reviewed the local `OnixResearch/memory-ir` checkout at commit
`5c1ee96c47aa574a4375af07ce91d59aa7d8b70c` (2026-11-09), especially
`rust/memory-ir-core/src/retention/{model,locations,plans,decision}.rs`,
`rust/memory-ir-core/src/recovery/{copies,model,decision}.rs`, and the repository
license notes. The owner-authored crate is `AGPL-3.0-only`; the repository states
that no public release is approved and has a pending third-party boundary.
Mneme has no adopted license file or dependency decision for AGPL code.

The inspected core has strong pure contracts that match several of Mneme's
requirements: explicit retention/deletion/authority facts, separate withdrawal
from purge, enumerated location classes, tombstones without a deletion claim,
dependent/derivative remediation plans, bounded inventory, and backup/replica
copy propagation with explicit uncertainty. Its `Decision` distinguishes
retain, withdraw, redact, purge, deny, and remediation-required outcomes.

The semantic gap is still material. It has no Mneme source/evidence/derivation
graph selector, no assertion lifecycle or independent-proof policy, no current
eligibility-generation barrier over workspace snapshots, no SQLite/blob cleanup
executor, no suppression ledger for replay/restore, and no notion of working-file
publication intents. Its identities and artifact envelopes differ from Mneme's
Preserves record model. Reusing it directly would also make Mneme depend on or
copy AGPL source before a licensing decision.

Decision: independent implementation under Mneme's own policy, with the
memory-ir vocabulary used only as a design cross-check. Revisit a narrow adapter
if the license boundary and a shared fact model become explicit. No upstream
source was copied.

### Operation and barrier semantics

- Four observed operation kinds share one request but separate effects:
  valid-time expiry, assertion retraction, source-content pruning, and
  forget/erasure. Source-support retraction is an assertion-retraction selector
  that withdraws evidence rooted in a named source while keeping an independent
  proof eligible.
- Every accepted retention commit advances the eligibility generation in the
  same SQLite transaction that writes lifecycle records, suppression rows, the
  operation, and its managed-location inventory. A failed command writes none of
  them. A committed barrier remains in force when cleanup fails.
- A managed working file is removed only when its current bytes still match the
  selected source digest exactly. A divergent external edit is preserved and
  reported as unavailable with a bounded diagnostic code; retention never
  overwrites or deletes newer user content.
- `withdrawn` suppression keeps an evidence record inspectable but ineligible;
  `forgotten` suppression removes the record and its revisions from snapshots and
  direct revision reads. Historical manifests remain audit structure, but a
  forgotten revision's blob need not remain.
- Forgetting a source suppresses directly dependent evidence and episodes,
  revises an assertion that retains independent evidence to cite only eligible
  evidence, and suppresses unsupported assertions, derivations, checkpoints, and
  proposals. A revised assertion's prior revisions are suppressed so historical
  reads cannot expose the forgotten citation. Unregistered semantic copies are a
  declared limitation, not guessed at by text matching.
- Physical cleanup is separated from logical withdrawal. Source and record blobs
  are removed only when no unsuppressed live/historical record or pending
  publication requires the digest. Shared content-addressed bytes are reported
  as retained without naming an unauthorized owner. Staging, temporary-export,
  SQLite-payload, and working-file inventory entries are reported separately.
- Retention operations, suppressions, and per-location progress persist in
  SQLite. Retrying the same actor/scope/idempotency key resumes the existing
  operation. New writes cannot recreate a forgotten record identity or, when
  policy requests content matching, the forgotten raw content.
- `Workspace::open_restored` fails closed until a canonical suppression-ledger
  export is applied. Applying it inserts the minimal suppression identities and
  advances the generation before any restored read or publication. The ledger
  contains no source text. Its authenticity is the restoring application's
  responsibility; an empty forged ledger remains a disclosed trust boundary.
- A projection or future payload-bearing adapter must register invalidation,
  purge, generation checks, and a storage inventory entry before
  `register_projection` accepts it. This is the participation contract for
  indexes, caches, summaries, vectors, and backups.

## Document authoring decisions

### Source authority, identity, and schema version

- Document source bytes are authoritative. The adapter stores each revision as a
  raw `SourceRevision` blob and emits schema version 3 `Document`,
  `DocumentBinding`, and `DocumentAnchor` records. Version 1/2 records remain
  interpretable; version 1 snapshot-local source references are resolved to the
  committed source revision for views.
- A document identity is independent of path, title, and hash. A path move emits
  a Document revision with the same ID and source pin. A deliberate header patch
  changes only the `:entity-id:` line; property edits emit Entity revisions and
  leave document bytes byte-for-byte unchanged.
- The bound entity must exist in the same scope. Duplicate, conditional,
  substituted, malformed, unset, or absent entity IDs reject the import with
  source-local diagnostics; the prior committed document remains authoritative.
- Import candidates are read from managed working files through the store's
  canonical-path check, so symlink escapes fail closed. External edits become
  candidates; supplied save bytes are committed with publication. Both use the
  workspace base-revision CAS and idempotency key.

### Processor selection and safe preview

The preview processor is a bounded native Rust subset rather than an embedded
Asciidoctor/Ruby process. This avoids a second language runtime and a
renderer-wide filesystem/network surface while keeping the security boundary in
Mneme code. The supported matrix and explicit unsupported constructs are in
[docs/asciidoc.md](asciidoc.md). The renderer escapes all source text and emits
only fixed tags; active HTML, event handlers, inline/raw passthrough, unsafe
URLs, unregistered macros, and asset fetches cannot execute. Unsupported syntax
is diagnosed, not silently trusted. Entity metadata is a labelled generated
projection and is excluded from extraction.

### Bounded includes and preview pinning

- Includes resolve only against committed documents under authorized logical
  roots. Remote/absolute targets, traversal, cycles, missing required sources,
  unauthorized scopes, and configured depth/input/byte/time limits fail closed.
  Missing optional inputs are non-fatal diagnostics.
- An accepted root stores canonical include path to pinned source-revision
  entries. Historical previews resolve that closure, then apply current source
  availability; they never substitute current working files or newer include
  revisions. Missing/pruned/erased inputs produce diagnostics and no invented
  text.
- Preview artifacts identify source revision, workspace revision, eligibility
  generation, include closure, source digest, configuration
  version/fingerprint, and processor version. The cache key covers document
  revision, generation, configuration fingerprint, processor version, and every
  included revision.
- Explicit anchors are source-byte spans, not generated heading IDs. Extraction
  candidates carry exact source pins/spans and deduplicate repeated include
  occurrences; rendered metadata and HTML are not extracted. Candidates remain
  proposals and do not become accepted assertions automatically.

## Current mismatches and limits

- Evidence policy is a bounded local implementation, not a universal ontology or
  calibrated truth model. Confidence values are retained but not combined into a
  belief score; conflict cardinality is a simple functional-value rule.
- Retention covers direct records, source/record blobs, publication intents, and
  declared inventory. Indexes, caches, vectors, summaries, and external backups
  do not exist yet; their adapters must satisfy the registered participation
  contract before persisting content. No forensic media-erasure claim is made.
- Retrieval, Datalog, consolidation, API/MCP, and the UI are not implemented.
  `mneme memory` and `mneme document` inspect one committed snapshot; they are
  not the bounded context packer or agent transport. The AsciiDoc preview is a
  documented safe subset, not general Asciidoctor compatibility or a lossless
  AST round trip.
- The human Preserves text writer is diagnostic-only. There is no text parser, so
  `examples/memory.pr` remains illustrative and is not a supported schema.
- The store is a local filesystem/SQLite prototype. It claims no atomicity across
  the filesystem and SQLite beyond the tested staging/rename/commit order, no
  backup or replica recovery, and no multi-process coordinator beyond SQLite
  locking plus the base-revision CAS. `Workspace::open` does not auto-recover;
  recovery is an explicit operation whose report is the evidence.
- Retention barriers now own current eligibility for snapshots, direct revision
  reads, explanation, and pending publication intents. In-memory query results
  already materialized before a barrier are outside the guarantee; service calls
  revalidate the generation, and published results are not cached.
- Projection registration records revision/scope/generation envelopes but does
  not build lexical, vector, or Datalog indexes. Resolution returns explicit
  compatibility outcomes, and canonical record reads work with no projection.
- The Nix application package now contains the CLI with the SQLite-backed store
  and evidence policy. The desktop UI and MCP service are not implemented, and no
  claim is made that the UI foundation compiles under this toolchain until the UI
  phase adds it.
- A restore must apply the current suppression ledger; the ledger's provenance
  and authenticity are supplied by the restoring application. Shared payloads,
  working files, inaccessible copies, and storage-media deletion remain explicit
  limitations rather than complete-erasure claims.
