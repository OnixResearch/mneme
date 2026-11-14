# Agent API evaluation

Reviewed 2026-11-12 for `add-agent-memory-api`. This records the shared command
surface, local authorization boundary, transport mapping, and known operation
limits. It does not claim a remote service or production identity system.

## Shared command surface

`mneme-api` owns validation and execution for:

- `record` — generic validated records and source blobs through the coordinator.
- `accept` — explicit acceptance decision plus assertion revision.
- `recall` — bounded lexical/vector/semantic recall; a structured request may
  carry a Datalog rule bundle (inline or by validated path) and is forwarded
  to the recall service. The response carries execution, coverage,
  completeness, the absence flag and index versions.
- `explain` — bounded evidence, decision, derivation, and corroboration view.
- `revise` — explicit supersede/correct, dispute, or retract transition.
- `resume` — read-only checkpoint view with episodes, attempts, observations,
  verified outcomes, and changed-revision disclosure.
- `image.read` — exact retained PNG/JPEG source revision, media type, dimensions,
  digest and typed original bytes; no local-file or network fallback.
- `forget` — retention-backed logical and physical progress receipt.
- `proposal.inspect` — retained proposal status without promotion.
- `capabilities` — versions, operations, and modes.

Commands and results are versioned tagged JSON documents using the typed-records
mapping. A command has `format`, `version`, `request-id`, `operation`, and
`payload`; a result has `format`, `version`, `request-id`, `operation`, `status`,
optional `context`, `data`, and optional structured `error`. Unknown or
wrong-typed members are refused, and `temporal` and the other enum members are
symbols, not strings. The exact Preserves value distinctions inside payloads and
results are preserved by `encode_document`/`decode_document`.

A result document is a deterministic function of workspace state and the
request. Recall results carry `context.at` and `budget`: `items`,
`context-bytes`, `quote-bytes` and `work` as `{used, allowed}`, and `time-ms` as
`{allowed, exhausted}`. No measured duration is written into a document, so the
same state and request produce the same bytes. Candidates carry
`support-limited` when their support was truncated, and each evidence entry
carries `eligible`. A recall that names no revision is served at the head read
once and discloses `stale` if a commit landed meanwhile. Every `invalid-input`
and `unsupported-version` error document carries at least one diagnostic object
with `code`, `stage`, `path` and `message`; the CLI prints diagnostics on
standard error. The `api/mcp` case `mcp-unsupported-tag-is-structured` and the
CLI/MCP parity cases exercise that path. API and MCP calls are bounded by their
time limit and cannot be cancelled mid-call.

## Local authorization

A session is a local JSON file with a principal, workspace root, and explicit
scope allowlist. The API checks the command scope against that allowlist before
opening the workspace, searching content, reading receipts, or mutating. Caller
scope labels never grant access. Results include scope, workspace revision, and
current eligibility generation. Recall and explain recheck the eligibility
barrier; a changed generation retries once and otherwise returns a conflict.

`crates/mneme-api/tests/api.rs::scope_is_authorized_before_content_or_receipt_lookup`
sends a cross-scope recall, explain, resume, forget and proposal inspection
through the service and requires a `denied` result with no context and no
revision change. The eval suites' `cross-scope-denied-before-content` case
exercises the record path; the integration test covers the reads.

This is local-process authorization, not a remote identity service. The session
file must be protected by host filesystem permissions.

## Authenticated assertion import

`mneme memory import-authenticated WORKSPACE --bundle BUNDLE.json --policy
POLICY.json --audience AUDIENCE --scope class:local --actor ACTOR` imports one
signed tagged-JSON bundle from local files. `--bundle` is the bounded signed
bundle; `--policy` is a host-owned JSON file; `--audience`, `--scope`, and
`--actor` are selected locally. For example, use a freshly initialized
synthetic workspace and an operator-controlled policy file:

```sh
mneme workspace init ./workspace
mneme memory import-authenticated ./workspace \
  --bundle ./signed-bundle.json --policy ./issuer-policy.json \
  --audience workspace:cedar --scope project:cedar --actor local-operator
```

The strict `mneme-import-policy-v1` policy JSON has exactly these camelCase
fields (unknown fields are refused):

```json
{
  "schema": "mneme-import-policy-v1",
  "issuer": "example-issuer",
  "keyEpoch": 1,
  "publicKey": "<64 hexadecimal characters>",
  "keyState": "active",
  "generation": 1,
  "allowedAudiences": ["workspace:cedar"],
  "allowedScopes": ["project:cedar"],
  "subjectMappings": {"foreign-subject": "<32 hexadecimal characters>"}
}
```

