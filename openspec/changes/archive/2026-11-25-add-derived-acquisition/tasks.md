## 1. Engine schema and validation (`mneme-core`)

- [x] 1.1 Add `Acquisition::Derived`, `DerivedAcquisition`, and `RecordSchema::derived_v6()` while keeping v1–v5 records readable without migration.
- [x] 1.2 Enforce `derived-from` consistency and upstream `source-revision` existence/scope/availability in store commit validation.
- [x] 1.3 Add regression tests for valid `derived` commits, dangling/missing upstream refusal, schema v5/v6 gating, and v2/v5 `authored`/`imported` decoding.

## 2. Application exposure (`mneme`)

- [x] 2.1 Bump `mneme-core` pin in `Cargo.toml` and `flake.nix` and update callers.
- [x] 2.2 Expose `derived` acquisition in `mneme record validate` and `mneme record show` with CLI tests and documentation.
