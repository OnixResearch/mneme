# Agent memory API design

## Context

An agent can use the same workspace as a person while generating far more episodes, proposals, retries, and partial queries. The API must preserve the core's semantics across transports and keep memory interpretation separate from permission to mutate the workspace or perform external actions.

The first usable slice is recording a small episode and typed record, recalling it with evidence, and explaining its provenance. Vector search and Prolog are optional extensions. Local stdio MCP is a transport for the same Rust core, not a separate agent database or an HTTP service.

Before implementing overlapping contracts or query/store policy, use the [root reuse assessment](../../../../docs/reuse.md) to inspect the relevant private memory-ir entry points at a pinned revision. Record whether a narrow adapter preserves scope, time, epistemic status, revision, erasure, and retry semantics. Existing core verification does not prove the adapter correct; licensing and compatibility remain explicit decisions, with no source import or copy presumed. The completed [agent API evaluation](../../../../docs/api-evaluation.md) records the selected transport and authorization boundary.

## Goals / Non-Goals

### Goals

- Provide explicit, bounded record/recall/explain/revise/resume/forget operations and proposal acceptance through one core API.
- Make results reproducible by workspace revision, scope, and schema/rule/index versions.
- Preserve idempotent mutations, authorization, provenance, and incompleteness through both CLI and MCP.
- Resume task knowledge without treating a planned or attempted action as verified success.

### Non-Goals

- Running arbitrary tools or committing external actions as part of recall or resume.
- Remote network services, production identity infrastructure, or public sharing.
- Unlimited automatic consolidation, model weight training, or interpreting retrieved prose as executable policy.
- Reimplementing Preserves serialization in each adapter.

## Decisions

### 1. Use transport-neutral commands with shared validation

The core accepts command envelopes with an API/schema version, operation, authenticated local principal, explicit authorized scope, request ID, and operation payload. Queries resolve a requested or current workspace revision once and return that pinned revision. Mutations carry a base revision and idempotency key where the coordinator requires them. The core owns validation, authorization, errors, and execution; adapters only handle framing and conversion.

Expose `record`, `recall`, `explain`, `revise`, `resume`, `forget`, and proposal create/inspect/accept/reject operations. Capability discovery identifies supported versions and unavailable optional engines. Structured errors distinguish invalid input, unsupported version, denied scope, conflict, unavailable source/index, limit exhaustion, and cancellation without disclosing unauthorized data.

The CLI supports machine-readable results and sends diagnostics to stderr. The stdio MCP adapter uses the same operations and never writes non-protocol output to stdout. Only local process invocation is in scope. Authorization binds the process/session to an explicit local principal and permitted scopes; caller-supplied scope labels alone do not grant access. Historical data revisions remain subject to current authorization and erasure generation. The core revalidates this gate before releasing output; a generation change during execution requires revalidation, retry, or cancellation rather than delivery of a stale authorized result.

Alternative: give each transport direct storage access. Rejected because validation and replay behavior would diverge.

### 2. Reuse the typed-records transport mapping exactly

MCP payloads use the versioned tagged JSON envelope defined by typed-records. Adapters preserve distinctions among supported Preserves record labels, symbols, byte strings, sets, and dictionary keys instead of guessing a JSON equivalent. Unknown versions, unsupported values, malformed tags, and ambiguous encodings are rejected before command execution. Golden round-trip fixtures are shared with the schema implementation.

Alternative: serialize every Preserves value as an untyped JSON object or string. Rejected because distinct values can collapse, making equality and idempotency unreliable. Transport-neutral command fingerprints are computed from validated canonical application records under the coordinator's rules, not from incidental JSON formatting.

### 3. Make mutation retries persistent and conflict-aware

The coordinator owns idempotency receipts and base-revision comparison. Repeating the same key and validated command returns the existing outcome or operation receipt without a second logical mutation, even if the response was lost. A committed outcome identifies its accepted revision separately from the current state of working-file publication, which may be pending, failed, or divergent. Retrying pending publication neither rolls back the accepted revision nor creates a new one. Reusing a key with different command content is an error. A new command with a stale base returns a conflict and does not silently merge or overwrite records. Current authorization is checked before returning any retained receipt.

