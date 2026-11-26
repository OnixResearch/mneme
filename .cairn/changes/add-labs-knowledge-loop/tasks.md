# Tasks

## Phase 1 — Universal Lab-Run Receipt Ingestor & Labs Knowledge Loop (`mneme.lab-run.v1`)

- [x] Author Cairn change (`proposal.md`, `design.md`, `tasks.md`) under `.cairn/changes/add-labs-knowledge-loop/` documenting the 5-bridge `Mneme ↔ *-labs ↔ Campaign ↔ Kiln ↔ Data-Lab ↔ RSI-Lab` contract, `mneme.lab-run.v1` schema, and strict non-promotion invariant.
- [x] Author checked-in Datalog frontier bundle `examples/labs-knowledge-loop-rules.json` (`mneme.labs-knowledge-loop`, version `1`) and documentation `docs/labs-knowledge-loop.md`.
- [x] Implement `mneme lab ingest <VAULT_ROOT> <RUN_DIR>` in `crates/mneme-cli/src/labcmd.rs` and wire `mneme lab` in `crates/mneme-cli/src/main.rs` with fail-closed `COMPLETE`, JSON, and symlink-escape checks, BLAKE3 `SourceRevision` retention, `--flake-lock` toolchain digest, atomic single-revision commit, idempotent replay, and strictly `proposed` `denied_because` blockers.
- [x] Implement read-only `mneme lab frontier <VAULT_ROOT>` via `Workspace::open_read_only` evaluating `mneme.labs-knowledge-loop` with `mneme-datalog` and emitting deterministic `mneme.lab-frontier.v1` JSON (`staleLabVerdicts`, `unblockedLabRetests`, `activeNoGoBlockers`, `campaignCandidates`, and full Datalog honesty metadata).
- [x] Add comprehensive offline CLI integration tests in `crates/mneme-cli/tests/lab_ingest.rs` and validate all repo gates (`just fmt`, `just check`, `cargo test`, `cargo-octet`, `cairn status`, `cairn change graph`).
