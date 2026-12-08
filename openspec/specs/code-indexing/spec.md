# code-indexing Specification

## Purpose

Ingest git-tracked multi-language repositories, `vein` clone reports, and compiler/test/linter/proof oracle receipts into Mneme with exact byte-span provenance, incremental `git diff` tombstoning, strict non-promotion of mined clones, and standing Datalog code-analysis queries.

## Requirements

### Requirement: Git-pinned source and symbol ingestion
`mneme code index <VAULT_ROOT> <REPO_ROOT>` SHALL walk regular git-tracked files at the resolved `git_rev`, excluding `.gitignore`d untracked files, and commit immutable source blobs with `SourceRevision` records and symbol `Entity` records (`file`, `module`, `fn`, `struct`, `trait`, `enum`, `type`, `test`) carrying exact inclusive `SourceSpan` byte provenance.

#### Scenario: Multi-language full index verifies byte spans and gitignore exclusion
- **WHEN** `mneme code index` runs on a git repository containing Rust, TypeScript, JavaScript, Python, Nix, and an untracked `.gitignore`d file
- **THEN** `.gitignore`d untracked files SHALL be excluded, all required entity kinds SHALL be committed, and every symbol `SourceSpan` SHALL slice the pinned retained source bytes containing that symbol

### Requirement: Multi-language code relation extraction
`mneme code index` SHALL extract `Relation` records (`defines`, `imports`, `calls`, `implements`, `tests`, `in_file`) via Tree-sitter across Rust, TypeScript/JavaScript, Python, and Nix, and support optional `--scip` JSON cross-file references.

#### Scenario: Code relations connect symbols and files across supported languages
- **WHEN** `mneme code index` indexes a repository with module imports, calls, trait implementations, and tests
- **THEN** `defines`, `imports`, `calls`, `implements`, `tests`, and `in_file` relations SHALL be committed between the corresponding entities

### Requirement: Incremental git diff updates and tombstoning
Re-indexing a repository at a new `git_rev` SHALL compute `git diff <prev_rev>..<new_rev>`, re-parse only added/modified files, tombstone deleted files, removed symbols, and dangling relations from the active snapshot, and replay idempotently with zero changes when the revision is unchanged.

#### Scenario: Deleted file is tombstoned and replay is idempotent
- **WHEN** a file is deleted between `rev1` and `rev2` and `mneme code index` runs incrementally, and is then re-run at `rev2`
- **THEN** the deleted file and its symbols SHALL disappear from the active snapshot and Datalog base extents, and re-running at `rev2` SHALL commit zero new records

### Requirement: Non-promoting clone and oracle ingest
`mneme code import-clones` and `mneme code ingest-oracle` SHALL import `vein` clone JSON strictly as `proposed` `ast_clone_of` relations and `Proposal` records without creating accepted assertions, and SHALL ingest `cargo test --message-format=json`, `cargo-octet` JSON, and `just proofs` JSON as `oracle_verdict` records linked to indexed files when matched.

#### Scenario: Mined clones remain proposed and oracle verdicts link to indexed files
- **WHEN** `vein` clone JSON and tool verdict JSON files are ingested into a code-indexed vault
- **THEN** every `ast_clone_of` relation and `Proposal` SHALL have status `proposed` with zero created assertions, and `oracle_verdict` records SHALL link to matching indexed files

### Requirement: Standing Datalog code-analysis rule bundle
`examples/code-analysis-rules.json` SHALL evaluate under `mneme memory query` and `mneme_datalog_repl` to derive `blast_radius`, `untested_public_api`, `dependency_cycle`, `cross_repo_clone`, and `stale_doc_ref` without silent truncation, completing within default work budgets on small fixture vaults, explicitly reporting non-exhaustive `partial` or `timeout` status when defaults are exceeded, and completing exhaustively when given explicit repository-scale budgets.

#### Scenario: Standing bundle derives exact code-analysis rows
- **WHEN** `mneme memory query` evaluates `examples/code-analysis-rules.json` over the indexed fixture vault under default budgets
- **THEN** every derived predicate SHALL complete within default budgets and return exact expected caller, untested API, cycle, cross-repo clone, and stale doc reference rows

#### Scenario: Repository-scale evaluation states explicit budgets and matches exact call-graph reachability
- **WHEN** `examples/code-analysis-rules.json` is evaluated over a repository-scale index of Mneme itself (1,721 files, 135,748 committed records, 40,074 `calls` edges, call-graph depth 35, 2,374,416 transitive `blast_radius` pairs)
- **THEN** evaluating under default budgets (`max_work = 100,000`, `max_time_ms = 2,000`, `max_result_rows = 1,000`, `max_supports_per_fact = 8`, `max_recursion_depth = 32`) SHALL explicitly report `status: "timeout"` or `"partial"` and `exhaustive: false` without silent truncation, and evaluating with explicit repository-scale budgets (`--max-work 500000000 --max-time-ms 600000 --max-result-rows 3000000 --max-supports-per-fact 1 --max-recursion-depth 64 --limit 3000000`, recorded in `docs/benchmarks.md`) SHALL return `status: "complete"` and `exhaustive: true` for all five derived predicates with `blast_radius` matching an independent breadth-first search over the indexed `calls` relations row-for-row
