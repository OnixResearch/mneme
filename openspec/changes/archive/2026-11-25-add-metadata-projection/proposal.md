# Add SQLite metadata projection index and read CLI commands

## Why

Listing imported documents or resolving entities by `external-id` previously required scanning every committed Preserves blob in the workspace. Issue [#89](https://github.com/OnixResearch/mneme/issues/89) requires a transactionally maintained SQLite metadata projection and read-only CLI commands backed by it.

## What Changes

- Maintain SQLite projection tables (`entities`, `relations`, `documents`) with secondary indexes (including partial indexes on `external_id`) inside `mneme-store` commit, retention-suppression, restore-ledger, open-time migration, and `recover` transactions.
- Expose bounded keyset-paged store read methods (`query_entities`, `query_relations`, `query_documents`) and single-record lookup (`current_record`) on `mneme_store::Workspace`.
- Expose read-only CLI commands `mneme document list`, `mneme entity find`, and `mneme record show` with JSON output.

## Capabilities

### New Capabilities

- `metadata-projection`: transactional SQLite metadata projection for entities, relations, and documents plus single-record lookup and read-only CLI inspection.

### Modified Capabilities

None. Prerequisites `add-canonical-workspace`, `add-asciidoc-documents`, and `add-retention-and-retraction` retain their existing contracts.
