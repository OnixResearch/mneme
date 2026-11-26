## Context

Mneme's `ContentDigest` records `(algorithm, profile, boundary, bytes)`. Historically, `HashAlgorithm` only had `Sha256`, and several SQLite queries in `mneme-store` omitted `blobs.algorithm` or assumed `revisions.manifest_digest` was always SHA-256.

## Decisions

1. **Additive `revisions.manifest_algorithm` column**: Added as a nullable `TEXT` column (`ALTER TABLE revisions ADD COLUMN manifest_algorithm TEXT`) without bumping `LAYOUT_VERSION`. Legacy rows with `NULL` (or an unmigrated read-only database lacking the column) are interpreted as `sha256`. New genesis and commit rows write `'blake3'`.
2. **Algorithm dispatch across all store paths**: Every `blobs` and `revision_blob_changes` query selects `algorithm` so `ContentDigest` values carry their true `HashAlgorithm`, `payload::blob_path` resolves `blobs/<algorithm>/<ab>/<hex>`, and `payload::read` / `payload::stage` / `verify::hash_file` / `transfers::package_asset` hash using the digest's own algorithm.
3. **Mixed-algorithm snapshots on commit**: `create_commit_manifest` preserves the prior `ContentDigest` (e.g., `sha256`) for unchanged records carried forward from `prior.records` while hashing new records with the default `blake3` algorithm.
4. **Kernel invariance**: `mneme-kernel::hashing::Digest` operates purely on 256-bit `(hi, lo)` pairs and remains unchanged.
