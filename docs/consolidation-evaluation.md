# Consolidation evaluation

Status: 2026-11-12. These suites exercise the consolidation proposal and
acceptance boundaries; they are not a benchmark claim or evidence that a
scheduler/model generator is enabled.

| Suite | Extraction validity | Evidence preservation | Downstream usefulness |
| --- | --- | --- | --- |
| `consolidation/summary` | Deterministic summaries and an optional extractor produce exact source-linked proposals; fabricated quotes are rejected. | Premises retain exact input revision, span, ancestry root, and recorded time. | Not scored: no downstream task adapter is enabled in this slice. |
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
