# Exchange memory records between devices

## Why

Sharing a folder vault carries note files between devices, but claims, evidence,
decisions and retention history remain in each device's private workspace. This
change closes that gap without synchronizing a SQLite workspace.

Issue: [#39](https://github.com/OnixResearch/mneme/issues/39).

## What Changes

- Add a signed record-exchange bundle profile that reuses the engine's strict
  Ed25519 verification boundary and carries authored records, required source
  bytes, note identities and forgotten-source barriers.
- Add `mneme exchange export`, `import` and `trust` commands for shared folders.
- Keep each device key and peer trust list in the user's configuration
  directory; never put private keys in the vault or exchange folder.
- Import trusted records as reviewable proposals, retain decisions as records,
  apply forget barriers before records, and map note identities by path and
  exact content digest.
- Add the `record-exchange` acceptance suite.

## Capabilities

### New Capabilities

- `record-exchange`: signed, replay-safe exchange of memory records between
  independent device workspaces.

### Modified Capabilities

None.

## Impact

The engine adds signing/export, import identity handling and retention-barrier
support to `mneme-memory` and `mneme-retention`. The application adds a CLI
exchange command and real-workspace acceptance cases. Folder transport remains
user-managed; this change does not synchronize note files or workspace SQLite
state.

## Dependencies

- [add-vault-sync](../archive/2026-11-14-add-vault-sync/proposal.md) defines
  shared-folder workspace boundaries.
- [add-authenticated-import](../archive/2026-11-14-add-authenticated-import/proposal.md)
  supplies the engine's strict authenticated-import profile.
