# Tasks: add-octet-lint-gate

## 1. Dependency and configuration

- [x] 1.1 Pin the Octet flake input, expose `cargo-octet` in the dev shell and as `apps.octet`, and lock the input closure.
- [x] 1.2 Add consumer-owned `dylint.toml` and `[workspace.metadata.octet]` with the documented starter profile and `mneme-core` scope.

## 2. Gate and findings

- [x] 2.1 Run the pinned Octet check against `mneme-core` and fix every enabled finding without a baseline.
- [x] 2.2 Add the `octet-core` Nix consumer check and include it in `nix flake check`.

## 3. Verification

- [x] 3.1 Verify `cargo octet check` in the dev shell, the Nix check, and the full gate set; document the license and rollout limits.
