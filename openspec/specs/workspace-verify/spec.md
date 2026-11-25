# workspace-verify Specification

## Purpose

Provide a read-only, deterministic end-to-end physical integrity scrub for Mneme workspaces (`mneme workspace verify <ROOT> [--quick]`).

## Requirements

### Requirement: Read-only end-to-end workspace integrity scrub
The CLI SHALL provide `mneme workspace verify <ROOT> [--quick]` to audit a workspace's physical integrity read-only without acquiring the commit lock or modifying the ledger.

#### Scenario: Healthy workspace passes verification
- **WHEN** `mneme workspace verify <ROOT>` runs on an intact workspace
- **THEN** it exits `0` and prints a JSON summary with `healthy: true`, `blobsChecked`, `bytesVerified`, `recordsChecked`, and `revisionsVerified`

#### Scenario: Quick mode checks existence and size only
- **WHEN** `mneme workspace verify <ROOT> --quick` runs on an intact workspace
- **THEN** it exits `0` with `mode: "quick"` and `bytesVerified: 0` without re-hashing blob contents

#### Scenario: Corrupted, truncated, or missing blob fails with diagnostics
- **WHEN** a blob file has a corrupted byte, is truncated, or is deleted
- **THEN** `mneme workspace verify <ROOT>` exits non-zero and reports the exact affected `digest`, `records`, and `path` in `issues`

#### Scenario: Revision chain and manifest integrity are verified
- **WHEN** the `revisions` parent chain or reconstructed `manifest_digest` is tampered with
- **THEN** `mneme workspace verify <ROOT>` exits non-zero and reports the affected `revision` and `sequence`
