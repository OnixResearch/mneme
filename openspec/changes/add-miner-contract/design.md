# Design: External Miner Contract (`mneme.miner-proposal.v1`)

## Architecture

1. **Contract (`mneme_core::miner`)**:
   - `MinerRequest` (`format = "mneme.miner-request"`, `version = 1`) carries `scope`, `baseRevision`, optional `sinceCursor`, `limits` (`maxRecords`, `maxBytes`, `maxWallClockMs`), optional `snapshotPath`, and optional read-only `attachments`.
   - `MinerProposalDocument` (`format = "mneme.miner-proposal"`, `version = 1`) carries `minerId`, `minerVersion`, `baseRevision`, optional `newCursor`, `records` (Preserves tagged-JSON `RecordEnvelope`s), `sourceBlobs` (inline `bytes` or streaming `filePath`), and structured non-fatal `diagnostics`.
   - `validate_proposal` fails closed on unknown fields, mismatched `baseRevision` or `scope`, any `predecessor`, disallowed record kinds (`decision`, `retention-directive`, etc.), any `assertion` whose `lifecycle` is not `proposed`, any `proposal` whose `status` is not `proposed`, or exceeded resource bounds.
   - `miner_idempotency_key` hashes `(minerId, baseRevision, newCursor)` into a fixed-length deterministic key (`miner-v1-<64-hex>`).

2. **Runner (`mneme miner run`)**:
   - Claims an exclusive `JobClaim` in `mneme-store` for `(scope, exec)` to serialize concurrent runs of the same miner and persist `sinceCursor` / `newCursor` across runs.
   - Spawns `<BIN>` directly without a shell (`Command::new`), clearing environment variables except `PATH`, `LANG`, and `LC_ALL`, writing `MinerRequest` to stdin, and reading stdout up to `maxBytes + 1` within `maxWallClockMs`.
   - Verifies verbatim-quote byte spans (`SourceSpan`) on `evidence` and `document-anchor` records against proposed or committed `source-revision` blobs before committing.
   - Commits atomically via `Workspace::commit` with the deterministic idempotency key and saves `newCursor` in the job claim progress.
