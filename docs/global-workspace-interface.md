# Global-Workspace Retrieval and Provisional Consolidation Interface (`#83`)

## Purpose and Engineering Non-Claims

This document specifies Mneme's opt-in **Global-Workspace read port** and **provisional consolidation write port** for external fast recurrent models and agent loops (issue `#83`, building on `#71` and preserving `#17` storage bounds).

**Explicit non-claims:**
- This interface is strictly a **durable external memory and truth-maintenance bus**.
- It makes **zero claims of consciousness, sentience, or subjective experience**.
- "Global Workspace" is used solely as a systems-architecture term for a narrow, budget-bounded, salience-ranked exchange channel between a fast transient working-state loop and Mneme's slow, source-attributed, retractable belief store.

## Relationship to `#17`, `#71`, and `mneme-kernel`

| Boundary | Guarantee |
| --- | --- |
| **No automatic belief promotion (`#71`)** | Every candidate accepted on the write port is committed strictly as `lifecycle = proposed` (`status = "provisional"`). It never appears in active beliefs or workspace queries until an explicit `promote` review commits a kernel-verified `DecisionKind::Acceptance` record. |
| **Zero retracted/superseded leakage** | The read port filters strictly through `mneme_memory::View::current_beliefs` at the requested point-in-time `--at`, reinforced by explicit lifecycle and retention-suppression checks. Retracted, superseded, withdrawn, and provisional claims are excluded from `items`. |
| **Snapshot/commit isolation (`#17`)** | Default lexical recall (`mneme_recall`), `mneme-kernel` proofs, and `#17` workspace snapshot/commit behavior are completely unchanged. Both ports are strictly opt-in. |
| **Clean provenance & selective retraction** | Every provisional proposal commits a canonical retained provenance `SourceRevision` blob plus a pinned `Evidence` record (linking any in-scope Mneme source IDs in `evidence_refs` as ancestry). Retracting either the source (`mneme memory retain retract --source <source_id>`) or the claim (`mneme memory retain retract --assertion <proposal_id>`) cleanly removes the derived belief without mutating unrelated claims. |

## 1. Narrow Global-Workspace Read Port

### CLI Contract

```sh
mneme memory workspace-query <WORKSPACE_ROOT> \
  --query "<text>" \
  [--scope <class:local>] \
  [--at <RFC3339>] \
  [--max-items <K>] \
  [--max-bytes <B>] \
  [--include-disputed]
```

### Library API (`mneme_cli::globalworkspace`)

- `WorkspaceQueryRequest` (`query`, `scope`, `at`, `max_items: u64`, `max_bytes: u64`, `disputed_policy: DisputedPolicy`, `actor`)
- `workspace_query(workspace: &mut mneme_store::Workspace, request: &WorkspaceQueryRequest) -> Result<BoundedWorkspaceBundle, WorkspaceError>`

### Output Schema (`mneme.global-workspace-bundle.v1`)

Compact, deterministic JSON guaranteed to satisfy:
1. `items.len() <= max_items`
2. `serialized_bytes == output.len() <= max_bytes` (returns an error if `max_bytes` is smaller than the minimal empty bundle envelope rather than emitting an over-budget payload)
3. Zero retracted, superseded, withdrawn, or provisional claims in `items`

```json
{
  "schema": "mneme.global-workspace-bundle.v1",
  "non_claims": "durable_external_memory_and_truth_maintenance_only_no_sentience_claims",
  "workspace_revision": "<hex>",
  "eligibility_generation": 0,
  "query": "tls port",
  "scope": "project:demo",
  "at": "2026-11-24T18:00:00Z",
  "budget": {
    "max_items": 4,
    "max_bytes": 2048,
    "items_returned": 1,
    "serialized_bytes": 742,
    "truncated_by_items": false,
    "truncated_by_bytes": false
  },
  "epistemic_summary": {
    "total_active_matches": 1,
    "retracted_or_superseded_excluded": 1,
    "provisional_excluded": 1,
    "conflicted_items": 0,
    "items_with_recent_retractions": 1
  },
  "items": [
    {
      "claim_id": "<record-id-hex>",
      "revision_id": "<revision-id-hex>",
      "subject_id": "<entity-id-hex>",
      "predicate": "workspace-claim",
      "claim_text": "Service alpha requires TLS 1.3 on port 8443",
      "stance": "affirm",
      "lifecycle": "accepted",
      "scope": "project:demo",
      "timestamp": "2026-11-24T17:55:00Z",
      "valid_time": {
        "kind": "bounded",
        "start": "2026-11-24T17:55:00Z",
        "end": null
      },
      "score": 1.25,
      "text_truncated": false,
      "source_refs": [
        {
          "evidence_id": "<record-id-hex>",
          "source_id": "<record-id-hex>",
          "source_revision": "<revision-id-hex>",
          "availability": "retained",
          "content_digest": "<sha256-hex>"
        }
      ],
      "conflict_flags": [],
      "recent_retraction_flags": [
        {
          "kind": "related_claim_retracted",
          "retracted_claim_id": "<record-id-hex>",
          "subject_id": "<entity-id-hex>",
          "predicate": "workspace-claim",
          "recorded_at": "2026-11-24T17:58:00Z"
        }
      ]
    }
  ]
}
```

