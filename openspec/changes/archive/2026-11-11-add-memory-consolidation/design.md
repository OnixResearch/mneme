# Context

No runtime implementation exists. Consolidation organizes durable external memory; it does not update the model's parameters. A generated summary or extracted relation is an interpretation supported by particular evidence. Current [Letta Agent SDK memory](https://docs.letta.com/agent-sdk/memory) and [MemFS](https://docs.letta.com/concepts/memfs) are references for durable memory and context selection, while [CoALA](https://arxiv.org/abs/2309.02427) distinguishes memory writes from changes to model parameters. Mneme's acceptance and provenance rules remain its own contract.

# Goals / Non-Goals

## Goals

- Turn bounded episode and assertion batches into inspectable proposals with exact support.
- Preserve originals, conflicting accounts, independent ancestry, and unknown time.
- Make retry, stale acceptance, partial processing, and deletion races safe and visible.
- Keep summaries, factual assertions, and executable procedural changes distinct.

## Non-Goals

- Automatic truth discovery, weight training, lossless semantic compression, or approval inferred from the fact that a job ran.
- Physical source deletion, unsolicited retention changes, or overwriting authored knowledge without an explicit accepted operation.
- Autonomous rule execution or a scheduler that repeatedly accepts its own proposals.

# Decisions

## 1. Assess reuse before implementing policy

