# Consolidation evaluation

Status: 2026-11-12. These suites exercise the consolidation proposal and
acceptance boundaries; they are not a benchmark claim or evidence that a
scheduler/model generator is enabled.

| Suite | Extraction validity | Evidence preservation | Downstream usefulness |
| --- | --- | --- | --- |
| `consolidation/summary` | Deterministic summaries and an optional extractor produce exact source-linked proposals; fabricated quotes are rejected. | Premises retain exact input revision, span, ancestry root, and recorded time. | The controlled reader comparison is now implemented; no model usefulness result is claimed until its pinned held-out run is retained. |
| `consolidation/promotion` | Supported proposals remain distinct from accepted assertions; disputes stay pending. | Acceptance rechecks base, target, source, support, and terminal state. | Acceptance/idempotency behavior is observed; no benchmark score is claimed. |
| `consolidation/invalidation` | No new extraction from forgotten/pruned bytes. | Forgot blocks acceptance; pruning preserves a claim envelope while refusing quotation. | Not scored; invalidation is a correctness gate, not a usefulness result. |

The suites also cover partial-run retry without duplicate proposals, later
ingestion not superseding an authored assertion, stale acceptance, repeated
acceptance, and explicit conflict reporting. The [evaluation schema](evaluation-schema.md)
records the report/stage contracts. No scheduler or model-based generator is
enabled by these results.

## Registration, suppression, and receipts

Registration refuses a proposal whose premise is forgotten, pruned or corrupt
where it quotes bytes, or altered; the refusal is a `RegistrationRefusal` with
the same conflict kinds acceptance uses. Suppression drops the derived content
and keeps only the proposal identity and the reason. A workspace receipt lists
each source of the scope that was not usable as `source is <availability>`.
`registration_refuses_premises_that_are_not_quotable`,
`suppression_keeps_only_the_identity_and_reason`,
`forgotten_premises_suppress_in_flight_outputs`, and the integration cases
`a_forgotten_source_yields_no_proposal` and
`a_pruned_source_is_skipped_with_its_reason` pin these boundaries.

## Opt-in supervised model extraction

The engine now has an explicit model-backed workspace entry point,
`consolidate_workspace_with_model`; the existing `consolidate_workspace`
path and deterministic generator remain the default. A job that declares an
extractor cannot silently fall back to deterministic output: absent or
mismatched runtime configuration is reported as unavailable/failed.
The deterministic-only `Executor::process_summary` API also refuses a job
with a declared extractor rather than emitting falsely model-attributed
summaries.

The shared supervised JSON worker receives only the exact retained source
text, its byte-base offset, and host-selected opaque entity handles. Its
OpenAI-compatible chat-completions response must contain a strict
`mneme.extractor-output/v1` claim envelope. The host resolves handles against
the pinned workspace, checks text-relative spans and exact quotes, then records
source-absolute spans. Valid citations do not establish semantic support;
generated interpretations remain pending hypotheses for existing review and
acceptance. Source instructions cannot change worker configuration or
acceptance authority.

Each worker call has a durable content-free reservation for exact serialized
input bytes, output bytes and wall time. The supervisor uses a monotonic
deadline, bounded output and cancellation, and reaps the worker before
returning. Progress retains digests, identities, proposal ids, byte counts,
status, observed elapsed time and available token usage, never request or
response text. A content-free digest of fully captured worker stdout is
computed before model-schema parsing. `declared_work_ms` remains separate from
`observed_elapsed_ns`; absent usage remains explicitly unavailable. An
unresolved attempt is not automatically replayed, and current source
availability, scope, eligibility and base are rechecked before commit.

Synthetic JSON worker fixtures are labeled as such and are contract evidence
only. The frozen Ornith 9B extractor was invoked through this workspace path on
2026-11-14. All its development and held-out calls were classified `malformed`,
no proposal was committed, and measured usage and elapsed time were retained.
Deterministic consolidation remains the default. See
[Host-pinned model experiments](benchmarks.md#host-pinned-model-experiments-2026-11-14)
for the receipts, the diagnosed output defects and the stop decision.

The separate `consolidation/model-extraction` suite, owned by the
`bounded-model-extraction` capability, pins two production-boundary refusals:
`declared-model-without-runtime-is-unavailable` requires an explicit
unavailable mode with no committed proposal or revision change, and
`zero-model-call-budget-refuses-before-dispatch` requires a refusal before
workspace unchanged.

## Controlled downstream consolidation comparison

`mneme_eval::reader::experiment::consolidation::run` evaluates
source-only lexical recall, deterministic production consolidation, and an
optional production model-extractor job over identical visible time-cut source
sets. Each question uses a fresh workspace and the same visible entity roster,
reader configuration, recall/context budgets, and pending-only review policy.
The model condition is explicitly unavailable when no extractor is configured;
it never falls back to deterministic output under a model identity.

The content-free report binds task/fixture/scoring identities, per-question
source-preservation digests, job and idempotency identities, observed commits and
evidence revisions, lifecycle/uncertainty/conflict counts, reader citations and
correctness, failure codes/digests, request/output identities, context sizes,
declared work, operation wall time, model elapsed time, and usage when supplied.
Ranked recall has a non-exhaustive source extent, so a successfully processed
consolidation job may retain engine status `partial` while the experiment arm is
`complete`. That arm status means all bounded job outcomes and reader
observations were measured; the job status remains visible and is not an
exhaustive-source claim. Skipped inputs, failed jobs, or incomplete reader
observations still make the arm incomplete and suppress aggregate metrics.
Known-answer correctness is scored only after the reader call, unknown answers
are scored as explicit abstentions, and unscored questions are excluded from
quality metrics. Time-cut correctness makes correction handling auditable;
disputed/superseded lifecycle and uncertainty counts record conflict handling
without promoting proposals to accepted knowledge. Raw source text, expected
values, model requests, and model outputs are not retained.

The synthetic scripted-reader regression is code-level contract evidence. The
host-pinned run on 2026-11-14 measured source-only and deterministic
consolidation at the same answer accuracy on both splits, with deterministic
proposals left pending. The model arm failed on every question because no
extractor output was schema-valid. See
[Host-pinned model experiments](benchmarks.md#host-pinned-model-experiments-2026-11-14).
