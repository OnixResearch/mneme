# Design: Shift-Left 100x Verification & Octet `1a8d55c0` Audit

## 1. Four-Pillar Shift-Left Architecture

| Pillar | Target Bottleneck | Concrete Mechanism |
| --- | --- | --- |
| Headless Core Extraction | `mneme-cli`/`mneme-eval` pulling `mneme-desktop` + `iced` + `vendor/rats` | Extract `crates/mneme-app`; re-export from `mneme-desktop`; feature-gate desktop UI eval suites behind `desktop-ui` |
| Test Harness & Linker | `80` standalone integration test binaries + GNU `ld` | Consolidate to `1` `tests/integration/main.rs` per crate (`4` total) + `.cargo/config.toml` with `-fuse-ld=mold` on Linux |
| Build & CI Pipeline | Uncached Crane deps + late CI lint feedback | Share `craneLib.buildDepsOnly` `cargoArtifacts` in `flake.nix`; wire `just guard`, `just seams`, `just test-fast`, and Tier-0 `octet-guard` CI |
| Octet Ratchet & Seam Burn-Down | `60` disabled lints in `dylint.toml` + un-audited clones/pure-core guard findings | Promote `27` zero-finding lints to `deny` in `dylint.toml`; burn down `mneme-notes` Tier-0 `guard` and Vein `seams`; file Rising-Tide upstream gaps |

## 2. Octet `1a8d55c0` (`cargo-octet 0.1.1-rc.1`) Workspace Audit Receipts

### 2.1 Tier-0 `cargo-octet guard` Baseline (667 Rust files + 3 Nickel files)

| Scope | Files | Total Findings | Breakdown by Rule | Notes |
| --- | ---: | ---: | --- | --- |
| `crates/mneme-notes/src/` (`--pure-core`) | 57 | 6 (4 prod + 2 test FP) | `function_length=3`, `no_expect=2` (test FP), `compound_assertion=1` | `1` auto-fixable (`linking/prose.rs:781`) |
| `crates/mneme-cli/src/` | 184 | 106 | `function_length=97`, `compound_assertion=4`, `nested_conditionals=2`, `unjustified_allow=2`, `too_many_parameters=1` | `4` auto-fixable |
| `crates/mneme-desktop/src/` | 245 | 387 | `no_expect=267` (100% in `*/tests.rs` / `*_tests.rs`), `function_length=97`, `unjustified_allow=17`, `nested_conditionals=3`, `too_many_parameters=2`, `no_panic=1` | `267/267` `no_expect` are external test-file false positives |
| `crates/mneme-eval/src/` | 177 | 63 | `no_expect=39` (100% in `*/tests.rs` / `*_tests.rs`), `function_length=19`, `compound_assertion=3`, `unjustified_allow=1`, `raw_bool_parameter=1` | `39/39` `no_expect` are external test-file false positives |
| `crates/mneme-tablet/src/` | 4 | 2 | `unjustified_allow=2` | `0` auto-fixable |
| Nickel files (`.cairn/claim-units.ncl`, `workflows/*.ncl`) | 3 | 0 | none | `0 ms` per file |

Across the workspace, **308 of 308 `octet.guard.no_expect` findings** (`267` in `mneme-desktop`, `39` in `mneme-eval`, `2` in `mneme-notes`) occur in external `#[cfg(test)] mod tests;` files (`*/tests.rs` or `*_tests.rs`), with **0** in production source files.

### 2.2 Vein `cargo-octet seams --algo-equiv --semantic-drift` Baseline

| Scope | Files | Total | `exact-clone` | `literal-clone` | `near-clone` | `type-shape-clone` | `algo-equiv` | `semantic-drift` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `crates/mneme-notes` (before) | 57 | 28 | 4 | 2 | 18 | 2 | 0 | 2 |
| `crates/mneme-cli` | 184 | 281 | 122 | 36 | 42 | 56 | 24 | 1 |
| `crates/mneme-desktop` | 231 | 232 | 12 | 30 | 158 | 17 | 14 | 1 |
| `crates/mneme-eval` | 179 | 314 | 88 | 102 | 10 | 62 | 50 | 2 |
| `crates/mneme-tablet` | 4 | 16 | 0 | 0 | 16 | 0 | 0 | 0 |
| Workspace (`crates/`) | 663 | 536 | 114 | 76 | 10 | 163 | 166 | 7 |

