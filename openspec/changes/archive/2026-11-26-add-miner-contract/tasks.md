# Tasks: add-miner-contract

- [x] 1.1 Define and validate `mneme.miner-request` v1 and `mneme.miner-proposal` v1 in `mneme-core`, enforcing `proposed`-only assertions, non-destructive additions, scope matching, and resource bounds.
- [x] 1.2 Implement `mneme miner run` in `mneme-cli` with direct `sh -c`-free execution, minimal environment, bounded wall-clock/output, verbatim-quote span verification, atomic commit, and cursor persistence.
- [x] 1.3 Add unit and CLI integration tests covering valid proposal batch commits, refusal of invalid/untagged/auto-promoted proposals, and idempotent replay.
