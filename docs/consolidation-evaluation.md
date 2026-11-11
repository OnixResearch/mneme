# Consolidation evaluation

Status: 2026-11-11. These suites exercise the consolidation proposal and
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
