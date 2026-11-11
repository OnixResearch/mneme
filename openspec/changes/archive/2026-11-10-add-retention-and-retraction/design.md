## Context

Mneme records evidence, interpretations, derivations, and task state in committed workspace revisions. A single piece of evidence can also appear in a retained source blob, a summary, a search entry, an embedding, a cached answer, a staged write, or a working document. Historical revisions and in-flight workers can continue to reference those copies after a user withdraws the source. The canonical ledger must therefore govern present eligibility independently of the data revision a reader selected.

The initial implementation has a local coordinator, SQLite manifests, and immutable blobs. There is no remote service, replica protocol, production backup service, or promise of secure hardware erasure. This design still records the actual managed locations and provides extension points for additional stores rather than equating a tombstone with deletion.

## Goals / Non-Goals

**Goals**

- Define what each retention operation means and make its authorized scope and dependent effects inspectable.
- Stop targeted content from contributing to reads, inference, or new writes as soon as the coordinator accepts a withdrawal barrier.
- Preserve independent eligible evidence while preventing copied or cyclic support from sustaining withdrawn claims.
- Execute cleanup with honest, resumable, per-location accounting and suppression of future resurrection.
- Support routine raw-source pruning without conflating unavailable source text with false or retracted assertions.

**Non-Goals**

- Recall responses already delivered to an external consumer or erase copies outside the application's control.
- Guarantee forensic erasure from SSD cells, operating-system snapshots, or inaccessible backups.
- Implement a general distributed deletion protocol or expand a user's authority to other scopes.
- Decide that a retracted assertion's opposite is true, or apply a confidence decay formula as a truth rule.

## Decisions

### 1. Distinct operations with explicit selectors

Retention requests identify operation kind, authorized principal and scope, selected source/record revisions or policy deadline, command idempotency key, and expected workspace revision. The coordinator resolves a concrete plan of selected identities, dependent records, managed locations, and expected outcomes before mutation. A plan is reviewable through the ordinary API; an already authorized request can execute without inventing another confirmation requirement.

The operation kinds have different semantics:

| Operation | Semantic effect | Byte effect |
| --- | --- | --- |
| Valid-time expiry | An assertion no longer applies to the selected real-world time; its history remains | None by itself |
| Assertion retraction | Withdraw the selected assertion as eligible support; preserve its historical lifecycle record where policy allows | None by itself |
| Source-content pruning | Mark source bytes unavailable while retaining only claims and provenance explicitly allowed by the selected policy | Remove selected source payload copies under that policy |
| Forget / erasure | Suppress targeted evidence and forbidden dependent semantic copies, including historical reads | Purge the planned managed payload copies and report unavailable locations |

Selectors distinguish source-identity forgetting from a content-wide erasure request. Equal content or shared storage does not authorize unrelated scope changes. Retention policy versions and allowed retained metadata form part of the plan. A request with ambiguous or unauthorized scope fails before committing a barrier; a legitimate exact selector does not expose records in another scope.

**Alternative rejected:** one generic delete flag. It cannot express whether the user wants to withdraw a belief, stop retaining a quotation, or erase the information throughout the managed workspace.

### 2. A current eligibility generation is an immediate barrier

The coordinator commits the plan identity, suppression entries, eligibility generation, and required record lifecycle changes together. That commit is the barrier's effective point. Physical cleanup may follow, but all current and historical readers must consult the current authorization and retention generations in addition to the pinned data revision. Cached results and projection labels include those generations or are revalidated before use.

A worker checks eligibility when acquiring inputs and again before publishing output or committing a derived proposal. If the generation changes, it revalidates every affected input or abandons the result with an explicit cancellation/failure outcome; it cannot return withdrawn content merely because computation started earlier. Failure to read authoritative eligibility state fails closed for affected data. Responses already delivered before the barrier are outside this guarantee.

Suppression applies equally to live views, explanations, direct snapshot reads, exported results still under managed staging, and pending working-file publication. A pending operation may not write a forgotten source back to disk. Historical manifests can remain as non-content audit structure, but referencing a past blob does not authorize access to erased payload.

**Alternative rejected:** wait for all indexes to finish deleting before withdrawing the record. Cleanup failures would otherwise extend the period during which forgotten information remains usable.

### 3. Invalidate proofs and semantic copies according to dependency meaning

Each proof alternative enumerates all required premises. Withdrawing any premise makes that alternative ineligible. A conclusion survives only if the operation permits it and at least one separate, eligible, grounded proof remains. A derived summary is a dependent copy of its source ancestry, not new independent evidence; ancestry cycles cannot restore eligibility.

The plan includes affected assertion revisions, derivations, summaries, cached explanations, searchable snippets, vector entries, and task checkpoints that repeat or depend on the targeted information. A retained independent assertion must not expose the forgotten quotation or falsely cite the forgotten source. If a mixed summary cannot be safely separated, the whole derived record is suppressed and any replacement is generated from eligible inputs through the normal command path. Deleting a derived view alone does not delete its underlying authorized sources unless the request selects them.

Retraction is not evidence for the opposite proposition. Content pruning alone can preserve a policy-permitted assertion, but its explanation explicitly reports that its source is no longer inspectable. An explicit forget request cannot be reinterpreted as content pruning to retain the same forbidden information.

