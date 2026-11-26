# Why

A 5-vault reconciliation audit (`onix-fleet-mneme`, `onix-insights-mneme`, `onix-labs-mneme`, `rsi-lab-mneme`, `x-bookmarks-mneme`) exposed a silent mechanical bug in `mneme memory discover-relations` and two cross-vault friction points:

1. **`collect_documents()` scans `0/838` real documents (`crates/mneme-cli/src/relationscmd.rs:193`):** It drops every `Document` whose payload lacks an explicit `"entity"` `local-ref` (only emitted when `:entity-id:` is manually declared in `.adoc`). Across all 4 document vaults, 0 of 838 real `.adoc` files set `:entity-id:`, so `discover-relations --dry-run` returns `documentsScanned: 0` everywhere.
2. **No cross-vault read-only `--attach` discovery:** Cross-vault citation (`arXiv:`/`github.com/`), shared-entity, and lexical bridge discovery currently requires ad-hoc external scripts instead of a read-only `--attach` pass.
3. **Silent mixed-scope splits:** `onix-insights-mneme` accumulated `01..11` under `project:onix-engineering` and `12..16` under `workspace:onix-engineering` without `workspace status` surfacing a scope-split warning.

**Vault Sources:** `onix-insights-mneme` (`13-mneme-post-merge-audit-invariants.adoc`, `16-ecosystem-swarm-invariants-and-lessons-2026-11.adoc`, `17-cross-vault-reconciliation-bridges-2026-11-26.adoc`); `x-bookmarks-mneme` (`papers/arxiv-2611.29709.adoc`, `papers/arxiv-2409.14252.adoc`, `bookmarks/2026-10-25-2114481827650093089.adoc`).

# What Changes

- Update `crates/mneme-cli/src/relationscmd.rs` (`collect_documents`) to resolve document entity IDs with deterministic fallback (`"entity"` `local-ref` -> existing `Entity` with matching `external-id` -> `record.record_id`) and report `fallbackEntityDocuments` in JSON output.
- Add strictly read-only `--attach <VAULT_ROOT>:<SCOPE>` support to `mneme memory discover-relations` (`DiscoverOptions`) to emit cross-vault `proposed` citation/entity/lexical bridge candidates without duplicating blobs or violating `#71` non-promotion.
- Surface a non-fatal scope inventory / mixed-class warning in `mneme workspace status` when a vault mixes `project:<local>` and `workspace:<local>` for the same local name.