`keyState` is `active` or `revoked`; `publicKey` is the host's 32-byte Ed25519
public key encoded as hex. `keyEpoch` and monotone `generation` are host
managed. Audience and scope sets are allowlists, and `subjectMappings` maps
foreign subjects to existing local entity record IDs. Keep this policy
operator-controlled and protected; the bundle cannot supply trust keys or
permissions. The CLI caps policy input at 64 KiB and bundle input at 2 MiB.

Authentication verifies strict Ed25519 over the domain-separated canonical
Preserves bytes, then separately admits only if issuer/key and epoch match,
the key is active, policy generation is current, audience and scope match the
request and allowlists, the subject maps locally, and the host-supplied current
time is inside the signed interval. The profile accepts only the initial
revision (sequence 1, no predecessor). Commit rechecks current policy,
workspace base, and retention eligibility generation. A success creates or
reuses the exact source, source-span evidence, and a **proposed** assertion;
`already-imported` means an exact local mapping already exists and no extra
support is written. Re-signing an identical eligible external revision does
not create a second support root. Equivocation or changed content is refused.

A valid signature authenticates bytes and signer provenance; it does **not**
establish truth, accept/promote the assertion, grant permissions, or establish
the issuer's completeness/latestness. The command performs no network access,
issuer discovery, or trust onboarding. It imports no rules or instructions.
Forgetting an imported source or its dependent import records uses ordinary
retention/forget semantics: the source, imported evidence, and assertion are
suppressed, and managed source bytes are purged subject to the retention
receipt's cleanup limits. The eligibility barrier also prevents stale plans or
replays from restoring them. See the engine contract in
`/home/brittonr/git/OnixResearch/mneme-core/crates/mneme-memory/src/authenticated/import.rs`
and the bounded CLI adapter in `crates/mneme-cli/src/authimportcmd.rs`; the
command and exact flags are declared in `crates/mneme-cli/src/main.rs`.

## Transports

- CLI: `mneme agent execute --session <file> [command.json|-]` prints the tagged
  result on stdout and exits 2 for a non-OK result. A document that cannot be
  decoded produces a structured tagged error document on stdout, with its
  diagnostics.
- Capabilities: `mneme agent capabilities --session <file>`.
- MCP: `mneme agent mcp --session <file>` serves newline-delimited JSON-RPC over
  stdin/stdout. `initialize`, `ping`, `tools/list`, and `tools/call` are
  implemented. Tool `mneme_command` accepts a tagged `document`; tool
  `mneme_capabilities` returns the API capability document. Only JSON-RPC
  messages are written to stdout; diagnostics go to stderr. The server keeps
  one shared record cache for its lifetime, and it runs startup recovery before
  serving: each publication intent it settles is reported on standard error.
- MCP tool `mneme_image` takes `scope`, canonical `target` and optional workspace
  `revision`. It returns metadata plus MCP `image` content containing base64
  PNG/JPEG bytes. The shared API authorizes scope before opening content and
  rechecks the current eligibility generation before delivery; forgotten
  historical pins are unavailable too. This tool neither imports files nor
  generates image descriptions. The equivalent tagged `image.read` payload
  uses `scope`, `source`, `source-revision` and optional `revision`.

## Typed MCP operation tools

`tools/list` advertises the operation-specific wrappers and their required
`contract_version: 1`; `mneme_capabilities` continues to return the shared API
capability document. Every wrapper also requires a caller-supplied `request_id`
and uses strict `additionalProperties: false` argument objects. The wrappers
lower to exactly one validated `mneme_api::ApiCommand` and execute it through
the same per-call `ApiService` as `mneme_command`. The result text is the shared
tagged API result, not a second JSON projection.

| Tool | Required arguments after version/request ID | Optional arguments and defaults |
| --- | --- | --- |
| `mneme_recall` | `scope`, `query`, RFC 3339 `at` | `revision`; `temporal`=`current`; `modes`=`["lexical"]`; API defaults for the stale/fallback/partial/status flags and item/context/quote/time limits |
| `mneme_explain` | `scope`, `assertion` | API defaults for `max_nodes` and `max_excerpt_bytes` |
| `mneme_resume` | `scope`, `checkpoint` | None; read-only |
| `mneme_proposal_inspect` | `scope`, `assertion` | None; read-only |
| `mneme_record` | `scope`, `base_revision`, `idempotency_key`, `records` | `sources` |
| `mneme_accept` | `scope`, `base_revision`, `idempotency_key`, `assertion`, `decision`, `decision_revision`, `accepted_revision`, `policy`, `rationale` | None; explicit promotion only |
| `mneme_revise` | `scope`, `base_revision`, `idempotency_key`, `assertion`, `action`, `rationale`, `decision`, `decision_revision`, `revised_revision` | `superseded_by` |
| `mneme_forget` | `scope`, `base_revision`, `idempotency_key`, `selector` | `effective` |

