# Design: Quiet-Host Scaling Closeout, Default Code Mode, and Fleet Dogfooding

## 1. Admitted Quiet-Host Qualification (`#169` + `#17`)

- Run qualification as a dedicated Lattice/Slurm-fenced quiet window (`load1 < 4.00`) on `aspen3` with clean `vendor/rats@6be26efd727611b10232fb6657653ea2b15ff651` (verified via `git status --porcelain` and `provenance: pass`).
- Execute:
  1. `first-journey-stages` across `1,000`, `10,000`, and `100,000` Markdown notes on ZFS (`warmup=2`, `samples=10`) followed by `first-journey-stages gate`.
  2. Paired 66-phase `sustained` A/B (`tmpfs` + `ZFS`) comparing baseline vs `mneme-core@c04ed08d`.
- Store immutable SHA-256 receipts under `~/.cache/mneme-bench/` and record exact verdicts in `docs/benchmarks.md`, closing `#169`, `#17`, `#173`, `#172`, and `#182`.

## 2. Default Progressive Discovery in `mneme agent mcp`

- Flip `crates/mneme-cli/src/agentcmd.rs` so `--code-mode` defaults to enabled (`MNEME_MCP_CODE_MODE` default `1`), adding `--full-catalog` (and `MNEME_MCP_CODE_MODE=0`) as an explicit compatibility opt-out.
- Retain every existing Code Mode security invariant documented in `docs/mcp-code-mode.md`: zero arbitrary script execution, no recursive meta-dispatch, strict `UniqueJson` duplicate-key rejection, per-call `LocalSession` scope reload, and `pinned::Fence` delivery.
- Update `crates/mneme-cli/tests/mcp_code_mode.rs` and `crates/mneme-cli/tests/agent.rs` to test both the new default Code Mode surface and the explicit `--full-catalog` flag.

## 3. Declarative `dots-onixos` Fleet Module

Follow `docs/fleet-agent-memory.md`:

- Add `modules/mneme/agent-client.nix` in `dots-onixos` (claimed via narrow Kiln scope on `dots-onixos` and deployed via `onix-deploy` from `onix-core` `main`):
  - Adds `mneme` to `environment.systemPackages` so `/run/current-system/sw/bin/mneme` is stable across NixOS generations.
  - Provisions host-local vault `~/.local/share/mneme/fleet-agents/<host>` (`0700`) and session file `~/.config/mneme/fleet-agents-<host>.session.json` (`0600`) with only `workspace:fleet-agents*` and `project:*` scopes.
  - Registers `onix.swarmNews.agentMcpServers.mneme` with `--session`, `--trace-log`, and default Code Mode so OMP, Claude Code, Codex, and Antigravity inherit it declaratively without imperative config drift.
- Run `mneme eval fleet-trace --fail-on-bounds --sustained-config` weekly over 14 days and feed observed operation mixes back into `#17` replay benchmarks.
