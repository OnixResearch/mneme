# Design: all-lint baseline ratchet

## Decisions

### Why a baseline, not a mass edit

The measured all-lint result after the strict-profile fixes is 3216 findings
across 2768 stable identities. The largest families are structural style rules
(`non_trait_imports` 2079, `explicit_defaults` 171,
`path_segment_repetition` 149, `unbounded_collection_growth` 141,
`function_length` 119, `bool_naming` 107, `excessive_file_length` 72) plus
`no_unwrap` 219. Editing them in one sweep would be a multi-week, high-risk
rewrite and would mix behavior changes into a lint-only gate. A committed
baseline is Octet's documented rollout mechanism: all lints are registered,
existing findings are accepted by stable identity, and new findings fail.

### Two checks

- `octet` is the strict consumer profile: the 17 enabled/deny-level families
  must stay at zero. It is the clean gate for current policy.
- `octet-all` swaps in `dylint-all.toml` (empty config → all lints at defaults)
  and runs with `--baseline octet-baseline.json`. It registers all 72 lints and
  fails on new findings. Stale accepted findings are reported but do not fail;
  fixing them is progress.

### Baseline identity and config

The baseline binds stable IDs and run metadata, including a hash of
`Cargo.toml` and `dylint.toml` plus effective scope and cargo args. Both checks
pass `--offline` so the hashed cargo arguments match the generation run.
`dylint-all.toml` is copied to `dylint.toml` only inside the all-lint Nix
derivation; the repository's strict consumer config is unchanged.

### Vendoring

The all-lint check uses the `crane` flake input to vendor `Cargo.lock` offline,
copies the generated `config.toml` to `CARGO_HOME`, and uses Octet's wrapped
runner and toolchain. This mirrors the pinned consumer helper without needing
baseline support in that helper.

## Risks

- The 1.3 MB baseline is review debt. It is generated, not hand-edited, and
  carries a BLAKE3 baseline hash.
- Config/arg drift invalidates identity matching (0 accepted, all new). Both
  checks therefore fix the argument set and pass `--offline`.
- Baseline acceptance can hide regressions that reuse an accepted stable ID on
  an unchanged line. New lines, files, or snippets produce new identities and
  fail.
- The all-lint check is slower and requires native UI inputs.
