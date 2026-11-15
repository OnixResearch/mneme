# Design: add-record-exchange

## Context

Folder sync carries note files only; each device's SQLite workspace stays
private. The engine already verifies bounded, canonical, signed imports. Record
exchange reuses its strict Ed25519 signing profile while retaining the current
host-owned trust boundary and local retention policy.

## Goals

- Exchange each device's own authored memory records and the source bytes they
  require through a shared folder.
- Make repeat and reordered imports idempotent and converge on identical
  claims without copying one device's workspace database.
- Propagate forget decisions as signed barriers before importing older bundles,
  including replay after the forgotten source is locally absent.
- Resolve note references by vault-relative path and exact content digest.
- Keep received assertions reviewable and never apply a foreign decision to a
  local assertion automatically.

## Non-goals

- Encrypting shared bundles, syncing notes or SQLite workspace state, or
  providing a hosted/direct transport.
- Automatically accepting, retracting, or otherwise applying foreign
  assertion decisions.
- Storing device keys in the vault or exchanging private keys.

## Decisions

### 1. Device keys and trust

The CLI generates a 32-byte Ed25519 secret and stores it under
`$XDG_CONFIG_HOME/mneme/exchange/devices/<device>.key` (or
`$HOME/.config/mneme/exchange` when XDG is unset). The containing directory is
mode 0700 and the key file mode 0600. Keys are not encrypted at rest; their
protection is the operating-system account boundary. They never enter the vault
or shared folder. `mneme exchange export` prints the matching public key;
`mneme exchange trust --issuer ID --public-key HEX` stores only an explicitly
provided peer public key in the same private configuration directory. A bundle
cannot supply its own trust key.

### 2. Immutable signed bundles

Export signs canonical Preserves bytes with the engine's domain-separated
`ed25519-strict-v1` profile. The bounded bundle carries current authored
records, exact retained source blobs, note identity aliases, and every active
forgotten-source barrier. It is written under the device's directory in the
shared exchange folder using its content digest as the filename. Existing
files are immutable; a changed workspace produces another bundle. Imported
records are tagged with their issuer and are excluded from later export, so a
record does not bounce between devices.

### 3. Trusted imports and convergence

Import reads only peer directories, authenticates every bundle against the
local configuration's issuer/public-key policy before changing the workspace,
and processes files in deterministic issuer/digest order. Record identity and
revision content determine whether records are new, already present or
conflicting. Imported assertions retain the existing authenticated-import
semantics: they are proposals with import origin. Decisions remain archival
records; they do not settle the received assertion. The receiver must review
and decide locally.

### 4. Forget barriers precede records

The importer authenticates all selected bundles, applies every signed forget
barrier through the retention engine, then imports bundle records. A barrier
with a present source runs the ordinary local forget plan; a barrier whose
target is absent commits a content-bound tombstone. The tombstone prevents an
older signed bundle from restoring the forgotten source or its dependent
assertions. This is independent of bundle order and is idempotent on replay.

### 5. Note identity

Note-local document, source and entity records are not copied as ordinary
memory records. References to them map by canonical vault-relative path and
exact source-content digest. A missing or ambiguous local match refuses the
whole import instead of guessing a device-local record identity.

### 6. Limits

Bundles and source blobs have fixed engine byte bounds, and the CLI bounds the
number and combined bytes of files it reads from one exchange folder. Bundles
are signed but not encrypted: the shared folder exposes their record content
and source bytes to its transport and readers. Device secrets are plaintext in
the protected configuration directory; use an OS-level encrypted home or
backup policy for at-rest protection.
