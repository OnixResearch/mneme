# Fleet Agent Memory Policy & Registration Guide (`#171`)

This document defines the dedicated vault, scope conventions, recording/recall discipline, retention policy, latency bounds, content-free operation tracing, and declarative registration snippets for running Mneme as external memory for coding agents on the fleet (**OMP**, **Claude Code**, **Codex**, and **Antigravity**).

Related documents and code:
- Content-free MCP trace logger: [`crates/mneme-cli/src/agentcmd/trace.rs`](../crates/mneme-cli/src/agentcmd/trace.rs)
- Trace analyzer & `#17` workload feeder: [`crates/mneme-eval/src/fleettrace.rs`](../crates/mneme-eval/src/fleettrace.rs)
- Opt-in harness lifecycle hooks & secret scrubbing: [`docs/harness-hooks.md`](harness-hooks.md)
- `#17` sustained-workload driver: [`crates/mneme-eval/examples/sustained.rs`](../crates/mneme-eval/examples/sustained.rs)

## Non-Goals & Scaling Prerequisites

Per OnixResearch/mneme#171:
- **Do not replace OMP's built-in memory wholesale.** Mneme operates alongside existing harness state as an external, evidence-backed store.
- **No remote or shared deployment.** Each pilot host owns a local, single-host vault.
- **No changes to belief or acceptance policy.** Agent records obey existing `proposed` vs. operator-accepted lifecycle rules and pinned evidence requirements.
- **Core scaling dependency (`mneme-core#56`, `mneme-core#58`):** Canonical Merkle-map commits (`O(changed · log N)` at the store layer) and on-demand snapshot reads have landed in `mneme-core@921ec40` (pinned in this repository), and warm recall stays flat (`~3 ms` p95 at 1k notes). Note that `mneme-memory::Engine::commit_inner` still materializes a full snapshot per write, so agent write latency remains sensitive to vault size until that caller migrates to `SnapshotHandle`; the latency bounds and stop-loss rule below remain enforced continuously against real fleet traffic.

---

## Observed Host Registration Status on `aspen3` (2026-12-10)

A read-only audit of `aspen3` and the Nix configuration repositories (`~/git/dots-onixos` and `~/git/onix-core`) observed:

| Harness | Config File(s) | Observed MCP Servers | Mneme Registered? | Declarative Management |
| --- | --- | --- | --- | --- |
| **OMP** | `~/.omp/agent/mcp.json` | `swarm-news`, `kiln`, `cloudflare` | No | Managed via Home Manager activation in `dots-onixos/modules/swarm-news/client.nix` (`agent-setup.sh` merges `onix.swarmNews.agentMcpServers`). |
| **Claude Code** | `~/.claude.json` | `kiln`, `swarm-news` (`projects` MCP: none) | No | Managed via Home Manager activation in `dots-onixos/modules/swarm-news/client.nix` (`claude mcp add --scope user`). |
| **Codex** | `~/.codex/config.toml` + `/etc/codex/config.toml` | User: `node_repl`, `cua_repl`; System (`/etc/static/codex/config.toml`): `kiln`, `swarm-news` | No | System layer managed declaratively by `dots-onixos/modules/swarm-news/client.nix` (`environment.etc."codex/config.toml"`). |
| **Antigravity** | `~/.gemini/config/mcp_config.json` | `kiln`, `swarm-news`, `mneme` | Local ad-hoc (`~/.nix-profile/bin/mneme`, `~/.local/share/mneme`, scopes `project:rsi-lab`, `user:default`) | `kiln`/`swarm-news` merged by `dots-onixos/modules/swarm-news/client.nix`; `mneme` entry is not yet declarative or bound to the dedicated `fleet-agents` vault. |