Scope is the ordinary `class:local` label and never grants access by itself.
Identifiers are canonical lowercase 32-character hexadecimal strings. Recall
limits (`max_items`, `max_context_bytes`, `max_quote_bytes`, `max_time_ms`) and
explanation limits (`max_nodes`, `max_excerpt_bytes`) use canonical decimal
strings so a JSON client cannot round them; the current shared command decoder
accepts values only through `i64::MAX`. Byte budgets are bytes, not tokens. The
wrapper does not accept tokenizer identifiers, status filters, structured
query bundles, or a reasoning operation; such fields receive structured
invalid-input diagnostics. Typed recall exposes `lexical`, `vector`, and
`semantic` modes. Selecting `semantic` only requests the host-configured
backend: `mneme_capabilities` reports it in `recall-modes` only when configured,
otherwise in `unavailable-modes`. With no backend, the shared service reports
semantic as unavailable and uses lexical fallback only when `allow_fallback`
permits it, or returns the shared `unavailable` refusal when fallback is
disabled; model configuration and worker descriptors never travel over MCP.
The low-level `mneme_command` remains available for the full shared API.

The `records` member and any digest selector target use the exact single-value
`mneme.preserves-tagged-json` tags. Record fields are not converted through
ordinary JSON objects: symbols, strings, sets, dictionary key kinds, bytes, and
arbitrary-precision integer decimal text retain their Preserves distinctions.
Source blobs likewise require a tagged `bytes` value; a string or integer array
is refused. Unknown wrapper fields and unsupported versions are returned as
structured tagged errors. The MCP stdout remains JSON-RPC-only. The wrappers
do not write storage directly or infer acceptance: `mneme_record` preserves the
submitted proposal lifecycle, while `mneme_accept` is the explicit transition.

### Minimal local smoke session

Use a fresh synthetic workspace, not the live vault. This uses the same local
session shape as the CLI integration fixtures; the pinned development
environment supplies `mneme` and `jq`.

```sh
tmp="$(mktemp -d "${TMPDIR:-/tmp}/mneme-typed.XXXXXX")"
chmod 700 "$tmp"
trap 'rm -rf "$tmp"' EXIT
root="$tmp/workspace"
mneme workspace init "$root"
revision="$(mneme workspace status "$root" | jq -r .revision)"
printf '{"principal":"typed-smoke","workspace_root":"%s","scopes":["project:cedar"]}\n' "$root" > "$tmp/session.json"
chmod 600 "$tmp/session.json"
cat > "$tmp/record.jsonl" <<EOF
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"mneme_record","arguments":{"contract_version":1,"request_id":"smoke-record","scope":"project:cedar","base_revision":"$revision","idempotency_key":"smoke-record-1","records":[{"t":"record","label":{"t":"symbol","v":"mneme-record"},"fields":[{"t":"int","v":"1"},{"t":"symbol","v":"entity"},{"t":"record","label":{"t":"symbol","v":"record-id"},"fields":[{"t":"string","v":"11111111111111111111111111111111"}]},{"t":"record","label":{"t":"symbol","v":"revision-id"},"fields":[{"t":"string","v":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]},{"t":"symbol","v":"none"},{"t":"record","label":{"t":"symbol","v":"scope"},"fields":[{"t":"symbol","v":"project"},{"t":"string","v":"cedar"}]},{"t":"record","label":{"t":"symbol","v":"recorded-time"},"fields":[{"t":"record","label":{"t":"symbol","v":"instant"},"fields":[{"t":"int","v":"0"}]},{"t":"int","v":"0"}]},{"t":"dictionary","entries":[{"t":"entry","key":{"t":"symbol","v":"entity-type"},"value":{"t":"symbol","v":"project"}},{"t":"entry","key":{"t":"symbol","v":"label"},"value":{"t":"string","v":"synthetic-cedar"}},{"t":"entry","key":{"t":"symbol","v":"properties"},"value":{"t":"dictionary","entries":[{"t":"entry","key":{"t":"symbol","v":"large"},"value":{"t":"int","v":"9007199254740993"}},{"t":"entry","key":{"t":"symbol","v":"bytes"},"value":{"t":"bytes","v":"AAH+/w=="}},{"t":"entry","key":{"t":"symbol","v":"set"},"value":{"t":"set","items":[{"t":"symbol","v":"same"},{"t":"string","v":"same"}]}},{"t":"entry","key":{"t":"symbol","v":"same"},"value":{"t":"symbol","v":"same"}},{"t":"entry","key":{"t":"string","v":"same"},"value":{"t":"string","v":"same"}}]}}]}]}]}}}
EOF
mneme agent mcp --session "$tmp/session.json" < "$tmp/record.jsonl" > "$tmp/record-reply.jsonl" 2> "$tmp/record-diagnostics.log"
jq -e '.result.isError == false' "$tmp/record-reply.jsonl" > /dev/null
record_revision="$(mneme workspace status "$root" | jq -r .revision)"
cat > "$tmp/requests.jsonl" <<EOF
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mneme_recall","arguments":{"contract_version":1,"request_id":"smoke-recall","scope":"project:cedar","revision":"$record_revision","query":"synthetic-cedar","at":"2026-01-01T00:00:00Z","temporal":"current","modes":["lexical"],"max_context_bytes":"256","max_quote_bytes":"64","max_time_ms":"250"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"mneme_recall","arguments":{"contract_version":1,"request_id":"foreign-recall","scope":"project:birch","query":"synthetic-cedar","at":"2026-01-01T00:00:00Z"}}}
EOF
mneme agent mcp --session "$tmp/session.json" < "$tmp/requests.jsonl" > "$tmp/replies.jsonl" 2> "$tmp/diagnostics.log"
jq -s -e 'length == 3 and .[0].result.tools != null and .[1].result.isError == false and .[2].result.isError == true' "$tmp/replies.jsonl" > /dev/null
test "$record_revision" = "$(mneme workspace status "$root" | jq -r .revision)"
```

