# Implementation decisions

Status: 2026-11-14. Every product capability and every tooling capability is
implemented and archived; there is no active change. The decisions below hold
for the current tree. This file records decisions and their rationale, not
evidence that a capability is complete; open items are listed in
[the coverage map](implementation-coverage.md#open-items-and-limits) and the
recurring [progress log](implementation-progress.md). Executable results live in
[implementation-coverage.md](implementation-coverage.md).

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
Rats is a private, authorized source dependency: Nix fetches it at the pinned
revision into `vendor/rats` for each build, and local Cargo work uses a checkout
at the same revision (see [development.md](../development.md#the-pinned-rats-source)).
The dependency keeps Rats' Iced family and records the actual dependency
licenses. No Rats source is copied into this repository, and no substitute
toolkit is introduced.

### Evaluation references

The acceptance suites use no external dataset, reader model, embedding model or
paid API. Where a case declares execution, the local harness runs the product
and reports measured values; a missing adapter is reported unavailable instead
of an invented baseline. LongMemEval and LMEB are scored separately, as
retrieval only, by `mneme eval benchmark` over a caller-supplied local copy of
the data: the corpus goes through the store's commit and production recall,
the metrics and the BM25 baseline are literal ports of the reference code, and
no data is committed (see [Retrieval benchmarks](benchmarks.md)).
LongMemEval-V2 and any question-answering run remain references only.

## Typed-record profile decisions

1. **Preserves binary and canonical bytes.** The encoder implements the
   specification's tag-byte layout, shortest varints, minimal two's-complement
   integers, and canonical set/dictionary ordering by encoded representation.
   The decoder rejects non-minimal integers and varints, duplicate set elements
   or dictionary keys, reserved tags, trailing bytes, integers longer than
   `binary::MAX_INTEGER_BYTES = 4096`, and excessive nesting
   (`binary::MAX_DEPTH = 40`, `MAX_ANNOTATIONS = 10_000`). Both codecs share the
   same depth and integer bounds so a value accepted by one cannot be refused by
   the other; the JSON transport additionally caps an integer's decimal form at
   `transport::MAX_INTEGER_DIGITS = 9864`.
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
  case. `just acceptance-dev` passes `--allow-incomplete`, which tolerates only
  unimplemented or skipped work: a failed case still fails the run, and the
  gaps stay in the report.
- The required-capability file declares a `cases` map from each required suite to
  the case identifiers its fixture must contain. The harness fails a required
  suite when a declared identifier is absent from the fixture or a fixture case
  is not declared, and `scripts/loop-state.mjs` validates the member before
  completion is accepted. The committed file lists 215 case identifiers in 53
  required suites for 16 capabilities.
- `evaluation/harness` and `evaluation/baselines` execute the system under test.
  `crates/mneme-eval/src/execution.rs` commits a synthetic history through the
  production store and memory APIs, runs production recall per question and
  mode, answers with the deterministic reader in `src/reader.rs`
  (`mneme-exact-pattern-reader`, revision `1`), scores the answer, replays the
  reader on the labelled oracle evidence, and writes measured baseline runs with
  real manifests. The `scorer-self-test-*` and `comparator-self-test-*` cases
  remain self-tests over fixture-authored values. The
  [evaluation schema](evaluation-schema.md#executed-evaluation-runs) records the
  executed path.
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
  `blobs/sha256/<first-two-hex>/<hex>` files, `staging/`, and `working/`. The
  coordinator source is a module directory (`mod.rs`, `commit.rs`, `history.rs`,
  `publishing.rs`, `recovery.rs`, `sweep.rs`, `validation.rs`); the
  [architecture](architecture.md#commit-and-recovery-protocol) records each
  module's role.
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
- Membership is stored as intervals in `record_membership`
  (`first_sequence`, `last_sequence`, nullable while the record is current), so
  the store does not grow one row per revision per record. A one-time in-place
  migration guarded by `meta.membership_format = 2` rewrites an older ledger.
  The manifest for a revision is rebuilt from membership intervals and verified
  against the recorded `manifest_digest`; a historical snapshot is therefore one
  complete manifest rather than a mixture of live files and newer records.
- The workspace root holds an advisory `workspace.lock`; commits take it shared
  and retention sweeps take it exclusive.
- Verified facts live in `mneme_store::SharedRecordCache`. A handle opened with
  `Workspace::open_with_cache` shares verified-record and verified-source facts
  with every other handle a process opens on that workspace, bound to the
  workspace's genesis revision; a plain `open` keeps a private cache. The
  desktop opens one cache per workspace and `mneme agent mcp` keeps one for the
  server's lifetime. A fact is served only while the blob file still has the
  identity recorded when its bytes were verified (length, modification time,
  device, inode); a deleted or rewritten blob fails on a warm handle. In-place
  corruption that preserves length and modification time is found by a handle
  without the fact, by any read that returns the bytes (they are re-hashed), and
  by `recover`. An eligibility-generation advance drops every fact in the cache,
  so a barrier cannot leave a pre-barrier payload served.
- A snapshot or pinned-view load uses set-based reads instead of one query per
  record. `Workspace::record_histories(&snapshot)` returns every history row a
  view needs from one ordered scan in one transaction,
  `Workspace::revision_sequences_for(&set)` reads only the named revisions in
  one transaction, and `Workspace::revision_at_sequence` answers one sequence.
  The same functions replace the per-record history loop and whole-ledger
  revision map in `mneme_memory::view_context`. Recovery's orphan-blob walk is
  streamed and has no file-count bound.

### Commit protocol

1. Validate command basics, actor/key shape, record scopes, duplicate publication
   paths, and record scopes against the command scope.
2. Resolve an existing scoped idempotency key first. `Workspace::replay_outcome`
   returns the recorded outcome only when the stored request fingerprint equals
   the caller's; any other fingerprint (including a row stored without one) is
   an idempotency conflict. Adapters call it before building the command and
   then commit with `commit_bound`, which stores the fingerprint.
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
   generation, recheck idempotency, write the blobs the new revision needs
   (restoring any that the prepared bytes can recreate), insert revisions,
   records, blob metadata, membership intervals, publication intents, and the
   durable command outcome, then advance the current revision and verify the
   manifest digest. A partial manifest is never visible.
9. Return commitment separately from publication. Publish new working-file
   intents afterward; publication failures are recorded, not reported as
   commitment failures. Injected fault points simulate a stop after staging,
   before the transaction, after the transaction, and before/after file
   replacement.

### Idempotency and concurrency

- Idempotency keys are primary-keyed by `(actor, scope, key)` and bound to a
  request fingerprint (`mneme_core::request_fingerprint` over a named request
  record). The fingerprint covers every input that changes the outcome: the
  operation, target ids and paths, supplied byte digests, options and flags, and
  the base revision when the caller has one. Stored time is excluded because the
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
- Replacement and purge work through a quarantine rename: the target is renamed
  to a unique sibling, hashed, and decided by `mneme_kernel::publish` or
  `purge`; the new bytes are then installed with `std::fs::hard_link`, which
  fails if a file appeared at the target, and the old file is removed. A
  quarantined file whose content was not the expected one is always restored,
  never deleted. Paths must be canonical, relative, and resolve inside
  `working/`; parent segments are created one at a time and must be real
  directories. Reads refuse FIFOs, sockets, devices, directories and symbolic
  links without opening them and are bounded by
  `payload::MAX_WORKING_FILE_BYTES` (64 MiB).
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
  A view that asks for hypothetical claims admits a hypothesis scope only when
  the caller's access authorizes that scope: the scope list of an API session,
  or every scope for the local operator (`mneme memory beliefs
  --include-hypothetical` therefore lists accepted claims of every hypothesis
  scope, each labelled with its scope).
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
- Evidence declares ancestry roots at its ancestors' roots only. Evidence whose
  declared ancestry cannot be resolved is not eligible, is not independent
  support, and marks the explanation truncated.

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
- `View::conflicts` honours the requested instant with the same rule as beliefs:
  both interval bounds are inclusive. `mneme memory conflicts --at` reads that
  view, so a conflict that starts or ends exactly at the instant is included or
  excluded by the same rule as the belief it belongs to.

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
  declared limitation, not guessed at by text matching; a copy held by a
  registered participant (such as the desktop draft store) is purged through
  that participant's `participant-file` locations, and a top-level workspace
  entry that is neither store-owned nor a registered participant directory is
  inventoried as `unregistered-store` and reported `Unavailable` rather than
  overlooked.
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

## Consolidation decisions

- Registration refuses a proposal whose premise is forgotten, pruned or corrupt
  where it quotes bytes, or altered, using `RegistrationRefusal` with the same
  conflict kinds acceptance uses. A derived summary therefore cannot be created
  from content that a current barrier no longer serves.
- Suppression drops the derived content and keeps the proposal identity and the
  reason, so a forgotten or pruned premise leaves an inspectable refusal rather
  than a completed summary.
- A workspace receipt lists the sources of the scope that were not usable, each
  as `source is <availability>`, so a job's output never hides skipped inputs.

## Decision kernel decisions

Kernel source, its translation and the verifier now belong to the selected
`OnixResearch/mneme-core` revision. Paths in this section are engine-relative;
Mneme's `just proofs` verifies that dependency rather than a local duplicate.

`crates/mneme-kernel` holds the decisions that used to be re-derived in more than
one shell. It is `no_std`, has no dependencies, performs no I/O, reads no clock
and allocates nothing; a shell reads the facts and calls the function.

- Moved decisions: admission and replay, publication and its retry condition,
  blob and working-file purge, cleanup settlement and resume, restore serving
  and ledger application, isolation (scope visibility and reference
  admissibility), claim lifecycle transitions and decision backing, verdict
  aggregation and acceptance, completeness and negative-absence rules, budget
  charging, extent arithmetic, digest equality, and text validation (lowercase
  hex, canonical relative paths, safe atoms). The module names are `admission`,
  `publish`, `purge`, `cleanup`, `restore`, `isolation`, `claim`, `verdict`,
  `completeness`, `budget`, `extent`, `hashing`, and `text`.
- Each crate keeps its own public enums for `Debug`, serialization and stable
  names, and converts to and from the kernel enums with exhaustive `match`es.
  `mneme-core` supplies the conversions (`ScopeClass::to_kernel`,
  `Lifecycle::to_kernel`, `ContentDigest::to_kernel`, `kernel_digest`, and
  `request_fingerprint` for idempotency fingerprints).
- Extraction constraints are part of the crate's contract: no `for` loops,
  iterators, closures or formatting, and no `return`/`break`/`continue`/`?`
  inside a loop body, so Charon and Aeneas translate it.
- Verification: `node scripts/verify-kernel-proofs.mjs` re-runs the extraction
  and requires byte identity with `proofs/kernel/MnemeKernel.lean`, refuses
  escape hatches, builds the proofs with the pinned Lean toolchain, checks the
  inventory against the sources, and requires every theorem to depend only on
  Lean's three standard axioms. `just proofs` runs it, and the completion
  controller retains the exact-pinned engine proof check. The proofs cover the
  translation only; see [the README](../README.md#trusted-base-and-non-claims).

## Lexical ranking decisions

`add-weighted-lexical-ranking` replaced the share-of-matched-words score of
lexical recall.

- Terms are English Snowball stems (`rust-stemmers` 1.2.0, MIT/BSD-3-Clause,
  no `unsafe`) of lowercase alphanumeric runs, with counts. No stop words are
  removed: rarity weighting already gives frequent words little weight, and a
  list would be language-specific. Excerpts still search the surface words.
- Statistics (document count, document frequencies, mean term count) are
  computed in `CachedIndex::new` from the index's own documents. The index is
  already confined to authorized scopes and available sources and is cached
  under revision, scope, authorization and eligibility generation, so the
  statistics inherit every visibility and erasure rule without a second
  filter.
- The score is BM25 with Lucene's always-positive IDF, k1 1.2 and b 0.25,
  divided by the query's largest possible sum; a full-query phrase adds 1, which
  keeps the old rule that a phrase match outranks every other match. b is mild
  because records range from path hints to whole notes; it was chosen on the
  public benchmarks the results are reported on (see
  [the design](../openspec/changes/archive/2026-11-13-add-weighted-lexical-ranking/design.md)).
- Ranking is not a kernel decision: it is floating-point relevance, not an
  admission, visibility or completeness rule, and the kernel table is
  unchanged.

## Auxiliary fusion and image decisions

- `add-weighted-rank-fusion` gives trigrams quarter weight only when lexical
  contributes candidates, with an inspectable versioned rank policy. The fixed
  policy passed the independent SciFact acceptance rule; lexical-only remains
  the product default because it still ranks better. This is relevance policy,
  not a new kernel admission/visibility rule.
- `add-beir-retrieval-benchmarks` reuses the real committed-corpus recall path
  and the TREC-style metrics. SciFact tests text-evidence transfer; MemLens,
  M-BEIR and ViDoRe are documented candidates, not claimed image results.
- `add-image-attachments` reuses canonical source revisions and retention, not
  a second asset store. `image` 0.25.10 (MIT/Apache-2.0) is enabled only for PNG
  and JPEG; Iced receives decoded pixels, not an unchecked external path.
  Imports are bounded to 8 MiB encoded, 8,192 pixels per dimension, 16,777,216
  pixels and a 128 MiB decoder allocation limit. Original bytes are preserved.
- Native/HTML previews share passive pin/caption syntax. HTML has an 8 MiB
  cumulative image-output ceiling (or the caller's lower output budget).
  Authored captions remain text. No OCR or image embedding is substituted for
  visual understanding; future generated descriptions require source/model
  provenance ([primary research](references.md#retrieval-fusion-and-images-reviewed-2026-11-13)).

## Current mismatches and limits

- Evidence policy is a bounded local implementation, not a universal ontology or
  calibrated truth model. Confidence values are retained but not combined into a
  belief score; conflict cardinality is a simple functional-value rule.
- Retention covers direct records, source/record blobs, publication intents,
  declared inventory, and every registered participant location (the desktop's
  `.mneme-ui/drafts` is registered as `document-keyed-files`). External backups
  and copies on other media are not reachable adapters; their owners must
  register the same participation contract before persisting content. No
  forensic media-erasure claim is made.
- The commit and snapshot cost per operation still grows linearly with the number
  of retained records. Measured on a release build over tmpfs, with 4,000
  single-entity records and a warm handle: a snapshot took 57 ms before this work
  and 33 ms after; a single-record commit took 135 ms before and 80 ms after.
  Per operation the cost is about 8 µs per retained record for a snapshot and
  20 µs per record for a commit. Storage now grows with commits rather than with
  revisions times records: 2,000 commits leave 2,000 membership rows and a 2 MB
  ledger, where the audited tree wrote 2,001,000 rows and 780 MB. The
  [progress log](implementation-progress.md) records the run.
- Remaining explicit bounds: a view holds at most 1,000,000 history entries
  (`mneme_memory::view_context` and the consumers' own checks), and
  `Workspace::revision_sequences()` (audit and tests only) refuses more than
  1,000,000 revisions.
- The AsciiDoc preview is a documented safe subset, not general Asciidoctor
  compatibility or a lossless AST round trip. `document preview` enforces the
  render deadline and expanded-byte bound but takes no scope or retention policy:
  it re-applies current source availability, not caller authorization.
- The human Preserves text writer is diagnostic-only. There is no text parser, so
  `examples/memory.pr` remains illustrative and is not a supported schema.
- The store is a local filesystem/SQLite prototype. It claims no atomicity across
  the filesystem and SQLite beyond the tested quarantine/staging/commit order, no
  backup or replica recovery, and no multi-process coordinator beyond the
  advisory workspace lock, SQLite locking and the base-revision CAS.
  `Workspace::open` does not auto-recover; recovery is an explicit operation, and
  the long-lived processes (desktop on workspace open, `mneme agent mcp` before
  serving) run it at startup and report, but do not abort on, a failure.
- Retention barriers own current eligibility for snapshots, direct revision
  reads, explanation, and pending publication intents. In-memory query results
  already materialized before a barrier are outside the guarantee; service calls
  revalidate the generation, and published results are not cached.
- Datalog registers a projection with its revision, scope, eligibility
  generation, schema/rule/index versions and build identity; recall builds its
  index per request and publishes no durable lexical or vector index. Resolution
  returns explicit compatibility outcomes, and canonical record reads work with
  no projection.
- The Prolog adapter is optional and uncertified: solutions carry no premise
  certificate, guarded negation and aggregation are disabled in the profile, and
  `mneme memory prove` fails with an explicit message when `MNEME_SCRYER_PROLOG`
  is empty or unset rather than falling back to another engine. On 2026-11-14,
  at the user's request, the Nix package began setting that variable to the
  pinned, conformance-tested Scryer 0.10.0 unless the caller sets it, so the
  installed CLI reasons without configuration. An empty value still turns it
  off. The agent API and MCP server still configure no engine.
- The Nix application package contains both the CLI and the desktop shell. The
  shell needs a display server for the GUI; `--render-shell DIR` renders it
  headlessly for checks.
- A restore must apply the current suppression ledger; the ledger's provenance
  and authenticity are supplied by the restoring application. Shared payloads,
  working files, inaccessible copies, and storage-media deletion remain explicit
  limitations rather than complete-erasure claims.

## Issue-driven campaign decisions (2026-11-14)

- **Semantic retrieval stops short of default activation.** The measured reader
  comparison was identical to lexical retrieval on the development and held-out
  sets; semantic retrieval remains optional and lexical recall remains default.
  This is a measured stop decision, not a claim that semantic retrieval cannot
  help on other data.
- **Model extraction stops short of replacing deterministic consolidation.** All
  28 measured extractor calls returned malformed output. The bounded adapter
  remains available as an opt-in path; deterministic consolidation stays the
  default. No model-quality claim follows from these calls.
- **Consolidation status `partial` is a measured outcome.** It records a job
  whose work completed only partially, rather than translating the status to
  success or failure; callers retain that distinction in reports and UI.
- **Reasoning data status is `complete` independently of transport status
  `ok`.** A successful transport does not establish that the reasoning result
  completely searched its domain; the completeness field remains authoritative.
- **Worker timeout reason precedence is cancellation, timeout, then observed
  output limits.** A later output-limit observation cannot mask an earlier
  cancellation or deadline expiry.
- **Authenticated re-signing of an already-imported item is idempotent.** A
  valid signature under a rotated host key does not add support or create a
  second imported assertion for the same external identity/revision.
- **Forget erases imported records.** Imported records participate in the
  existing forget barrier and cleanup rather than receiving an exemption from
  retention policy.
- **Purging drafts may leave empty canonical draft directories.** Empty
  directories are not retained draft content and their presence does not turn
  successful content cleanup into an incomplete purge.
- **Model-call budgets are per job and per experiment, not one shared pool.**
  Job reservations enforce the job-local limit; experiment comparisons apply
  their own declared budget so one job cannot silently consume another's
  allowance.
- **For UI evaluation suites, fixture expectation equals case id.** This
  preserves an unambiguous case-to-expectation mapping instead of an inferred or
  separately named expected value.