**Key Nix management finding:**
- `~/git/dots-onixos/modules/swarm-news/client.nix` is the single declarative authority that propagates `onix.swarmNews.agentMcpServers` into **OMP**, **Claude Code**, **Codex**, and **Antigravity** (just as `~/git/dots-onixos/modules/kiln-fleet/client.nix` registers `kiln`).
- `~/git/onix-core` does not manage those harness MCP files directly.
- `/run/current-system/sw/bin/mneme` is **not** currently present on `aspen3` (only `~/.nix-profile/bin/mneme` and `~/.local/bin/mneme` exist). Declarative registration in `dots-onixos` should add the `mneme` package to `environment.systemPackages` so every harness points at the stable path `/run/current-system/sw/bin/mneme`.
- **Never imperatively hand-edit `~/.omp/agent/mcp.json`, `~/.claude.json`, or `/etc/codex/config.toml` on Nix-managed hosts**; edits will drift or be overwritten on the next activation.

---

## Dedicated Vault & Scope Convention

Keep fleet agent memory strictly isolated from personal notes and project-specific lab vaults:

| Artifact | Host-Local Path Convention | Permissions |
| --- | --- | --- |
| Dedicated vault root | `~/.local/share/mneme/fleet-agents/<host>` (e.g. `~/.local/share/mneme/fleet-agents/aspen3`) | `0700` |
| Session document | `~/.config/mneme/fleet-agents-<host>.session.json` | `0600` |
| Content-free trace log | `~/.local/state/mneme/fleet-trace-<host>.jsonl` | `0600` |

Initialize the vault once on the pilot host:

```bash
mneme workspace init "$HOME/.local/share/mneme/fleet-agents/$(hostname)"
```

Example session file (`~/.config/mneme/fleet-agents-aspen3.session.json`):

```json
{
  "principal": "fleet-agents-aspen3",
  "workspace_root": "/home/brittonr/.local/share/mneme/fleet-agents/aspen3",
  "scopes": [
    "workspace:fleet-agents",
    "workspace:fleet-agents-aspen3",
    "project:mneme",
    "project:onix-core",
    "project:dots-onixos",
    "project:rsi-lab"
  ]
}
```

### Scope Rules
- **`workspace:fleet-agents`** (or host-partitioned `workspace:fleet-agents-<host>`): host-local cross-repo operational memory (toolchain quirks, Nix/build tips, verified fleet workflow commands).
- **`project:<repo-slug>`**: repository-specific architectural decisions, verified invariants, and verified build/test commands (e.g. `project:mneme`).
- **Forbidden in agent sessions:** never grant `private:*`, `user:*`, `personal:*`, or `secret:*` scopes to automated coding-agent sessions. (Even if an agent attempts to call a sensitive scope, the trace logger hashes any non-allowlisted scope class to `scope:blake3:<16-hex>`.)

---

## What Agents Record & Recall

Agents operate strictly within Mneme's existing record kinds, pinned evidence rules, and scope grants.

### Allowed Record Categories
1. **Decisions** (`Assertion` with `lifecycle = proposed` + supporting `Evidence` + `SourceRevision`):
   - Architectural trade-offs, API/contract choices, rejected alternatives, and the commit SHA or issue URL that anchors them.
   - Agents must **never** silently self-accept decisions; operator acceptance policy stays unchanged.
2. **Repository facts** (`Assertion` with `lifecycle = proposed` anchored to a pinned `SourceRevision`):
   - Non-obvious module boundaries, lint/build constraints (e.g. Octet lint rules, `just check` prerequisites), pinned dependency invariants, and known failure modes.
   - Always include file path(s) and commit SHA so staleness can be audited.
3. **Verified commands** (`Episode` with `episode-type = outcome` + optional `Checkpoint`):
   - Exact build, test, lint, or diagnostic commands that were **actually executed** and observed to pass, together with the target repo/crate and environment (`nix develop`, required flags).

### Explicitly Excluded Content
- Secrets, tokens, private keys, bearer headers, `/run/secrets/*`, or sensitive env values (all automated capture hooks must scrub payloads before record creation; see [`docs/harness-hooks.md`](harness-hooks.md)).
- Unverified guesses, raw conversational transcripts, or ephemeral scratch notes.

