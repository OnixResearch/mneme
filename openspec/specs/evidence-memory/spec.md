# evidence-memory Specification

## Purpose
Represent durable agent and human knowledge as attributed, scoped assertions with inspectable evidence, explicit belief lifecycle, and revisable derivation support.

## Requirements

### Requirement: Evidence anchors to exact source revisions

Evidence MUST identify its source snapshot, exact revision/hash, acquisition origin, and scope. Source spans or selectors SHALL be validated against that revision. Retained originals MUST remain distinguishable from normalized views, summaries, and model interpretations. Unavailable content MUST NOT be replaced with fabricated original text.

#### Scenario: Source changes after extraction

- **GIVEN** an assertion extracted from a span in source revision S1
- **WHEN** source S2 changes that text
- **THEN** the assertion still refers to S1 and an explanation does not silently quote S2 as its evidence.

#### Scenario: Evidence span is invalid

- **WHEN** a proposed evidence span exceeds its source bytes or names a mismatched source revision
- **THEN** validation rejects the evidence and dependent new assertions are not committed.

### Requirement: Assertions preserve origin and epistemic lifecycle

Assertions MUST carry an attributed origin, typed claim, stance, and explicit lifecycle. Model extraction SHALL remain an interpretation with input evidence and extractor-version lineage. Promotion to accepted belief MUST record an authorized act or named policy decision. Persistence, repetition, and retrieval MUST NOT imply promotion.

#### Scenario: Model extraction is recorded

- **WHEN** an extractor proposes a claim from an episode
- **THEN** the workspace stores a proposed assertion with source and extraction lineage unless an explicit authorized acceptance decision is included.

#### Scenario: Stored proposed assertion is repeatedly summarized

- **GIVEN** a proposed assertion with no acceptance decision
- **WHEN** multiple agents retrieve or summarize it
- **THEN** its lifecycle remains proposed and the derived summaries do not silently become accepted evidence of its truth.

### Requirement: Claims are qualified by context and time

Assertions MUST identify applicable scope/context and distinguish valid time from recorded time. Hypothetical claims SHALL remain isolated from operational belief views. Unknown/open bounds MUST remain explicit. A current-belief selection SHALL declare its effective-time policy and pinned workspace revision.

#### Scenario: A future change is learned early

- **GIVEN** an accepted claim recorded today but valid only from a future date
- **WHEN** a belief view asks what applies today
- **THEN** it does not substitute that future claim for the currently applicable value.

#### Scenario: A hypothesis is useful to a planner

- **WHEN** a planner records a claim in a hypothetical task context
- **THEN** ordinary project memory excludes it unless a separate authorized operation promotes it into that operational context.

### Requirement: Disagreement and unknown remain explicit

Incompatible claims SHALL be retained with attribution and evaluated for conflict under declared scope, time, and predicate policies. Resolution MUST be recorded explicitly. Missing or unretrieved evidence MUST NOT become a negative assertion without an authorized completeness basis for the relevant relation, scope, and revision.

#### Scenario: Retrieved snippets omit a prerequisite

- **GIVEN** a partial retrieval containing no recorded blocker
- **WHEN** a caller proposes that no blocker exists solely from that result
- **THEN** the proposal remains unsupported and the memory does not store accepted absence as a consequence of partial retrieval.

### Requirement: Derivations capture complete alternative supports

Each derivation MUST record all required premise IDs, rule ID/version, evaluation revision/scope, and completeness assumptions. Alternative justifications MUST be represented separately. A conclusion SHALL be eligible only with a complete eligible grounded justification; unsupported circular conclusions MUST NOT sustain themselves.

#### Scenario: One independent justification is withdrawn

- **GIVEN** a conclusion supported by two independently eligible complete derivations
- **WHEN** a premise of only one derivation is retracted
- **THEN** that derivation becomes ineligible while the conclusion may remain supported by the other, with the surviving explanation identified.

#### Scenario: Conclusions only support each other

- **GIVEN** a cycle of derived claims with no eligible grounded premise
- **WHEN** support eligibility is evaluated
- **THEN** the cycle does not qualify as accepted support and cannot keep its conclusions eligible.

### Requirement: Corroboration respects evidence ancestry

Extraction, quotation, summarization, and consolidation records MUST retain source ancestry. Distinct records or agents SHALL NOT imply independent evidence. Corroboration policies MUST identify shared roots and declared independence assumptions. Cyclic ancestry MUST be rejected.

#### Scenario: Three summaries share one source

- **GIVEN** three summaries ultimately derived from one source snapshot
- **WHEN** a belief policy assesses corroboration
- **THEN** it identifies the common source ancestry and does not count the summaries as three independent observations.

### Requirement: Revision and withdrawal preserve meaning

Supersession and retraction MUST be explicit attributed operations with reason and scope. Retraction SHALL withdraw support and trigger dependent eligibility updates without asserting the opposite. New corrections MUST preserve retained prior revision lineage, subject to current erasure and access policy.

#### Scenario: A mistaken observation is corrected

- **WHEN** an authorized correction supersedes or retracts a prior assertion
- **THEN** current views update its eligibility, dependent justifications are reevaluated, and the prior assertion is not silently rewritten as if the correction had always been known.

### Requirement: Explanations expose support availability

Explanations MUST identify source/evidence, assertion, derivation, rule, scope, and evaluation revision as applicable. They SHALL distinguish retained, content-pruned, erased, inaccessible, and corrupt support. Content pruning MUST NOT silently assert a claim's opposite, and erasure barriers MUST prevent explanations from revealing targeted data.

#### Scenario: Raw evidence was pruned under policy

- **GIVEN** a permitted retained claim whose original source bytes are content-pruned
- **WHEN** an authorized caller requests its explanation
- **THEN** the explanation reports the retained lineage and uninspectable source status without inventing a quote or claiming the source was inspected.

### Requirement: Action memories distinguish intent from outcome

Action intents, attempts, and observed outcomes MUST be distinct episode types. Completed-action assertions SHALL require an observed outcome or explicit attributed confirmation. Unknown outcomes MUST remain unknown and checkpoints SHALL reference the actual episode/revision state used for resumption.

#### Scenario: An agent plans an action without executing it

- **WHEN** an agent records an intention to test a device but no attempt or confirmed outcome
- **THEN** later recall may report the intention but cannot report that the device was tested.
