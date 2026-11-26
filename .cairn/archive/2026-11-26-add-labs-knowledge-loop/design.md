# Design: Universal Lab-Run Receipt Ingestor & Labs Knowledge Loop (`mneme.lab-run.v1`)

## 5-Bridge Self-Improving Knowledge Loop Contract

The Onix research stack closes an evidence-backed, non-promoting feedback loop across five explicit boundaries:

1. **Bridge 1 — `*-labs -> Mneme` (Lab Publication to Durable Receipts):**
   Every Onix lab (`memory-lab`, `environment-lab`, `data-lab`, `security-lab`, `systems-lab`, `fabric-lab`, `trace-lab`) writes completed runs to a fresh directory and creates an empty `COMPLETE` marker file last. `mneme lab ingest` consumes only completed, confined directories and commits immutable BLAKE3 `SourceRevision` blobs plus `oracle_verdict` (`receipt-kind = lab_run`) and `proposed` `denied_because` records in one atomic revision.
2. **Bridge 2 — `Mneme -> Campaign` (Read-Only Frontier Derivation):**
   `mneme lab frontier` opens the vault strictly read-only (`Workspace::open_read_only`) and evaluates the standing stratified Datalog bundle [examples/labs-knowledge-loop-rules.json](../../../examples/labs-knowledge-loop-rules.json) (`mneme.labs-knowledge-loop`, version `1`). It surfaces `staleLabVerdicts`, `unblockedLabRetests`, `activeNoGoBlockers`, and prioritized `campaignCandidates` with full Datalog honesty metadata (`status`, `exhaustive`, `truncated`, `coverage`, `work`).
3. **Bridge 3 — `Campaign -> Kiln` (Scoped Work Dispatch):**
   `Campaign` inspects `campaignCandidates` (all tagged `nonPromotion: "proposed_only"`) and dispatches bounded, fenced retest or mitigation work orders through `Kiln` claims—never executing unreviewed mutations directly from Datalog output.
4. **Bridge 4 — `Data-Lab -> Mneme` (Split Hygiene & Contamination Quarantine):**
   `data-lab` audits split hygiene (`data-lab.rsi-split-audit.v1`) and curation budgets (`data-lab.report.v1`). Any held-out label leak (`held_out_labels_used_for_ranking = true`) or quarantined train collision (`population.quarantined_total > 0`) becomes a `proposed` `denied_because` blocker tied to the audited target revision.
5. **Bridge 5 — `RSI-Lab <-> Mneme` (Bounded Candidate Evaluation & Retesting):**
   `rsi-lab` candidates and mitigations bind to pinned target revisions and `mitigates(Unblocker, Blocker)` edges; once re-evaluated under a lab suite and recorded with `retested_with(Target, Unblocker)`, the frontier removes the cleared blocker from `unblocked_lab_retest` and `lab_no_go_blocker` while preserving immutable historical receipts.

## Explicit Non-Promotion Invariant

Lab ingestion **never silently promotes product beliefs or mutates code**:

- Every `oracle_verdict` (`receipt-kind = lab_run`), verdict edge (`verifies` / `falsifies` / `inconclusive_for` / `no_go_for`), `blocker` entity, and `denied_because` relation carries `properties.status = proposed` (symbol).
- Every detected failed or `no_go` arm/control also emits a `Proposal` record (`proposal-kind = denied_because`, `status = proposed`) pointing at the `denied_because` relation candidate.
- Promoting an engineering conclusion or changing code requires an explicit reviewed decision outside the lab ingestor, matching Mneme's [oracle-verdicts](../../../docs/oracle-verdicts.md) and non-promotion contracts.

## Fail-Closed Publication & Security Checks

Before opening or modifying the Mneme workspace, `mneme lab ingest` validates:

