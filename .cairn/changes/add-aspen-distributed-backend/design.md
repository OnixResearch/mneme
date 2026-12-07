# Design: Aspen-Backed Distributed Backend for Mneme

## Trust and Authority Boundary

Mneme never delegates trust, belief promotion, or erasure authority to the transport layer:

1. **Authoring & signatures stay in Mneme.** Every bundle pushed over Aspen is produced by `mneme_desktop::notes::exchange::export` and signed with the originating device's Ed25519 key.
2. **Admission & barriers stay in Mneme.** Every bundle pulled from Aspen is imported through `mneme_desktop::notes::exchange::import`, which verifies peer keys against the local `trust.json` allowlist, refuses out-of-scope records, and applies deletion barriers before records.
3. **Transport integrity is fail-closed.** Every bundle and asset chunk transferred over `mneme.aspen-exchange-envelope.v1` carries an explicit SHA-256 hex digest. Both sender and receiver verify digests and canonical artifact names, and every frame must end in its newline within 24 MiB.

## Wire Contract (`mneme.aspen-exchange-envelope.v1`)

One newline-terminated JSON frame per direction over a local Unix domain socket (`--socket <PATH>`). The relay reads a request, and writes its receipt, each before an absolute 30 s deadline re-armed on every read and write; clients bound the whole exchange by 150 s. A frame that is unterminated within 24 MiB, followed by more bytes, or carries a duplicate object key at any depth is refused.

- **Request**: `{ schema, op, device?, relPath?, authorityRefs?, sha256?, bytesBase64?, manifest?, after? }`
  - `op`: `"health"` | `"put-bundle"` | `"put-chunk"` | `"list-bundles"` | `"get-bundle"` | `"get-chunk"`
  - each operation accepts only its own fields (`manifest` only on `put-bundle`, `after` only on `list-bundles`); a foreign field is refused even as `null`.
- **Response**: `{ schema, decision: "admitted" | "refused", detail?, entries?, nextAfter?, withheld?, sha256?, bytesBase64? }`

### Artifact names and kinds

Bundles and chunks have disjoint canonical names: a bundle is `<digest>.json` (the Mneme BLAKE3 source digest of its bytes, checked on put), a chunk `assets/<asset digest>/<index>.chunk`. Any other spelling (`./x`, `a//b`, leading zeros, uppercase hex) is refused, and `put-chunk`/`get-chunk` can never address a bundle name or the reverse.

### Signed bundle manifests

`put-bundle` carries `manifest: { body, signature }`, `body = { schema: "mneme.aspen-bundle-manifest.v1", device, relPath, sha256, bytes, scopeHeads: [{ scope, eligibilityGeneration, headDigest }], chunks: [{ relPath, sha256, bytes }] }`, signed with the device's exchange Ed25519 key over `"mneme.aspen-bundle-manifest.v1\0" ‖ JSON(body)`. `aspen-push` samples the workspace head before and after its export and pushes only when both agree (retrying up to three times), so the declared heads are those of the exact exported snapshot, for every exported scope. It pushes the bundle first, then each chunk its manifest names.

A relay started with `--trusted-peer <device>=<key>` verifies the signature and authenticates the bundle bytes with `mneme_memory::exchange::authenticate_json` under a policy accepting exactly the declared scopes, so every record, barrier and asset in the bundle lies in a declared scope; each manifest chunk must be a chunk index of an asset the bundle signs. Such a bundle is *verified*. A bundle from a device without a trusted key is unverified.

### Committed artifacts

