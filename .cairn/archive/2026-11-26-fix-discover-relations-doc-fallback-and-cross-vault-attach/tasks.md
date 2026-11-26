# Tasks

## Phase 1 — Fallback Resolution & Read-Only `--attach` (`mneme-cli`)
- [x] Update `collect_documents()` in `crates/mneme-cli/src/relationscmd.rs` to fall back to matching `external-id` or `record.record_id` when `"entity"` is absent and emit `fallbackEntityDocuments`.
- [x] Add repeatable read-only `--attach <VAULT_ROOT>:<SCOPE>` to `mneme memory discover-relations` emitting strictly `Proposed` cross-vault links.
- [x] Add `mixedScopeWarnings` reporting to `mneme workspace status` when the same local scope name spans multiple scope classes.

## Phase 2 — Verification
- [x] Add regression tests in `crates/mneme-cli/tests/discover_relations.rs` for docs without `:entity-id:`, read-only `--attach` cross-vault discovery, and mixed-scope status warnings.
- [x] Verify `just check`, `cargo-octet check -p mneme-cli`, and live `--dry-run` against real vaults (`documentsScanned > 0`).
