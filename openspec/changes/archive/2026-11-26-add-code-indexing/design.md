# Design: code-indexing

## Architecture

1. **Pure extraction core (`crates/mneme-cli/src/codecmd/treesitter.rs`)**:
   - Uses `tree-sitter` grammars (`tree-sitter-rust`, `tree-sitter-typescript`, `tree-sitter-javascript`, `tree-sitter-python`, `tree-sitter-nix`) over UTF-8 source bytes without filesystem I/O.
   - Records inclusive `SourceSpan` byte intervals (`[start_byte, end_byte - 1]`) bound to each file's pinned `SourceRevision`.
   - Resolves intra-file and cross-file `imports`, `calls`, `implements`, and `tests` edges across newly parsed files and unchanged snapshot symbols, plus optional SCIP JSON (`--scip`).

2. **Git shell and incremental tombstoning (`crates/mneme-cli/src/codecmd/git.rs`, `crates/mneme-cli/src/codecmd.rs`)**:
   - `git rev-parse --verify <rev>^{commit}` pins the exact commit.
   - Full mode uses `git ls-tree -r -z <rev>` to read regular git-tracked blobs without `.gitignore`d untracked files.
   - Incremental mode runs `git diff --name-status -M -z <prev_rev>..<new_rev>` and tombstones deleted files, removed symbols, and dangling relations via revision-scoped `RetentionSuppression` (`SuppressionMode::Forgotten`), allowing clean re-creation if a path is later re-added.
   - `path-hint` on `SourceRevision` uses `<repo>/<rel_path>` so multiple repositories in one vault never collide on binding checks.

3. **Clone and oracle adapters (`crates/mneme-cli/src/codecmd/oracle.rs`)**:
   - `vein` clone JSON creates `repo`/`code_unit` entities (reusing indexed code symbols when present), `in_repo` relations, `ast_clone_of` relations with `status = proposed`, and `Proposal` records (`status = proposed`).
   - `cargo test --message-format=json`, `cargo-octet` JSON, and `just proofs` JSON emit `oracle_verdict` `Episode` + `Entity` + `Relation` observations pinned to matching `SourceRevision` and file entities when available.

4. **Standing Datalog rule bundle (`examples/code-analysis-rules.json`)**:
   - Derives `blast_radius(Symbol, Caller)`, `untested_public_api(Fn)`, `dependency_cycle(ModA, ModB)`, `cross_repo_clone(A, B)`, and `stale_doc_ref(Doc, Ref)` using existing canonical `entity`, `relation`, and `document` extents within default `mneme_datalog::Limits`.
