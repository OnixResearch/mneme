# Context

No runtime implementation exists. The canonical workspace is a committed manifest plus retained content and typed record revisions. The Datalog adapter consumes that state; it does not make its own database authoritative. Queries must distinguish an assertion's recorded status from the truth of its subject and must preserve the conditions under which an inference follows.

The first runtime slice needs exact positive queries and explainable joins. Recursive reachability, aggregation, negation, and more efficient maintenance can follow as their contracts are verified. Cozo is a Rust engine candidate and Lion is a semantics reference for a possible native profile; no engine dependency is adopted. Cozo's official [documentation](https://docs.cozodb.org/en/latest/) and [repository](https://github.com/cozodb/cozo), plus the source-grounded [Lion assessment](../../../../docs/lion-evaluation.md), are implementation references; the application contract below determines eligibility.

# Goals / Non-Goals

## Goals

- Evaluate every request against one authorized, identifiable committed snapshot.
- Make coverage, bounds, and support visible to callers.
- Publish only coherent projection builds and remove unsupported results after changes.
- Keep rules portable at the application boundary and make the first implementation small enough to verify by full recomputation.

## Non-Goals

- A second source of truth, a general unbounded query console, or a promise of universal Datalog termination.
- Incremental maintenance in the first implementation, automatic acceptance of inferred claims, or an exhaustive enumeration of every recursive proof path.
- Prolog callbacks, a fixed point spanning engines, or executing rule text discovered during retrieval.

# Decisions

## 0. Assess reuse before implementing kernel policy

