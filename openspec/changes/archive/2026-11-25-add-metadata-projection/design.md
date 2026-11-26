# Design: SQLite metadata projection index

## Authority and Consistency

The immutable Preserves envelope blobs and the `record_membership` / `records` / `retention_suppressions` ledger tables remain authoritative. The `entities`, `relations`, and `documents` tables in `ledger.sqlite3` are a derived projection maintained inside the exact SQLite `Immediate` transaction of every commit, retention barrier, restore-ledger application, migration, and recovery rebuild.

## Update, Migration, and Rebuild

- **Commit**: `insert_prepared_commit` upserts committed `Entity`, `Relation`, and `Document` records, deletes dropped records, and removes `Forgotten` suppressions inside the commit transaction.
- **Restore**: `apply_restore_suppression_ledger` removes `Forgotten` rows inside the same transaction that clears `restore_pending`.
- **Migration**: `open_handle` checks `metadata_projection_format` in `meta`; if absent, it creates the projection tables/indexes and populates them from active verified blobs in one transaction.
- **Recovery**: `Workspace::recover` clears and deterministically rebuilds the tables from verified snapshot records.

## Alternatives Considered

- **Querying raw `records` + scanning blobs**: O(N) blob I/O for `external-id` deduplication; rejected because ingestion pipelines require O(log N) indexed lookup.
- **Separate SQLite database**: complicates cross-process transactional consistency with `ledger.sqlite3`; keeping projection tables inside `ledger.sqlite3` gives atomic commit/rollback.
