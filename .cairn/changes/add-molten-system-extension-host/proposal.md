# Why

Mneme currently runs as independent per-process SQLite/Merkle instances (`mneme-desktop`, `mneme` CLI, per-session `mneme agent mcp`, plus a separate `mnemed` HTTP/Unix daemon and a 1,629-line bolted-on Aspen Unix-socket relay in `crates/mneme-cli/src/exchangecmd/aspen.rs`). That architecture duplicates daemon supervision, capability token validation, revocation sets, and RPC framing, forces cold cache rebuilds across processes, and binds fleet coding agents to host-local `session.json` files instead of cluster-wide attenuated capabilities.

`brittonr/aspen` (`origin/molten`) is explicitly designed as a workload-neutral distributed-systems fabric (`docs/distributed-system-fabric.md`) built on the **exact same Preserves + BLAKE3 + Iroh + Basalt/UCAN spine**, with a normative three-tier ownership split enforced by `crates/molten-core/src/fabric/tier.rs`:
1. **Sandboxed plugin** (`molten.plugin.host-abi.v1`): narrow callback-only Wasm — deliberately forbidden from owning storage, networking, timers, or long-running state.
2. **System extension** (`molten-node-host` `node_service_host::installed::Owner`): long-lived supervised service with typed `fabric-port-descriptor-v1` ports, durable journal/value namespaces, `checkpoint`/`recover`, and upgrade/rollback.
3. **Application workload**: thin consumer of admitted services over typed fabric ports.

Elevating `mneme-core` into a first-class **`origin/molten` System Extension** — and turning `mneme-desktop`, `mneme-android`, `mneme-cli`, MCP Code Mode, and the Python/TS SDKs into thin Molten Application Workloads — gives Desktop, CLI, and all fleet agents one warm shared memory authority (one Merkle LRU, one columnar Datalog standing store, one persistent hybrid recall index) governed by Molten's Basalt/UCAN capability fabric, while retiring `mnemed` and `exchangecmd/aspen.rs`.

# What Changes

- **Embedded personal-vault host profile (upstream Rising-Tide in `brittonr/aspen` `origin/molten`):** Add a zero-ceremony single-node local profile to `molten-node-host` (`Owner`) that auto-bootstraps a local trust root and session-scoped UCAN delegation so offline `mneme-desktop --folder <DIR>` and `mneme-android` start in `<= 50 ms` without manual `--preview-load` signing rituals, while speaking the exact same `fabric-port-descriptor-v1` ports as multi-node cluster hosts.
- **Mneme System Extension (`mneme-core` + `mneme`):** Package `mneme-core` (`mneme-kernel`, `mneme-memory`, columnar `mneme-datalog`, persistent `mneme-recall`, `mneme-doc`, `mneme-retention`) as a native/materialized `origin/molten` System Extension (`mneme-memory-ext`) exposing versioned Preserves `fabric-port-descriptor-v1` ports:
  - `mneme.recall.v1` (bounded hybrid recall + context compilation)
  - `mneme.epistemic.v1` (record, accept, revise, explain, Wave 16 Epistemic 2.0 audits, direction context)
  - `mneme.datalog.v1` (demand-driven columnar Datalog queries, standing views, REPL, Prolog)
  - `mneme.doc.v1` (source-first Markdown/AsciiDoc authoring, vaults, versions, attachments)
  - `mneme.retention.v1` (forget, retraction, erasure barriers, key-tree puncturing)
- **Lifecycle & checkpoint binding (`mneme`):** Implement Molten's required `checkpoint` and `recover` callbacks bound to Mneme's committed workspace head digest, `eligibility_generation`, and key-tree stamp.
- **Thin Application Workloads & retirement (`mneme`):** Route `mneme-desktop`, `mneme` CLI, `mneme agent mcp` (Code Mode proxy), and SDK clients over Mneme's admitted Molten fabric ports; retire `mnemed` and `crates/mneme-cli/src/exchangecmd/aspen.rs`.

# Kill Gate & Non-Claims

- **Pre-registered adoption gate:**
  - Offline single-user personal vault (`mneme-desktop --folder <DIR>`) boots through embedded `molten-node-host` in **`<= 50 ms`** with zero network dependency and preserves Wave 18 100k latency (`open_note <= 5 ms`, `save <= 15 ms` at 10k).
  - Desktop, CLI, and multi-host fleet MCP agents (OMP, Claude Code, Codex, Antigravity) share one live `mneme-memory-ext` instance with fail-closed Basalt/UCAN scope attenuation and live revocation (zero static `session.json` bypasses).
  - Supervised crash-recovery and hot-upgrade (`checkpoint`/`recover`) preserve 100% of committed revisions, draft custody, and erasure barriers across kill-9 fault injection.
  - `mnemed` and `crates/mneme-cli/src/exchangecmd/aspen.rs` are cleanly removed with full test parity.
- **Non-claims:** Mneme does **not** run inside Molten's narrow Wasm sandboxed-plugin tier (`molten.plugin.host-abi.v1`); Phase 1 retains Mneme's Wave 18 local Merkle/SQLite storage inside the System Extension rather than migrating storage onto `prolly_map` prematurely.
