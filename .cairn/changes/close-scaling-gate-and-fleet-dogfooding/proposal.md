# Why

Three high-impact, near-zero-risk blockers currently keep Mneme's Wave 17–18 gains invisible and unused in daily fleet work:

1. **Unclosed scaling gate (`#169`, `#17`, `#173`, `#172`, `#182`):** Wave 18 (`mneme-core@c04ed08d`) already reduced 100k `open_note` to `3.46 ms`, 10k `save` to `14.6 ms`, and 4k warm commits by `-98.0%` (`113.0 ms -> 2.28 ms`), while isolated `scaleprofile` measured 100k `save` at `4.26 ms`. Yet the formal gate still reports `passed: false` solely because the Wave 18 run executed under `load1 = 29–41` with a dirty `vendor/rats` checkout (`3445a1f9+dirty` instead of `6be26efd`), keeping the `#172` capability hold active and leaving `README.md` advertising stale `0.5 s` switches and `1.4 s` saves at 10k notes.
2. **16.8k-token MCP handshake tax by default:** `mneme agent mcp` currently advertises all 44 tools (`67,073 B` / `~16,769 tokens`) by default even though `--code-mode` (`#87`) is implemented and cuts upfront context by **96.9% to 2,038 B (~510 tokens)**.
3. **Zero declarative fleet dogfooding (`#171`):** On `aspen3`, **0/3** of OMP, Claude Code, and Codex have Mneme registered declaratively, `/run/current-system/sw/bin/mneme` is not installed system-wide, and Antigravity only has an ad-hoc personal-vault entry. Without real daily coding-agent traffic and citation follow-through telemetry, Mneme cannot optimize for real agent ergonomics.

Closing the quiet-host scaling gate, flipping MCP Code Mode (or a lean progressive-discovery surface) to default ON, and deploying the declarative `dots-onixos` fleet module turns Mneme from an isolated lab artifact into daily fleet infrastructure.

# What Changes

- **Quiet-host scaling qualification (`mneme`):** Restore clean flake-pinned `vendor/rats@6be26efd`, execute the admitted `load1 < 4.00` three-tier (`1k/10k/100k`) `#169` gate and 66-phase paired `#17` A/B qualification, record receipts in `docs/benchmarks.md`, refresh `README.md`, and formally lift `#172`.
- **MCP Code Mode default ON (`mneme`):** Switch `mneme agent mcp` default discovery mode to progressive Code Mode (preserving `--full-catalog` / `MNEME_MCP_CODE_MODE=0` opt-out for legacy clients) and verify all 44 tools remain discoverable and schema-validated via `mneme_search_tools` + `mneme_execute_tool`.
- **Declarative fleet registration (`dots-onixos` + `mneme`):** Ship `modules/mneme/agent-client.nix` in `dots-onixos` installing `/run/current-system/sw/bin/mneme` and wiring `onix.swarmNews.agentMcpServers.mneme` (with `--code-mode`, dedicated host-local `fleet-agents-<host>` vault, scoped session file, and content-free `--trace-log`) across OMP, Claude Code, Codex, and Antigravity.
- **14-day `#171` fleet dogfooding pilot (`mneme`):** Run weekly `mneme eval fleet-trace --fail-on-bounds` checks, export real workload configs into `#17` `sustained.rs`, and record a Keep/Change/Remove verdict based on p95 latency and agent citation follow-through.

# Kill Gate & Non-Claims

- **Pre-registered adoption gate:**
  - `#169` `gate.json` emits `passed: true` (`17/17` checks pass) on quiet host (`load1 < 4.00`, clean `vendor/rats`), and `#17` paired A/B emits `verdict: pass` on both tmpfs and ZFS.
  - Default `mneme agent mcp` `tools/list` footprint is `<= 4,096 B` (`<= ~1,024 tokens`, down from `67,073 B`).
  - All 4 fleet harnesses (OMP, Claude Code, Codex, Antigravity) are declaratively managed via `dots-onixos` against `/run/current-system/sw/bin/mneme` with `0` `private:*`/`user:*` scopes granted to automated sessions.
  - 14-day `mneme eval fleet-trace --fail-on-bounds` passes all latency bounds with measurable positive citation follow-through and zero content leakage in trace logs.
- **Non-claims:** Fleet dogfooding uses dedicated host-local `fleet-agents-<host>` vaults and does not replace personal vaults or alter `Proposed` vs `Accepted` belief promotion policy.
