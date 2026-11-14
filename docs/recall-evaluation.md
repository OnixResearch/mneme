# Recall evaluation

Reviewed 2026-11-13 for `add-semantic-retrieval`. This records the selected
retrieval plan, the local vector comparison, the semantic adapter contract, and
the memory-ir reuse boundary. It does not establish general retrieval quality
or reader-task improvement.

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
- **Semantic:** a separate, explicit model-backed mode. The implementation
  profile specifies Nomic Embed Text v1.5, its matching tokenizer/runtime
  identity, mean pooling, 768D L2-normalized output, cosine similarity, and
  `search_document: ` / `search_query: ` prefixes. It chunks authorized indexed
  text at UTF-8 boundaries (1,024 bytes, no overlap), caps exact search at 512
  chunks, ranks each document by its best chunk, and uses the shared bounded
  inference supervisor. `ApiService::with_semantic_backend` installs one
  immutable host-configured model/worker identity; the request can select the
  mode but cannot supply its configuration. No semantic backend is installed by
  default. Capability reporting means configured, not a live health guarantee.

The parent-provided configured identity is alias `mneme-nomic-v1.5-f16`, GGUF
upstream revision `0188c9bf409793f810680a5a431e7b899c46104c`, and artifact SHA-256
`f7af6f66802f4df86eda10fe9bbcfc75c39562bed48ef6ace719a251cf1c2fdb`. Its
configured runtime is
`/nix/store/axyhszdxdhxh6wywhzfjq7fbcs19qpxk-llamacpp-rocm-rpc-9859/bin/llama-server`,
SHA-256 `ea37d0f4a5145fbc6d0b17241b8f852e418c9269c68088dfc09901913b63bc3a`,
NAR hash `sha256-EWTgBoFJMaaISRw3r7GEUCNjMgKW3hVPQOFXY0D0AxQ=`. This is a
configured identity, not evidence that an executable semantic worker or endpoint
is available. The worker command shape is
`curl --silent --show-error --fail-with-body --max-time 120 --header Content-Type:application/json --data-binary @- http://127.0.0.1:13451/v1/embeddings`;
the parent will retain the resolved curl store path/hash and exact args in the
configuration before runs. It forwards the library's OpenAI-compatible JSON on
stdin to the endpoint and returns its response on stdout; `llama-server` itself
is not the stdin/stdout worker. There is no implicit health probe or quiet
fallback: only explicit semantic requests attempt invocation, report actual
availability, and follow the caller's stated fallback policy.

The semantic corpus also has a separate raw-float-value ceiling of 393,216
values (512 chunks × 768 dimensions), in addition to its supervised JSON
input/output byte bounds. HiddenReader's configured reader limits are separate:
128 KiB of raw reader response and 256 generated tokens are distinct limits,
and neither is the semantic embedding-row budget. Its reader worker receives a
bounded OpenAI-compatible chat-completions request (temperature 0, top-p 1,
seed 42, 256 tokens, JSON-object response format) and returns one strict JSON
reader object through the shared supervised stdin/stdout worker seam.

Ranking uses `weighted-rrf-k60-lexical1-structured1-trigram0.25-semantic1-v3`:
reciprocal ranks with k=60, lexical/structured/semantic weight 1, and
character-trigram weight 0.25 when lexical contributes candidates (otherwise
1). Candidate ID is the stable tie-breaker. Raw mode scores and weighted
contributions remain inspectable. The previously measured v2 policy improved
equal-RRF ranking on LongMemEval and unseen SciFact, but did not beat
lexical-only ([measurements](benchmarks.md#weighted-auxiliary-fusion)); those
measurements do not include semantic retrieval.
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
No embedding model, remote provider, or vector database is activated by the
default service. The explicit semantic adapter is a separate opt-in production
path; its model/runtime identity and measured quality/cost are not yet available
in this evaluation. Since the local trigram projection is rebuilt in memory
from the same generation-fenced snapshot rather than published separately,
there is no delayed trigram job that could resurrect a deleted source. A future
durable vector index must add a pinned model and an independently verified
erasure/publication path before activation.

## Semantic evaluation state

The semantic path uses exact model/configuration identity, ordered chunk
source-bindings, exact response indices and counts, dimension/finite/nonzero
vector validation, and exact cosine ranking. Document vectors exist only in the
owning in-memory index; its outer key binds revision, scope, authorization,
eligibility generation, temporal instant, and status/hypothesis filters. The
semantic configuration digest additionally binds the runtime, model artifact
and revision, tokenizer, worker command, input/output schemas, preprocessing,
chunking, pooling, dimensions, normalization, metric, invocation limits, and
fusion profile. Eligibility is rechecked after every supervised batch, before
cache insertion and ranking, and at the existing response-release barrier.
Unavailable, malformed, timed-out, and cancelled invocations are reported
explicitly; lexical fallback is separately attributed and follows
`allow_fallback`.

Semantic fixtures exercise response identity/order/count, dimensions, malformed
and non-finite/zero vectors, stable ties, empty rankings, chunk boundaries,
source mapping, and distinct timeout/cancellation/unavailable outcomes. Those
fixture vectors are contract tests, not quality or performance evidence. The
pinned nomic-embed-text v1.5 arm ran through issue #14's hidden-answer reader
runner on the development and held-out fixtures on 2026-11-14. It returned the
same reader context and answers as lexical recall on both splits, at extra
embedding cost. The decision is to stop: semantic stays opt-in and lexical stays
the default. These fixtures are too small to separate the arms, so this is an
inconclusive no-benefit result. Configuration, costs and outcomes are in
[Host-pinned model experiments](benchmarks.md#host-pinned-model-experiments-2026-11-14).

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