**Alternative rejected:** recursively delete every reachable conclusion without inspecting proof alternatives. That destroys conclusions still supported by independent evidence and can make a source-specific request overbroad.

### 4. Managed-store cleanup has accountable boundaries

Every component that persists source or derived payload registers its storage role and purge/rebuild operation. The initial inventory includes immutable blobs, record payloads, working files managed by the workspace, transaction staging, temporary exports, and SQLite payload-bearing storage. Later adapters add indexes, embedding stores, and caches before they can persist memory content. Cleanup must account for retained database pages or WAL content through an appropriate verified maintenance strategy; deleting a logical row is insufficient evidence of payload removal.

Content-addressed blobs may be shared. The plan counts live permitted references and determines whether removing the bytes is possible without affecting untargeted data. If an untargeted authorized record still needs the bytes, the operation can complete source-specific logical withdrawal while reporting that shared bytes remain; it must not report physical erasure. A broader content-erasure request requires sufficient authority and a correspondingly expanded plan, not an implicit scope escalation. Reports use safe counts/statuses rather than revealing inaccessible owners or content.

Physical completion means that the documented application-managed locations have passed their cleanup verification. It does not mean forensic media erasure. Accessible managed backups or replicas participate in the inventory; inaccessible or externally controlled copies are reported as unavailable or outside managed scope. The outcome states the requested scope and known limitations, including unresolved stores, without silently collapsing those states into success.

**Alternative rejected:** claim deletion once a tombstone is visible or the primary file is unlinked. Both can leave retrievable bytes elsewhere.

### 5. Suppression survives replay, rebuild, and supported restore

The retained suppression ledger contains the minimum necessary protected identity, operation, generation, and digest information needed to block resurrection; it does not store forgotten text or quotations. New imports, index rebuilds, source replays, consolidation, and stale job commits consult it before accepting a previously forgotten source or derivative. Identity matching and content matching follow the request's selector semantics rather than treating every equal-content document as one entity.

Application-supported restoration overlays the current retention ledger onto restored historical data before any restored content becomes queryable. A restoration that cannot obtain a required current suppression state refuses publication and reports the missing prerequisite. Restoring the entire operating environment, including an old suppression ledger, outside the application is outside this guarantee and is disclosed as a limitation; the application does not claim knowledge it no longer possesses.

**Alternative rejected:** keep a tombstone only in the current projection. Rebuilding that projection from an older canonical snapshot would resurrect the source.

### 6. Cleanup jobs are idempotent and resumable

A retention job records barrier state and per-location cleanup state, last attempt, bounded error details, and verification outcome. A crash resumes from the durable plan. Repeating a successful purge is harmless, and retrying the same command key returns the same operation identity. A failed or cancelled cleanup leaves the eligibility barrier in force; lifting suppression is a separate, explicitly authorized policy decision and cannot silently restore erased payloads.

The API reports logical withdrawal, managed cleanup, unresolved shared bytes, and external-copy limitations separately. Errors and audit records contain operation identifiers and safe diagnostic codes rather than deleted payloads. Any metadata retained for audit or replay suppression is specified by policy and appears in the impact plan.

### 7. Assess reusable retention contracts before implementing an overlapping kernel

Review the relevant `memory-ir` policy, retention, and store contracts and the schema/content-identity cores under the [repository reuse assessment](../../../../docs/reuse.md). Compare their effects/planning boundary, lifecycle semantics, identifier representation, and license status with the Mneme barrier and cleanup requirements. Record whether reuse, an adapter, or an independent implementation is appropriate. This proposal makes no import, source-copying, licensing, or compatibility claim; application persistence and adapters remain Mneme responsibilities unless a later decision changes that boundary.

## Risks / Trade-offs

- Dependency completeness is a correctness obligation. A component that omits source ancestry can hide a semantic copy; new storage adapters must register both provenance and cleanup behavior before use.
- An immediate barrier can make an older pinned snapshot partially unavailable. The query envelope must report affected coverage and cannot label filtered historical results as a complete historical reconstruction.
- Source pruning preserves useful compact memory only under a declared policy, and reduces future inspectability. Explanations must retain that distinction.
- Shared payloads and unknown external copies can prevent a full physical-erasure result. Clear partial outcomes are preferable to either unsafe over-deletion or false completion.
- Minimal suppression metadata still reveals some information about prior identities or digests. Restrict its access and retention separately; removing all such state sacrifices replay protection.
- SQLite and filesystem cleanup methods depend on the eventual storage configuration. Verification must state what application-level guarantee was established, without assuming a media-level guarantee.

## Migration Plan

1. Define operation kinds, selectors, plan/results, eligibility generations, suppression records, and minimal audit fields using typed records.
2. Land transactional barrier enforcement on the initial direct-read path and normal commit path before adding asynchronous cleanup.
3. Add source/record dependency planning and managed blob/file/SQLite cleanup with durable per-store progress and restart recovery.
4. Require each later projection, recall, consolidation, and export component to implement registration, invalidation, purge, and generation checks before enabling persistence there.
5. Add supported import/replay/rebuild/restore filtering and fixtures for old snapshots and stale workers.
6. Validate the entire forget lifecycle, including failures and scope boundaries, before presenting physical deletion as complete in any interface.
