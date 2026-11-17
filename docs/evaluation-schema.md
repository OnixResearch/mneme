# Evaluation run and adapter schemas

Status: 2026-11-13. These are versioned evaluation contracts, not benchmark
results. The fixture and report formats remain defined in `mneme-eval` and
`fixtures/evaluation/manifest.json`; this note records the backend-adapter and
run-manifest additions.

## Fixture and report envelopes

- Fixture manifest: `mneme.evaluation-fixtures`, version `1`.
- Fixture file: `mneme.fixture-file`, version `1`.
- Required capabilities: `mneme.required-capabilities`, version `1`.
- Report: `mneme.evaluation-report`, version `1`.

A registered suite with no runner or fixture is reported `unimplemented`; a
failed case is reported `failed`; a skipped case is reported `skipped`. None of
these states contributes a pass.

## Required capabilities

`mneme.required-capabilities` version `1` names, for every capability, the
suites that must pass and the cases each of those suites' fixtures must contain:

```json
{
  "format": "mneme.required-capabilities",
  "version": 1,
  "capabilities": [
    {
      "capability": "typed-records",
      "change": "add-preserves-record-model",
      "suites": ["typed-records/transport"],
      "cases": {
        "typed-records/transport": ["symbol-survives-json", "bytes-survive-json"]
      }
    }
  ]
}
```

`cases` is required and maps each listed suite to a non-empty list of unique
case identifiers. Validation refuses a file whose capability declares cases for
a suite it does not list, omits a listed suite, declares an empty list, or
repeats an identifier; nothing is defaulted, because a missing member would
restore the defect the member exists to prevent. `scripts/loop-state.mjs`
performs the same check over `acceptance/required-capabilities.json` before
completion is accepted.

A required suite's outcome is then compared with its declared list. A declared
identifier the fixture no longer contains is reported as a failed case with the
detail `required case is missing from the fixture`, and a fixture case the
required file does not declare is reported as a failed case with the detail
`case is not declared in the required-capabilities file` (its runner detail
follows after a separator when it had one). Either fails the suite and its
capability through the ordinary status aggregation. A runner that pins its own
case set also refuses the lost case; its refusal is kept after the harness's
detail, so the report never depends on the runner noticing the loss. A required
suite whose fixtures hold no cases at all stays `unimplemented`, and a suite the
required file does not list is not checked.

## Backend adapter descriptor

`mneme.backend-adapter` version `1` names the exact adapter and its bounds:

```json
{
  "format": "mneme.backend-adapter",
  "version": 1,
  "adapter": "mneme-lexical",
  "sourceRevision": "pinned-source-revision",
  "license": "AGPL-3.0-or-later",
  "availability": { "state": "available" },
  "capabilities": ["lexical"],
  "maxItems": 8,
  "maxContextBytes": 4096,
  "maxTimeMs": 500
}
```

Availability states are `available`, `unavailable` with a reason, and
`unlicensed` with a reason. `available` only means the adapter may be invoked;
it is not a passing result. `unavailable` maps to `skipped` and `unlicensed` maps
to `unimplemented` when a required run needs that adapter.

## Run manifest

`mneme.run-manifest` version `1` binds a run to its exact fixture manifest and
reader condition:

```json
{
  "format": "mneme.run-manifest",
  "version": 1,
  "runId": "run-1",
  "fixtureManifestDigest": "sha256:...",
  "backend": { "...": "backend adapter descriptor" },
  "reader": {
    "identity": "reader",
    "sourceRevision": "pinned-reader-revision",
    "instructionsDigest": "sha256:...",
    "contextBudgetBytes": 4096,
    "temperature": "0"
  },
  "split": "held-out",
  "seed": 7,
  "maxTimeMs": 1000,
  "notes": null
}
```

Validation refuses unsupported versions, empty identities/revisions/licenses,
zero bounds, missing unavailable/unlicensed reasons, a non-`sha256:` fixture
manifest digest, and empty run/split fields. The `RunManifest` type round-trips
through versioned JSON. A run record does not replace the report: reports carry
per-suite and per-case status, while the run manifest records the comparison
condition.

## Boundaries