Testing `cargo-octet seams crates/mneme-notes --algo-equiv --semantic-drift --emit-rustfix <plan>` produced `{"schema": "octet.seams.rustfix-plan.v1", "replacements": []}` (`cargo-octet fix --dry-run`: `0` edits across `0` files), confirming `--emit-rustfix` currently covers domain-string/validator migrations rather than clone deduplication.

## 3. `crates/mneme-notes/src/` Burn-Down Results (Before vs After)

### 3.1 Tier-0 `guard --pure-core` (`4 -> 0` production findings; `6 -> 2` total)

- `crates/mneme-notes/src/linking/prose.rs`: split compound `debug_assert!(after > 0 && ...)` into two separate `debug_assert!` statements (`octet.guard.compound_assertion`: `1 -> 0`).
- `crates/mneme-notes/src/editing.rs`: extracted `VimState::motion` and `VimState::enter_mode`, shortening `normal_command` (`71 -> 46` lines) and sharing motion dispatch with `visual_command` (`octet.guard.function_length`: `-1`).
- `crates/mneme-notes/src/linking/tags.rs`: extracted `FrontMatter::mapping_line` from `FrontMatter::line` (`74 -> 37` lines; `octet.guard.function_length`: `-1`).
- `crates/mneme-notes/src/vault/imports.rs`: extracted `next_markdown_link` from `rewrite_notion_links` (`76 -> 51` lines; `octet.guard.function_length`: `-1`).
- Retained (not worked around locally): `crates/mneme-notes/src/ink/tests.rs` lines 36 and 74 (`octet.guard.no_expect`), which are upstream false positives on a `#[cfg(test)] mod tests;` external test file.

### 3.2 Vein `seams` (`28 -> 19` total; exact `4 -> 0`, literal `2 -> 0`, semantic-drift `2 -> 1`)

- **Exact clones eliminated (`4 -> 0`):**
  - Promoted `crate::linking::media::byte_range` to `pub(crate)` and removed the duplicate `byte_range` in `crates/mneme-notes/src/search/passages.rs`.
  - Promoted `crate::vault::properties::is_writable_name` to `pub(crate)` and replaced `is_valid_column_name` in `crates/mneme-notes/src/listing/query.rs`.
- **Literal clones eliminated (`2 -> 0`):**
  - Added private `Capability::metadata(self) -> (&'static str, &'static str)` in `crates/mneme-notes/src/vault/plugins.rs` as the single source of truth backing both `pub const fn name` and `pub const fn describe`.
- **High-signal near-clones & semantic drifts eliminated (`near-clone 18 -> 16`, `semantic-drift 2 -> 1`):**
  - Extracted `page_hits` in `crates/mneme-notes/src/search.rs` shared by `passages_for` and `lines_for` (dropping jaccard similarity from `0.83` to `0.61` across thin 5-line forwarding wrappers).
  - Extracted `lines_of_kind` in `crates/mneme-notes/src/editing/outline/lists.rs` shared by `code_lines` and `prose_lines` (eliminating `2` near-clone diagnostics).
  - Extracted `crate::linking::is_under_prefix` shared by `linking::is_archived_path` and `vault::templates::is_path` (eliminating `1` `vein/semantic-drift` warning).
- **Intentionally retained domain separations:**
  - `vault::imports::Omitted` vs `vault::imports::Failure` (`vein/type-shape-clone`, 2 diagnostics): both are public structs passed side-by-side into `Report::with_results(..., failures: Vec<Failure>, omitted: Vec<Omitted>)`; collapsing them via a type alias would weaken compile-time argument safety and invite `ambiguous_params`.
  - `direction::epistemics::support::fits` (`len < bound`) vs `fits_within` (`len <= bound`) (`vein/semantic-drift`, 1 diagnostic): intentionally distinct strict vs inclusive capacity checks.

## 4. `dylint.toml` vs `octet-baseline.json` Zero-Finding Promotion Ratchet

