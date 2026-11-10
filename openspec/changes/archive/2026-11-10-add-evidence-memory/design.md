## Context

Mneme combines a human knowledge workspace with external agent memory. Its new typed-record model and revisioned workspace will supply identity, exact source snapshots, and transaction boundaries. This change defines what the stored memory means; it is not an extractor implementation or a new query engine.

The [W3C PROV data model](https://www.w3.org/TR/prov-dm/) provides useful distinctions among entities, activities, attribution, and derivation. We will use those concepts as design references without requiring RDF storage or claiming PROV conformance. The existing `OnixResearch/memory-ir` contracts should be assessed before implementing overlapping assertion, policy, or provenance kernels under [docs/reuse.md](../../../../docs/reuse.md); optional reuse requires an explicit interface and licensing assessment.

## Goals / Non-Goals

### Goals

- Preserve observations, statements, interpretations, plans, and outcomes without conflating them.
- Explain accepted or disputed beliefs using exact source revisions and complete derivation lineage.
- Support corrections, time-dependent validity, and independent alternative evidence.
- Prevent model-generated summaries from becoming independent sources for their own claims.
- Let retrieval and reasoning select a policy-defined view without mutating the underlying evidence record.

### Non-Goals

- Establishing real-world truth merely by storing a record or executing a rule.
- A universal ontology, calibrated probabilistic logic, or automatic resolution of every contradiction.
- Full extraction pipelines, vector indexes, or autonomous actions.
- Storing hidden chain-of-thought; explicit evidence, concise decisions, outcomes, and checkable derivations suffice.

## Decisions

### 1. Evidence and assertions are different records

A source snapshot records exact retained bytes, source identity, source revision/hash, acquisition activity, origin, and scope. An episode identifies an event or interaction with actor, event time if known, and related source snapshots. Evidence points to an exact source revision and a validated span or structured selector. Byte spans specify their offset convention; generated or normalized views preserve a mapping to the retained original rather than pretending to be original text.

An assertion contains subject, predicate, typed object, stance, asserted-by attribution, evidence references, origin category, and lifecycle. Model extraction is an interpretation activity with model/extractor/prompt version identifiers and a link to its input evidence. Direct user statements and tool observations remain attributed observations; they are not globally true by virtue of origin.

Alternative: store only normalized subject/predicate/object triples. Rejected because that erases source, attribution, modality, and the ability to inspect extraction errors.

### 2. Lifecycle is explicit and policy promotion is recorded

Initial lifecycle values are proposed, accepted, disputed, superseded, and retracted. A separate origin/modality distinguishes observation, authored statement, model extraction, hypothesis, and derived conclusion. These dimensions are not encoded by overloading confidence.

Promotion from proposed to accepted requires an authorized explicit act or a named policy decision. The decision records its policy version, actor, input revision, and relevant evidence. Committing a proposed assertion, retrieving it frequently, or summarizing it does not promote it. A policy may define a default current-belief view while the source assertions remain inspectable under access and retention rules.

Alternative: a single truth boolean or unqualified confidence number. Rejected because it collapses uncertainty, disagreement, acceptance policy, and evidence quality.

### 3. Context and two time axes qualify every claim

Assertions carry workspace/project/user/agent/task context as applicable and an explicit hypothetical-context identity when relevant. Scope inheritance is declared, not inferred from a matching label. Valid time describes when a claim applies; recorded time describes when Mneme learned or revised it. Unknown and open bounds remain distinct. A correction may change an effective period in a new recorded revision without rewriting what the agent knew previously.

Current-belief views require an explicit context, effective-time policy, and workspace revision. Hypothetical planning facts do not enter operational views without an explicit accepted change. A recent write is not inherently more authoritative than an older observation.

### 4. Conflicts and absence remain explicit

The model retains opposing or incompatible assertions. A conflict policy compares subject/predicate cardinality, stance, overlapping validity, and scope, and produces a disputed result with links to both claims. Different contexts or non-overlapping periods need not conflict. Resolution is a new attributed decision or evidence-backed assertion, not silent last-write-wins.

Missing records mean unknown unless a query relation has an explicit completeness declaration for its scope and revision. Partial retrieval cannot establish a negative claim. The Datalog capability owns evaluation rules; this model carries enough scope and completeness references to avoid inventing false facts from absence.

### 5. Each derivation records one complete justification

A derivation record identifies its conclusion, all premises required by that particular proof, rule ID/version, evaluation workspace revision, evaluation scope, and relevant completeness assumptions. Separate derivation records represent alternatives: all premises within one derivation are required, while any independently eligible complete derivation can support the conclusion.

Eligibility is evaluated against current authorization/retention barriers as well as the pinned data snapshot. A derivation must have a grounded finite explanation through eligible assertions to evidence or an explicitly authored premise. Circular conclusions with no grounded support cannot sustain themselves. Rule changes invalidate eligibility of old conclusions for a view requiring the new rule version; historic derivations remain labelled historic when retained.

Alternative: save only the producing rule ID or one union of all known premise IDs. Rejected because it cannot distinguish alternative support or correctly retract one failed proof.

### 6. Root evidence ancestry controls corroboration

Extraction, quotation, summarization, and consolidation activities carry ancestry edges to their source evidence. Independence is never inferred solely from different record IDs, different agents, or multiple summaries. The system can report distinct root evidence sets and any unresolved independence assumption. Cyclic ancestry is rejected.

Confidence is stored with its method and meaning. Combining it into a belief score requires a named policy; the model does not multiply or count scores as independent probabilities by default.

### 7. Revision and retention compose without falsifying history

Supersession links old and new assertions with a reason and validity scope. Retraction withdraws an assertion's eligibility and triggers dependent-support invalidation; it does not assert the logical opposite. Correction does not destroy prior retained history.

Source availability is separately represented as retained, content-pruned, erased, inaccessible, or corrupt. A declared retention policy may prune raw source bytes while explicitly retaining permitted assertion/provenance records. That makes source inspection unavailable; it does not automatically make the historical claim false. Explicit forget targets evidence and dependent semantic copies according to the retention plan, preventing a summary from retaining data the user requested erased. Retention owns those barriers and deletion outcomes.

### 8. Plans, attempts, and outcomes have distinct event types

Action-intent episodes describe proposed future action. Attempts identify an actual invocation. Observed-outcome episodes cite tool output, receipts, or another explicit observation. Checkpoints reference these records and the committed revision needed to resume. A planner saying an action should happen cannot create a completed-action memory. If execution outcome is unknown, the memory records unknown and permits later reconciliation.

## Risks / Trade-offs

- Rich provenance increases record volume. Small immutable records and bounded explanation expansion should precede aggressive consolidation.
- Entity resolution can be wrong. Proposed identity merges need explicit evidence and reversible lineage, rather than automatically combining all matching labels.
- Conflict policies are domain-specific. The first version should provide simple declared cardinality/stance rules and expose unresolved disputes.
- Pruned sources reduce auditability. Explanations must disclose uninspectable evidence instead of reconstructing a quotation from a summary.
- Current erasure barriers intentionally limit historical reconstruction. Privacy/retention obligations override a promise to replay every past answer.

## Migration Plan

1. Add source, episode, evidence, assertion, and derivation variants to the versioned record schema.
2. Implement explicit recording and explanation before automated extraction or consolidation.
3. Introduce policy promotion, conflict views, and revision/retraction using small deterministic fixtures.
4. Add extraction and reasoning adapters only after they can produce the same evidence contract.
5. Import existing plain memories as attributed legacy assertions in the proposed lifecycle, with unknown fields explicitly marked; do not infer acceptance or provenance that was never retained.