### Epistemic Flag Semantics

- **`conflict_flags`**: Populated from `mneme_memory::View::conflicts` at `--at`. Whenever two active claims in scope conflict on the same `(subject, predicate)` (different affirmed values or affirm vs. deny), each returned item names its active conflicting sibling (`active_value_conflict` or `affirm_deny_conflict`). Disputed claims (when `--include-disputed` is set) also carry `disputed_lifecycle`.
- **`recent_retraction_flags`**: Metadata-only flags emitted when a claim on the same `(subject, predicate)` in the same scope was retracted (`related_claim_retracted`) or superseded (`related_claim_superseded`), or when a related evidence/source record was withdrawn (`related_source_retracted`). Retracted claim text and forgotten payloads are never included.

## 2. Provisional Consolidation Write Port

### Lifecycle: `propose -> validate -> promote | reject`

1. **Propose (`mneme memory propose-consolidation`)**:
   - Reads a JSON proposal payload (`--input <path>` or `-` for stdin) with required fields:
     - `source_digest` (non-empty string)
     - `session_id` (non-empty string)
     - `surprise_score` (finite non-negative number)
     - `claim_text` (non-empty string)
     - `scope` (valid `<class>:<local>` scope; `hypothesis:*` or operational scopes supported explicitly)
     - `evidence_refs` (non-empty array of non-empty strings)
   - Optional fields: `subject` (entity label or existing 32-hex entity ID), `predicate` (default `"workspace-claim"`), `valid_from` (RFC 3339, default `--at`), `valid_until` (optional RFC 3339).
   - Atomically commits a subject `Entity` (if needed), a retained provenance `SourceRevision` blob, a pinned `Evidence` record, and a `Proposed` `Assertion` (`Origin::ModelExtraction`).
   - Returns `mneme.provisional-consolidation-receipt.v1` with `"status": "provisional"`, `"lifecycle": "proposed"`, `"promoted": false`, plus `proposal_id`, `source_id`, `evidence_id`, and `workspace_revision`.

2. **Validate (`mneme memory review-consolidation --proposal <ID> --action validate`)**:
   - Read-only inspection verifying that the proposal is still `proposed`, not suppressed/withdrawn, backed by retained eligible evidence, and checking whether promotion at `--at` would conflict with any existing active beliefs.
   - Returns `mneme.consolidation-review-receipt.v1` with `"mutated": false`, `"valid"`, `"promotable"`, `"has_conflicts"`, `"conflicting_claim_ids"`, and `"issues"`.

3. **Promote (`mneme memory review-consolidation --proposal <ID> --action promote`)**:
   - Re-runs validation fail-closed; refuses if non-provisional or lacking eligible retained evidence.
   - Commits a kernel-verified `DecisionKind::Acceptance` decision and `Lifecycle::Accepted` assertion revision through `mneme_memory::Engine::commit`.

4. **Reject (`mneme memory review-consolidation --proposal <ID> --action reject`)**:
   - Commits a kernel-verified `DecisionKind::Retraction` decision and `Lifecycle::Retracted` assertion revision on a `proposed` assertion, permanently preventing promotion.

5. **Post-Promotion Retraction**:
   - Retracting either `--source <source_id>` or `--assertion <proposal_id>` via `mneme memory retain retract` cleanly removes the promoted claim from all subsequent `workspace-query` and `beliefs` calls while leaving unrelated claims intact.

## 3. Evaluation Hook for `memory-lab#25` and `environment-lab#14`

- **`OnixResearch/memory-lab#25` (fast-weight sidecars vs. retractable Mneme):** Harness drivers can submit novel facts through `propose-consolidation` + `review-consolidation --action promote`, flush fast working context, query via `workspace-query` under matched item/byte budgets, and execute selective retraction (`retain retract --source` / `--assertion`) to verify zero retraction leakage and zero collateral interference on unrelated claims.
- **`OnixResearch/environment-lab#14` (epistemic-foraging benchmarks):** Epistemic-foraging agents can invoke `workspace-query` with strict `--max-items` / `--max-bytes` budgets and consume explicit `conflict_flags` and `recent_retraction_flags` to detect stale/retracted traps and conflicting active claims before committing irreversible actions.