### Recall & Citation Discipline
- Call `mneme_compile_context` at task start for a single budget-bounded, provenance-tagged packet (`token_budget <= 4096`, `max_bytes <= 16384`).
- Use `mneme_recall` for targeted lookups with explicit `scope`, `at`, `max_items` (default `<= 16`), `max_context_bytes` (`<= 16384`), and `max_time_ms` (`<= 250`).
- When an agent acts on a recalled record, reference its exact 32-hex record ID via `mneme_explain`, `mneme_revise`, or `mneme_record` (`related` / `source`) so the content-free trace accurately measures agent citation follow-through.

---

## Retention Policy for Agent Records & Traces

Retention uses Mneme's existing scoped retention operations (`mneme memory retain`) without altering belief semantics:

| Category | Active TTL / Cadence | Expiration & Cleanup Action |
| --- | --- | --- |
| Verified command episodes (`episode-type: outcome` / `attempt`) | **30 days** | Expire or retract superseded command episodes after toolchain/revision bumps; prune unreferenced source blobs after an erasure barrier. |
| Repository fact assertions | **90 days** review cadence | Retract (`mneme memory retain retract --assertion <id>`) or supersede (`mneme_revise`) whenever the underlying file/invariant changes. |
| Engineering decision assertions & checkpoints | **180 days** (or milestone lifetime) | Supersede via explicit `mneme_revise` rather than silent overwrite; forget only when a decision is retired or contained sensitive material. |
| Content-free JSONL trace logs (`fleet-trace-<host>.jsonl`) | **30 days** raw / archive summaries indefinitely | Logger enforces a `64 MiB` hard per-file cap (fail-open). Rotate weekly after running `mneme eval fleet-trace` to archive the JSON summary and `#17` workload profile. |

---

## Stated Per-Operation Latency Bounds

Interactive coding sessions must never feel sluggish because of memory calls. The default fleet latency policy enforced by `mneme eval fleet-trace --fail-on-bounds` is:

| Operation Class | MCP Operations | p95 Bound | p99 Bound |
| --- | --- | ---: | ---: |
| **Control / metadata** | `initialize`, `ping`, `tools/list`, `shutdown`, `mneme_capabilities` | `25 ms` | `50 ms` |
| **Point lookup** | `mneme_explain`, `mneme_proposal_inspect`, `mneme_resume`, `mneme_entity_find`, `mneme_document_list`, `mneme_direction_context`, `mneme_scope_tier`, `mneme_image` | `75 ms` | `150 ms` |
| **Bounded recall** | `mneme_recall`, `mneme_workspace_query`, `mneme_command:recall` | `150 ms` | `300 ms` |
| **Context compilation** | `mneme_compile_context` | `250 ms` | `500 ms` |
| **Write / commit** | `mneme_record`, `mneme_accept`, `mneme_revise`, `mneme_forget`, consolidation, `mneme_command:record` | `150 ms` | `300 ms` |
| **Other bounded tools** | Datalog REPL, branch/playbook/watch/diff tools | `250 ms` | `500 ms` |

**Pilot stop-loss rule:** If weekly `mneme eval fleet-trace --fail-on-bounds` reports sustained `p95` violations as the vault grows, export the `#17` sustained-workload profile (`--sustained-config`), attach the measurement to `#171`/`#173`, and either trim expired episodes or pause registration on that host rather than degrading interactive sessions.

---

## Content-Free MCP Operation Tracing

Tracing is **strictly opt-in** and disabled unless `--trace-log <PATH>` or `MNEME_MCP_TRACE_PATH` is set.

### Activation Flags & Environment Variables

| Option | Env Fallback | Purpose |
| --- | --- | --- |
| `--trace-log <PATH>` | `MNEME_MCP_TRACE_PATH` | Append `mneme.mcp-trace.v1` JSONL lines to `<PATH>` (`O_APPEND \| O_NOFOLLOW`, mode `0600`). |
| `--trace-harness <LABEL>` | `MNEME_MCP_HARNESS` | Sanitized harness label (`omp`, `claude-code`, `codex`, `antigravity`). |
| `--trace-redact-scopes` | `MNEME_MCP_TRACE_REDACT_SCOPES=1` | Always hash every scope label as `scope:blake3:<16-hex>` (by default only sensitive/non-allowlisted scopes are hashed). |