The record is synthetic and contains a large integer, a byte string, a set,
and symbol/string distinctions inside the exact tagged mapping. The first read
session discovers contract versions; its pinned recall is read-only and the
foreign-scope request is denied without opening that scope. The final revision
equality checks that the read calls did not mutate the workspace. The
`typed_mcp_read_tools_are_advertised_and_match_all_transports` and
`typed_mcp_mutations_preserve_exact_values_replay_conflict_and_forget` tests in
`crates/mneme-cli/tests/agent.rs` run fuller synthetic record, replay, changed
key, stale-base, explicit-accept, revise, forgotten-history, exact-value, and
read-only sequences through a real stdio child process.

The `api/cli`, `api/mcp`, and `api/errors` suites compare direct core calls with
the CLI and MCP adapters at the same workspace revision and test denied scope,
idempotent retry, changed-key conflict, and unsupported versions.

## Coordinator and lifecycle semantics

- Mutations carry a base revision and a scoped idempotency key bound to a request
  fingerprint. `Memory::commit_at_base` validates the batch and then commits with
  `commit_bound`, and a replay first asks `replay_outcome`, so a retry of the same
  request returns the original revision while a stale base or a reused key with
  different content returns a conflict. The evidence for a *lost response*
  retry across processes is limited: the tests retry in process, and the
  fingerprint rule is what makes a cross-process replay safe.
- Acceptance and revision operations build explicit decision records and
  assertion revisions; they never make a proposal accepted implicitly and never
  erase source history.
- `resume` only reads a checkpoint. It reports attempts without promoting them to
  outcomes and reports checkpoint/current revision differences.
- `forget` delegates to retention and returns logical withdrawal,
  `physical_cleanup_complete`, cleanup counts, and limitations. A tombstone alone
  is never presented as complete physical deletion.
- Recall never establishes factual absence. The API preserves recall's
  execution, coverage, candidate, omission, index-version, and boundary fields.

## Reuse boundary

`brittonr/memory-ir` is AGPL-3.0-only. Its query/store policy principles informed
the need for explicit epochs, authority, and cache identity, but no source is
imported, linked, or copied. The API validation, session allowlist, coordinator
calls, and transport envelopes are implemented in this repository. The CLI and
MCP adapters contain no independent database writes or inference.

## Known limits

- Scope authorization is a local allowlist; there is no remote authentication,
  multi-user identity, or network listener.
- Token budgeting is byte-based. No tokenizer identifier is accepted, so there
  is no invented token count.
- `correct` is an explicit supersession alias; a replacement assertion is
  recorded separately and linked by `superseded-by`. `proposal.inspect` exposes
  proposed status; rejection can be represented by an explicit retraction
  transition rather than a separate lifecycle value.
- A structured recall request is forwarded, but it must name exactly one of an
  inline bundle or a validated bundle path, and the structured mode reports its
  own coverage; it does not make the recall response exhaustive.
- Resume reports stored facts but cannot discover external effects that were never
  recorded.
