# Design: Document Fallback & Read-Only Cross-Vault `--attach` for `discover-relations`

## 1. Deterministic Document Entity Resolution (`crates/mneme-cli/src/relationscmd.rs`)
- Replace the hard `let Some(entity_id) = extract_local_ref(record, "entity") else { continue; };` filter in `collect_documents()` with a 3-tier resolution order:
  1. Explicit `"entity"` `local-ref` on the `Document` record.
  2. Existing active `Entity` in scope whose `external-id` equals `document:<logical_path>` or the document `RecordId` hex.
  3. Deterministic fallback to `record.record_id` (tracking `fallback_entity_documents: usize` in JSON output so callers see how many docs used fallback identity).

## 2. Read-Only Cross-Vault `--attach <VAULT_ROOT>:<SCOPE>`
- Accept repeatable `--attach <VAULT_ROOT>:<SCOPE>` on `mneme memory discover-relations`, opening each attached vault via `Workspace::open_read_only`.
- Extract canonical identifiers (`arXiv:*`, `doi:*`, `github.com/<owner>/<repo>`, shared entity labels, and TF-IDF tokens) across primary + attached scopes and emit cross-vault links strictly as `Proposed` relations (tagged with attached vault revision metadata, never mutating attached vaults).

## 3. Mixed-Scope Warning in `workspace status`
- Inspect distinct active `(scope.class, scope.local)` pairs in `workspacecmd.rs`; when the same `local` name appears under multiple scope classes (e.g. `project:onix-engineering` and `workspace:onix-engineering`), include a structured `"mixedScopeWarnings"` array in status JSON.

## Verification Plan
- Regression test in `crates/mneme-cli/tests/discover_relations.rs` importing `.adoc` files *without* `:entity-id:` and asserting `documentsScanned == 2`, `fallbackEntityDocuments == 2`, and non-zero proposed relations.
- Cross-vault test attaching a read-only (`chmod 0555`) secondary vault and verifying cross-vault `arXiv:`/`github.com/` proposed links are discovered with 0 writes to the attached vault.
- `just check`, `cargo-octet check -p mneme-cli`, and `cargo test --locked -p mneme-cli --test discover_relations`.