Follow the [repository reuse boundaries](../../../../docs/reuse.md) and assess the existing [OnixResearch/memory-ir](https://github.com/OnixResearch/memory-ir) query, policy, and image contracts before implementing overlapping behavior. Record revision/epoch mapping, completeness witnesses, semantic mismatches, and licensing constraints. No import, source copying, license grant, or compatibility is assumed; the assessment precedes adapter policy implementation. The completed [engine evaluation](../../../../docs/datalog-evaluation.md) selects the native profile and records Cozo as an unadopted comparison candidate.

## 1. Pin the evaluation context before reading facts

The context includes `workspace_revision`, authorized scope, `schema_version`, `rule_bundle_version`, `projection_build_id`, and the current authorization/retention barrier identifiers. The scope covers the explicit project, user, agent, and task dimensions applicable to the request. Authorization occurs before loading source relations. A cache key includes the entire context plus normalized query and query options.

An explicit historical request still observes current access and forget restrictions. A retained old manifest is not permission to expose explicitly forgotten content. The input extent is the declared eligible corpus; an unresolved missing required record makes its coverage incomplete. Source-byte availability is separate: policy may prune bytes while retaining an eligible assertion and provenance envelope, which can remain in the relation with its evidence unavailable for inspection.

Alternative: filtering unauthorized rows after inference is rejected because paths, counts, and negative answers could already depend on excluded information.

## 2. Separate execution status, coverage, and freshness

The shared response concept is:

- Execution status: `complete`, `partial`, `timeout`, `cancelled`, or `failed`, with reason codes and consumed limits.
- Requested and served revision, scope, rule/schema/build versions, and current barrier identifiers.
- Relation coverage: which source extent and predicates are complete, incomplete, or unknown at that context, with reasons.
- Result exhaustiveness and any result truncation, independently of execution status.
- Positive rows, each with conditional derivation metadata or a clear unsupported-explanation status.

`complete` means the contracted evaluation finished. It does not assert that the real world is fully known. A `complete` query over an explicitly incomplete relation can yield positive matches but cannot justify a negative conclusion about that relation.

If the requested projection is unavailable, the adapter may build it within budget or fail explicitly. Serving an older build requires an explicit caller option and reports its actual revision; no row can be labeled with the requested revision when evaluated at another one. All rows in one evaluation share a served context.

## 3. Validate a deliberately restricted rule profile

Rule bundles declare input/output predicates, schema compatibility, dependency order, permitted built-ins, and predicates requiring completeness. Registration rejects unsafe variable use, unsupported constructs, side effects, and non-stratified negation. Numeric or term-generating extensions are admitted only through a versioned profile with runtime limits; syntax alone is not treated as a termination proof.

The first profile may support only positive finite relations and bounded recursion. Negation and aggregation are enabled only after their conformance scenarios pass. Engine-specific syntax stays inside the adapter and is never inferred from arbitrary document content.

Alternative: expose an engine's unrestricted scripting language. Rejected because its side effects, termination behavior, and result semantics would become accidental application guarantees.

## 4. Treat completeness as a barrier for negation and aggregation

A relation is complete only after every eligible record in its declared source extent has been projected and all required lower-stratum derivations have completed for the exact context. This is a closed-world declaration about that extent, not a claim about facts outside it.

Negation and absence-sensitive aggregates require this barrier. A top-k candidate set, timed-out subquery, unresolved required input, or partially built relation cannot satisfy it. Eligibility exclusions must be applied before declaring the extent complete; an omitted eligible record cannot be hidden as an exclusion. If coverage is insufficient, the query reports an unknown/incomplete outcome rather than a negative-derived row or a zero count represented as exhaustive.

## 5. Build privately, then publish one coherent projection

Initially, rebuild in a private engine instance from the full eligible snapshot. Validate counts, dependency completion, and build metadata, then publish the build pointer through the coordinator. Recheck authorization and retention barriers immediately before publication. A failed build leaves the last valid build identifiable but does not relabel it as current.

Source, schema, rule, scope, and eligibility changes invalidate affected builds. Full recomputation is the correctness baseline and the fallback for deletions; incremental maintenance can replace it only after equivalent behavior is demonstrated.

## 6. Bound execution and qualify every partial answer

Requests have wall-clock, result-count, memory, and relevant recursion/work limits. Cancellation must interrupt or isolate the engine sufficiently to preserve the host. A successful empty result requires normal completion under the declared coverage.

The initial adapter discards incomplete results for negating and aggregate queries. It may return previously verified positive rows from monotone evaluation only if the engine can establish their soundness at the pinned context. Otherwise it returns no rows with the failure status. Partial rows are never published as a complete materialization.

## 7. Preserve conditional support without promising infinite explanations

Each recorded derivation names the rule and version, every premise record or derivation ID used in that derivation, the evaluated revision/scope, and any temporal parameters. The explanation describes a conclusion conditional on those premises and rules. It does not promote an accepted assertion to verified real-world truth.

Distinct support sets are not collapsed into one source. Shared ancestry is deduplicated so copied summaries do not appear as independent corroboration. Recursive explanations use finite, cycle-aware references to derivations. If an explanation budget prevents a complete support certificate, the response marks that limitation and does not persist the result as a fully supported assertion. Completeness of all possible alternative proofs is separate from completeness of the premises for each supplied proof.

On assertion retraction, recomputation determines whether alternative eligible support still derives the result. Removing one support does not justify deleting an independently supported result, and retaining one obsolete proof does not justify retaining an unsupported result. Source-content pruning alone does not retract a permitted claim envelope: explanations retain the source revision and mark unavailable bytes without reconstructing a quote. Explicit forget suppresses the targeted evidence and semantic copies according to the retention policy, including in in-flight builds and cached explanations.

## 8. Keep the engine boundary one way

The projection reads canonical records and its own allowed Datalog dependencies. It cannot call Prolog, use transient Prolog solutions as input facts, or write conclusions directly into canonical records. Optional Prolog consumers receive immutable selected results. An explicitly accepted proposal can enter a later canonical revision through the ordinary command API; that action is not an automatic recursive feedback channel or an implicit rule registration.

## 9. Apply Lion findings to a Rust adapter profile

Lion's JSON program representation is a reference for agent-generated and visually inspected rules. The product must be implemented in Rust; do not add its JavaScript evaluator as a sidecar. Evaluate Rust-compatible engines or a small native profile using the same conformance fixtures. Load only an authorized pinned projection, validate a restricted rule profile, map supported Preserves values explicitly, and enforce host-level execution/output limits. A native syntax inspired by Lion must distinguish data from programs and must not expose ambient host effects.

The pilot must distinguish one returned `why` proof from all independent supports, and semi-naive computation within a full rebuild from maintenance across mutations. Include the observed computed-body recursion case, completeness-gated negation, retraction with surviving support, and current erasure barriers. Select or exclude the candidate from measured conformance; a documentation guarantee or successful sample query is insufficient. Fold Map may inform a later rule-authoring surface, while its program node identities do not become memory entity IDs.

# Risks / Trade-offs

- Full recomputation favors understandable deletion semantics over update latency. Measure build sizes before adding incremental complexity.
- Complete provenance can be large. Bound explanations independently from query evaluation and never hide the resulting limitation.
- Closed-world declarations can be too broad. Review source extents as part of rule registration; scope-local absence must retain its scope in every consumer.
- Candidate engines may not support interruption, term limits, or provenance extraction adequately. Failure of a conformance gate means reducing the profile or choosing another adapter.
- Retention and authorization can race with long-running builds. A final barrier check and invalidation of in-flight responses are required, not cache eviction alone.
- Cross-spec contract: retrieval and agent APIs must preserve execution, coverage, and freshness independently; the evidence model must distinguish incomplete proof enumeration from an incomplete individual proof.

# Migration Plan

There is no existing runtime data to migrate. Implement positive snapshot projection and its conformance fixtures first. Add bounded recursion, then guarded negation/aggregation only after their gates pass. Version every build/profile; incompatible changes discard derived storage and rebuild from retained committed sources. Rollback selects a previously supported adapter/profile and rebuilds rather than migrating derived rows into canonical truth.