1. `<RUN_DIR>` exists and is a directory.
2. `COMPLETE` exists inside `<RUN_DIR>` as a confined regular file. There is intentionally **no** `--allow-incomplete-marker` or bypass flag.
3. Every artifact read (`COMPLETE`, `inputs.json`, `results.json`, `receipt.json`, `qualification.json`, `public_tasks.json`, `run.json`, `sample.json`, `summary.md`) is canonicalized and verified to reside inside canonical `<RUN_DIR>` (rejecting symlink escapes and dangling symlinks), must be a regular file, and must not exceed `64 MiB`.
4. Recognized layouts:
   - `standard`: `inputs.json` + `results.json` (+ optional `summary.md`)
   - `qualification`: `qualification.json` + (`receipt.json` or `public_tasks.json`, retaining both when present + optional `summary.md`)
   - `trace`: `run.json` + `sample.json` (+ optional `summary.md`)
5. Primary input and result files must parse as valid JSON objects; optional `public_tasks.json` must parse as valid JSON; optional `summary.md` must be valid UTF-8.

## `mneme.lab-run.v1` Canonical Record Graph

All records for one lab run commit atomically in one `CommitCommand`:

- **Immutable BLAKE3 `SourceRevision` blobs** (`schema-version = 5`, `ContentDigest::of_source_bytes`): one per retained artifact (`application/json` or `text/markdown`), bound to `verdict_id`.
- **Entities (`schema-version = 1`):**
  - `lab`: `lab:entity:<lab>`
  - `lab_target`: `lab:target:<lab>:<suite>`
  - `repo` (when `target_repo` is supplied or inferred; reuses an existing indexed `:repo` entity in the same scope when its label matches)
  - `target_revision` (when `target_rev` is supplied or inferred): `lab:revision:<repo_or_lab>:<target_rev>`
  - `oracle_verdict`: `lab:verdict:<lab>:<suite>:<metrics_digest>` with `properties`: `schema = "mneme.lab-run.v1"`, `receipt-kind = :lab_run`, `oracle-kind = :lab_run`, `lab`, `suite`, `layout`, `outcome` (`:verified | :falsified | :inconclusive | :no_go`), `metrics-digest`, `inputs-digest`, `results-digest`, optional `summary-digest`, optional `target-repo`, optional `target-rev`, optional `toolchain-digest` (BLAKE3 of `--flake-lock`), `blocker-count`, and `status = :proposed`.
  - `blocker`: one per detected failed or `no_go` arm/control (`status = :proposed`).
- **Relations (`schema-version = 1`):**
  - `owned_by_lab(Target, Lab)`, `published_by(Verdict, Lab)`, optional `targets_repo(Target, Repo)`
  - `verifies` | `falsifies` | `inconclusive_for` | `no_go_for` from `Verdict -> Target`
  - `tested_at_rev(Verdict, Rev)`, `current_rev(Target, Rev)` (superseded via `predecessor` when a newer `target_rev` arrives, also emitting `supersedes_rev(NewRev, OldRev)`)
  - Strictly `proposed` `denied_because(Target, Blocker)` and `blocker_evidenced_by(Blocker, Verdict)` plus a `Proposal` record per blocker.

## Read-Only Frontier Bundle (`mneme.labs-knowledge-loop`)

The standing Datalog bundle [examples/labs-knowledge-loop-rules.json](../../../examples/labs-knowledge-loop-rules.json) uses only standard `entity/3` and `relation/3` base predicates with stratified negation over `complete-predicates = ["entity", "relation", "retested", "retested_blocker", "has_verdict_at_rev"]`:

- `stale_lab_verdict(V, T, TestedRev, HeadRev)`: verdicts whose `tested_at_rev` disagrees with `current_rev(T, HeadRev)`, `current_rev(Repo, HeadRev)` (via `targets_repo`), or a `supersedes_rev(NewerRev, TestedRev)` edge.
- `unblocked_lab_retest(T, B, U)`: `denied_because(T, B)` and `mitigates(U, B)` with `not retested(T, U)`.
- `lab_no_go_blocker(T, B, V)`: `denied_because(T, B)` evidenced by `blocker_evidenced_by(B, V)` or `no_go_for(V, T)` with `not retested_blocker(T, B)`.
- `open_lab_target_retest(T, HeadRev)`: targets whose current target or repo head revision has `not has_verdict_at_rev(T, HeadRev)`.

See [docs/labs-knowledge-loop.md](../../../docs/labs-knowledge-loop.md) for CLI examples and JSON schemas.
