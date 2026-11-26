# code-indexing Specification

## Purpose

Ingest git-tracked multi-language repositories, `vein` clone reports, and compiler/test/linter/proof oracle receipts into Mneme with exact byte-span provenance, incremental `git diff` tombstoning, strict non-promotion of mined clones, and standing Datalog code-analysis queries.

## ADDED Requirements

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
`examples/code-analysis-rules.json` SHALL evaluate under `mneme memory query` within default work budgets to derive `blast_radius`, `untested_public_api`, `dependency_cycle`, `cross_repo_clone`, and `stale_doc_ref`.

#### Scenario: Standing bundle derives exact code-analysis rows
- **WHEN** `mneme memory query` evaluates `examples/code-analysis-rules.json` over the indexed fixture vault
- **THEN** every derived predicate SHALL complete within default budgets and return exact expected caller, untested API, cycle, cross-repo clone, and stale doc reference rows
