# datalog-views Specification

## Purpose
Provide bounded, explainable relational views over authorized committed workspace revisions while preserving coverage, source support, and conditional inference semantics.

## Requirements

### Requirement: Pinned authorized evaluation context

The adapter SHALL authorize input access before evaluation and pin workspace revision, scope, schema version, rule version, and build identity. Every result and cache entry MUST identify that context and observe current authorization and retention barriers.

#### Scenario: Query one committed snapshot

- GIVEN two committed revisions with different dependency edges
- WHEN a query requests the earlier revision
- THEN all rows and explanations use that revision's eligible records and report its exact context.

#### Scenario: Excluded records cannot influence inference

- GIVEN an authorized project and an excluded project with a connecting edge
- WHEN a caller queries paths or counts in the authorized project
- THEN the excluded edge is not loaded and cannot change rows, counts, or absence conclusions.

### Requirement: Validated versioned rule profiles

The adapter SHALL register rules only through a versioned profile declaring predicates, built-ins, dependencies, and completeness needs. It MUST reject unsupported, unsafe, side-effecting, or non-stratified rules before execution and MUST NOT treat language syntax as a universal termination guarantee.

#### Scenario: Reject an unsafe rule bundle

- GIVEN a bundle with an unbound output variable or forbidden external operation
- WHEN the bundle is registered
- THEN registration fails with a diagnostic and no active build or canonical record changes.

### Requirement: Explicit relation completeness

The adapter SHALL distinguish completed execution from relation coverage. Negation and absence-sensitive aggregation MUST require complete declared input extents and completed dependencies at the same revision and scope; missing, unknown, or partial coverage MUST produce an explicit incomplete outcome.

#### Scenario: Negation over a complete scoped relation

- GIVEN a relation whose declared scoped source extent and dependencies are complete
- WHEN a supported negative query finishes without finding a matching fact
- THEN the result may state absence within that exact relation, scope, and revision.

#### Scenario: Top-k input cannot establish absence

- GIVEN an input containing only ranked search candidates
- WHEN a rule attempts negation or an exhaustive count over that input
- THEN the adapter rejects the completeness claim or returns an incomplete outcome without an absence-derived row.

### Requirement: Bounded execution and partial results

The adapter SHALL enforce configured execution and result limits, evaluate multi-atom joins and stratified negations deterministically using Free Join sorted-trie intersection with cardinality-aware planning, and return complete, partial, timeout, cancelled, or failed status. Partial output MUST remain non-exhaustive with only verified positive rows; incomplete negations or aggregates MUST NOT yield absence-based results.

#### Scenario: Cyclic triangle and 4-clique queries complete under default limits

- **WHEN** cyclic triangle or 4-clique graph queries with high-degree hubs run under default limits (`max_work: 100_000`, `max_result_rows: 1_000`)
- **THEN** Free Join completes exhaustively without intermediate binary-join blowup and matches binary evaluation results

#### Scenario: Unfactored multi-atom rule completes within default limits

- **WHEN** an unfactored five-atom entity and relation rule with stratified negation runs over a 194-record workspace under default limits (`max_work: 100_000`)
- **THEN** Free Join completes exhaustively within budget with identical rows and derivation support to manually factored rules

#### Scenario: Recursive query exhausts its budget

- GIVEN a supported query that exceeds its work or wall-clock budget
- WHEN the limit is reached
- THEN execution stops with timeout or partial status and no empty result is represented as proof of absence.

#### Scenario: Cancel an evaluation

- GIVEN an active query
- WHEN cancellation is requested
- THEN the adapter terminates or isolates the work, returns cancelled status, and keeps other workspace operations available.

### Requirement: Coherent versioned publication

The adapter SHALL publish only coherent builds from one eligible snapshot after dependency and barrier validation. It MUST NOT mix revisions or relabel an old build as current. Serving an older revision requires explicit caller permission and disclosure of requested and served revisions.

#### Scenario: Rebuild fails while a prior build exists

- GIVEN a published build and a newer requested revision
- WHEN the new build fails validation
- THEN the prior build remains identifiable, the request receives an explicit failure or authorized stale response, and no mixed build is published.

### Requirement: Conditional derivation provenance

Each emitted derivation and row SHALL identify its rule version, premises, revision/scope, temporal parameters, source availability, and algebraic `epistemic` provenance (`Accepted > Proposed > Rejected`). Explanations MUST preserve conditional inference, independent support, shared ancestry, and incomplete proof disclosures; `explain_missing` MUST diagnose absent target atoms without mutating state, and pruning source bytes MUST NOT retract an eligible premise.

#### Scenario: Explain a result with copied evidence

- GIVEN two summaries that both descend from one original episode
- WHEN a derived result is explained
- THEN the explanation lists its premises and common ancestor without presenting the summaries as two independent corroborating sources.

#### Scenario: Source bytes are pruned but a claim remains eligible

- GIVEN a retained assertion and provenance envelope whose original source bytes were pruned by policy
- WHEN a permitted query derives a result from that assertion
- THEN the result can retain that support while the explanation marks source content unavailable and does not fabricate a quote.

#### Scenario: Explain why a derived atom is missing without side effects

- **WHEN** a caller runs `mneme memory explain-missing` against a committed snapshot and rule bundle
- **THEN** the command returns deterministic JSON identifying missing base facts, blocking stratified negations, unmet constraints, or budget cutoffs while leaving the workspace revision unchanged

### Requirement: Retraction preserves only eligible support

Premise retraction, rule, schema, or eligibility changes SHALL invalidate affected projections. Recalculation MUST remove conclusions with no eligible support while preserving independent support. Explicit forget and current access barriers MUST prevent affected builds, cached responses, and semantic copies from exposing suppressed content.

#### Scenario: Retract one of two independent supports

- GIVEN a conclusion independently supported by two eligible premise sets
- WHEN one set is retracted and a new snapshot is evaluated
- THEN the conclusion remains with the surviving support and disappears if that final support is later removed.

#### Scenario: Explicit forget races with projection publication

- GIVEN a build that loaded a source before an explicit forget barrier advanced
- WHEN that build reaches publication or response delivery
- THEN the barrier mismatch prevents returning its affected rows and triggers invalidation or rebuilding.

### Requirement: One-way engine boundary

Datalog evaluation SHALL consume only canonical snapshot facts and declared Datalog dependencies. It MUST NOT call Prolog, consume transient Prolog output, or commit inferred assertions. Optional consumers may read immutable results; accepting a proposal requires the ordinary command path and a later revision.

#### Scenario: Reject automatic cross-engine feedback

- GIVEN a rule or adapter request that would obtain a Prolog solution and insert it into an active Datalog build
- WHEN the request is validated
- THEN it is rejected and the active evaluation and canonical workspace remain unchanged.

### Requirement: Engine conformance before activation

An engine profile SHALL remain unavailable until its supported features pass snapshot, scope, bounds, completeness, provenance, and retraction scenarios. Unsupported features MUST fail explicitly instead of silently changing query meaning.

#### Scenario: Candidate lacks a required interruption guarantee

- GIVEN a candidate adapter that cannot contain a nonterminating query under configured limits
- WHEN its profile is evaluated for activation
- THEN activation is blocked or the profile is reduced and revalidated; no unsupported guarantee is advertised.
