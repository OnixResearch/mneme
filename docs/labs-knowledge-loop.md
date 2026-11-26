# Labs Knowledge Loop (`mneme.lab-run.v1`)

Conventions on existing Mneme records (`source-revision`, `entity`, `relation`, `proposal` — zero schema changes to `mneme-core` or `mneme-kernel`), the universal CLI ingestor `mneme lab ingest`, the read-only frontier command `mneme lab frontier`, and the standing Datalog bundle [`examples/labs-knowledge-loop-rules.json`](../examples/labs-knowledge-loop-rules.json) (`id: mneme.labs-knowledge-loop`, `version: 1`).

Design and Cairn change records: [proposal.md](../.cairn/archive/2026-11-26-add-labs-knowledge-loop/proposal.md), [design.md](../.cairn/archive/2026-11-26-add-labs-knowledge-loop/design.md), [tasks.md](../.cairn/archive/2026-11-26-add-labs-knowledge-loop/tasks.md). Related oracle verdict conventions: [oracle-verdicts.md](oracle-verdicts.md).

## 5-Bridge Architecture

| Bridge | Direction | Responsibility |
| --- | --- | --- |
| 1. Publication | `*-labs -> Mneme` | `mneme lab ingest` retains immutable BLAKE3 blobs (`inputs.json`, `results.json`, `summary.md`, or qualification/trace equivalents) and commits `oracle_verdict` + `proposed` `denied_because` records atomically. |
| 2. Frontier | `Mneme -> Campaign` | `mneme lab frontier` opens the vault read-only (`Workspace::open_read_only`) and derives `staleLabVerdicts`, `unblockedLabRetests`, `activeNoGoBlockers`, and prioritized `campaignCandidates`. |
| 3. Dispatch | `Campaign -> Kiln` | `Campaign` converts `proposed_only` candidates into fenced `Kiln` work orders without mutating beliefs automatically. |
| 4. Data Hygiene | `Data-Lab -> Mneme` | Split-leakage and quarantine audits emit `proposed` blockers whenever `held_out_labels_used_for_ranking` is true or `quarantined_total > 0`. |
| 5. Retesting | `RSI-Lab <-> Mneme` | Candidate mitigations attach via `mitigates(Unblocker, Blocker)` and clear active blockers only once verified by `retested_with(Target, Unblocker)`. |

## Non-Promotion Invariant

Lab ingestion **never silently promotes beliefs or mutates product code**:

- Every `oracle_verdict` receipt, outcome relation (`verifies` / `falsifies` / `inconclusive_for` / `no_go_for`), `blocker` entity, and `denied_because` relation sets `properties.status = proposed`.
- Every detected failed or `no_go` arm/control emits an explicit `Proposal` record (`proposal-kind = denied_because`, `status = proposed`).
- Every entry in `campaignCandidates` carries `"nonPromotion": "proposed_only"`.

## Supported Lab Run Layouts & Fail-Closed Rules

`mneme lab ingest` requires `<RUN_DIR>/COMPLETE` (empty marker file written last) and **has no bypass flag**. Missing `COMPLETE`, malformed JSON, non-regular files, or symlinks escaping `<RUN_DIR>` fail closed with zero records committed.

| Layout | Primary Inputs | Primary Results | Optional Files |
| --- | --- | --- | --- |
| `standard` (`memory-lab`, `data-lab`, `security-lab`, `systems-lab`, `fabric-lab`, `environment-lab` baseline) | `inputs.json` | `results.json` | `summary.md` |
| `qualification` (`environment-lab` epistemic-foraging) | `receipt.json` (or `public_tasks.json`) | `qualification.json` | `public_tasks.json`, `summary.md` |
| `trace` (`trace-lab`) | `run.json` | `sample.json` | `summary.md` |

## CLI Usage

### Ingest a completed lab run

```sh
mneme lab ingest <VAULT_ROOT> <RUN_DIR> \
  --lab memory-lab \
  --suite correction-retraction-v1 \
  --target-repo OnixResearch/mneme \
  --target-rev b274a31 \
  --flake-lock /path/to/flake.lock \
  --scope workspace:onix-labs \
  --actor lab-ingestor
```

- `--suite`, `--target-repo`, and `--target-rev` are optional and auto-inferred from `inputs.json`/`results.json` (or layout equivalents) when present.
- `--flake-lock` hashes the exact file with BLAKE3 and records `toolchain-digest` on the `oracle_verdict` entity.
- `--idempotency-key` defaults deterministically to `lab-run:<lab>:<suite>:<metrics_digest>` derived from the BLAKE3 digests of primary inputs and results. Re-ingesting the identical run directory replays idempotently with `recordsWritten: 0`.

### Query the read-only frontier

```sh
mneme lab frontier <VAULT_ROOT> --scope workspace:onix-labs
```

`mneme lab frontier` opens `<VAULT_ROOT>` strictly read-only (`Workspace::open_read_only`), runs [`examples/labs-knowledge-loop-rules.json`](../examples/labs-knowledge-loop-rules.json) (or an override passed via `--rules`), and prints `mneme.lab-frontier.v1` JSON containing:

- `staleLabVerdicts` (`stale_lab_verdict(V, T, TestedRev, HeadRev)`)
- `unblockedLabRetests` (`unblocked_lab_retest(T, B, U)`)
- `activeNoGoBlockers` (`lab_no_go_blocker(T, B, V)`)
- `campaignCandidates` (priority-ordered candidate list for `Campaign` / `Kiln`)
- Full Datalog honesty fields: `status`, `exhaustive`, `truncated`, `coverage`, `work`, and per-relation `absenceEstablished` / `reason`.
