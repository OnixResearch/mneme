# Coding-Agent Harness Hooks

Mneme provides an opt-in, fail-open, secret-scrubbing hook runner ([sdks/hooks/mneme_hook.py](../sdks/hooks/mneme_hook.py)) and drop-in configuration snippets for **OMP**, **Claude Code**, **Codex**, and **Antigravity**.

## Safety Guarantees

1. **Strictly opt-in**: hooks are inactive by default and exit `0` with a non-blocking no-op payload unless `MNEME_HOOK_ENABLED=1` (or `--enable`) is explicitly configured.
2. **Bounded wall-clock timeout and fail-open**: every `session-start`, `capture-outcome`, and `session-end` invocation enforces a strict wall-clock deadline (`--timeout-ms`, default `300ms`). If `mnemed` is stopped, missing, stalling, or refuses the request, the hook exits `0` with a non-blocking response so coding sessions are never blocked.
3. **Secret and credential scrubbing BEFORE capture**: every captured payload passes through [sdks/python/mneme_sdk/scrub.py](../sdks/python/mneme_sdk/scrub.py) BEFORE any `Episode` or `Checkpoint` record is constructed or transmitted. Scrubbed classes include:
   - GitHub tokens, Slack tokens, AWS access/secret keys, Google API keys, prefixed API keys (`sk-...`, `hf_...`)
   - PEM private key blocks and headers
   - JWTs, `Authorization: Bearer` / `Basic` headers, URL-embedded credentials
   - `/run/secrets/...` and `/etc/secrets/...` paths
   - `KEY=VALUE` / `TOKEN=VALUE` / `SECRET=VALUE` / `PASSWORD=VALUE` assignments and sensitive JSON field names
   - Active sensitive environment variable values (`*SECRET*`, `*TOKEN*`, `*KEY*`, `*PASSWORD*`, `*CREDENTIAL*`, `*AUTH*`)
4. **Per-project scoping and attenuated capabilities**: captures target `project:<slug>` (derived deterministically from the project directory or set via `MNEME_SCOPE`) and support attenuated `mneme.sync-capability.v1` lease files via `MNEME_CAPABILITY_FILE` / `--capability-file`.

## Lifecycle Events

- **`session-start`**: queries `mneme_compile_context` on `mnemed` under the strict timeout and injects a compact `data-only` context brief formatted for the target harness (`--harness omp|claude-code|codex|antigravity`).
- **`capture-outcome`**: scrubs tool verification events and records a typed `Episode` (`episode-type: outcome` for verified passes, `attempt` otherwise).
- **`session-end`**: scrubs session summary/goal and records a linked `Episode` + `Checkpoint` (schema v2 with `revision`, `episodes`, and `verified-outcomes`).

## Drop-in Adapter Snippets

- **Claude Code**: [sdks/hooks/adapters/claude-code/settings.snippet.json](../sdks/hooks/adapters/claude-code/settings.snippet.json)
- **Antigravity**: [sdks/hooks/adapters/antigravity/hooks.snippet.json](../sdks/hooks/adapters/antigravity/hooks.snippet.json)
- **OMP**: [sdks/hooks/adapters/omp/hook.snippet.json](../sdks/hooks/adapters/omp/hook.snippet.json)
- **Codex**: [sdks/hooks/adapters/codex/hook.snippet.toml](../sdks/hooks/adapters/codex/hook.snippet.toml)

## Running Hook Tests

```bash
python3 -m unittest discover -s sdks/hooks/tests -v
```
