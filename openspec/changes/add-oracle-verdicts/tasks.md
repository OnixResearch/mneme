# Tasks

- [x] 1.1 Document the relation/entity conventions in `docs/oracle-verdicts.md`.
- [x] 1.2 Check in the versioned rule bundle `examples/oracle-verdict-rules.json`.
- [x] 1.3 Add `fixtures/oracle-verdicts/workspace-command.json` and CLI tests asserting exact rows for `falsified_under`, `open_hypothesis` and `unblocked_retest_candidate`.
- [x] 1.4 Read-only JSONL training export `mneme memory export-oracle-verdicts` (#85): one scope of one generation-pinned snapshot, sorted `mneme.oracle-verdict-export.v1` `(hypothesis, bridge, verdict)` tuples with convention fields, derived rows and provenance. The app-side typed `oracle_verdict` check validates the original `oracle_kind`/`artifact_digest`/`outcome` value types and syntax, withholds verdicts that disagree with their bridge type, and decides `artifact_source` eligibility from authoritative current provenance plus the retention ledger (independent of `--revision`/`--as-of`) so a forgotten source always withholds the label. Derived rows use only admitted bridges, detailed `withheld` diagnostics are capped, and publication is fenced on the eligibility generation with no-clobber atomic output. Tests: `crates/mneme-cli/tests/oracle_verdicts.rs`.
- [ ] 1.5 Follow-up in mneme-core: a typed `oracle_verdict` record kind and schema-version bump to replace the property convention.
