# Sharing a vault between devices

Mneme keeps every device's workspace local. This document says how a vault is
shared between devices today, what travels and what stays, how conflicts are
settled, and the slices that follow. The first slice is implemented by
[add-vault-sync](../openspec/changes/archive/2026-11-14-add-vault-sync/proposal.md);
the later ones are designs.

## The model

A folder vault (`mneme-desktop --folder DIR`) keeps its notes as plain files in
`DIR` and its workspace in `DIR/.mneme`. The files are the shared part. Each
device opens the same folder with its own workspace, which imports the files
other devices changed about every six seconds, exactly as it imports edits
made by another editor on the same machine. A file-sync tool carries the files
between devices: Syncthing, git, Dropbox, Nextcloud, iCloud Drive or anything
else that copies files.

The workspace must not travel. It is a SQLite ledger and a content store that
one process at a time writes; a sync tool copying it between devices produces
conflicting copies inside it, and two devices writing one ledger corrupt
their histories. Each device rebuilds its own from the files.

## Setting up a shared folder

1. Put the vault folder under the sync tool on every device.
2. Open the folder with `mneme-desktop --folder DIR` on each device. Mneme
   adds `/.mneme` to the folder's `.gitignore` and `.stignore` if absent,
   keeping the existing rules. The palette command **Keep the workspace out
   of git and Syncthing** retries adding the rules.
3. Check the sync client before sharing. Ignore rules do not untrack a ledger
   already committed to git. If a parent folder is the Syncthing root, put
   the appropriate relative exclusion in that root's `.stignore`. On each
   Dropbox device, set and verify `com.dropbox.ignored` on `.mneme`. Do not
   keep an in-folder workspace in iCloud Drive, which cannot exclude it.
   Mneme warns in the sidebar when it cannot add a rule or recognizes a
   likely sync location. This is a heuristic, not proof that a provider is
   active or a rule is effective; verify the exclusion in the actual client.

## What travels and what stays

| Travels with the files | Stays in each device's workspace |
| --- | --- |
| Note text, Markdown and AsciiDoc | Revision history and the ability to go back |
| Front matter properties and `mneme-view` blocks | Recoverable drafts and unsaved changes |
| Links, tags, folders and archived notes (the `archive/` folder) | Claims, evidence, decisions and agent activity |
| Renames and moves, as moved files | Images attached through Mneme (`mneme-image:` references) |
| | A note whose file was deleted on another device stays committed until addressed in the Inbox |

## Peer-to-peer sync policy and first-pull recovery

`mneme sync serve` rechecks `peers.json` and `revocations.json` for new
authorization decisions, including checks on cached capability leases. A
successful `sync peer revoke` removes allowlist access; a separate valid
capability remains valid until it expires or is revoked with `sync cap revoke`.
Use the same state directory for the server and policy commands. If either
policy file goes missing or becomes unreadable or invalid after initialization,
restore it from a known-good copy. The server does not substitute an empty
policy or roll back revocations it already merged.

