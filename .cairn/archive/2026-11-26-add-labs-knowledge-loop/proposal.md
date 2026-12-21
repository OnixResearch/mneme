# Why

The OnixResearch labs (`memory-lab`, `environment-lab`, `data-lab`, `security-lab`, `systems-lab`, `fabric-lab`, and `trace-lab`) publish deterministic, self-contained experiment directories ending in an empty `COMPLETE` marker file, while downstream orchestration (`Campaign`, `Kiln`) and research loops (`data-lab`, `rsi-lab`) need a durable, content-addressed, queryable epistemic substrate to prevent re-running refuted hypotheses, detect stale benchmark verdicts after code changes, and surface newly unblocked retests.

Without a universal fail-closed ingestor and standing frontier rule bundle in `mneme`:

1. Lab runs remain isolated JSON directories on disk without BLAKE3 provenance blobs, revision bindings, or cross-lab relational structure.
2. Stale verdicts (benchmarks run against an older target revision after the target or repository advances) cannot be detected declaratively across labs.
3. Failed or `no_go` arms and controls have no canonical `proposed` blocker representation that `mitigates` / `retested_with` edges can later unblock for `Campaign` / `Kiln` dispatch without risking silent belief promotion.

# What Changes

- Document the 5-bridge `Mneme ↔ *-labs ↔ Campaign ↔ Kiln ↔ Data-Lab ↔ RSI-Lab` self-improving knowledge loop contract and the `mneme.lab-run.v1` receipt schema in [design.md](design.md) and [docs/labs-knowledge-loop.md](../../../docs/labs-knowledge-loop.md).
- Add CLI subcommand `mneme lab ingest <VAULT_ROOT> <RUN_DIR>` in [labcmd.rs](../../../crates/mneme-cli/src/labcmd.rs):
  - Strictly fail closed when `COMPLETE` is absent (no bypass flag), when JSON is malformed, or when any artifact symlink escapes `<RUN_DIR>`.
  - Support all three Onix lab layouts (`inputs.json` + `results.json`, `receipt.json`/`public_tasks.json` + `qualification.json`, and `run.json` + `sample.json`) plus optional `summary.md` and `--flake-lock` BLAKE3 toolchain digests.
  - Atomically commit immutable BLAKE3 `SourceRevision` blobs, `lab` / `lab_target` / `repo` / `target_revision` / `oracle_verdict` (`lab_run`) / `blocker` entities, revision lineage (`tested_at_rev`, `current_rev`, `supersedes_rev`), verdict edges (`verifies` / `falsifies` / `inconclusive_for` / `no_go_for`), and strictly `proposed` `denied_because` blockers with `Proposal` records.
  - Replay idempotently on identical run directories without minting duplicate revisions or records.
- Add read-only CLI subcommand `mneme lab frontier <VAULT_ROOT>` (via `Workspace::open_read_only`) executing the checked-in [examples/labs-knowledge-loop-rules.json](../../../examples/labs-knowledge-loop-rules.json) Datalog bundle (`mneme.labs-knowledge-loop`, version `1`) and emitting deterministic JSON (`mneme.lab-frontier.v1`) with `staleLabVerdicts`, `unblockedLabRetests`, `activeNoGoBlockers`, `campaignCandidates`, and complete Datalog honesty metadata (`status`, `exhaustive`, `truncated`, `coverage`, `work`).
- Add comprehensive offline CLI integration tests in [lab_ingest.rs](../../../crates/mneme-cli/tests/integration/lab_ingest.rs).
- Leave `mneme-core`, `mneme-kernel` proofs, and default recall/storage paths completely untouched.