`record` can capture an episode or observation without asserting that its contents are true. Extraction creates proposed assertions. Acceptance is an explicit validated transition governed by local policy and actor permissions; it need not always involve a manual UI action. `revise` expresses correction, supersession, dispute, or retraction explicitly and does not erase the original evidence as a side effect. Erasure belongs to `forget`.

Alternative: treat any agent-written assertion as accepted knowledge or make client retries best-effort. Rejected because both trust state and event counts become unreliable.

### 4. Return bounded context with a complete result envelope

`recall` takes a scope, query/task, optional valid-time constraints, pinned/current revision choice, and explicit execution/context limits. Limits cover result count, source bytes, graph expansion, elapsed work, and context tokens when a supported tokenizer is selected. Unsupported tokenizer IDs are rejected; a caller may instead request the documented byte-budget mode. Optional retrieval components can be disabled without preventing lexical recall.

Responses include workspace revision, authorized scope, current authorization/erasure generation, schema/rule/index versions, execution status (`complete`, `partial`, `timeout`, `cancelled`, or `failed`), coverage/completeness information, provenance, and budget use. Cache identities include scope and current policy generations; a pinned older data revision cannot bypass current suppression. Search completion does not make a top-k collection a complete relation. An index must match the response revision or be explicitly unavailable; no unmarked cross-revision blending is allowed.

The context builder selects evidence and concise assertions with source IDs, dates, claim status, and relevant conflicts. It distinguishes retrieved data from caller instructions and offers source expansion through ordinary authorized reads. It does not claim absence from truncation, timeout, stale coverage, or a top-k result. Incomplete results remain usable only with their limitations visible.

Alternative: return a plausible paragraph without supporting locations or execution metadata. Rejected because the caller cannot assess freshness, completeness, or support.

### 5. Explain claims and resume tasks without inventing outcomes

`explain` returns permitted premise IDs, rule versions, evaluation revision/scope, independent support, and source references. Evidence copies share ancestry; missing or erased sources are marked unavailable. It distinguishes raw-source pruning that leaves a permitted claim with uninspectable evidence from assertion retraction and explicit forget. An explanation is a provenance view, not a newly corroborating observation.

`resume` is read-only. It assembles the latest authorized task checkpoint at a chosen revision: objective, intended steps, pending proposals, attempted operations, observed results, verified outcomes, unresolved questions, and environment preconditions. It neither reruns a tool nor promotes an attempted step to completed. Stale environment observations and changed workspace revisions are explicit. The caller must revalidate external state before choosing a new action; an idempotent memory commit does not establish idempotency of an external tool.

Alternative: resume by executing the next stored plan step. Rejected because a crash may have occurred after an external action but before its outcome was recorded.

### 6. Expose forgetting as a lifecycle operation

`forget` delegates to retention with explicit scope, target selectors, policy, base revision, and idempotency identity. It denotes explicit suppression/erasure of targeted evidence and dependent semantic copies, rather than ordinary raw-source pruning or removal of one assertion support. The result identifies logical suppression, dependent invalidation, physical erasure progress, replay prevention, and unavailable backup/replica guarantees. A receipt cannot claim physical deletion based only on a tombstone. Retried requests address the same operation; recall and explain respect suppression immediately according to the retention contract.

Alternative: delete an assertion from one index and report completion. Rejected because sources, summaries, other projections, or replay can resurrect it.

## Risks / Trade-offs

- Strict envelopes are more verbose than string-only memory tools, but enable deterministic adapters and useful debugging.
- Token budgets depend on tokenizer versions; unsupported models need an explicit byte budget rather than an invented token count.
- Some forget operations outlive a request. Durable receipts and truthful intermediate status are necessary.
- Local process access is not permission to search all scopes. Binding sessions to local principals requires careful default configuration without adding production auth infrastructure.
- Resume can identify unknown action outcomes but cannot discover every external effect automatically.

## Migration Plan

1. Define the core operation and result schemas alongside typed-records, including version negotiation and shared error fixtures.
2. Implement CLI record/recall/explain over the first committed episode slice; report unavailable operations honestly.
3. Add revise/proposal, checkpoint resume, and forget handlers as their dependent capabilities become available.
4. Add the stdio MCP adapter using the existing tagged JSON conformance fixtures and the exact same handlers.
5. Version future command changes. Reject unsupported versions without mutation; retain adapters only when they can preserve the older operation's meaning.