Supported on both stdio (`mneme agent mcp`) and daemon HTTP/Unix MCP (`mneme daemon serve` / `mnemed serve`).

### Zero-Content-Leakage Guarantees
- **Never logged:** query text, task descriptions, note bodies, excerpts, record payloads, error messages, filesystem paths, or bearer tokens.
- **Fields emitted (`mneme.mcp-trace.v1`):** `schema`, `timestamp` (RFC 3339 UTC), `session_id` (opaque 16-hex BLAKE3 digest), `harness`, `transport`, `operation`, `scope` (allowlisted `project:*`/`workspace:*`/`fleet:*`/`team:*` or `scope:blake3:<16-hex>`), `record_count`, `result_count`, `latency_ms`, `latency_us`, `status` (`ok` | `tool_error` | `rpc_error`), `error_kind` (canonical error code symbol only), and `cited_record_ids` (strictly validated hex record IDs / `blake3:` / `sha256:` digests only).
- **Atomic, bounded, fail-open:** each line is bounded to `<= 4096` bytes (`PIPE_BUF`) and appended in one `write()` syscall strictly **after** the MCP response frame has been delivered and any erasure fence has been dropped. File growth stops fail-open at `64 MiB`.

---

## Declarative Registration Snippets

### 1. Recommended Fleet-Wide Nix Module (`dots-onixos`)

Because `dots-onixos/modules/swarm-news/client.nix` declaratively merges `onix.swarmNews.agentMcpServers` into **OMP**, **Claude Code**, **Codex**, and **Antigravity** (and `mneme agent mcp` defaults to Code Mode progressive discovery, keeping `tools/list <= 4 KiB`), register Mneme declaratively via `dots-onixos/modules/mneme/agent-client.nix` (standalone NixOS module exposing `onix.mneme.agentClient.*`) or `onix.swarmNews.mnemeFleet` (`modules/swarm-news/mneme-fleet.nix`):

```nix
{
  config,
  inputs,
  pkgs,
  ...
}:
let
  host = config.networking.hostName;
  mnemePkg = inputs.mneme.packages.${pkgs.stdenv.hostPlatform.system}.mneme;
  sessionFile = "/home/brittonr/.config/mneme/fleet-agents-${host}.session.json";
  traceLog = "/home/brittonr/.local/state/mneme/fleet-trace-${host}.jsonl";
in
{
  environment.systemPackages = [ mnemePkg ];

  # Stable /run/current-system/sw/bin path survives NixOS generations.
  # Propagates automatically to OMP (~/.omp/agent/mcp.json),
  # Claude Code (~/.claude.json via `claude mcp add --scope user`),
  # Codex (/etc/codex/config.toml), and Antigravity (~/.gemini/config/mcp_config.json).
  # Code Mode is default ON (`--code-mode` kept explicit for compatibility with older binaries).
  onix.swarmNews.agentMcpServers.mneme = {
    command = "/run/current-system/sw/bin/mneme";
    args = [
      "agent"
      "mcp"
      "--session"
      sessionFile
      "--code-mode"
      "--trace-log"
      traceLog
    ];
    harnessArgs = {
      omp = [ "--trace-harness" "omp" ];
      claude-code = [ "--trace-harness" "claude-code" ];
      codex = [ "--trace-harness" "codex" ];
      antigravity = [ "--trace-harness" "antigravity" ];
    };
  };
}
```

> **Per-harness attribution tip:** If a harness needs distinct `harness` labels in the shared trace file, wrap `mneme` with a tiny per-harness script or pass `--trace-harness <omp|claude-code|codex>` in harness-specific configs (or extend `agentMcpServers` in `dots-onixos` to support `env`).

