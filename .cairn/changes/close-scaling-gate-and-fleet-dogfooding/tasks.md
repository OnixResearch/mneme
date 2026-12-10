# Tasks

## Scaling Gate Closeout (`OnixResearch/mneme`)
- [ ] Restore clean flake-pinned `vendor/rats@6be26efd` and execute quiet-host (`load1 < 4.00`) three-tier (`1k/10k/100k`) `#169` gate and 66-phase `#17` paired A/B qualification.
- [ ] Record admitted `gate.json` (`passed: true`) and `#17` verdict receipts in `docs/benchmarks.md`, update stale scaling numbers in `README.md`, and formally close `#169`, `#17`, `#173`, `#172`, and `#182`.

## Default MCP Code Mode (`OnixResearch/mneme`)
- [ ] Flip `mneme agent mcp` to default ON for Code Mode progressive discovery (`<= 4 KiB` upfront `tools/list`) with explicit `--full-catalog` / `MNEME_MCP_CODE_MODE=0` compatibility opt-out.
- [ ] Update `crates/mneme-cli/tests/mcp_code_mode.rs`, `crates/mneme-cli/tests/agent.rs`, and `docs/mcp-code-mode.md` and pass `just check` + `just rust-test`.

## Declarative Fleet Registration & Pilot (`dots-onixos` + `OnixResearch/mneme`)
- [ ] Under a narrow Kiln claim in `dots-onixos`, add `modules/mneme/agent-client.nix` installing `/run/current-system/sw/bin/mneme` and registering `onix.swarmNews.agentMcpServers.mneme` for OMP, Claude Code, Codex, and Antigravity.
- [ ] Deploy to pilot host (`aspen3`) via `onix-deploy` from `onix-core` `main` and verify all 4 harnesses connect with Code Mode and content-free tracing enabled.
- [ ] Complete the 14-day `#171` pilot, run `mneme eval fleet-trace --fail-on-bounds`, replay the exported `#17` workload profile, and record the pilot verdict in `docs/fleet-agent-memory.md`.
