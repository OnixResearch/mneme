# Memory evaluation design

## Context

Mneme combines source documents, versioned records, durable transactions, evidence, inference, retrieval, and agent interfaces. Errors can arise at any layer and can be hidden by an apparently good generated answer. Evaluation must therefore report both semantic correctness and the stage responsible for a failure.

LongMemEval separates indexing, retrieval, and reading, and evaluates extraction, cross-session reasoning, knowledge updates, temporal reasoning, and abstention. Its experiments found information loss when extracted facts or summaries replaced original conversation values, supporting a fixture design that retains original evidence alongside projections. LongMemEval-V2 additionally evaluates agent histories involving static state, dynamic changes, workflow knowledge, environment gotchas, and premise awareness. These benchmarks inform the harness; neither establishes Mneme's performance or substitutes for task-completion tests.

Primary references:

- [LongMemEval paper](https://arxiv.org/html/2410.10813v2)
- [LongMemEval official repository](https://github.com/xiaowu0162/LongMemEval)
- [LongMemEval-V2 paper](https://arxiv.org/abs/2605.12493)
- [LongMemEval-V2 official repository](https://github.com/xiaowu0162/LongMemEval-V2)

## Goals / Non-Goals

### Goals

- Establish reproducible small fixtures and honest reports before optional engine integration.
- Separate storage/revision correctness, extraction, retrieval, reading, and observed task completion.
- Detect known failure modes involving scope, time, provenance, incomplete queries, and memory lifecycle changes.
- Compare memory approaches under controlled reader, corpus, context, and evaluation conditions.

### Non-Goals

- Claiming benchmark scores, production readiness, formal verification, or superiority from an unrun proposal.
- Requiring every optional baseline or external dataset for a local development check.
- Treating an LLM judge as the oracle for transaction, scope, deletion, or byte-level evidence correctness.
- Copying private memory-ir code or redistributing external benchmark data before compatibility and rights are resolved.

## Decisions

### 1. Inspect existing cores, then define a thin integration harness

Use the [root reuse assessment](../../../../docs/reuse.md) to compare OnixResearch/memory-ir contracts, query policy, store semantics, and evaluation facilities with Mneme's revision, scope, provenance, erasure, and context-budget contracts. Record compatible semantics, mismatches, testable adapters, source revisions, and license status before duplicating policy or harness code. A reuse/adapt/build decision is evidence-based; an import or compatibility promise is not presumed.

The harness talks to stable public core/API adapters and loads typed fixture manifests. It must not validate a backend solely by inspecting its own internal data structures or rewriting its state behind the commit API. Direct fault-injection hooks are allowed for explicit recovery tests and are labeled as such.

Alternative: immediately create another standalone memory benchmark framework. Rejected because existing policy and harness concepts may be useful, while blindly depending on them could impose incompatible semantics.

### 2. Make deterministic correctness a separate gate

Small local fixtures define source bytes, IDs, revisions, scopes, valid/recorded times, actions, expected evidence, and explicit unknowns. Deterministic checks cover schema/transport fidelity, compare-and-swap conflicts, idempotency, crash recovery, include/source locations, authorization, derivation support, and erasure barriers. Golden expectations are authored independently of the code under test.

A suite reports `passed`, `failed`, `skipped`, or `unimplemented`; absence of an adapter is not a pass. Required correctness gates are declared for each milestone. Quality improvements cannot waive a cross-scope leak, lost update, invented source span, erased-content resurrection, or unsupported assertion of a completed task. Human or model judgments may supplement prose-quality evaluation but cannot replace deterministic state checks.

Alternative: one end-to-end generated-answer score. Rejected because it cannot localize failures or establish durable-state guarantees.

### 3. Attribute failure to the correct memory stage

Extraction tests distinguish observed source text, candidate assertions, accepted claims, entity resolution, and source attribution. Retrieval tests measure relevant source-span recall within a fixed token/byte budget and precision or ranking where the fixture has sufficient labels. Reading tests score answers and abstention given a fixed retrieved context, including whether cited evidence supports each answer. Task tests verify actual postconditions independently of the agent's plan or self-report.

The same fixture can be replayed with oracle evidence to distinguish retrieval misses from reading failures. Facts without complete labels are marked unknown or unscored rather than automatically false. Evidence ancestry identifies duplicated summaries so copying a source cannot improve independent-support metrics.

Alternative: count all retrieved facts or generated citations as correct. Rejected because relevance, support, and independence are separate properties.

### 4. Control baseline comparisons and report missing baselines

Baseline families are no-memory, lexical search over original episodes, vector search, and structured facts/rules plus search. Compare the same reader version, system/task instructions, authorized corpus, history split, context cap, scoring protocol, and permitted tools. Record the context builder, tokenizer, query/rule/index versions, retrieval parameters, and randomness configuration. The no-memory baseline receives the same current task input with no historical-memory retrieval.

Optional vector or Prolog components can be unavailable; reports say so and avoid claiming superiority over unrun baselines. Include ablations that remove extraction, rules, or vector expansion when assessing their contribution. Training/tuning fixtures and held-out evaluation histories are separated. Changing the reader or adding more context creates a different comparison group rather than an apparent memory improvement.

Alternative: compare published scores from different readers, prompts, or budgets. Rejected because those scores do not isolate the memory system.

### 5. Exercise revision, scope, and lifecycle adversaries

Required cases include explicit corrections versus later-recorded historical facts, unknown/open time bounds, same-name entities in separate scopes, contradictory sources, independent supports, source copies, and unsupported negative answers from top-k results. Declared-complete relation fixtures test legal negation; partial, cancelled, timeout, and failed results must not establish absence.

Retention tests distinguish raw-source pruning, assertion retraction, and explicit forget. Pruning may leave a permitted claim/envelope whose source is uninspectable; retracting one support must not erase independent support; forgetting targets suppressed evidence and dependent semantic copies according to policy. Historical snapshots, old query caches, persisted summaries, rebuilt indexes, restart/replay, and queued imports are exercised after forget. Current authorization and erasure generations apply even to pinned old data revisions.

Fault tests interrupt commit staging, ledger acceptance, working-file publication, and recovery at the coordinator's declared boundaries. Tests inspect complete revisions and receipts, rather than assuming one distributed filesystem/database transaction.

### 6. Evaluate bounded context and actual continuation

Task fixtures contain a goal, a checkpoint, attempted operations, observed results, verified outcomes, and environmental preconditions. Inject interruptions before and after an external side effect, including a lost observation. Resume must expose uncertainty and never execute an action merely by retrieving the checkpoint. A fixture runner or explicit simulated environment provides independent outcome evidence.

Context tests use long irrelevant histories, instruction-like source text, unsupported premises, and exact identifier queries. Measure answer/evidence quality at a fixed budget along with insertion, consolidation, and query cost. Record actual context tokens or declared byte mode, memory growth, invocation counts, timeout/cancellation behavior, and sampled latency with sample count. Percentiles are reported only with the run's sample information; one timing is not presented as a robust distribution.

Alternative: label a task successful when an agent emits a plausible final plan. Rejected because plans and verified external outcomes are different memory states.

### 7. Keep external benchmarks optional, pinned, and transparent

Adapters for LongMemEval and LongMemEval-V2 record the exact dataset and harness revision, preprocessing, data-use constraints, reader configuration, context limits, and evaluation protocol. External data and online model calls are explicitly configured and not downloaded or invoked by default local checks. A benchmark adapter may assess evidence gathering and QA without claiming to assess autonomous task completion.

Store per-case outputs, expected evidence where available, execution envelopes, and failure categories. Keep a stable machine-readable report plus a concise human summary. Report skipped datasets, incomplete runs, unsupported modalities, missing labels, judge limitations, and regressions alongside aggregate metrics.

## Risks / Trade-offs

- Synthetic tests can overfit the implementation; independent fixtures, varied history shapes, and held-out external cases reduce this risk.
- Natural-language answers can be semantically correct without matching a reference string. Use suitable scoring and human inspection while retaining deterministic provenance and state checks.
- Model-based readers and judges vary over time. Pin versions/configuration and distinguish deterministic tests from statistically sampled results.
- Physical-erasure verification has storage-boundary limits. Test owned storage and replay barriers; report unavailable backups or replicas rather than declaring an impossible universal guarantee.
- Strict correctness gates can fail a fast prototype. Report the failure clearly and keep the capability unimplemented or limited instead of lowering its semantics silently.
- Private code reuse may be blocked by license or contract differences. The harness interface must permit a separate implementation without claiming compatibility.

## Migration Plan

1. Create the fixture/report schema and an unimplemented-backend adapter so the harness can exist before runtime code without producing false passes.
2. Enable schema and transaction suites as those changes land, then the initial event/typed-record/recall slice in the roadmap.
3. Enable lifecycle, document, inference, API, and UI conformance suites incrementally; keep capability and baseline availability in each report.
4. Add controlled lexical versus structured comparisons, then optional vector and consolidation ablations.
5. Add pinned external benchmark adapters after data-use and compatibility review. Version fixture schemas and migrate expected outputs only with an explained semantic change; do not overwrite failed historical reports to manufacture improvement.
