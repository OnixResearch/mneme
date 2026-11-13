# Recall evaluation

Reviewed 2026-11-12 for `add-hybrid-recall`. This records the selected retrieval
plan, the local vector comparison, and the memory-ir reuse boundary. It does not
establish general retrieval quality or reader-task improvement.

## Selected plan

`mneme-recall` selects one scoped workspace revision and one eligibility
generation before candidate generation. The default plan is lexical only. Modes
are explicit:

- **Lexical:** in-memory index of English Snowball stems over eligible claims,
  accepted source text, raw episodes, and entity labels, ranked by BM25 with
  statistics from the request's own index (`mneme-lexical-bm25-v2`; see
  [weighted lexical ranking](../openspec/specs/lexical-relevance/spec.md)).
  Source matches return exact source bytes and an inclusive byte span. A source
  whose bytes are pruned, erased, corrupt, or not UTF-8 text is not indexed;
  eligible claim envelopes remain retrievable with an unavailable-evidence
  label. Image media types are excluded before reading or decoding their bodies
  as text. A scope with unsearchable image bodies has incomplete corpus coverage;
  authored captions in note text remain searchable.
- **Structured:** an optional caller-supplied Datalog bundle and query over the
  same revision and scope. Rows retain Datalog coverage and their conditional
  derivations. A structured relation can be exhaustive in its own result, but the
  recall response as a whole remains non-exhaustive.
- **Vector:** an optional local sparse character-trigram hash projection. It is
  not a learned embedding and does not claim semantic equivalence. Query and
  document vectors are compared by cosine similarity. The projection is built
  from the same eligible documents as the lexical index and is discarded with
  that index.

Ranking uses `weighted-rrf-k60-lex4-vector1-v2`: reciprocal ranks with k=60,
lexical/structured weight 1, and character-trigram weight 0.25 when lexical
contributes candidates (otherwise 1). Candidate ID is the stable tie-breaker.
Raw mode scores and weighted contributions remain inspectable. The frozen
policy improved equal-RRF ranking on LongMemEval and unseen SciFact, but did not
beat lexical-only ([measurements](benchmarks.md#weighted-auxiliary-fusion)).
Scores are ranking evidence, not probabilities of
truth. Ancestry-aware packing promotes one candidate per independent source-root
cluster before copied descendants; a candidate sharing a selected root is marked
`independent_support = false`. A candidate without evidence roots is treated as
independently identified rather than as shared ancestry.

## Local vector comparison

The vector adapter uses `mneme-trigram-hash-v1`, a pinned, dependency-free
projection. It is explicitly opt-in; lexical remains the default. The
`recall/fusion` case `lexical-versus-token-vector-comparison` runs both modes over
the same committed snapshot, query (`SQLitte`), item budget, and context budget:

| Mode | Observed result |
| --- | --- |
| Lexical | no candidate: the stem `sqlitt` is absent |
| Local token vector | candidate returned from the SQLite source/claim trigram overlap |

The case used `SQlitee` until lexical terms became stems: the English stemmer
removes its final `e`, so it now matches `SQLite` lexically.

This demonstrates approximate character matching, not semantic retrieval.
No embedding model, remote provider, or vector database is activated. Since the
vector projection is rebuilt in memory from the same generation-fenced snapshot
rather than published separately, there is no delayed embedding job that could
resurrect a deleted source. A future durable vector index must add a pinned model
and an independently verified erasure/publication path before activation.

## memory-ir reuse mapping

`brittonr/memory-ir` is AGPL-3.0-only. Its `memory-ir-query-core` provides a pure
epoch-bound query plan, authority facts, continuation binding, filter/ordering
identity in cache keys, and provenance/accelerator checks. Those principles
inform Mneme's requested/served revision and generation fields. It is not a
lexical, vector, or hybrid recall implementation and has no Datalog candidate
adapter; no source is imported, linked, or copied. Mneme implements its own
retrieval contract, and its licensing boundary is unchanged.

## Bounds and failure behavior

- `max_items`, `max_context_bytes`, `max_quote_bytes`, and `max_time_ms` are
  enforced during packing. Any text cut is marked; source-span end is adjusted
  to the exact returned bytes. If attribution cannot fit, the item is omitted
  with a reason.
- A response reports the evaluation instant as `context.at` and its budget use
  as `budget` (`items`, `context-bytes`, `quote-bytes`, `work` as
  `{used, allowed}` and `time-ms` as `{allowed, exhausted}`). A candidate whose
  support was truncated is marked `support-limited`, and every evidence entry
  carries `eligible` for the current view. `budget_truncation_keeps_source_span_and_reports_omissions`
  and `recall_reports_budget_use_and_the_evaluation_instant` (API) pin the
  accounting.
- Cancellation and time exhaustion produce `cancelled` or `timeout` status and
  never an exhaustive empty or absence result. A stopped response returns no
  candidates and still names every requested mode: `omitted` after a
  cancellation, `timed_out` after a time or work limit, each with the stop as
  its reason (`cancellation_never_looks_successful`,
  `a_spent_time_budget_is_an_explicit_timeout`). A failed or unavailable requested
  mode is reported; `allow_fallback` and `allow_partial` determine whether other
  requested results are qualified and returned.
- The index cache key includes revision, scope, generation, temporal mode,
  evaluation time, and status/hypothesis filters. Any generation change clears
  the cache. Immediately before delivery the generation is rechecked; a change
  triggers one retry and then an explicit barrier error rather than stale output.
- The response always reports `exhaustive = false` and
  `absence_established = false`. Ranked omissions are not factual absence.
- Retrieved material carries a data-only boundary. Instructions in source text
  cannot change scope, tools, execution, or rule registration.

## Residual limits

- The local vector is a lexical/trigram approximation, not an embedding model.
- Lexical terms are Unicode alphanumeric runs with English stemming only: other
  languages are stemmed by English rules, and there are no other
  language-specific analyzers, phrase syntax or relevance learning.
- Time is checked around index/structured/packing steps; an individual large
  source excerpt or SQLite read can exceed the requested wall time.
- Source spans for non-UTF-8 bytes are not invented; those sources are skipped.
- No durable lexical/vector index is published. Every request builds or reuses
  an immutable in-memory index for its exact context.
