# Mneme Client SDKs (Python and TypeScript)

Mneme ships thin, typed, zero-runtime-dependency client SDKs for Python and TypeScript that wrap the versioned `mneme-api` / `mnemed` contract without duplicating any storage, epistemic, or cryptographic rules outside Rust.

## Design Boundaries

- **Rust remains the sole domain and authority engine**: all record validation, belief revision, retention barriers, context compilation, and capability signature/revocation verification execute inside `mnemed` (`crates/mneme-cli/src/daemoncmd/`).
- **Lossless tagged JSON (`mneme.preserves-tagged-json` v1)**: both SDKs implement strict duplicate-key-rejecting codecs verified against shared Rust-generated contract vectors in [sdks/contract-vectors/v1/vectors.json](../sdks/contract-vectors/v1/vectors.json).
- **Zero external runtime dependencies**:
  - Python SDK ([sdks/python/mneme_sdk/](../sdks/python/mneme_sdk/__init__.py)) uses Python 3.11+ standard library only.
  - TypeScript SDK ([sdks/typescript/src/index.mts](../sdks/typescript/src/index.mts)) uses strict erasable ESM TypeScript runnable natively on Node 22+ with zero npm runtime dependencies.
- **Repository policy**: [scripts/check-repo-policy.mjs](../scripts/check-repo-policy.mjs) permits thin zero-dependency client bindings strictly under `sdks/typescript/` while keeping `crates/` Rust-only and root [package.json](../package.json) `"private": true` with zero runtime dependencies.

## Supported Operations

Both Python (`MnemeClient`) and TypeScript (`MnemeClient`) expose typed wrappers over BOTH `mnemed` transports (private Unix socket and loopback Streamable HTTP MCP):

| Method (Python / TypeScript) | Wire Surface | Authority Required |
|---|---|---|
| `health()` / `status()` | `GET /health` or Unix `status` | Loopback bearer / `SO_PEERCRED` |
| `initialize()` / `list_tools()` (`listTools()`) | MCP `initialize`, `tools/list` | Transport auth |
| `capabilities()` | `mneme_command` (`capabilities`) | `read-only` |
| `recall(...)` | `mneme_recall` (contract v1) | `read-only` |
| `compile_context(...)` (`compileContext(...)`) | `mneme_compile_context` (`mneme.context-packet` v1) | `read-only` |
| `record(...)` | `mneme_command` (`record`) | `sync-push` |
| `explain(...)` | `mneme_command` (`explain`) | `read-only` |
| `revise(...)` | `mneme_command` (`revise`) | `sync-push` |
| `resume(...)` | `mneme_command` (`resume`) | `read-only` |
| `forget(...)` | `mneme_command` (`forget`) | `sync-push` |

## Attenuated Capability Scoping (`mneme.sync-capability.v1`)

`mnemed` reuses `mneme-sync`'s Ed25519-signed `CapabilityToken` delegation chains and grow-only `RevocationSet` CRDT ([crates/mneme-cli/src/daemoncmd/transport/capability.rs](../crates/mneme-cli/src/daemoncmd/transport/capability.rs)):

1. Initialize node identity and issue an attenuated lease token:
   ```bash
   mneme sync identity /path/to/workspace
   mneme sync cap grant /path/to/workspace \
     --peer <AGENT_ENDPOINT_ID> \
     --scope project:alpha \
     --authority read-only \
     --ttl-secs 900 \
     --out lease.json
   ```
2. Start `mnemed` with capability enforcement and live revocation reloading:
   ```bash
   mnemed serve \
     --session session.json \
     --http 127.0.0.1:8787 \
     --http-scope project:alpha \
     --capability-root <ROOT_ENDPOINT_ID> \
     --capability-vault <VAULT_ID> \
     --revocations /path/to/workspace/sync/revocations.json \
     --require-capability
   ```
3. Attach the token from either SDK:
   - **HTTP**: carried in a single `X-Mneme-Capability` header (RFC 4648 base64url JSON, duplicate headers rejected fail-closed) with optional `X-Mneme-Presenter`.
   - **Unix socket**: carried in the `"capability"` request frame field (base64url or JSON object) with optional `"presenter"`.
4. Revoke live without restarting `mnemed`:
   ```bash
   mneme sync cap revoke /path/to/workspace \
     --token-id <TOKEN_ID> \
     --out /path/to/workspace/sync/revocations.json
   ```

Expired, revoked, over-scoped, under-authorized, missing, or tampered capability tokens are rejected fail-closed BEFORE any read or write reaches the workspace store.

## Running Verification Suites

```bash
# Rust canonical vector lock + live mnemed capability enforcement
cargo test --locked -p mneme-cli --test sdk_contracts

# Python SDK unit, contract vector, and live mnemed tests
python3 -m unittest discover -s sdks/python/tests -v

# TypeScript SDK contract vector and live mnemed tests (Node 22+)
node --test sdks/typescript/tests/sdk.test.mts
```
