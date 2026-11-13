# Reuse assessment

Status: headless-engine extraction reviewed 2026-11-13; external candidate
assessments below retain their earlier review dates. Mneme is the application
and integration repository; its own headless backend is extracted into private
[OnixResearch/mneme-core](https://github.com/OnixResearch/mneme-core).

## Adopted Mneme engine boundary

The engine is extracted from Mneme at
`b77325d65aa2904f45234d1d9029081988a9b981`, not copied from any third-party
application. It owns the eleven backend crates, their tests and kernel proofs;
Mneme retains desktop, CLI and application evaluation. The extraction preserves
75 relevant commits and initially matched all 128 crate/proof files byte for
byte. Cargo and Nix consume an exact engine revision, and the application
completion workflow retains upstream verification and its own acceptance.

This is reuse of Mneme's existing implementation, not evidence that the
separate memory-ir or other candidate cores below became compatible or linked.
Private publication does not add a license grant absent from the source.

## Existing OnixResearch memory cores

The existing private [memory-ir](https://github.com/OnixResearch/memory-ir)
repository describes a source extraction of typed memory cores and shells. Its
contracts, query and store entry points explicitly keep encoding, hashing,
persistence, clocks, indexes and protected effects in caller-owned shells:

- [Contracts entry point](https://github.com/OnixResearch/memory-ir/blob/main/rust/memory-ir-contracts-core/src/lib.rs)
- [Query entry point](https://github.com/OnixResearch/memory-ir/blob/main/rust/memory-ir-query-core/src/lib.rs)
- [Store entry point](https://github.com/OnixResearch/memory-ir/blob/main/rust/memory-ir-store-core/src/lib.rs)
- [Repository roles and provenance](https://github.com/OnixResearch/memory-ir/blob/main/README.md)
- [Core contribution and verification contract](https://github.com/OnixResearch/memory-ir/blob/main/AGENTS.md)

Those boundaries are promising for Mneme's deterministic core and imperative
shell. Reading exports and repository documentation does not establish that their
complete semantics match the new requirements. No compatibility pilot or core
test run has been performed as part of this repository's work.

| Existing component | Candidate use | Mneme implementation assessed |
| --- | --- | --- |
| `memory-ir-contracts-core` | Artifact envelopes, epistemic states and temporal contracts | Preserves schema, source spans, document bindings, transport mapping |
| `memory-ir-planner-core` | Dependency invalidation planning | Map document/rule/index dependencies and independent evidence supports |
| `memory-ir-policy-core` | Conflict and reopening policy | Define human/agent promotion and dispute behavior in the workspace |
| `memory-ir-store-core` | Transition, replay, rollback and recovery decisions | SQLite transactions, blob publication, crash recovery effects and receipts |
| `memory-ir-query-core` | Epoch-bound query, paging, recall and accelerator checks | Datalog/search adapters, current access/erasure barriers, context assembly |
| `memory-ir-image-core` | Task-memory linker and derived views | User-visible checkpoints and resumable agent context |
| `memory-ir-core` | Relevant admission, retention, coordination and summary policies | Select narrow compatible modules instead of importing unrelated campaign behavior |
| `memory-ir-derived-state-eval` | Synthetic fixture/witness and maintenance evaluation patterns | Mneme-specific source, workspace, UI/API and task-completion suites |

This table summarizes repository-stated roles and proposed reuse, not a claim
that a crate already satisfies a Mneme scenario. The source is private, has
source/provenance and licensing boundaries, and is not described as release
approved. Existing verification receipts remain bound to their original source
and tooling; an adapter or changed source needs its own evidence.

The [Datalog engine evaluation](datalog-evaluation.md) reviewed
`memory-ir-query-core` at its AGPL-3.0-only boundary. Its epoch, authority,
continuation and completeness principles informed `mneme-datalog`'s context and
result types, but no source is imported or linked. The selected profile is a
narrow native Rust rule evaluator; Cozo was exercised as a comparison engine and
is not a dependency.

The [recall evaluation](recall-evaluation.md) makes the same boundary explicit
for retrieval: memory-ir query plans contribute principles for epoch-bound
context, authority and cache identity, not lexical/vector ranking or fusion.
`mneme-recall` implements its own retrieval contract and token-trigram projection;
no memory-ir source is imported or linked.

The [agent API evaluation](api-evaluation.md) applies the boundary to transports:
the local command/result schemas, session allowlist, coordinator idempotency, and
CLI/MCP dispatch are implemented here. Memory-ir contributes no source or
compatible protocol claim.

## Identity and schema cores

[schema-identity-core](https://github.com/OnixResearch/schema-identity-core)
describes explicit schema lineage, stable member identities, aliases and
compatibility decisions. Its documented consumer boundary leaves decoding,
authorization, persistence, time, migration execution and semantic interpretation
to the application. It references
[content-identity-core](https://github.com/OnixResearch/content-identity-core)
for content identity framing.

Evaluate these before inventing a new identity protocol. The compatibility study
must distinguish stable entity identity, source-content identity, schema identity
and workspace revision. A matching digest does not establish access permission,
semantic equivalence or successful migration. See the
[schema core README](https://github.com/OnixResearch/schema-identity-core/blob/main/README.md).

## Compatibility pilot

Before implementing overlapping policy:

1. Pin the candidate source revision and inspect its exported types, tests,
   dependency closure and applicable source terms.
2. Map a small synthetic episode, assertion, source revision and independent
   derivation into the candidate contracts without losing scope, time or status.
3. Exercise stale revisions, incomplete enumeration, conflict, expiry, retraction,
   explicit forget and recovery. Include disagreement cases, not only happy paths.
4. Record whether to reuse directly, use a narrow adapter, propose a shared-core
   extension, or implement an application-specific policy. State unsupported
   semantics explicitly.
5. Run the selected core's own required checks and the Mneme conformance fixtures
   at the exact selected revision. A successful build alone is not compatibility.

This is an implementation task, not a reason to delay the requested new
repository or its specifications. The current implementation copies no upstream
source.

## Flowstone and Humanist

Both projects inform the design, but they solve different portions of the
workspace. A new integration boundary is preferable to assuming either is the
complete agent-memory substrate.

| Project | Useful reference | Observed limitations relevant to Mneme |
| --- | --- | --- |
| [Flowstone](https://github.com/lawless-m/Flowstone/tree/e9ee1ca6d83b8b9aa21fbbffd9b0270ffb2783c3) | Rust/Cozo note and link queries, YAML graph extraction, browser editing | Paths act as identity; watcher rebuilds do not establish transactional incremental maintenance; packaging includes a sibling Cozo fork |
| [Humanist](https://github.com/mat-mgm/humanist/tree/2b4422f472a7e181d0825a459dd1f52241eb2969) | Stable entities, traits, attachments, Tauri/React UI and Prolog-backed relationships | Embedded Scryer has its own engine semantics; observed synchronization/derived-edge model does not establish complete support tracking or bounded query execution |

Flowstone source reviewed includes
[database setup](https://github.com/lawless-m/Flowstone/blob/e9ee1ca6d83b8b9aa21fbbffd9b0270ffb2783c3/flowstone-core/src/db.rs)
and the
[watcher](https://github.com/lawless-m/Flowstone/blob/e9ee1ca6d83b8b9aa21fbbffd9b0270ffb2783c3/src/watcher.rs).
Humanist source reviewed includes
[models](https://github.com/mat-mgm/humanist/blob/2b4422f472a7e181d0825a459dd1f52241eb2969/core_engine/src/models.rs),
[engine](https://github.com/mat-mgm/humanist/blob/2b4422f472a7e181d0825a459dd1f52241eb2969/prolog_engine/src/lib.rs)
and
[synchronizer](https://github.com/mat-mgm/humanist/blob/2b4422f472a7e181d0825a459dd1f52241eb2969/prolog_engine/src/synchronizer.rs).

These are source observations at the listed revisions, not runtime certification.
Mneme has not forked either codebase. If adapters or source reuse are later chosen,
record the exact component boundaries and licenses; neither project's whole stack
should be characterized from a single root license file.

## Lion

[Lion](https://github.com/andrueandersoncs/lion) is a reference for Datalog
semantics and structured rule/query authoring. Its Fold Map editor is a
reference for a source-preserving program workbench. The
[candidate assessment](lion-evaluation.md) records the inspected source revision,
published package probes, provenance and recursion limits, and a bounded pilot.

The Rust implementation requirement excludes a Lion JavaScript runtime sidecar.
A native Rust rule profile may reuse ideas and test cases after source and license
review; a Rust engine can also satisfy the same application contract. Mneme owns
canonical records, source identity, evidence, scope and retention. Lion's program
graph is a separate rule-authoring reference, not the memory entity graph.
No Lion dependency, fork or adapter implementation is included here.

## Rats UI foundation

The user selected [brittonr/rats](https://github.com/brittonr/rats) for the UI.
Use Ratcore and the native `iced-widgets` library from the pinned source in the
[Rats integration contract](rats-integration.md). Mneme owns canonical state,
IDs, revisions, scope, drafts and effects; Rats projects supplied snapshots and
returns typed intents for Mneme to revalidate. Do not create a second canonical
store or assume the showcase implements the document workspace.

## Reuse principles

Keep the domain core deterministic and pass time, identity, authority and other
external facts explicitly. Keep filesystem, database, process and model calls in
adapters. An approved plan is not proof that an effect occurred. Expose observed
outcomes separately from proposals and expected effects.

Prefer one owner for each policy. If a reusable core owns eligibility or conflict
resolution, Mneme's adapters should translate and enforce that result rather than
quietly implementing a second competing policy. Preserve a conformance boundary
so replacing an engine does not change the user-visible memory contract.

## Consolidation reuse assessment (2026-11-11)

Reviewed the local `OnixResearch/memory-ir` checkout at commit
`5c1ee96c47aa574a4375af07ce91d59aa7d8b70c`, specifically
`rust/memory-ir-core/src/coordinator/vocabulary.rs`,
`rust/memory-ir-core/src/patch/data/schema.rs`,
`rust/memory-ir-query-core/src/query/{model,planning}.rs`, and the
`memory-ir-shell/tests/summary_zoom` admission tests. This is a semantic
assessment, not an import or compatibility claim. The repository records
`AGPL-3.0-only` source and a pending third-party boundary; Mneme has no adopted
AGPL dependency decision, and no source was copied or linked.

| Consolidation concern | memory-ir observation | Mneme gap / decision |
| --- | --- | --- |
| Context | Query requests bind an immutable epoch, explicit authority facts, scope/sensitivity filters, and caller-supplied time. | Mneme additionally binds workspace revision, eligibility generation, import candidates, and current scope visibility. Implement these in `mneme-consolidation` over `Workspace`/`MemoryView`; do not reuse memory-ir identities as Mneme record IDs. |
| Completeness | `Bounds`, `Continuation`, and `RecallProposal` support bounded pages and only narrowing an authorized request; they do not declare a complete source extent for a consolidation job. | Mneme must preserve recall status/coverage/omissions and an explicit reviewed extent. Top-k, timeout, or cancellation can never justify absence or cleanup. |
| Summary | `memory-ir-shell` `summary_zoom` tests admission/denial and lineage of a summary, not generation of durable summaries. | Mneme owns typed summary proposals whose claims carry exact source revision/span support, separate from quoted source material and subject to explicit acceptance. |
| Proposal | `ProposalDraft` carries model/compiler/policy identities, parent epoch, frozen input notes, and operation drafts. | Mneme proposals must additionally encode target record/revision, source and derivation premises, candidate text/fields, semantic-support review, disposition, and idempotency. Model/policy identities remain metadata, never correctness evidence. |
| Licensing | `AGPL-3.0-only`, private source, pending third-party boundary. | Build an independent Rust implementation under Mneme's own types and tests. Revisit a narrow adapter only after an explicit license and compatibility decision plus a pinned pilot. |

Decision: independent implementation, using memory-ir only as a design
cross-check for epoch/authority, bounded query, and proposal-versus-admission
separation. No memory-ir source is imported, copied, or declared compatible.

## Prolog reasoning reuse assessment (2026-11-11)

Reviewed the local `OnixResearch/memory-ir` checkout at
`5c1ee96c47aa574a4375af07ce91d59aa7d8b70c`, especially
`rust/memory-ir-planner-core/src/lib.rs` and `planning.rs`,
`rust/memory-ir-query-core/src/query/{model,planning}.rs`,
`rust/memory-ir-policy-core/src/lib.rs`, and the proposal/admission types under
`rust/memory-ir-core/src`. This is an obligations mapping, not a source import or
compatibility claim. The repository is private `AGPL-3.0-only` with a pending
third-party boundary; Mneme has no adopted AGPL dependency decision.

| Prolog obligation | memory-ir observation | Mneme implementation boundary |
| --- | --- | --- |
| Immutable pinned context | Query requests bind an epoch, authority facts, filters, bounds, and explicit time; planner inputs are caller-supplied graph identities. | Resolve one workspace revision, scope, rule/schema version, eligibility generation, and selected Datalog build before constructing a disposable Prolog image. Mixed revisions are rejected. |
| Restriction and effects | Planner is a pure dry-run invalidation closure; policy plans transitions without execution. Neither supplies a bounded Prolog engine, rule allowlist, finite-term codec, or worker reset. | Implement a new isolated profile with validated goals/rules, finite terms, no file/process/network/dynamic mutation, and no engine dependence from baseline memory. |
| Completeness | Query `Bounds`/`Continuation` distinguish pages; `RecallProposal` may only narrow an authorized request. | Carry Prolog status, search exhaustiveness, coverage, consumed limits, and remaining-unknown results separately. A timeout or solution cap cannot prove absence. |
| Negative reasoning | memory-ir query/planner types do not provide closed-world negation or a negative-result certificate. | Keep negation disabled unless complete declared inputs and completed subgoal search are demonstrated; otherwise fail explicitly. |
| Evidence and proposals | Proposal drafts carry model/compiler/policy identities, parent epoch, inputs, and operations, but are not Prolog proof certificates or action plans. | Define Mneme-owned conditional proofs naming canonical premises, Datalog derivations, assumptions, rule versions, temporal context, revision/scope, and source availability. Plans/fact changes remain proposals through the normal command path. |
| Cross-engine boundary | Planner/query cores are pure and caller-driven; no engine callback protocol is assumed. | Prolog consumes only preloaded immutable facts and selected Datalog results. No Datalog callback, automatic acceptance, or output reinsertion during search. |

Decision: independent implementation after engine conformance; use memory-ir only
as a design cross-check for epoch/authority, bounded completeness, dry-run
planning, and proposal-versus-execution separation. No engine is selected, no
source is imported or copied, and the capability remains disabled until a profile
passes conformance.