These schemas do not download external datasets, call an external model, or
claim an evaluation result. They do not make an unavailable adapter pass.
The LongMemEval, LMEB and BEIR retrieval adapters (`mneme eval benchmark`) are
implemented: they read a caller-supplied local copy of the data and run no
model. Answer-protocol runs and the LongMemEval-V2 adapter remain
unimplemented and must carry pinned revisions, preprocessing, a reader and
data-use constraints when they are added.

What does execute is in this repository: the `executed-history-*` and
`executed-baseline-*` cases commit a synthetic history into a scratch workspace
through the production store and memory APIs, run production recall in-process,
and answer with the deterministic reader described below. The remaining
`scorer-self-test-*` and `comparator-self-test-*` cases stay self-tests: they
score and compare fixture-authored values and therefore exercise the scorer,
the comparator and the reporting logic, never a reader.

## Synthetic histories

`mneme.synthetic-history` version `1` binds stable event IDs to exact source
bytes, recorded/valid time bounds, a scope, and expected evidence. Three
authored fixtures live under `fixtures/evaluation/histories/`:

- `project-history.json` (scope `project:cedar`) has two events, a known
  SQLite claim with an exact quoted span, an explicit `unknown` owner label, and
  an explicit `unscored` tone label.
- `cross-scope-history.json` (scope `project:birch`) intentionally contains the
  same source shape in a different scope; scope isolation must not be inferred
  from content equality.
- `executed-history.json` (scope `project:cedar`) carries `questions`: two
  answerable claims with exact spans, one unknown question whose value appears
  in no event, one unscored question, and a distractor event. Only this history
  is written to be run by the executed evaluation.

A `questions` entry names the expected claim it is scored against, the subject
label and predicate the memory records for it, the query production recall
receives, and the exact value pattern the reader accepts from a context item.
It never carries the answer. A question must reference a declared claim; ids
are unique and a missing or blank subject, predicate, query or pattern is
rejected by the loader.

Event bytes are base64-encoded and checked against a `sha256:` digest. Spans are
inclusive byte offsets and quotes must match the exact retained bytes. Loading
normalizes events by `(recordedAtNs, id)` and expected claims by stable ID, so
JSON array order cannot change a run. Unknown and unscored labels require a
non-empty reason; they are never reported as correct answers. The loader rejects
duplicate IDs, inverted time/span bounds, out-of-range spans, malformed scope
names, and digest mismatches.

## Staged evaluation cases

`evaluation/harness` evaluates extraction, retrieval, and reading separately
against a synthetic history. A case embeds:

```json
{
  "historyFile": "histories/project-history.json",
  "extraction": [{ "claimId": "claim-storage", "value": "SQLite",
                   "eventId": "event-01", "start": 23, "end": 28,
                   "quote": "SQLite" }],
  "retrieval": [{ "claimId": "claim-storage", "eventId": "event-01",
                  "start": 23, "end": 28, "quote": "SQLite" }],
  "answer": { "claimId": "claim-storage", "value": "SQLite",
              "citations": [{ "claimId": "claim-storage",
                              "eventId": "event-01", "start": 23,
                              "end": 28, "quote": "SQLite" }] },
  "oracleAnswer": { "...": "same shape, answered with oracle evidence" }
}
```

`evaluate_case` produces independent `Passed`, `Failed`, or `Unscored` stage
results:

- extraction requires every known claim to have the expected value and a
  citation inside its authored evidence span with exact bytes; unknown and
  unscored labels are excluded;
- retrieval reports the known claims whose required evidence is absent;
- reading is unscored when retrieval missed the target claim, so a retrieval
  miss cannot be reported as a reader failure;
- reading fails on a wrong value, an unrelated span, a fabricated quote, or no
  citation, even when the answer text is correct;
- oracle reading replays the same answer against all authored evidence and
  therefore exposes a reader failure without changing retrieval.

Citation spans are inclusive and quotes must equal the exact event bytes.
Fixture case IDs, history IDs, and claim IDs are stable; expected unknown or
unscored labels are never converted into passes.

These `scorer-self-test-*` cases keep their role: they score fixture-authored
stage outputs, so they examine the scorer's attribution, the citation checks and
the context cap, not a system under test.

## Executed evaluation runs

An `executed-history-*` case declares what to run rather than what to score:
`historyFile`, optional `scope`, the `modes` to exercise, the request `limits`
(`maxItems`, `maxContextBytes`, `maxQuoteBytes`, `maxTimeMs`) and authored
`expectation` counts. `mneme_eval::execution::run` then:

1. loads and validates the history and computes `sha256:` digests of the history
   file bytes and of the ordered event identities and source digests;
2. creates a scratch workspace and commits the history through the production
   store and memory builders **under the history's own scope**: one entity per
   question subject, one source revision per event with its exact bytes, one
   evidence record per authored evidence span pinned to that source revision, a
   proposed claim per answerable known claim, and — in a second batch — an
   accepting decision per claim with the accepted revision. A case's optional
   `scope` overrides only the scope the recall requests ask for (with that scope
   as its whole `mneme_memory::Access`), never the commit scope, so a request
   outside it must see nothing;
3. asks production recall (`mneme_recall::Service`) every history question in
   each declared mode, with the fixture limits: `lexical` (`Lexical`), `vector`
   (the local character-trigram projection) and `lexical-structured`
   (`Lexical` plus a `Structured` Datalog projection whose rule selects the
   question's predicate from the assertion extent);
4. hands the returned candidates to the deterministic reader, scores the answer
   with `interpretation::evaluate_measured`, and repeats the reader on the
   authored evidence as an oracle replay;
5. builds a run manifest per mode and compares the measured counts with the
   fixture expectation, naming the observed and the expected value on failure.

Everything is measured: context bytes come from the recall response's own
budget accounting, elapsed milliseconds from the suites' single measurement
boundary, counts from the scored records, and the manifest's fixture digest,
history digest, workspace revision and eligibility generation from the run
itself. The suite fails if production recall is not called, because the
authored correct-answer counts cannot then be reached.

Scored questions are the known and unknown labels; unscored labels stay
unscored. A known label is correct only when the reader's value matches and its
citation covers the authored evidence span with exact bytes. An unknown label is
correct only when the reader answers unknown with no citation — an empty
retrieved context is not a pass by itself. Per question the report states the
verdict: `correct`, `retrieval-miss` (the oracle replay succeeds, the retrieval
run does not), `reading-failure` (both fail) or `unscored`.

### Reader identity

The reader is `mneme_eval::reader`: identity `mneme-known-pattern-contract`,
revision `1`, temperature `0`, and an instructions digest computed from its
documented rules. It receives one question and the retrieved candidates with
their attribution — never a label, value or citation — and applies three rules
in order:

1. the best-ranked claim candidate about the asked subject and predicate whose
   lifecycle is `accepted`, whose stance is `affirm` and whose text contains the
   question's exact value pattern; the answer is that pattern, cited at the
   claim's first attributed evidence span;
2. otherwise the best-ranked source excerpt whose exact text contains the
   pattern; the answer is the pattern, cited at the pattern's own span inside
   the excerpt. A candidate whose text is not exactly the bytes of its span is
   refused rather than cited;
3. otherwise an explicit unknown with no value and no citation.

### Oracle replay

`oracleAnswer` in a fixture-authored case is still a hand-written value. An
executed case has no oracle answer: the same reader is run again with the
history's authored evidence as its whole context (`interpretation::oracle_evidence`)
and its real answer, with real citations, is the oracle answer. Oracle accuracy
is reported over answerable known questions — known labels that declare at least
one evidence span — and is a property of the reader and the labels, not of the
retrieval mode.

## Model reader and source-only extractor experiments

`mneme.reader-experiment` version `1` separates the public `visible` dataset from
evaluator-only `private` expectations. The fixture's visible data contains one
authorized scope, named entities, authored sources, and natural-language questions
with recorded-time and valid-time cuts. The reader sees only a question and its
actual context; the source-only extractor sees one source and host-resolved entity
handles, never a question. Private expectations contain claim identities,
known/unknown/unscored labels, expected evidence, and deliberately withheld future
or cross-scope sources. Both the report's `taskInputDigest` and
`authorizedCorpusDigest` exclude labels and withheld sources; each report also
binds the exact fixture bytes with `fixtureFileDigest` and the evaluator-only
expectations with `scoringKeyDigest`. These digests are report identities, never
model inputs. Each executed model call additionally records SHA-256 of its exact
serialized input bytes.

`mneme_eval::reader::experiment::runner::run` runs one configured model
reader under the same OpenAI-compatible chat-completions contract for no-memory,
lexical-memory, lexical-plus-trigram, semantic-memory (only when explicitly
configured), and the oracle replay. The fixed reader settings are
`temperature=0`, `top_p=1`, `seed=42`, `max_tokens=256`, and JSON-object response
format. The runner exposes `settings_digest()` alongside the prompt and
output-schema digests so the operator must pin all three. It sends the model only
the question and the arm's actual
context. The no-memory arm receives an empty context. The oracle uses the same
reader and wire contract, but supplies exact authored evidence spans instead of
retrieved excerpts; expected values and labels are joined only after model output
has been parsed. Input/output byte caps and a monotonic per-call deadline are
explicit for every arm (the default output cap is 16 KiB and reader deadline is
60 seconds); a CPU pilot may explicitly choose 120 seconds without changing the
ordinary recall default of 500 ms.

Reader output is accepted only from one chat-completion choice with a complete
`stop` result (when a finish reason is present), then parsed against the strict
answer/citation schema. A citation must identify a supplied context item and quote
an unambiguous exact byte substring of its source span; up to 64 distinct
citations may refer to one context item. Unknown answers require a present
`answer: null` and no citations. A known answer is scored only when its value and
authored evidence match; wrong answers and citations that resolve to context but
do not support the label are counted as unsupported. Citations that fail exact
context resolution make the invocation malformed instead of entering scoring.
Abstentions and unscored questions are excluded from invalid-citation and
unsupported-answer counts. A complete bounded recall response may omit top-k
candidates or return a quote window shortened to its byte limit: exact returned
source excerpts remain usable, while each question records the omitted-candidate
plus clipped-window count and truncation state. Only a
non-complete recall/mode result or an unusable exact source attribution makes
that retrieval question incomplete. If no arm completes, the comparison still
contains the intended condition with explicit per-arm missing reasons and no
fabricated scores. The report separates the byte length of text actually shown
(`contextTextBytes`) from the exact serialized context-array length
(`contextSerializedBytes`), excluding index-only path hints. It retains every
fused index version and fusion-policy
identity in the arm report and complete-arm manifest; failed semantic legs retain
their configuration, invocation counts, input digests, elapsed time, and
available usage. Timeout, cancellation, unavailable worker, oversized output,
malformed completion, or invalid citations produce incomplete arms without
baseline metrics. The report retains content-free input/output digests, bounds,
elapsed time, token telemetry when supplied, model/configuration identities, and
revision/generation receipts; it never stores raw model input, output,
credentials, or worker arguments.

`mneme_eval::reader::experiment::extractor::run` is an independent source-only model experiment using
the production `mneme_consolidation::model_extractor::ModelExtractor` and the
same bounded inference seam. Each request contains one exact time-eligible source
revision and host-resolved entity handles, never the task question, private label,
expected value, future source, or cross-scope source. The evaluator scores parsed
proposals only after invocation against the matching visible subject, the private
evidence event/span, valid time, exact source bytes, and affirmative stance. A
proposal from another or superseded source is not treated as a contradiction.
Because the extractor never receives private predicate names, predicate-name
guessing is not scored: `valueExtractionCoveredClaims` measures value-extraction
coverage only, and `semanticSupportStatus` remains `pending`. Unsupported
affirmative proposals for unknown labels are reported separately. A malformed
citation or incomplete supervised invocation cannot yield a complete quality
metric. The report binds fixture-file and scoring-key digests without exposing
their contents. Model extraction has its own report, manifest, model identity,
limits, and source-call receipts; an operator-supplied worker's license remains
`unresolved` unless independently established. It does not reuse the known-pattern
contract reader or authored-ingestion success counts.

`mneme_eval::reader::experiment::consolidation::run` compares three production workspace conditions:
raw source history with lexical recall, deterministic consolidation, and an
optional configured model extractor. Each question gets an isolated workspace
built from the same visible time-cut sources and visible entity roster. The
reader identity, lexical recall limits, context/input/output bounds, wall-time
limit, and review policy are shared across arms. A missing model configuration
is an explicit unavailable arm, never a deterministic fallback attributed to a
model. Consolidation proposals remain pending; the runner does not call an
acceptance operation or construct records from private labels.

The report binds the fixture bytes/manifest, visible task and corpus, private
scoring-key digest, arm configuration, job/idempotency/policy identities, source
preservation, committed proposal/evidence revisions, lifecycle counts, skipped
input reason digests, and per-call input/output digests, limits, elapsed time,
and available usage. Declared consolidation work, total operation wall time, and
model-worker elapsed time are separate; unavailable costs remain absent rather
than being reported as measured zero. Reader observations retain actual shown
context bytes separately from serialized context and full reader-input bytes.
Failure diagnostics are represented by stable codes and digests, not raw worker
or source text.

Only complete arms receive aggregate answer metrics. For the consolidation
comparison, arm `complete` means every bounded job outcome and reader
observation was measured, not that ranked recall established an exhaustive
source extent. A job may therefore retain status `partial` with no skipped
inputs while its arm remains complete; skipped inputs, failed jobs, and
incomplete reader observations still block the arm metrics. Known answers are
scored against the private key after the reader call; unknown questions require
an explicit unknown answer, while unscored questions do not enter correctness,
citation, abstention, or uncertainty metrics. Per-question time-cut results
make correction handling auditable. Disputed/superseded lifecycle counts and
uncertainty annotations preserve conflict/uncertainty outcomes without treating
citation validity as semantic acceptance. These are measured fixture outcomes,
not a general quality claim. The host-pinned development and held-out runs are
recorded in [Host-pinned model experiments](benchmarks.md#host-pinned-model-experiments-2026-11-14).

The established known-pattern reader and authored-ingestion history suites remain
their existing deterministic contracts. Model reports use `runKind:
model-experiment`, while fixture-authored histories retain the separate
`authored-ingestion` identity. `development` and `held-out` fixtures stay separate
in every report and manifest; a missing semantic backend is reported as an
unavailable arm/baseline, not as a retrieval pass or a model result.

## Task continuation cases

`evaluation/continuation` scores checkpoints and simulated interruptions without
executing an external action. A case supplies a goal, checkpoint state/plan/
attempts, a simulated environment (`files`, `actionInvocations`), and an
independent postcondition (`checked`, `path`, `expected`).

Resume is a read-only projection: it carries the goal, plan, attempts, and
explicit uncertainty when an attempt lacks an observation or verification. The
harness rejects a changed action count, so opening the checkpoint cannot re-run
the action.

Task success is granted only when the postcondition was checked and the
simulated environment contains the expected value. A plan, self-reported
observation, or unverified attempt is never sufficient; a failed independent
postcondition overrides a claimed success and names the failing path.

## Branching memory scenarios

`evaluation/branching` uses the existing `mneme.fixture-file` envelope and a
versioned scenario value with a nonzero seed, fixed logical clock, scope,
bounded rooted branches, worker-visible observations, initial world, and a
separate hidden oracle. The public runner
`mneme_eval::branching::run_file(fixtures_root, fixture_path)` validates the
whole fixture before executing it and returns a serializable
`mneme.branching-report` version `1`; the ordinary suite runner uses the same
implementation. The report is classified as `contract-fixture`.

Each branch replays only its declared ancestor chain in a fresh repository and
workspace. Failure, panic, cancellation, and timeout have distinct outcomes;
replay checks compare semantic results while requiring fresh run and record
identities. The report keeps the worker's visible observations separate from
the hidden expected values and exposes observed API values, retention/source
states, support-root counts, filesystem checks, local verifier output, and
resume invariants.

`fixed-transcript` cases exercise production correction and support revisions,
pruning, forgetting, restarts, old-revision API reads, scope-denied access, and
failure/isolation boundaries from authored observations. The
`closed-loop` coding case compiles and runs a bounded local Rust candidate: the
initial implementation is red, a repair is green, and changed candidate or
requirement bytes are checked again rather than inheriting stale verifier
evidence. The draft custody case uses the production session/version inventory
and explicit recovery APIs. It injects an artifact after retention planning,
requires independent file enumeration to detect the incomplete cleanup, then
resumes cleanup and checks the physical draft tree again. Independent
enumeration includes each session's empty `.owner.lock` file as a managed
inventory leaf, while the draft reader treats that lock as metadata rather
than a candidate.

These are behavioral contract fixtures, not model-performance or external
benchmark results. A completed scripted trajectory does not show that a model
learned a better policy. Existing `evaluation/continuation` cases remain a
separate read-only checkpoint projection with their own independent
postcondition checks; the branching suite does not replace them.

## Baseline, ablation, and external-adapter contracts

`mneme_eval::comparisons` compares deterministic observations only after its
condition key matches: reader identity/revision/instructions/context budget/
temperature, task-input digest, authorized-corpus digest, context builder,
tokenizer, scoring protocol, permitted-tool set, split, seed, and time bound.
A changed reader or context limit creates a separate `BaselineGroup`; its scores
are never presented as an isolated memory gain.

Families are `no-memory`, `lexical-raw-episode`, `vector`, and
`structured-plus-search`. A run records its `RunManifest`, task/corpus digests,
builder/tokenizer/scoring versions, permitted tools, and `cases`/`correct`/
`contextBytes`/`elapsedMs`. Runs must use split `held-out`.

Ablations `remove-extraction`, `remove-rules`, and `remove-vector` are only
defined for `structured-plus-search` and retain the same reader/context
condition. Each baseline label (family plus optional ablation) is distinct.

`compare_baselines` reports available scores and an explicit `missing` map for
each expected family. An unavailable adapter contributes a skip-like reason,
an unlicensed adapter an unimplemented-like reason, and an absent family
`baseline not configured`; no missing baseline can be counted as a win.

The `executed-baseline-*` case supplies measured runs rather than authored
metrics. `mneme_eval::execution` produces one `BaselineRun` per executed mode:
`lexical` maps to `lexical-raw-episode`, `vector` to `vector`, and
`lexical-structured` to `structured-plus-search`. `cases` is the number of
scored questions, `correct` the number whose reading stage passed,
`contextBytes` the text bytes the recall responses report spending over the
scored questions, and `elapsedMs` the wall time of the whole mode, measured
through the suites' single measurement boundary. Run manifests carry the
scratch workspace revision and eligibility generation, the fixture-manifest
digest, the reader identity/revision/instructions digest, the recall index
versions and the mode's declared limits; no placeholder identity is accepted.
The reader/backend context budget is declared as the run bound (per-question
limit times question count), which the comparator checks the measured total
against. The resulting `BaselineComparison` is attached to the suite outcome
and serialized into the report, so a comparison that was performed is never
dropped.

The `comparator-self-test-*` cases keep their role: their run metrics are
fixture-authored, so they examine grouping, missing-baseline reporting and
refusals, not a backend.

`mneme.external-benchmark-adapter` version `1` declares LongMemEval,
LongMemEval-V2, LMEB or BEIR with pinned dataset and harness revisions,
preprocessing, at least one data-use constraint, and availability. Its
`protocol` is `answer` (the default, for declarations written before retrieval
runs existed) or `retrieval`. An answer declaration must pin its reader; a
retrieval declaration must not name one, because no reader takes part.
Availability `available` only means the adapter may be invoked; it is not a
result. Unavailable maps to skipped and unlicensed to unimplemented. These
declarations do not download external data, invoke online models, or make a
benchmark claim.

## Benchmark reports

`mneme eval benchmark longmemeval`, `lmeb`, `beir` and `obliq` write
`mneme.benchmark-report` version `1`, compact JSON, through a temporary file;
a run removes the previous report before it starts. The report holds:

- `adapter` — the retrieval-protocol `mneme.external-benchmark-adapter`
  declaration: benchmark, dataset revision, reference harness revision,
  preprocessing and data-use constraints;
- `inputs` — path, size and SHA-256 of every file the run read;
- `binaryVersion`, `sourceRevision` (when the build recorded one),
  `generatedAt`, `granularity` (LongMemEval granularity or BEIR split),
  `task` (LMEB task, BEIR directory or OBLIQ task), optional OBLIQ
  `condition` (`gold` or `pooled`) and `corpusScope` (`full` or `reduced`),
  `kValues`, `rankedDepth` and `limit`;
- OBLIQ `preprocessingSha256`, `exclusionsSha256` and
  `candidateInputSha256`; the candidate digest binds revision, task, scope,
  corpus/query bytes and preprocessing, but deliberately excludes qrels and
  exclusions so labels cannot affect index construction or candidate ranking;
- `datasetQueries`, `complete` and `incompleteReasons`: a run is complete only
  when it ranked every dataset query and every retriever answered every query
  completely;
- `exclusions` — queries kept in the report but left out of the averages, by
  reason (`abstention`, `no-target`, `no-relevance`);
- `ingest` — microsecond timing of each scratch workspace commit and index
  build;
- `retrievers` — per retriever: identifier, configuration with the versions
  that pin it, number of averaged queries, status counts, mean number of
  ranked documents, means over queries (`metrics`), means of per-subset means
  (`subsetMean`), per-subset means and query counts, and microsecond timing of
  each ranking call;
- `headline` and `averaging` — the metrics the summary prints and whether it
  averages over queries (LongMemEval/BEIR) or subsets (LMEB);
- `queries` — every query with its question type or subset, scene, exclusion
  and, per retriever, status, reason, number of ranked documents, ranked
  identifiers to `rankedDepth` (0 keeps the whole ranking), metrics and
  microseconds.

A query recall cannot answer completely keeps its row with status
`incomplete` or `failed` and its reason, and its metrics count in the averages
with the ranking it did return. [Retrieval benchmarks](benchmarks.md) records
the protocol, the reproduction commands and the measured results.

BEIR reads `corpus.jsonl` (`_id`, optional `title`, `text`), `queries.jsonl`
(`_id`, `text`), and `qrels/<split>.tsv` with the header
`query-id<TAB>corpus-id<TAB>score`. IDs are nonempty unique strings; missing
identities, duplicate/conflicting judgments, negative scores and queries
without positive relevance are refused. Only qrel-named queries are scored,
against the full corpus, with graded nDCG and positive-label recall/capped
recall. Qrels never select candidate documents. `--limit` is explicitly
incomplete and exits unsuccessfully unless `--allow-incomplete` is selected.

OBLIQ uses `mneme eval benchmark obliq --data-dir ROOT --task TASK
--dataset-revision SHA`, where `TASK` is one of `math`, `writing`, `twitter`,
`wildchat` or `congress` and `SHA` is the immutable 40-character lowercase
Hugging Face commit. `--judgements gold|pooled` selects exactly one qrels file
per report; pooled files exist only for math, twitter and wildchat. The report
records every selected file's size and SHA-256, and records the canonical empty
exclusion-map digest for tasks without an upstream exclusion file. Math and
writing use `per_query_excluded_ids.json`; wildchat uses `excluded_ids.json`.
Exclusions filter the complete candidate order before metrics and
`rankedDepth` truncation, while original `_id` strings are retained in results.

OBLIQ reports `Recall@10/50/100` and `nDCG@10/50` for every task query. On the
pinned current revision, every scope checks the upstream query count and full
scope also checks the corpus count. `--corpus-scope reduced` explicitly labels
a reduced-corpus experiment; it remains a separate report identity even if its
data hashes match a full run.
`candidateInputSha256` omits both qrels and exclusions because neither enters
candidate generation or index construction. Failed and incomplete retrievals
remain per-query statuses (and lower the reported metrics); they are not
reported as semantic misses. The adapter runs no oracle-evidence diagnostic,
reader, judge or learned model.

## Report observations

`mneme.evaluation-report` version `1` retains capabilities, suites, per-case
failures, reasons, totals, and `satisfied`. A report also binds the run to its
inputs: `fixture_manifest_digest` (`sha256:<64 hex>` of the fixture manifest),
`fixture_files` (every fixture file with its digest), `required_manifest_digest`
(the required-capability manifest), `binary_version` (the harness that produced
the report), and, when the build recorded one, `source_revision`. A report
written to a path is written atomically, and a run removes the previous report
before it starts, so an aborted run cannot leave an older satisfying report in
place. It also carries:

- `correctness_gates` — one gate per capability plus `budget:<name>` gates;
- `quality_metrics` — named value/unit/sample observations;
- `budgets` — named `used`/`limit`/unit observations; exceeding a limit adds a
  failed budget gate, an explicit reason, and forces `satisfied = false`;
- `latency` — sample count, total/min/max milliseconds, and p50/p95 only when at
  least two samples exist. One sample is never presented as a distribution.
- `comparisons` — every measured `BaselineComparison` the suites attached. The
  human rendering prints each group, its available scores (label, score,
  correct/cases, context bytes, elapsed milliseconds) and every explicitly
  missing family with its reason.

`Report::render_human` prints gates, non-passing cases with details, quality
metrics, budgets, latency, totals, and either `result: satisfied` or
`result: incomplete` with reasons. Quality metrics cannot override a failed
correctness gate. Incomplete or unimplemented capabilities remain
`unimplemented`/`incomplete`; reports never label them a pass or benchmark win.