Auditing `dylint.toml` (`60` disabled lints, `8` `deny`, `7` `warn`, `2` default-active = `77` catalog lints, matching `1a8d55c0`'s `77`-lint `octet-lint-metadata`) against `octet-baseline.json` (`8,862` findings across `34` lints) identified `28` disabled lints at `0` baseline findings:

- **`27` lints promoted directly from `disabled_lints` to `deny` in `dylint.toml`:**
  - Functional core purity (`10`): `concrete_construction_in_core`, `global_state_in_core`, `impure_call_in_core`, `interior_mutability_in_core`, `logging_in_core`, `pure_attr_contract`, `resource_return_from_core`, `spawn_in_core`, `verified_purity`, `zero_alloc_attr_contract`.
  - Safety, API & determinism (`17`): `acronym_style`, `borrowed_argument_types`, `clone_then_borrow`, `defaulting_trait_method`, `deref_polymorphism`, `fat_trait`, `float_for_currency`, `multi_lock_ordering`, `newtype_invariant_bypass`, `no_panic`, `no_todo`, `nondeterministic_output`, `primitive_domain_alias`, `public_unsafe_api`, `raw_domain_value`, `unbounded_loop`, `unjustified_no_todo_allow`.
- **`1` zero-baseline lint intentionally kept disabled in `dylint.toml`:**
  - `excessive_file_length` is only `0` in `octet-baseline.json` because `dylint-all.toml` sets `excessive_file_length_max = 5000` (vs default `300`); Mneme already enforces a stricter `1,500`-LoC ratchet in `scripts/check-repo-policy.mjs` + `scripts/loc-ceilings.json`.
- **Live verification:** Running pinned `cargo-octet check` (`0.1.0`, `nightly-2026-03-21`) across `mneme-notes`, `mneme-tablet`, `mneme-desktop`, `mneme-eval`, and `mneme-cli` confirmed **`0` errors from all `27` newly promoted `deny` lints**. (`mneme-cli/src/epistemic_diff.rs` had `6` pre-existing `fallible_int_fallback` errors on `main` from an already-`deny` lint.)
- **Next low-hanging burn-down targets (`<= 10` findings in `octet-baseline.json`):** `missing_const_fn` (`1`), `ambient_random` (`2`), `sentinel_fallback` (`3`), `module_file_count` (`3`), `nested_conditionals` (`5`), `ignored_join_handle` (`5`), `no_recursion` (`6`), `unchecked_division` (`8`), `catch_all_on_enum` (`8`), `unchecked_narrowing` (`10`).

## 5. Wave Plan & Rising-Tide Upstream Friction Audit

### Wave Plan

1. **Wave 1 (this change):** Land headless `mneme-app`, consolidated test harnesses + `mold`, Crane `buildDepsOnly` + Tier-0 `guard`/`seams` hooks, `mneme-notes` seam/guard burn-down, and `27` zero-finding `dylint.toml` promotions (`8 -> 35` `deny` lints).
2. **Wave 2 (Completed — Upstream `OnixResearch/octet@8d617224`):** Landed external test-module recognition in `guard.rs` & `vein_seams.rs` (`308 -> 0` `no_expect` false positives across Mneme), batch/directory/`--changed-only`/`--fail-on-errors` in `cargo octet guard`, `--profile workspace` in `cargo octet ide-config`, and lightweight zero-dylint `packages.cargo-octet-guard` / `apps.cargo-octet-guard` in `octet/flake.nix`; pinned Mneme to `8d6172241cde716c2c8549a0731c0f0a2c6f4f85`, replaced shell-loop workarounds in `justfile`, `flake.nix`, and `.github/workflows/verification.yml`, and resolved the final 3 `unjustified_allow` findings (`0` Tier-0 guard errors across all `772` Rust files + `3` Nickel files in `1.49s`).
3. **Wave 3 (Workspace burn-down + single-pass Dylint):** Burn down the `<= 10`-finding lints (`10` lints totaling `51` findings) to promote `deny` count from `35 -> 45`, burn down `mneme-cli`/`mneme-eval`/`mneme-desktop` `vein/exact-clone` and `vein/algo-equiv` seams, add single-pass `--config`/deny+baseline evaluation to `cargo octet check`, and refresh `octet-baseline.json` on a Nix build host.

### Upstream Friction (`OnixResearch/octet`)

- Resolved in `OnixResearch/octet@8d617224`: external test-module recognition in `guard.rs` & `vein_seams.rs`, multi-path/directory/`--changed-only`/`--fail-on-errors` in `cargo octet guard`, `--profile workspace` in `cargo octet ide-config`, and zero-dylint `packages.cargo-octet-guard` / `apps.cargo-octet-guard`.
- Remaining: `Upstream Friction: OnixResearch/octet: cargo octet check lacks --config PATH / single-pass deny+baseline evaluation (forcing double Dylint builds in CI via dylint.toml + cp dylint-all.toml dylint.toml), --changed-only, and crate-sharded baselines; cargo octet seams --emit-rustfix does not yet emit clone deduplication edits -> tracked for Wave 3.`