Follow the [repository reuse boundaries](../../../../docs/reuse.md). Before implementing overlapping planner, query, summary, or policy behavior, assess the existing [OnixResearch/memory-ir](https://github.com/OnixResearch/memory-ir) contracts against this change. Record reusable interfaces, semantic mismatches, scope/epoch/completeness obligations, and licensing boundaries. This proposal mandates neither an import nor source copying and makes no compatibility or license-grant claim. The assessment must precede kernel-policy implementation.

## 2. Pin a batch and preserve its coverage

A job records its stable identity/idempotency key, base workspace revision, authorized scope, input record IDs and exact revisions, consolidation policy version, extractor/model configuration if used, and applicable authorization/retention barriers. For range-based processing, the batch also records an explicit eligible source extent and the records actually reviewed.

Recall can select a useful batch, but top-k retrieval is not a complete census. The job retains all coverage, omitted-mode, timeout, and truncation metadata from recall. It cannot infer that an older assertion disappeared simply because no supporting record was retrieved. A job claiming to review an entire declared extent must enumerate and complete that extent rather than rely on similarity search.

Alternative: treat a transcript summary as the only durable record. Rejected because later correction and explanation require the retained evidence, and summaries can omit or reinterpret details.

## 3. Generate proposals before any canonical mutation

The job produces typed proposal records. Each proposal identifies the requested operation, target record IDs where relevant, its source/premise revisions, rationale, candidate text or typed fields, and the resulting assertion status if accepted. A proposed assertion remains proposed until a separate authorized acceptance operation validates it.

The initial implementation supports explicit acceptance and rejection. Programmatic acceptance policy is a later decision and must not be smuggled in as an implementation detail of scheduling. A successful consolidation run alone never constitutes acceptance. Generated summaries remain distinguishable from quoted source material even after acceptance.

## 4. Preserve ancestry and uncertainty

Every substantive proposed assertion or summary claim links to source spans/fields from exact retained revisions or to a complete chain of existing derivations. An extractor cannot attach a whole document as purported support when the relevant statement has no identified supporting passage. When support cannot be supplied, retain the candidate only as an unsupported hypothesis with that limitation; it is not eligible for acceptance as a supported assertion without additional evidence or an explicitly authored claim operation.

Mechanical validation checks source identity, exact revision, span/field existence, eligibility, and declared lineage. A valid citation does not establish that its text semantically entails a model interpretation. Record the interpretation's support assessment separately, including reviewer or policy identity/version and its outcome. Initial acceptance requires an explicit review of the proposed claim and cited evidence; it records that attributed judgment rather than labeling semantic correctness mechanically proven. Rejected or pending support assessments remain visible and cannot be silently converted into certified entailment.

Each support set records all premises used. Shared ancestry is deduplicated before measuring independent support, and existing independent support is retained on revisions. Model confidence, if recorded, is labeled as a model estimate, not a calibrated truth probability or a substitute for evidence.

Source-content pruning does not automatically retract a permitted assertion/provenance envelope. Such an assertion can be an explicitly identified input to a new proposal, with its original evidence marked unavailable. The worker may summarize that retained assertion but cannot quote, re-extract from, or claim to have checked the unavailable bytes. A proposal requiring those bytes is blocked until it has an eligible alternative basis; it is not repaired by inventing a passage.

## 5. Treat conflict and time as data

Preserve separate valid-time and recorded-time fields. Unknown or open valid-time bounds remain explicit. A new ingestion timestamp does not establish that a claim supersedes an older claim. Source-specific assertions can coexist as disputed accounts.

A supersession proposal must identify the prior assertion, the basis for supersession, and the intended valid-time relationship. Explicit corrections can justify a proposal; contradictory model output or a higher retrieval score cannot silently override an authored statement. Acceptance retains prior versions and independent support according to the evidence and retention contracts.

## 6. Bound processing and distinguish proposal readiness from job completeness

Jobs have time, source-count, output-size, and applicable model-call/resource budgets. States include `complete`, `partial`, `timeout`, `cancelled`, and `failed`. A completed source extent means it was reviewed under the recorded policy, not that every true fact was extracted.

On interruption, retain only fully formed candidates with individually validated provenance and label the parent job incomplete. Such candidates may be reviewed independently, but no whole-batch absence or global cleanup conclusion is allowed. A review cursor advances only over explicitly completed input units; a timeout or missing event cannot create a completed-coverage gap.

Retries with the same idempotency key resume or return the recorded run and existing proposal identities. A new policy/model version creates an identifiable new run; reconciliation checks existing proposals rather than duplicating accepted memory. Storing a model's hidden reasoning is not required: source references, structured rationale, operations, and provenance are sufficient review artifacts.

## 7. Revalidate acceptance at the command boundary

An acceptance command includes proposal identity, expected proposal revision, expected base workspace revision, and an idempotency key. The coordinator checks authorization, retained source eligibility, target revisions, current rule/policy constraints, schema validity, and the current retention barrier. A stale base or changed premise produces a conflict/revalidation result; it does not silently rewrite the proposal against newer evidence.

The user or authorized agent can explicitly request a regenerated/rebased proposal, review the resulting changes, and accept that version. One atomic workspace transaction records accepted operations and proposal disposition. A repeated acceptance returns the existing outcome rather than applying changes twice.

## 8. Keep procedures and source retention behind separate commands

A procedural lesson may propose an AsciiDoc runbook, a prompt/configuration change, a Datalog rule, or a Prolog rule bundle. It is not installed or executed by the consolidation worker. The relevant validator and command path must accept any executable change separately. Content inside episodes is evidence data and cannot grant privileges to the worker.

Consolidation never erases original sources or issues retention deletion operations. Retention is an explicit separate capability. If targeted evidence is explicitly forgotten while a job is running, suppress affected candidates and prevent retry/rebuild from restoring forbidden content or semantic copies. Source-byte pruning instead changes availability and blocks only operations requiring the unavailable bytes. Previously accepted derived records follow the retention/retraction contract rather than being silently re-created from a summary copy.

# Risks / Trade-offs

- Explicit review adds friction but prevents model interpretation from silently becoming canonical knowledge. Later acceptance policies need independent evaluation.
- Exact claim-to-source mappings are more work than whole-document summaries. Keep the first slice small and make unsupported hypotheses visible.
- Coverage cursors and idempotency must survive crashes together with proposal records; otherwise restarts may duplicate or skip work.
- A partial recall set can overrepresent one opinion. Preserve unresolved contradiction and never use retrieval rank as source authority.
- Retention can make old proposals unverifiable. Mark them blocked or unsupported rather than synthesizing replacement evidence.
- Cross-spec contract: the record model must represent proposal disposition, source revisions, support sets, and extraction configuration; the API must make acceptance a distinct compare-and-swap mutation.

# Migration Plan

There is no existing runtime data to migrate. Begin with a deterministic, explicit source batch and one reviewable summary/assertion proposal. Add an extractor adapter only after proposal and acceptance semantics pass. Scheduling is optional and uses the same job contract. Schema or policy changes preserve old proposal versions and require explicit revalidation before acceptance. Rollback disables the worker; accepted record revisions and their provenance remain readable, while unaccepted proposals can be rejected or regenerated without rewriting history.
