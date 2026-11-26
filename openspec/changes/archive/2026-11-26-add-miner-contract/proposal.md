# Add external miner contract (`mneme.miner-proposal.v1`) and `mneme miner run`

## Why

Multiple external consumers (`x-bookmarks-mneme`, `OnixResearch/vein --emit-mneme`, `.cairn/` / `onix-insights-mneme`, and PDF companion derivation) need to emit structured proposals into Mneme vaults without embedding a heavy C FFI / dynamic plugin host or hand-rolling raw `WorkspaceCommand` JSON against `ledger.sqlite3`. Issue [#103](https://github.com/OnixResearch/mneme/issues/103) defines a minimal, versioned stdin/stdout data contract (`mneme.miner-request` v1 and `mneme.miner-proposal` v1) and a bounded `mneme miner run` runner.

## What Changes

- Define and validate `mneme.miner-request` v1 and `mneme.miner-proposal` v1 in `mneme-core` (`mneme_core::miner`), keeping all mined assertions strictly `proposed`, rejecting `accepted`/`disputed` beliefs, `decision` records, `retention-directive` records, and predecessor overwrites, and enforcing resource bounds (`maxRecords`, `maxBytes`, `maxWallClockMs`).
- Implement `mneme miner run <ROOT> --scope <SCOPE> --exec <BIN> [-- args...]` in `mneme-cli` using direct `sh -c`-free process execution with a clean minimal environment, bounded stdin/stdout/wall-clock limits, verbatim-quote span verification when present, deterministic idempotency keys over `(minerId, baseRevision, newCursor)`, and durable cursor persistence via `mneme-store` job claims.
- Support both inline base64 `bytes` and streaming `filePath` references in `sourceBlobs`.

## Capabilities

### New Capabilities

- `miner-contract`: versioned out-of-process miner request/proposal contract and bounded `mneme miner run` runner.

### Modified Capabilities

None. Existing `mneme workspace commit` and `mneme document import-batch` paths remain unchanged.

## Dependencies

- `add-canonical-workspace`: atomic workspace transactions, blob staging, and idempotency keys.
- `add-agent-memory-api`: versioned tagged-JSON record transport and scope authorization.

## Impact

Adds `mneme_core::miner` in `mneme-core`, `crates/mneme-cli/src/minercmd.rs` and `MinerCmd` dispatch in `mneme`, and integration tests in both repositories. No kernel rule or default behavior changes.