During the first `mneme sync pull DEST` with default state, existing `DEST/sync`
is kept in the private sibling `.mneme-sync-stage-DEST/.saved-sync` (where `DEST`
in the sibling name is the destination's basename). An interrupted pull checks
this location before loading or creating an identity on retry. If `DEST/sync`
was recreated, the retry reports a conflict and leaves both copies alone. Stop
other sync commands and inspect or back up both copies before restoring the
intended state to `DEST/sync`. Do not delete the stage as temporary download
data: it may contain the only copy of your identity, policy, and pull receipts.

## Diagnosing peer sync and relays

`mneme sync doctor ROOT` reports the device identity, the relay policy, the
path to an optional `--peer`, the discovery mode, the workspace head and the
sync state, as text or with `--json`.

- **It never modifies the vault or the device identity.** The identity key is
  read with one read-only open that accepts at most 256 bytes; a device
  without one reports `identity.ready: false` and none is created. The
  workspace is opened read-only. A live `--peer` probe binds a sync node,
  whose engine stages blobs in an ephemeral temporary directory outside the
  vault; nothing under the vault or its sync state is written.
- **It reads no note text or record payload.** The head revision, sequence,
  eligibility generation and manifest digest come from ledger metadata and
  describe one revision: the digest is kept only when the status read before
  and after it agree. `--scope` reports scope metadata only (whether the scope
  is encrypted at rest, and the receipts of pulls into it). The pinned engine
  has no per-scope record fingerprint that avoids reading record envelopes, so
  `recordFingerprint` is `null`. `remoteHeadStatus` is `unknown`: the doctor
  queries no remote head, and receipts are history.
- **Relay probes.** Each `--relay-url` (at most 8) gets three independent
  probes, all under one absolute deadline, `--probe-timeout-ms`; each result
  is kept as soon as it finishes, so a listener that accepts TCP but never
  answers HTTP reports `tcpOk: true` and `httpPingOk: false`.
  - `tcpOk` (`tcpConnect`): the port accepts TCP. Reported only; it never
    selects a relay.
  - `httpPingOk` (`httpPing`): `GET /ping` answers `200 OK` with
    `Access-Control-Allow-Origin: *`, as an Iroh relay does. This is HTTP
    health only.
  - `relayTransportVerified` (`relayTransport`): the relay's WebSocket
    endpoint, `<relay>/relay`, accepts an RFC 6455 upgrade offering
    `iroh-relay-v2` and `iroh-relay-v1`, sent with a `Sec-WebSocket-Key`
    from a fresh random nonce. The answer must carry all of: `101 Switching
    Protocols`; exactly one `Upgrade: websocket`; a `Connection` header
    whose token list includes `upgrade` (both without regard to case);
    exactly one `Sec-WebSocket-Accept`, the one derived from this request's
    key; exactly one `Sec-WebSocket-Protocol`, of `iroh-relay-v2` or
    `iroh-relay-v1`; no `Sec-WebSocket-Extensions`, since the probe offers
    none; and at most 25 header fields, the most Iroh's relay client
    parses. A cached or replayed answer, one selecting a version or
    extension Iroh cannot speak, one repeating a handshake field (Iroh's
    client may read a different copy than the probe), or one Iroh's client
    would refuse for its size fails, and selection moves on to the next
    listed relay. The probe presents no key and stops at the upgrade, so it
    uses no identity and a key-admitted relay answers it too; the QUIC relay
    path is not probed.

  A relay is `usable`, and may be selected, only when both `httpPingOk` and
  `relayTransportVerified` hold, so a healthy `/ping` in front of a broken
  relay upstream does not mask a working relay listed after it. `selected`
  marks each relay the endpoint was given, and `relay.selectedRelays` lists
  them in listed order (report schema `mneme.sync.doctor.v3`). `sync serve`
  and `sync pull` run the same probes before binding, so the doctor reports
  the selection they make.
- **Peer probe.** The doctor binds a sync node exactly as `sync pull` would
  (same discovery, relays and explicit route from `--peer-addr` and
  `--peer-relay`) but with a fresh ephemeral key, reported as `probeIdentity:
  ephemeral-diagnostic`, so a running device keeps its relay registration. A
  key-admitted relay does not enroll that key, so a relayed path through one
  cannot be probed; `identity.relayAdmission` reports what the relay does with
  the device's own key under `--admission-policy`. `path.route.source` says
  whether the peer is found by explicit route, discovery, both or neither. One
  deadline covers binding, connecting and closing.
- **Public relay contact.** `relay.relayPolicy` is the configuration
  (`public_permitted` or `public_forbidden`). `relay.observedPublicRelayContact`
  is what the doctor observed of its own network use. `none` only when that
  use was nothing at all: no relay was probed and no Iroh endpoint was bound.
  Relay probes go only to the listed URLs, with no proxy and no redirect,
  but a listed address or host name may itself be a public relay service
  and a probe cannot establish who operates it, so any relay probe makes the
  result `unknown`. Once a `--peer` probe binds an endpoint, Iroh's egress
  is opaque (a failed handshake leaves no connection to inspect, and net
  reports and relay dials are not reported), so the result is `observed`
  only when its home relay or a connection path used a relay positively
  identified as public, one of Iroh's n0 relays under `n0.iroh.link`, and
  `unknown` otherwise, never `none`. A relay outside the private list is not
  thereby public: under `private-preferred` a peer route may name its own
  privately operated relay, and contact with it reports `unknown`.

Rejected relay URLs are named by option, position and component (scheme,
host, credentials, query or fragment), never repeated, so a password or token
in one does not reach the terminal. `--admission-policy` reads a regular file
of at most 256 KiB without following a symbolic link and names a malformed
endpoint by field and index.

### Private-only relays

With `--relay-mode private-only`, `sync serve`, `sync pull` and `sync doctor`
close every way the commands can hand Iroh a relay URL outside the
`--relay-url` list, and check this before contacting any relay or peer:

- Every listed relay is probed, whether one is given or several. The
  endpoint is bound with the engine's `RelayPreference::PrivateOnly`
  allowlist of every listed relay that passes both the HTTP ping and the
  relay transport probe; Iroh elects its home relay among them. When none
  passes, relays are disabled
  (`fail_closed_blocked`): no traffic goes to a relay that failed or to the
  public n0 relays, only direct `--peer-addr` paths remain, and a warning says
  so. An n0 relay cannot be listed.
- `--discovery mdns` and `--discovery mdns-dht` are refused, and discovery
  defaults to `offline`. mDNS and DHT records carry the peer's own home relay,
  and Iroh dials whatever relay a peer address names.
- A `--peer-relay` must match a listed relay by scheme, host, port and base
  path, compared the way Iroh joins its relay paths: a trailing `/` is
  implied, so `https://relay.example/private` and
  `https://relay.example/private/` match, while `https://relay.example/other`
  and `https://relay.example/private/sub` do not. The route always carries the
  allowlisted URL, never the caller's spelling of it, and leaves out a peer
  relay whose relay failed its probes and so is not on the allowlist.
- `sync serve` does not join the vault's gossip topic and refuses
  `--bootstrap`, because gossip peer data also carries relay URLs. Heads are
  not announced over gossip; peers pull by explicit route. The refusal comes
  before any relay is probed.

So only configured base URLs are forwarded for relay transport: relay URLs
reach Iroh only from the private list, `mneme sync` discovers no other relay
through mDNS, the DHT or gossip, and relay traffic goes to no other origin
or path. The pinned engine, `mneme-core@0819287`, enforces the same
allowlist on its own under `RelayPreference::PrivateOnly`, so it also covers
addresses added to a sync node outside these commands:

- every relay config is built with `quic: None`, so no QUIC address
  discovery probe (UDP port 7842) leaves the host, and Iroh's captive-portal
  check and gateway port mapping are off; the only probe left is the HTTPS
  latency probe, `GET <relay base>/ping` on the configured scheme, port and
  path, which Iroh needs to elect a home relay;
- mDNS and Mainline DHT discovery are refused and no n0 DNS lookup is
  installed; relay host names resolve only through the system DNS
  configuration, with Iroh's public fallback nameservers disabled;
- every registered peer address has its relay URLs rewritten to the exact
  allowlisted URL they canonically match, or stripped, and the endpoint's
  address lookup is confined to those registered addresses;
- a connect whose target names a relay that is not exactly allowlisted is
  refused locally.

With relays disabled (`fail_closed_blocked`) the endpoint is bound with no
relay at all, and the command's own refusals keep every relay URL out of
the route. The self-hosted relay module (`packaging/nixos/iroh-relay.nix`)
leaves the relay's QUIC discovery listener off. Its admission policy,
`/etc/mneme/iroh-relay-admission.json`, is installed as a root-owned regular
file, so `--admission-policy` reads it without following a symbolic link.

## Remote Streamable HTTP MCP over Iroh QUIC (`mnemed`)

`mnemed` (and `mneme daemon serve`) can expose its Streamable HTTP MCP surface
directly over mutually authenticated Iroh QUIC on ALPN `/mneme/mcp-http/1`,
without opening a public TCP port or relying on a bearer token alone.

### Starting the Iroh QUIC MCP endpoint

```bash
mnemed serve \
  --session /path/to/session.json \
  --socket "$XDG_RUNTIME_DIR/mneme/mnemed.sock" \
  --iroh \
  --iroh-scope project:cedar \
  --iroh-state-dir /path/to/workspace/sync \
  --iroh-relay-mode disabled
```

- `--iroh-scope` (repeatable, required with `--iroh`) fixes the upper bound of
  scopes the Iroh endpoint may serve; every scope must be granted by `--session`.
- `--iroh-state-dir` defaults to `<workspace_root>/sync`, sharing `identity.key`,
  `peers.json`, `revocations.json`, and `state.json` with `mneme sync`.
- `--iroh-relay-mode` defaults to `disabled` (direct UDP / loopback only). Pass
  `--iroh-relay-mode private-only --iroh-relay-url <URL>` to confine relay
  traffic to explicit private relays; public `n0.iroh.link` relays, ambient
  mDNS/DHT discovery, QUIC address discovery (`quic: None`), captive-portal
  probes, port mapping, and public DNS fallback resolvers are all refused.
- `--iroh-trusted-root <ENDPOINT_ID>` (repeatable) adds root capability issuers
  alongside the daemon's own `EndpointId`.
- Readiness JSON announced on stdout includes `iroh.endpointId`, `iroh.alpn`
  (`/mneme/mcp-http/1`), `iroh.addrs`, `iroh.relayUrls`, and a compact
  addressing `iroh.ticket` (`mneme-iroh-v1:...`, carrying network hints only,
  never trust or capability authority).

### Endpoints, tools, and fail-closed authorization

Each bidirectional QUIC stream carries one bounded HTTP/1.1 exchange:

- `GET /health` — liveness check (`200 OK`, requires peer or capability auth).
- `POST /mcp` — JSON-RPC 2.0 Streamable HTTP MCP (`Content-Type: application/json`,
  exposing `mneme_capabilities`, `mneme_command`, `mneme_recall`, and
  `mneme_compile_context`).
- `GET /events` — Server-Sent Events invalidation stream (`event: ready`,
  `event: invalidate`, `: keepalive`), rechecking both live peer/capability
  authorization and the session grant before every chunk.

Authorization runs on the TLS-authenticated peer `EndpointId`
(`connection.remote_id()`) **after reading the bounded request head and BEFORE
reading request bodies, parsing JSON-RPC, admitting a session, or touching the
workspace**:

1. **Peer allowlist (`peers.json`)**: reloaded live on every request (opened
   without following symlinks, fail-closed if removed or corrupted after
   initialization). A peer is limited to the intersection of its `peers.json`
   `ScopeAllowance`, `--iroh-scope`, and `--session`.
2. **Attenuated capability tokens (`X-Mneme-Capability`)**: a single header
   carrying RFC 4648 base64url-encoded UTF-8 JSON of a signed
   `mneme_sync::CapabilityToken` (bounded to 64 KiB, duplicate headers refused
   with `400`). Verified offline against the daemon's `vault_id`, `presenter ==
   remote_id`, `trusted_roots`, monotonic delegation attenuation, expiry, and
   the live join-only `revocations.json` CRDT. Presenting an invalid, expired,
   revoked, wrong-presenter, or out-of-scope token always fails closed (`403`),
   even for an allowlisted peer.
   - `ReadOnly` and `SyncPull` tokens permit read-only tools (`mneme_recall`,
     `mneme_compile_context`, `mneme_capabilities`, read-only `mneme_command`,
     `/health`, `/events`) and refuse mutating `mneme_command` operations
     (`record`, `accept`, `revise`, `forget`) before touching the workspace.
   - `SyncPush` tokens permit reads and writes strictly within their attenuated
     scopes.
3. **Never widen from caller input**: caller-supplied HTTP headers or JSON
   `scope` fields can never widen or substitute for peer or capability
   authority.
4. **Resource and custody bounds**: capped at 64 concurrent connections, 16
   concurrent streams and 1,024 total streams per connection, 16 KiB request
   head, 64 headers, 1 MiB body, chunked `Transfer-Encoding` refused (`501`),
   15 s per-stream I/O timeout (`408`), and 25 s work budget. Every read holds
   its erasure fence until response delivery finishes or times out.

### Connecting remote clients (`mneme daemon iroh`)

Clients connect through `mneme_sync::SyncNode` (obeying the same `disabled` /
`private-only` relay confinement) by `--ticket` or by `--peer` + `--peer-addr`:

```bash
# Health check
mneme daemon iroh health --ticket "$TICKET" --identity /path/to/identity.key

# One-shot typed MCP tool call (optionally with an attenuated capability token)
mneme daemon iroh call --ticket "$TICKET" --identity /path/to/identity.key \
  --capability /path/to/cap.json \
  --tool mneme_compile_context \
  --arguments '{"contract_version":1,"request_id":"r1","scope":"project:cedar","task":"summarize architecture"}'

# Stdio JSON-RPC MCP proxy for coding-agent hosts over Iroh QUIC
mneme daemon iroh proxy --ticket "$TICKET" --identity /path/to/identity.key
```

## Scoped vault backup and restore

A file sync is not a backup: it carries the notes, but not the history,
retained attachments, memory records, or retention decisions that live in the
workspace. A complete move to a new machine uses the portable backup instead:

```bash
mneme workspace backup /path/to/folder/.mneme --scope project:cedar --out vault.mneme-backup
mneme workspace restore-backup /path/to/new-workspace --archive vault.mneme-backup
```

`workspace backup` writes one checksummed archive containing the committed
notes, their retained revision histories, the exact source blobs behind
`mneme-image:` attachments and every other retained source revision in the
chosen scope, memory records in that scope, and the suppression and pruning
decisions an imported copy needs. It never copies a live `.mneme` directory,
the SQLite ledger or its WAL, drafts, working files, static exports, or
repository files. Records outside the requested scope are not exported. Use a
separate archive for each scope you need. Store the archive privately: its
checksum detects damage but is neither encryption nor authentication. Restore
only archives you trust. An archive made before a forget is not redacted by
that later forget; manage older copies separately.

`workspace restore-backup` verifies the whole archive before writing anything,
then rebuilds a new workspace in a private staging directory and installs the
exported retention decisions before importing content. A forgotten identity or
forgotten source digest stays forgotten after the move. The destination
directory must not exist. Open the result with `mneme-desktop --workspace`
and the matching `--scope`, not as a synced folder. Current working files are
rebuilt under `working/` from committed bytes where a path is unambiguous. The
command reports omissions by reason, such as a foreign-scope record, a pruned
revision, or a revision the running schema can no longer validate.

The archive preserves record identities, record revision identities and their
payloads, source bytes, and every retained revision it can include for each
record. If a retained revision is omitted (for example a pruned or
foreign-scope revision), the revisions on either side stay, and the restore
relinks the kept history and reports the rewritten predecessor links. It does
not preserve workspace revision identities,
per-commit actor names or commit times: the restored workspace has its own
commit history. Recoverable drafts and unsaved editor state are not part of a
committed backup. The format caps the archive at 8 GiB, the manifest at
256 MiB, and a source blob at 1 GiB. If a needed retained blob is missing or
retained references cannot resolve inside the scope, export refuses instead of
writing a partial archive.

## Content-addressed remote sync and archival (`mneme sync remote`)

`mneme sync remote` layers durable off-site archival and P2P blob hydration over
`mneme_sync::CaRemote` without ever copying `ledger.sqlite3`, `-wal`, or `-shm`.
Two pluggable backends share the same canonical object layout and Ed25519-signed
manifest contract:

- **`--backend s3`** (`S3CaRemote`): S3 / S3-compatible object storage (AWS S3,
  R2, B2, MinIO) signed with pure-Rust AWS SigV4, redirect-disabled HTTPS
  (loopback `http://` only for local testing), and write-once blob uploads
  (`If-None-Match: *`) compatible with S3 Object Lock.
- **`--backend iroh-blobs`** (`IrohBlobsRemote`): content-addressed `iroh-blobs`
  store (`--iroh-dir DIR`) opened directly via
  `IrohBlobsRemote::with_persistent_dir`, persisting signed manifests under
  `<DIR>/manifests/` and atomic write-once blobs under
  `<DIR>/blobs/{blake3,sha256}/<ab>/<hex>`. On reopen, `IrohBlobsRemote`
  verifies persisted blob digests, rejects symlinks and on-disk tampering
  fail-closed, restores legacy `sha256 <-> blake3` mappings automatically, keeps
  zero-translation BLAKE3 addressing on `DiskBlobStore`, and supports optional
  allowlisted QUIC peer fetches (`--peer`, `--peer-addr`, `--peer-state-dir`)
  with full Bao Merkle verification.

### Canonical remote layout, idempotent re-push, and client-side transforms

Remotes store only immutable content-addressed blobs and versioned signed
manifests; the key validator rejects traversal segments, control characters,
and any SQLite ledger, WAL, or SHM filename fail-closed:

- `blobs/blake3/<ab>/<hex>` (and `blobs/sha256/<ab>/<hex>` for legacy SHA-256
  blobs): write-once, content-addressed payloads.
- `manifests/<vault_id>/<seq:020>-<rev-hex>.json`: Ed25519-signed
  `SignedRemoteManifest` (`mneme.ca-remote-manifest/v1`) binding `vaultId`,
  `scope`, `sequence`, `revision`, `eligibilityGeneration`, `manifestDigest`,
  `exchangeBundleDigest`, `suppressionLedgerDigest`, and every referenced
  `blobEntries` descriptor. Re-pushing an unchanged revision across later
  timestamps is natively idempotent in `push_workspace_archive`, `S3CaRemote`,
  and `IrohBlobsRemote` via `SignedRemoteManifest::verify_idempotent_match`:
  when the stored manifest matches every logical field from the same signer,
  `mneme sync remote push` returns `alreadyPresent: true` with the original
  signed manifest, while any conflicting signer, scope, transform, or digest
  fails closed.

Before upload, `BlobTransformConfig` applies optional bounded Zstd compression
for `text/*` payloads (on by default; pass `--no-zstd` to disable; framed as
`MNCAZST1` when plaintext) and optional client-side `XChaCha20Poly1305` AEAD
encryption (`--encryption-key-file` or `MNEME_REMOTE_ENCRYPTION_KEY_FILE`;
framed as `MNCAENC1` with AAD binding `vault_id`, canonical content digest, and
compression flags). When an encryption key is configured, decrypting plaintext
or compressed-only objects fails closed to prevent downgrade attacks.

### Commands

```bash
# Generate a restricted (0600) 32-byte client-side XChaCha20Poly1305 key file
mneme sync remote keygen --out /path/to/remote-enc.key

# Push one scope to encrypted S3 (credentials via env or --s3-credentials-file)
MNEME_S3_ACCESS_KEY_ID=... MNEME_S3_SECRET_ACCESS_KEY=... \
mneme sync remote push /path/to/workspace \
  --scope project:cedar \
  --backend s3 \
  --s3-endpoint https://s3.example.com \
  --s3-bucket mneme-archive \
  --s3-region us-east-1 \
  --encryption-key-file /path/to/remote-enc.key

# Push one scope to a persistent iroh-blobs remote directory
mneme sync remote push /path/to/workspace \
  --scope project:cedar \
  --backend iroh-blobs \
  --iroh-dir /path/to/iroh-remote

# List manifests (pass --trusted-signer to verify signatures and inspect digests)
mneme sync remote list --vault-id "$VAULT_ID" --trusted-signer "$SIGNER_ID" \
  --backend s3 --s3-endpoint https://s3.example.com --s3-bucket mneme-archive

# Fail-closed verify manifest signatures, suppression ledgers, exchange archive, and all blobs
mneme sync remote verify --vault-id "$VAULT_ID" --trusted-signer "$SIGNER_ID" \
  --backend s3 --s3-endpoint https://s3.example.com --s3-bucket mneme-archive \
  --encryption-key-file /path/to/remote-enc.key

# Restore into a fresh directory (or pass --manifest-key for a historical snapshot)
mneme sync remote restore /path/to/fresh-workspace \
  --vault-id "$VAULT_ID" \
  --trusted-signer "$SIGNER_ID" \
  --backend s3 --s3-endpoint https://s3.example.com --s3-bucket mneme-archive \
  --encryption-key-file /path/to/remote-enc.key

# Pull: restores when destination is absent, or barrier-first ingests into an existing workspace
mneme sync remote pull /path/to/workspace \
  --vault-id "$VAULT_ID" \
  --trusted-signer "$SIGNER_ID" \
  --backend s3 --s3-endpoint https://s3.example.com --s3-bucket mneme-archive \
  --encryption-key-file /path/to/remote-enc.key

# Thin-client lazy hydration: try iroh-blobs (local or live allowlisted --peer) -> fallback encrypted S3
mneme sync remote hydrate \
  --vault-id "$VAULT_ID" \
  --digest "blake3:<64-hex>" \
  --out /path/to/blob.out \
  --backend iroh-blobs \
  --iroh-dir /path/to/iroh-remote \
  --fallback-s3-endpoint https://s3.example.com \
  --fallback-s3-bucket mneme-archive \
  --encryption-key-file /path/to/remote-enc.key
```

### Retention and erasure-barrier safety

Every `push` uploads the workspace's portable suppression ledger alongside the
portable exchange archive and binds both digests into the Ed25519-signed
manifest. During `restore`, `pull`, and `verify`, Mneme scans every trusted
manifest for `vault_id`, rejects any foreign-genesis or stale-generation
suppression ledger, merges all suppressions and prunings monotonically to the
highest `eligibilityGeneration`, rebuilds inside a private sibling staging
directory, applies the merged suppression barrier, and runs full workspace
verification (`mneme workspace verify`) before publishing. Restoring or pulling an
older `--manifest-key` can never resurrect any record or blob erased past a
newer erasure barrier.

## Conflicts

When two devices change one note before the tool has carried either change
across, the sync tool may keep the other device's version beside the note:

| Tool | Copy of `Beds.md` |
| --- | --- |
| Syncthing | `Beds.sync-conflict-20260501-101010-ABCDEFG.md` |
| Dropbox | `Beds (Ann's conflicted copy 2026-05-01).md` |
| Nextcloud | `Beds (conflicted copy 2026-05-01 101010).md` |
| iCloud Drive | `Beds 2.md` (numbered duplicate, starting at 2) |
| OneDrive | `Beds-LAPTOP.md` or `Beds-DESKTOP-ABC123.md` (uppercase device suffix) |

Mneme does not import a copy as a note when the note it belongs to exists. The
Inbox lists it under **Changed on two devices** with the lines that differ
between the committed note and the copy, and three choices:

- **Keep this version** deletes the copy.
- **Use the other version** commits the copy's text as the note's next
  revision, rewrites the note's file, and deletes the copy. A note with unsaved
  changes is refused, so a draft is never overwritten.
- **Keep both** renames the copy to `Beds (other version).md`; the next sync
  imports it as a note of its own.

Open **Show differences** before choosing a version. The decision is bound to
that note revision and those exact bytes of the copy. Mneme refuses a stale
comparison and refreshes it. If the copy changes while **Use the other version**
is saving, the reviewed text can already be committed; the newer copy stays
for a new review. The final check moves the copy aside first, so cleanup never
unlinks a replacement at the old path. If a newer file prevents safe restoration
of a displaced copy, the error gives its `.mneme-quarantine-…` path. These steps
do not lock other editors out of files they already have open.

A git merge that stopped on a conflict leaves `<<<<<<<`, `=======` and
`>>>>>>>` lines in the file. Mneme imports the file like any other edit and
lists the note under **Unfinished merges**; editing the markers away and saving
removes it from the list. Markers inside fenced code are not counted.

### Limits of this slice

- A numbered or device-suffixed name could be intentional. It is held for
  review only when the base note exists in the same folder or is committed
  at that path. Choose **Keep both** to retain a deliberately separate
  note. Other provider-specific name forms are not inferred.
- A sync compares the first 20 copies; a copy larger than 512 KiB or not UTF-8
  text is listed without its differences. Only compared copies can be settled
  in the Inbox.
- Choosing a version replaces whole text. Merging the two versions line by line
  is done by hand: keep both, then copy the wanted lines across.
- Settling is a file operation on this device; the sync tool carries the
  result to the others.

## Missing note files

**Missing from the folder** lists committed notes whose working files were
not found. **Restore file** writes the exact committed bytes without making
a new revision or replacing a file that has reappeared. **Forget note…**
asks for confirmation before applying normal retention and blocking replay
of the forgotten source. It refuses unsaved drafts. Both actions are bound
to the note and source seen in the Inbox; a changed note or a returning file
must be reviewed again. The sync tool, not Mneme, determines when files
arrive on other devices.

## Later slices

### Memory exchange

Claims, evidence, decisions and agent activity are records in one workspace.
Sharing them needs an exchange the file layer cannot provide by copying the
ledger. Each device would export the records it created as signed bundles into
its own directory of a shared exchange folder, written only by that device, so
the sync tool never sees two writers of one file. Every device imports the
bundles of the others through the engine's authenticated import, which already
verifies signed assertion bundles. Records are immutable and content
addressed, so importing a bundle twice or in another order converges on the
same set. Two rules carry over from the engine and must hold across devices:
a retraction or decision travels as a record, never as an edit of an earlier
one; and a forgotten source travels as its deletion barrier, so a device that
still holds the source cannot resurrect it on the others. Record references to
notes resolve by path and content digest, because each device assigns its own
note identities.

### Three-way merge of note text

Both devices' histories hold the revision the two versions started from,
recognisable by its content digest. With that base, edits to different lines
merge without asking, and only overlapping edits come to the Inbox. This needs
the exchange above to find the base when the two devices never shared a
revision.

### Direct transport

The exchange folder can travel by any file-sync tool. A later transport could
carry the same bundles directly between a user's devices without a third-party
service; the bundle format stays the same.

### Not planned

A hosted sync service, and real-time co-editing of one note by several people.