### 2. Per-Harness Reference Snippets (Resulting Config Shapes)

#### OMP (`~/.omp/agent/mcp.json`)

```json
{
  "mcpServers": {
    "mneme": {
      "command": "/run/current-system/sw/bin/mneme",
      "args": [
        "agent",
        "mcp",
        "--session",
        "/home/brittonr/.config/mneme/fleet-agents-aspen3.session.json",
        "--trace-log",
        "/home/brittonr/.local/state/mneme/fleet-trace-aspen3.jsonl",
        "--trace-harness",
        "omp"
      ]
    }
  }
}
```

#### Claude Code (`~/.claude.json`, managed via CLI)

```bash
claude mcp add --scope user mneme -- \
  /run/current-system/sw/bin/mneme agent mcp \
  --session "$HOME/.config/mneme/fleet-agents-aspen3.session.json" \
  --trace-log "$HOME/.local/state/mneme/fleet-trace-aspen3.jsonl" \
  --trace-harness claude-code
```

#### Codex (`/etc/codex/config.toml` system layer or `~/.codex/config.toml`)

```toml
[mcp_servers.mneme]
command = "/run/current-system/sw/bin/mneme"
args = [
  "agent",
  "mcp",
  "--session",
  "/home/brittonr/.config/mneme/fleet-agents-aspen3.session.json",
  "--trace-log",
  "/home/brittonr/.local/state/mneme/fleet-trace-aspen3.jsonl",
  "--trace-harness",
  "codex",
]
```

---

## Analyzing Traces & Feeding `#17` Sustained Workloads

Run the trace analyzer at any time against the host's content-free JSONL log:

```bash
mneme eval fleet-trace \
  "$HOME/.local/state/mneme/fleet-trace-aspen3.jsonl" \
  --report target/fleet-trace-report.json \
  --sustained-config target/fleet-sustained-config.json \
  --storage-medium local-nvme \
  --fail-on-bounds
```

This reports:
- Event counts by status (`ok`, `tool_error`, `rpc_error`), harness, and transport
- Operation mix and `p50` / `p95` / `p99` / `max` latencies checked against the stated latency bounds
- Recall citation coverage (`recalls_with_citations / recall_ops`) and agent citation follow-through (`unique_agent_cited_ids / unique_recalled_ids`)
- A directly replayable `#17` parameter JSON file (`--sustained-config`) matching `crates/mneme-eval/examples/sustained.rs`

Replay the derived real-workload profile directly through `#17`:

```bash
cargo run --release -p mneme-eval --example sustained -- \
  seed target/fleet-sustained-config.json /tmp/mneme-fleet-replay target/fleet-seed-report.json
cargo run --release -p mneme-eval --example sustained -- \
  measure target/fleet-sustained-config.json /tmp/mneme-fleet-replay target/fleet-measure-report.json
cargo run --release -p mneme-eval --example sustained -- \
  mixed target/fleet-sustained-config.json /tmp/mneme-fleet-replay target/fleet-mixed-report.json
```

---

## Pilot Review & Decision Protocol (Issue `#171` Step 4)

1. **Pilot window:** 14 calendar days on one host (`aspen3` or `britton-desktop`) with at least two harnesses (**OMP** + **Claude Code**) running daily against the dedicated host vault.
2. **Evidence collected:**
   - Aggregated `mneme.fleet-trace-report.v1` JSON (zero private content)
   - Derived `#17` `sustained.rs` config & replay reports
   - Qualitative notes on recall usefulness and friction
3. **Decision criteria recorded on `#171`:**
   - **Keep:** All stated latency bounds pass (`all_bounds_satisfied == true`), positive agent citation follow-through, and zero session stalls.
   - **Change:** Latency bounds regress as record count grows (file a `#173` scaling follow-up with the exported `#17` profile) or recall/prompt ergonomics need tuning.
   - **Remove:** Low citation follow-through or unacceptable session latency after tuning.
