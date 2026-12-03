# Working on Mneme

## Current state

This repository contains specifications and five application crates:
`mneme-notes` (the pure notes core), `mneme-desktop`, `mneme-tablet` (stylus
input on Wayland), `mneme-eval` and `mneme-cli`, plus the Android app
`crates/mneme-android` in its own Cargo
workspace. Twelve backend libraries (`mneme-kernel`, `mneme-core`,
`mneme-store`, `mneme-memory`, `mneme-consolidation`, `mneme-prolog`,
`mneme-retention`, `mneme-doc`, `mneme-datalog`, `mneme-recall`, `mneme-api`,
and `mneme-sync`) and the kernel proofs belong to public
`OnixResearch/mneme-core`; the application consumes one exact engine revision
over public HTTPS across all five pin files (`Cargo.toml`, `Cargo.lock`,
`crates/mneme-android/Cargo.lock`, `flake.nix`, `flake.lock`) managed via
`just pin-core <rev>`, not a sibling checkout or local source copy.
[`docs/plan.json`](docs/plan.json) lists 93 changes (76 product capabilities
and 17 tooling capabilities): 88 are implemented and archived with populated
baselines under `openspec/specs/`, and 5 capture qualification changes remain
active (`add-handwriting-pages`, `add-native-ink`, `add-live-dictation`,
`add-android-media`, `evaluate-capture-workflows`). [`docs/experiments.json`](docs/experiments.json)
tracks 21 optional experiments (20 archived, 1 active). The 88 archived required
changes include authenticated import, bounded
query modes, branching scenarios, draft custody, typed MCP tools, optional
semantic retrieval, bounded model extraction, versioned work projection,
candidate-slice verification, admitted-work assurance, reader-candidate
qualification, hidden-answer evaluation and retained-workload
scaling, the per-revision vault index, the editor essentials, note navigation, the notes-first surface, structured views, vault sync, desktop reach, rendered editing, paste and drop, hover previews, keyboard access, graph filters and groups, theme files, bookmarks, aliases and mentions, note templates, daily notes, vault-wide task views, note export and publishing, web clipping, note assistance, version history, graph import, canvas boards, search operators with vault-wide replacement, rich rendering, spellchecking, vim mode and remappable shortcuts, richer views, record exchange, an Android companion, block references with outliner editing, rendered notes on the phone, sandboxed plugins, comments shared by scope, recognized media text review, voice notes, media exchange, portable vault backup, the engineering decision workspace and versioned project direction. The baselines are typed records, workspace
transactions, evidence memory, memory retention, Datalog views,
memory retrieval, lexical relevance and auxiliary rank fusion, document authoring
and image attachments, the agent memory API and stdio MCP, the native
desktop workspace (notes vault, note management, vault index, note editing,
note navigation, notes-first surface, structured views, vault sync,
desktop reach, rendered editing, paste and drop, hover previews, keyboard access, graph filters and groups, theme files, bookmarks, aliases and mentions, note templates, daily notes, vault-wide task views, note export and publishing, web clipping, note assistance, version history, graph import, canvas boards, search operators with vault-wide replacement, rich rendering, spellchecking, vim mode and remappable shortcuts, richer views, record exchange, an Android companion, block references with outliner editing, rendered notes on the phone, sandboxed plugins, comments shared by scope, recognized media text review, voice notes, media exchange, portable backup, decision workspace, project direction, visual system, launcher),
memory consolidation, the optional Prolog adapter, memory evaluation, the three
Octet lint gates, the verified decision kernel, and the external retrieval
benchmarks including BEIR (`mneme eval benchmark`, results in
[docs/benchmarks.md](docs/benchmarks.md)). The engine's `crates/mneme-kernel` holds
the pure decision functions, the shells take their decisions from it, and
its `proofs/kernel` holds the Charon/Aeneas Lean translation with its theorems. An
archived baseline records implemented baseline behavior; open items are listed
in [README.md](README.md) and where the affected capability is described.

