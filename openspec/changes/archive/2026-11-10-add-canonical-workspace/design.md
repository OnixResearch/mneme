## Context

Mneme has no runtime yet. Its shared architecture selects SQLite for a transaction ledger and manifests, immutable blobs for exact source/record payloads, and AsciiDoc working files as the authored prose surface. A complete committed workspace revision is the authority for queries. Derived indexes may lag or be absent; they do not define committed state.

The coordinator must handle two different events: a validated application command committing a new snapshot, and an external editor changing a working file. The operating system and SQLite do not share an atomic commit boundary. The implementation must model publication and recovery explicitly.

Before implementing a new store/transaction kernel, assess applicable `OnixResearch/memory-ir` contracts and existing content-identity components under [docs/reuse.md](../../../../docs/reuse.md). Document interface and licensing boundaries without assuming compatibility or importing source. Mneme remains a distinct application/integration repository.

## Goals / Non-Goals

### Goals

- Give every query a complete, identifiable snapshot of records and exact source bytes.
- Prevent lost updates, duplicate retries, mixed-revision inference, and silent external-file overwrites.
- Recover deterministic commit/publication states after crashes and I/O failures.
- Keep metadata authority and source/entity bindings unambiguous.
- Compose historical reads with current authorization and erasure barriers.

### Non-Goals

- A distributed filesystem/database transaction, multi-writer replication, or collaborative CRDT editor.
- Treating every working-file byte change as already committed knowledge.
- Requiring Datalog, embeddings, or a GUI to commit and read the first memory.
- Defining the query status enum owned by recall and API changes.

## Decisions

### 1. Committed manifests are the query authority

A workspace revision names immutable record revisions, retained source/blob hashes, bindings, and parent revision. The SQLite ledger assigns its sequence and recorded time. A manifest is visible only after its referenced payloads have been durably staged and verified. Readers pin one manifest; they never combine the latest source file on disk with a different committed record revision.

The working file remains where a user authors prose. A committed snapshot records exactly which bytes have been accepted. Pending external edits and pending publication are explicitly separate from that snapshot. Structural acceptance of an assertion record does not change its epistemic lifecycle.

Alternative: query live files and whichever indexes are available. Rejected because results would depend on races and could not be reproduced or explained against one revision.

### 2. One coordinator serializes commands

All application writes carry actor/scope context, a base workspace revision, and an idempotency key bound to the actor, scope, and normalized command digest. The coordinator validates the complete proposed batch, checks authorization and reference invariants, then performs a compare-and-swap commit. A stale base fails with a conflict rather than implicit last-write-wins. A repeated identical key returns the original outcome; reusing a key for different content fails.

The ledger's sequence supplies ordering even when wall-clock timestamps coincide or move backward. Consumers must not infer transaction order only from timestamps.

Alternative: let each interface or background worker write directly. Rejected because it bypasses policy, retention barriers, and retry guarantees.

### 3. Commit and file publication are separate recoverable states

Use durable staging, a publication intent, and a committed manifest. The intended sequence is: validate; prepare and hash immutable blobs; durably record required publication intents; commit the manifest and command outcome in SQLite; publish working files; mark publication outcomes. Atomic replacement of an individual file is permitted where supported, but no cross-file atomicity is claimed.

Each publication intent records its target binding, expected previous working-file hash, desired committed blob hash, and operation identity. Publication checks the expected previous hash before replacing bytes. An unexpected external edit produces a divergence outcome and retains both the committed payload and import candidate; it is never overwritten silently.

A crash before manifest commit leaves no newly visible revision; staged orphans are recoverable or collectible. A crash after commit leaves a queryable committed revision and pending publication work. Startup recovery replays intents idempotently and distinguishes already published content from unexpected divergence. Responses distinguish commitment from file publication, including a committed revision whose working-file publication is pending or failed.

Alternative: promise a single atomic filesystem-plus-SQLite write. Rejected because the system cannot provide that boundary. Alternative: silently roll back an already visible commit after publication failure. Rejected because readers may already have observed it.

### 4. External edits enter the same validation path

The watcher/importer captures exact candidate bytes and the observed previous binding/revision. It validates encoding, document binding, referenced metadata, and any required document-specific checks before submitting a normal command. Invalid candidates retain diagnostics and leave the last-known-good committed snapshot available. A candidate arriving after a competing command must rebase explicitly through a new validation attempt.

Entity metadata is owned by structured records. The source's entity-ID marker is a binding, not a second metadata store. Conflicting or duplicate bindings fail. Metadata-only edits do not regenerate authored prose; any localized source modification must be an explicit document operation.

### 5. Projections are fenced by revision and policy generation

A projection records its workspace revision, schema/rule/index version, and authorized scope. It may be used only for a request compatible with that envelope, or its lag must be explicit and an exact-snapshot fallback chosen. Fresh memory recording and direct snapshot reads do not require every projection to exist.

Pinned historical data does not bypass current erasure or authorization decisions. Each read evaluates the current eligibility generation before work and before response publication; a newer barrier invalidates affected in-flight outputs and background writes. Retention owns barrier semantics; this coordinator provides the transactional and read-fencing hooks.

### 6. Recovery states are observable and testable

Expose command ID, committed revision if any, publication state, and actionable conflict/error locations. Do not report an unavailable blob as an empty document. On a missing or corrupted retained blob, fail the affected read explicitly, quarantine the broken revision from normal consumption, and identify the recovery requirement. A retention-redacted source instead returns the retention-defined unavailable state.

## Risks / Trade-offs

- One writer limits throughput but simplifies a local prototype's correctness. Measure before adding concurrency.
- Commit-before-publication can temporarily leave the editor's working copy behind the query snapshot. The UI/API must show that state and avoid silently overwriting later external edits.
- Immutable payloads consume disk until retention/GC. Collection must respect manifests, active reads, and erasure policy.
- Background indexes add latency or lag. Revision-labelled results and direct-read fallbacks prevent fabricated freshness.
- Durability depends on tested filesystem/SQLite flush behavior. Fault injection must cover each declared recovery boundary.

## Migration Plan

1. Introduce a fresh workspace layout and manifest version; import is explicit and leaves input files unchanged.
2. Implement single-command record/write/read with no optional index dependency.
3. Add staged source publication and a recovery journal before enabling source mutations.
4. Add external-edit candidates and concurrent-update conflict handling.
5. Attach projections and retention barriers through the shared revision contract.
6. Test upgrade/recovery against copied fixtures; do not upgrade an unknown layout in place without a validated migration plan.
