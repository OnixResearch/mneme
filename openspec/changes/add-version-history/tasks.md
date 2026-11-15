# Tasks: add-version-history

## 1. Engine

- [x] 1.1 Add bounded, restore-gated reads of named commit metadata and paged record-to-commit history; verified by the `mneme-store` unit, facts and workspace tests.
- [x] 1.2 Pin actor, commit time, mapping, page bound and forgotten-record refusal with engine tests; `cargo test --locked --offline --all-targets --all-features -p mneme-store` passes (95 tests), and scoped engine Clippy passes.

## 2. Application

- [x] 2.1 Add the pure bounded line diff and exercise changed, unchanged, CRLF, empty and over-bound inputs with `mneme-notes` tests.
- [x] 2.2 Read retained history and sources through the engine-backed vault adapter; use cancellable background reads for pages, comparisons and restore.
- [x] 2.3 Add the History context panel, palette command, bounded page cache, comparison and clean-note restore through the existing draft/save path; `mneme-desktop` tests pass, including dirty-restore refusal and preservation of later versions.
- [x] 2.4 Add and register `ui/history` with five real-workspace cases; all five history cases pass in the acceptance report.
- [x] 2.5 Verify on Xvfb `:82`: history lists actor/time/size, selecting a prior version shows changed lines, and restore makes it current while preserving later revisions.

## 3. Change record and checks

- [x] 3.1 Add the temporary local engine patch for all eleven consumed `mneme-core` crates and keep `Cargo.lock` consistent with those paths.
- [x] 3.2 Validate this change with `node scripts/openspec.mjs validate add-version-history --strict`; it passes. `npm run check` was also run; its docs gate awaits integrator registration of this active change and reports two other unlisted active changes.
- [x] 3.3 Run the application format, Clippy and unit-test gates; all pass. Acceptance reports 311 passed and only the five expected `evaluation/baselines` digest failures. Octet strict profile reports `Status: clean`; the full-catalog report lists no new findings outside its accepted families.