**Kernel rule.** Every decision listed in the kernel table of
[README.md](README.md#the-decision-kernel) is taken from `mneme-kernel`: a shell
gathers the facts and calls the decision function instead of re-deriving the
rule inline. Change kernel source in the engine repository. A kernel change is
not complete until its translation is regenerated there with
`node scripts/verify-kernel-proofs.mjs --update` and `just proofs` passes.
Mneme's completion checks must verify the same engine revision it compiles,
including backend tests/lints and the actual kernel proofs.

The repository also supplies the pinned Nix development environment and the
[implementation loop](docs/implementation-loop.md).

## Read first

- [README.md](README.md)
- [Architecture](docs/architecture.md)
- [Roadmap and dependency order](docs/roadmap.md)
- [OnixResearch reuse boundaries](docs/reuse.md)
- The archived proposal, design, tasks, and scenarios for a change before
  modifying its behavior.

## Workflow

Use the OpenSpec workflow for product capability specifications in this
repository. Planned capability behavior lives under `openspec/changes/`;
archived behavior lives under `openspec/changes/archive/` with its baseline in
`openspec/specs/`. Archive a change and populate its baseline as soon as its
implementation and relevant verification exist (`scripts/check-docs.mjs` fails
on `in_progress` changes with 100% tasks checked `[x]` without archival).
Cross-repository audit and multi-crate implementation campaigns live separately
under `.cairn/changes/` and do not replace OpenSpec capability baselines. Keep
unrelated changes separate.

Use the pinned Nix shell and OpenSpec version from package-lock.json:

```sh
nix develop
just setup
just check
```

`npm run check` validates planning documents. It does not build an application,
execute memory benchmarks, or prove any runtime invariant.

## Design constraints

- Preserve stable entity identity separately from paths and revision digests.
- Query a complete committed workspace revision; never substitute a mixed index.
- Keep observations, assertions, hypotheses, plans, outcomes and derivations distinct.
- Source evidence references exact revisions; provenance that affects meaning is data.
- Scope filtering precedes retrieval and inference and participates in cache keys.
- A top-k result, timeout, or stale projection cannot establish absence or completeness.
- Prolog work is bounded and read-only; effects return through validated commands.
- Retraction preserves independent support and follows complete evidence ancestry.
- Deletion barriers prevent stale caches and future replays from resurrecting data.
- AsciiDoc is source-first; do not claim general lossless AST round trips.
- Evaluate reuse of existing OnixResearch pure cores before duplicating their policies.

## Engineering & Code-Quality Invariants

- **Move bug classes to compile-time errors**: Whenever fixing a runtime bug caused
  by a silent fallback (`sentinel_fallback`), wildcard catch-all (`_ =>`), implicit
  placeholder default (`explicit_defaults`), ignored `Result` / `#[must_use]`
  return value (`ignored_result`), unbounded buffer/collection growth
  (`unbounded_collection_growth`), stringly-typed dispatch, or swapped primitive
  arguments (`ambiguous_params`, `numeric_units`), encode the invariant in the type
  system so the bug class cannot compile again (exhaustive `match` over typed enums
  without silent wildcards, `const` invariant assertions, `#[must_use]` on fallible
  APIs, domain newtypes, explicit constructors, and bounded capacities).
- **Never paper over safety lints with suppressions**: Do not add new
  `#[allow(...)]` suppressions for bug-class lints (`catch_all_on_enum`,
  `foreign_enum_catch_all`, `state_machine_exhaustiveness`, `sentinel_fallback`,
  `ignored_result`, `unbounded_collection_growth`, `explicit_defaults`, `no_unwrap`,
  `no_panic`, `unchecked_narrowing`, `raw_arithmetic_overflow`). When touching a
  file with legacy suppressions, burn them down by fixing the root cause; once a
  lint reaches zero across a workspace, add it to the repo's CI / Octet
  forbidden-suppression ban list with a negative self-test.
- **Extract toward hexagonal / FCIS & share pure cores**: Whenever fixing a bug or
  editing a file, look for pure domain logic, state transitions, wire/data facts,
  or policies that can be extracted into a framework-free Functional Core behind
  explicit hexagonal ports/adapters (checked with Vein structural seams and Octet
  `core_source_scopes`). Share pure cores across components (e.g., server & client)
  instead of duplicating wire constants or rules, and keep the base runtime a
  composable engine with domain features built as plugins over engine ports.
- **Ratchet structural & concurrency bounds downward**: Treat schedule/concurrency
  ceilings (exclusive systems, sync barriers), structural seam ceilings (Vein),
  and file-size god-module boundaries as one-way ratchets — never raise a ceiling
  to work around a feature; instead convert to typed/parallel boundaries or
  decompose into cohesive submodules and tighten the ceiling constant when lowered.
- **Determinism at the core, effects at the shell**: Keep wall-clock time
  (`ambient_clock`), randomness (`ambient_random`), environment variables
  (`ambient_env`), and I/O at the imperative shell behind explicit ports/resources
  so pure cores remain deterministic and unit-testable without mocks, sockets,
  or GPUs.

## Implementation language and build

Implement the product in Rust: domain core, storage, retrieval, logic adapters,
CLI, MCP service, and desktop UI. Use the user-selected
[brittonr/rats integration](docs/rats-integration.md): Ratcore and native
`iced-widgets`, pinned to the reviewed source revision. Existing Node
files are development tooling for specifications and loop control, not a product
runtime. Native dependencies such as SQLite are allowed. Do not introduce a
JavaScript/TypeScript frontend, Node service, or Lion JavaScript sidecar. Lion
remains a language/semantics/editor reference; evaluate Rust-compatible engines
or a small native Rust rule profile against the same contract.

Use the toolchain in rust-toolchain.toml through flake.nix. Commit Cargo.lock when
the dependency set changes. Build the application with the same pinned toolchain
in Nix: `packages.<system>.default` builds the CLI and desktop binaries, and
`checks` covers documentation, loop control, Octet, formatting, the locked Rust
tests and the desktop help path. A docs check or an empty skeleton is not an
application build. Do not silently replace Nix with host-installed tools.

## Implementation guidance

Prefer a deterministic functional core with an imperative storage/tool shell.
Prototype one vertical slice before introducing both reasoning runtimes, distributed
synchronization, or a visual block editor. Record exact source versions, commands and
results for validation. Keep private fixtures, credentials and real conversations out
of the repository. Examples must remain synthetic.

For loop work, read [the full prompt](prompts/implement-mneme.md) and durable
[progress](docs/implementation-progress.md) each iteration. Follow the lifecycle
fields in [the loop guide](docs/implementation-loop.md#openspec-lifecycle).
Never mark tasks complete solely from a proposed design or weaken acceptance
checks to produce a completion signal. Use the verification controller to record
completion; report a blocker distinctly if required work cannot proceed.

Do not copy upstream application code into this repository without checking the
actual source and its license boundaries. Reference material is not an implementation
dependency, and a successful syntax check is not a functional verification.

## Cross-Repo Rising-Tide Mandate

- **Never work around upstream bugs locally — fix them upstream:** Whenever an experiment, workflow, or integration uncovers a bug, missing primitive, performance bottleneck, or ergonomic gap in any of our repositories (`OnixResearch/*`, `onixcomputer/*`, `brittonr/*` — including `lattice`, `kiln`, `mneme`, `cairn`, `vein`, `octet`, `noble-lang`, `onix-core`, `OnixOS`, `rsi-lab`, and all `*-lab` repos), spawn a dedicated swarm worker (with a narrow Kiln claim) to fix it upstream in that repository with regression tests and merge to `main`, then immediately update the consuming repository and verify end-to-end.
- **No silent local workarounds:** Do not leave permanent monkey-patches or copy-pasted fallbacks in one repo for defects that belong in another owned repo; every improvement compounds across the entire ecosystem (*rising tides raise all ships*).

## Lattice-First Orchestration Mandate

- **Orchestrate multi-step & multi-lab workflows in Lattice (`*.ncl`), not Python or Bash glue:** Whenever a workflow chains two or more stages, invokes multiple `OnixResearch/*-lab` or fleet binaries, fans out parallel checks/arms, or branches on pass/fail/promotion gates, author and run it as a typed **Lattice Nickel DAG (`*.ncl`)** via `lattice` (calling compiled Rust CLIs directly from Lattice nodes, using native `Condition`, `Merge(All)`, and `Merge(First)` edges) rather than writing sequential Python or Bash orchestrator scripts.
- **Keep leaf helpers thin and atomic:** Python or shell scripts are strictly for single-node atomic compute/adapters (e.g., thin JSON formatting, GPU worker kernels, or single-stage unit logic), never for multi-stage pipeline orchestration, ad-hoc retry loops, or stringing together multiple lab tools.
- **Fix Lattice upstream when orchestration hits a gap:** If a workflow cannot be expressed cleanly in Lattice (e.g., missing node policy, timeout/resume behavior, or conditional merge edge case), apply the **Cross-Repo Rising-Tide Mandate** — fix it upstream in `OnixResearch/lattice` with regression tests and merge to `main` instead of falling back to Python/Bash orchestration.
