# Tasks: add-desktop-launcher

## 1. Startup behavior

- [x] 1.1 Add deterministic default-workspace resolution and workspace bootstrap that creates missing/empty roots and refuses non-empty non-workspace directories.
- [x] 1.2 Replace the silent argument parser with help, version, scoped errors, `--flag=value` support, and `user:default` default scope.
- [x] 1.3 Show the resolved vault path and first-run prompt in the empty shell state.

## 2. Packaging

- [x] 2.1 Add `apps.default`, `apps.desktop`, and `apps.cli`, plus the `packages.desktop` alias.
- [x] 2.2 Add a Nix check that runs the packaged desktop help and version commands.

## 3. Verification

- [x] 3.1 Add launcher unit/acceptance cases, run the full gates, and record the zero-argument run and first-note UX.
