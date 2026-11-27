# Design: Bounded Global-Workspace Retrieval & Provisional Consolidation Interface (#83)

## Non-Claims & Scope Boundary

This interface is framed **strictly as a durable external memory and truth-maintenance interface** for fast recurrent/agent loops. It makes **zero consciousness, sentience, or phenomenological claims**. "Global Workspace" is used solely in the systems-engineering sense of a narrow, salience-ranked, budget-bounded read/write memory bus between a fast transient loop and a slow authoritative store.

### Invariant Boundaries (#17, #71, Kernel)

1. **Zero automatic belief promotion (#71):** `propose-consolidation` constructs assertions exclusively via `mneme_memory::build_proposed_assertion` (`lifecycle = proposed`). Promoting a proposal to `accepted` requires an explicit `review-consolidation --action promote` command committing a kernel-verified `DecisionKind::Acceptance` record bound to the exact replaced workspace revision (`mneme_kernel::claim::revision_admissible`).
2. **Zero retracted/superseded leakage:** `workspace-query` reads from one pinned `mneme_memory::View` and filters strictly through `view.current_beliefs(&belief_view)` plus explicit lifecycle and suppression guards. Retracted, superseded, withdrawn, and provisional claims are never emitted as workspace items.
3. **Zero regression to `#17` or default recall:** Default lexical recall (`mneme_recall`), `mneme-kernel` proofs, and `#17` workspace snapshot/commit paths are not modified. The new port is purely additive and opt-in.

## Narrow Read Port (`mneme.global-workspace-bundle.v1`)

- **CLI:** `mneme memory workspace-query <ROOT> --query <TEXT> [--scope <SCOPE>] [--at <RFC3339>] [--max-items <K>] [--max-bytes <B>] [--include-disputed]`
- **Library:** `mneme_cli::globalworkspace::workspace_query(workspace, &WorkspaceQueryRequest)`
- **Contract:**
  - Hard budget guarantees: `items.len() <= max_items` AND `serialized_json.len() <= max_bytes` (with fixed-point exact `budget.serialized_bytes` reporting; refuses with `BudgetTooSmall` rather than emitting an over-budget payload).
  - Deterministic ranking: combines `mneme_recall::Service` lexical recall scores over the pinned revision with deterministic stem overlap (`mneme_recall::lexical_terms`), breaking ties deterministically by timestamp and `claim_id`.
  - Epistemic metadata per claim: `claim_id`, `revision_id`, `subject_id`, `predicate`, `claim_text`, `stance`, `lifecycle`, `scope`, `timestamp`, `valid_time`, `source_refs`, `conflict_flags`, and `recent_retraction_flags`.
  - `recent_retraction_flags` carries metadata-only references (retracted claim/source IDs, subject, predicate, timestamp) and never leaks retracted payload text.

## Provisional Consolidation Write Port (`propose -> validate -> promote | reject`)

- **CLI:**
  - `mneme memory propose-consolidation <ROOT> --input <PATH_OR_DASH> [--actor <ACTOR>] [--idempotency-key <KEY>] [--at <RFC3339>]`
  - `mneme memory review-consolidation <ROOT> --proposal <ID> --action <validate|promote|reject> [--actor <ACTOR>] [--policy <POLICY>] [--rationale <TEXT>] [--at <RFC3339>] [--idempotency-key <KEY>]`
- **Library:** `mneme_cli::globalworkspace::{propose_consolidation, review_consolidation}`
- **Provenance & Clean Retraction:**
  - Every provisional proposal atomically commits a retained canonical provenance `SourceRevision` blob (capturing `source_digest`, `session_id`, `surprise_score`, `claim_text`, `scope`, `evidence_refs`), a pinned `Evidence` record (linking any in-scope Mneme `SourceRevision` IDs listed in `evidence_refs` into `ancestry`), and a `Proposed` `Assertion` (`Origin::ModelExtraction`).
  - `validate` is read-only and checks lifecycle, evidence availability/eligibility, suppression status, and potential conflicts against active beliefs before promotion.
  - `promote` commits an attributed `Acceptance` decision + `Accepted` assertion revision through `mneme_memory::Engine::commit`.
  - `reject` commits an attributed `Retraction` decision + `Retracted` assertion revision on a provisional proposal.
  - Post-promotion retraction via `mneme memory retain retract --source <source_id>` or `--assertion <proposal_id>` cleanly withdraws/retracts the derived belief via `mneme_retention::Engine` without mutating unrelated claims.
