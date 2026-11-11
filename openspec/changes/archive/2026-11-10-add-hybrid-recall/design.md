# Context

No runtime implementation exists. Recall is a selection operation over an authorized memory corpus, not a complete account of all knowledge. A relevant source may be reachable by exact ID, wording, a relationship, or approximate meaning. The first milestone must work with lexical search and raw episodes so embeddings do not become a dependency for recording and using memory.

Useful first-party references are [Graphiti](https://github.com/getzep/graphiti) for combining graph, keyword, and embedding candidates, and [Letta MemFS](https://docs.letta.com/concepts/memfs) for separating durable files from the small active context. These inform candidate designs; no performance or compatibility claim is imported into Mneme.

# Goals / Non-Goals

## Goals

- Retrieve authorized evidence with exact source and revision references.
- Support structured, lexical, and optional vector candidates under one explicit budget.
- Make degradation, incomplete index coverage, truncation, and stale serving inspectable.
- Preserve uncertainty, claim status, source ancestry, and historical context when packing results.

## Non-Goals

- Exhaustive factual reasoning from ranked search, automatic fact acceptance, or proof that an unreturned fact is false.
- Mandatory embeddings, an initial remote search service, an autonomous consolidation scheduler, or execution of retrieved content.
- A promise that one fixed hybrid ranking formula is best across all tasks.

# Decisions

## 0. Assess reuse before implementing retrieval policy

Follow the [repository reuse boundaries](../../../../docs/reuse.md) and compare the existing [OnixResearch/memory-ir](https://github.com/OnixResearch/memory-ir) recall/planner/policy contracts before implementing overlapping policy. Record revision/epoch mapping, completeness witnesses, ranking and context-budget boundaries, semantic differences, and licensing restrictions. No imports, copied source, compatibility, or license grants are assumed. The completed [recall evaluation](../../../../docs/recall-evaluation.md) records the selected profile and the memory-ir boundary.

## 1. Use the common pinned-context contract

A recall request carries a query, authorized scope, requested workspace revision, temporal intent, candidate-mode options, and budgets. The planner resolves one served revision before collecting candidates. Each participating index declares its source revision, schema/projection version, tokenizer or embedding model version where relevant, and coverage extent. Authorization and retention barrier identifiers are included in cache and result identities.

Candidates from different revisions are not silently fused. The planner either builds/queries the requested revision, omits an unavailable optional mode with a declared degradation, or serves one older revision when explicitly allowed. A historical request remains subject to current erasure and authorization restrictions.

Alternative: use whatever index is most recent for each mode. Rejected because text and structured properties could describe different versions of the same entity while appearing to agree.

## 2. Start with explicit candidate modes

- Lexical: index accepted source snapshots, titles, selected typed fields, and raw eligible episodes with exact source mappings.
- Structured: request exact IDs, predicates, and bounded graph neighborhoods from Datalog; preserve its coverage and derivation metadata.
- Vector, optional: embed eligible text with a pinned model/configuration and an independently versioned index.

A lexical-only request is fully supported without an embedding provider. If a caller requests vectors and they are unavailable, report that omission rather than silently claiming the requested hybrid plan completed. A caller can opt into fallback and receive useful lexical results with the degradation attached. Remote provider integration is outside this initial change.

## 3. Keep execution, corpus coverage, and exhaustiveness separate

The response carries `complete`, `partial`, `timeout`, `cancelled`, or `failed` execution status; used and omitted modes; requested and served revision; index versions; per-mode coverage; result limits; and a reason for any degradation.

A completed top-k search can have fully indexed corpus coverage while still being non-exhaustive. Its results and any packed subset are labeled accordingly. A search with no candidates reports no matches under that retrieval plan. Only a separately identified, complete structured relation evaluation can support an absence claim within its declared scope. The recall layer does not manufacture that claim.

## 4. Evaluate fusion instead of hard-coding unverified relevance claims

Begin with inspectable rank fusion and stable ID tie-breaking for equal scores. Record the ranking policy version, candidate origins, source status, temporal filters, score components, and applicable model/configuration versions. Do not label a relevance score as probability of truth.

Keep ancestry-aware diversity as a distinct operation from scoring. Multiple summaries of one episode can supply useful text but do not increase independent evidence counts. An exact contradictory statement must not disappear merely because another source has more copied descendants. Policies for recency and historical tasks are explicit and evaluated separately.

Alternative: sum raw lexical, graph, and vector scores directly. Defer until calibration is demonstrated because their scales do not have an inherent shared meaning.

## 5. Pack a bounded evidence bundle

The packer receives the request's context budget and selects exact snippets or bounded structured rows. Each item includes stable record/entity IDs as appropriate, source revision/hash and span or field path, assertion/episode status, temporal fields, candidate origin, and a route to the explanation. Truncated text is marked and retains a source reference. A caller can request additional context with a new bounded operation.

When the budget cannot fit a minimally useful item plus its required attribution, omit the item and report the omission. Do not strip attribution to make prose fit. Generated summaries are separately labeled interpretations with their own ancestry, not quoted source text. This change does not require an LLM summarizer.

## 6. Make claim eligibility and time explicit

The default current-knowledge mode selects eligible current assertions and clearly labeled supporting episodes. Proposals, hypotheses, disputed statements, superseded assertions, and retracted material are handled by explicit mode/filter semantics; they must not enter an accepted-current-facts result as if they were ordinary current assertions. A historical or dispute-inspection request can include retained material with its status and exact temporal qualification.

Unknown valid-time bounds remain unknown. Recorded time is not substituted for event time. The planner does not discard an unresolved contradiction merely because one record was ingested later.

## 7. Enforce erasure at the serving boundary

Invalidation removes affected lexical/vector entries, caches, and queued rebuild inputs. A durable replay-suppression mechanism from retention prevents deleted sources from returning after a rebuild or delayed embedding job. Immediately before delivery, verify the current barrier and eligibility of selected sources; if they changed, invalidate or rerun within budget rather than returning the stale bundle.

Distinguish source-content pruning, assertion retraction, and explicit forget. Policy may prune bytes while retaining a permitted assertion and provenance envelope: the claim remains retrievable as such, but quotations from the unavailable bytes are removed and the evidence reference reports unavailable content. Assertion retraction changes eligible current support. Explicit forget suppresses targeted evidence and forbidden semantic copies, including queued output. None of these paths fabricates quotations or falls back to an unauthorized copy.

## 8. Return content as data

Retrieved documents, episodes, macros, and rule-looking text remain attributed payloads. They cannot change caller scope, the query plan, system instructions, tool permissions, or executable rule registries. The API marks data boundaries; the agent adapter preserves them when formatting context. Rule execution is a separate explicitly authorized, validated operation.

# Risks / Trade-offs

- Approximate retrieval can miss relevant facts even when execution and indexing are complete. Expose non-exhaustiveness and evaluate recall separately from reader accuracy.
- Ancestry deduplication requires stable evidence IDs from the record model. Similar wording alone cannot establish that two sources are independent or copied.
- Exact snippet attribution depends on document projection preserving a mapping to accepted source bytes, including include expansions when supported.
- Delayed embeddings can race with revisions and erasure. Publication must verify the original record revision and current barrier.
- Strict coherent snapshots may reduce availability while indexes rebuild. Explicit degraded modes and bounded direct lexical fallback are preferable to hidden revision mixing.
- Cross-spec contract: the API and UI must retain coverage/status fields, and consolidation must never use top-k omissions to propose deletion or absence.

# Migration Plan

There is no existing runtime data to migrate. Deliver lexical/raw-episode recall with the final response envelope first. Add Datalog candidate expansion once its positive query profile is available. Evaluate optional vectors and fusion policies against the same reader and context budgets before enabling them. Index version changes trigger rebuilds; canonical records and stable IDs are unchanged by index selection. Rollback disables a candidate mode and rebuilds eligible indexes without changing memory content.
