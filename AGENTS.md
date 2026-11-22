# Working on Mneme

## Current state

This repository contains specifications and five application crates:
`mneme-notes` (the pure notes core), `mneme-desktop`, `mneme-tablet` (stylus
input on Wayland), `mneme-eval` and `mneme-cli`, plus the Android app
`crates/mneme-android` in its own Cargo
workspace. Eleven backend libraries and the
kernel proofs belong to private `OnixResearch/mneme-core`; the application
consumes one exact engine revision, not a sibling checkout or local source copy.
[`docs/plan.json`](docs/plan.json) lists eighty-two implemented and archived
changes: sixty-eight product capabilities and fourteen tooling capabilities. All
eighty-two have populated baselines, including authenticated import, bounded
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

Use the OpenSpec workflow requested for this repository. This does not migrate
other OnixResearch projects away from their own Cairn or OpenSpec workflows.
Planned behavior lives under `openspec/changes/`; archived behavior lives under
`openspec/changes/archive/` with its baseline in `openspec/specs/`. Archive a
change and populate the baseline only after its implementation and relevant
verification exist. Keep unrelated changes separate.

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