`<store>/.aspen-relay/` holds `lock` (an exclusive `flock` for the relay's lifetime, so one store serves one relay), `state.json`, and `objects/<sha256>` (immutable bytes). A put stages its bytes under their digest, then commits one state update naming them; list and get serve committed records only, reading bytes through held directory handles with `O_NOFOLLOW` and verifying the digest. Every replacement is a uniquely named temporary, `fsync`ed, renamed, and followed by a directory `fsync`, and a state document that would exceed 32 MiB is refused before anything is replaced. The store is initialized in a private directory renamed into place whole; afterwards a missing `state.json` is lost state and the relay refuses to start.

Put, list and get of one artifact all decide through the same check on its committed record: a bundle is eligible when the peer is granted all its declared scopes, it declares heads, and — once any barrier exists — it is verified and every declared head reaches its scope's barrier; a chunk is eligible only while an eligible bundle of its device names it with the same digest and length. A chunk put is refused unless that already holds. Listings apply eligibility before paginating 4,096 entries at a time with a `nextAfter` cursor, and report how many artifacts in the peer's scopes are withheld.

## Phase 2 Wire Contract (`mneme.aspen-query-rpc.v1`)

Served on the same socket; the relay routes a frame by its `schema`.

- **Request**: `{ schema, op, scope, authorityRefs, query?, limit?, maxBytes?, revision?, rulesJson?, relation?, maxWork?, maxRows?, timeoutMs?, eligibilityGeneration?, headDigest? }`
  - `recall-lexical` (`query`, `limit` ≤ 64, `maxBytes` ≤ 256 KiB, `revision`): lexical recall with access to exactly `scope`; every hit must reference only current records of `scope`.
  - `query-datalog` (`rulesJson` ≤ 1 MiB, `relation`, `limit` ≤ 1000, `maxWork` ≤ 1,000,000, `maxRows` ≤ 10,000, `timeoutMs` ≤ 30 s, `revision`): runs `mneme memory query` in a child that is killed at its deadline; rows are sorted and the build's completeness is returned unchanged. `attach` is not expressible.
  - `dispatch-curator` (`timeoutMs` ≤ 120 s): runs `mneme memory discover-relations` only when the workspace head differs from the last curated revision, then records the post-curation revision; returns `{ baseRevision, revision, candidates, skipped }`.
  - `put-barrier` (`eligibilityGeneration`, `headDigest`) / `get-barrier`.
- **Response**: `{ schema, decision: "admitted" | "refused", detail?, result? }`

Authority: the relay holds grants `--grant 'ref=<authority>;uid=<n|relay>;ops=<op,…>;scopes=<scope,…>'`. Each presented reference must name a grant bound to the connecting peer's kernel-reported user id (`SO_PEERCRED`; `relay` is the relay's own user); the request's operation must be one of the presented grants' operations (or groups `push`, `pull`, `query`, `curate`, `barrier`) and its scopes among theirs — for exchange reads too, which list and serve only artifacts in granted scopes. Every request but `health` needs a grant; `--legacy-unauthenticated-exchange` explicitly re-admits reference-less exchange operations for any local peer and every scope, and never query RPC. Phase 2 in `brittonr/aspen` maps grants to Basalt/UCAN capabilities.

`dispatch-curator` passes the sampled base to the child as `memory discover-relations --expected-base`, which refuses any other head and commits on exactly that base (the store refuses a stale base). The relay accepts the child's report only when its `scope` and `baseRevision` are the pinned ones, and refuses — recording nothing — when the workspace moved. Bounded children start from an empty environment plus `TMPDIR` and `TZ`; a failed child is reported as a stable code (`child-failed`, `child-deadline-exceeded`, …), its stderr only logged by the relay.

The relay binds its socket only in a directory owned by its user and not group- or world-writable, refuses an existing non-socket or another user's socket, refuses while a listener answers, and removes only its own stale socket.

## Scope Barriers

Barriers live in the committed relay state described above:

- A barrier `(scope, eligibilityGeneration, headDigest)` only advances. A lower generation, or a different digest at the same generation, is refused.
- Once any barrier exists, a bundle is admitted or served only when verified, and every declared head must reach its scope's barrier. Stored bundles whose signed heads fall below a later barrier are withheld from `list-bundles` and refused by `get-bundle`, as are the chunks they name, so a stale peer cannot resurrect what a forget removed. Ancestry is established by the signed eligibility generation: generations only grow within a workspace lineage.
- Generations are per workspace. The floor is meaningful only between peers that share a coordinated generation, which is what Trellis Raft replication provides. Until that lands, each relay enforces its own floor.
