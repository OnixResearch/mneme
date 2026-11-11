# Mneme

**A shared knowledge workspace for people and durable external memory for agents.**

Mneme is an OnixResearch design project for combining editable documents, typed
knowledge, evidence, relational views, and bounded reasoning in one local
workspace. A person can read and correct the same memory that an agent recalls,
with each claim linked to its sources, time, scope, and revision.

**Status: typed records, durable workspace, evidence memory, retention, Datalog,
recall, agent API, document authoring, and the native Rats/Iced desktop workspace
implemented.** The versioned record contract, SQLite/blob
workspace coordinator, attributed evidence/belief policy, scoped retention
barriers and cleanup, source-first document adapter with safe preview, bounded
Datalog projections, recall, local agent API/stdio MCP, and evaluation-harness
scaffold exist in Rust. The `mneme` CLI records and inspects a
durable workspace, explains claims, plans/executes retention, imports and
previews documents, and runs the evaluation suites. The `typed-records`,
`canonical-workspace`, `evidence-memory`, `memory-retention`, `datalog-views`,
`memory-retrieval`, `agent-memory-api`, `document-authoring`,
`add-workspace-ui`, `add-memory-evaluation`, `add-memory-consolidation`, and
`add-prolog-reasoning` changes are implemented and archived; all twelve planned
capabilities are complete.
`just acceptance` fails honestly while their required suites are absent. See the
[coverage map](docs/implementation-coverage.md) for the exact verified
obligations and [progress log](docs/implementation-progress.md) for the current
slice.

The product is implemented in **Rust**, including the desktop UI, CLI, MCP
service, storage, and reasoning adapters. The UI uses
[brittonr/rats](https://github.com/brittonr/rats), with Ratcore and its native Iced
widgets. Node is development tooling only.

## Proposed architecture

| Layer | Responsibility | Initial direction |
| --- | --- | --- |
| Documents | Human-authored prose, stable anchors, source references | AsciiDoc source editor and preview |
| Typed records | Entities, relations, episodes, assertions, evidence, checkpoints | Versioned Preserves application schema |
| Workspace | Commit revisions, coordinate writes, recover, export | Rust core; SQLite manifests and immutable blobs |
| Relational views | Backlinks, tables, graph traversal, derived relations | Rust Datalog adapter; Cozo candidate and Lion semantics reference |
| Recall | Find eligible evidence and build bounded context | Lexical plus structured retrieval; optional vectors |
| Reasoning | Explore bounded queries and produce explicit proposals | Optional Prolog adapter after the core is stable |
| Interfaces | Read and change one consistent workspace | Rust CLI, local stdio MCP, and Rats/Iced desktop UI |

One committed workspace revision is the authority for queries. Search indexes,
logic-engine databases and UI views are rebuildable projections; stored summaries
remain explicitly derived records with evidence lineage.
Recording a model's assertion does not make that assertion true or accepted.
Deletion and current access rules apply even to historical reads.

The design keeps original evidence under an explicit retention policy, records
independent support for derived conclusions, distinguishes unknown from false,
and makes incomplete retrieval visible. See the [architecture](docs/architecture.md)
for the update protocol and reasoning boundary.

## Read the design

- [Architecture and invariants](docs/architecture.md)
- [Roadmap and dependencies](docs/roadmap.md)
- [Existing OnixResearch cores and upstream reuse](docs/reuse.md)
- [Lion candidate evaluation and observed limits](docs/lion-evaluation.md)
- [Required Rats UI integration and source pin](docs/rats-integration.md)
- [Primary references and source review](docs/references.md)
- [Evaluation fixture, adapter, run, and report schemas](docs/evaluation-schema.md)
- [Synthetic document and memory example](examples/README.md)
- [Contributor and agent guidance](AGENTS.md)

## OpenSpec changes

Each change includes a proposal, design, normative requirements and scenarios,
and an implementation task list. The `typed-records`, `canonical-workspace`,
`evidence-memory`, `memory-retention`, and `document-authoring` changes are
archived with populated baselines and executable evidence; the others remain
open.

| Change | Capability |
| --- | --- |
| [add-preserves-record-model](openspec/changes/archive/2026-11-10-add-preserves-record-model/proposal.md) | Typed records, identity, schema evolution, JSON transport |
| [add-canonical-workspace](openspec/changes/archive/2026-11-10-add-canonical-workspace/proposal.md) | Committed snapshots, write coordination, recovery |
| [add-evidence-memory](openspec/changes/archive/2026-11-10-add-evidence-memory/proposal.md) | Sources, assertions, support, time, scope |
| [add-retention-and-retraction](openspec/changes/archive/2026-11-10-add-retention-and-retraction/proposal.md) | Retraction, forgetting, erasure, replay suppression |
| [add-datalog-views](openspec/changes/archive/2026-11-10-add-datalog-views/proposal.md) | Versioned rules, relational views, query completeness |
| [add-hybrid-recall](openspec/changes/archive/2026-11-10-add-hybrid-recall/proposal.md) | Scoped lexical, structured and optional local vector retrieval |
| [add-memory-consolidation](openspec/changes/archive/2026-11-11-add-memory-consolidation/proposal.md) | Evidence-linked summaries and reusable memory candidates |
| [add-prolog-reasoning](openspec/changes/archive/2026-11-11-add-prolog-reasoning/proposal.md) | Optional bounded reasoning and proposed plans |
| [add-asciidoc-documents](openspec/changes/archive/2026-11-10-add-asciidoc-documents/proposal.md) | Source ownership, anchors, includes, safe preview |
| [add-agent-memory-api](openspec/changes/archive/2026-11-10-add-agent-memory-api/proposal.md) | Record, recall, explain, revise, resume, forget |
| [add-workspace-ui](openspec/changes/archive/2026-11-11-add-workspace-ui/proposal.md) | Notes, properties, tables, graph, evidence inspection |
| [add-notes-vault](openspec/changes/archive/2026-11-11-add-notes-vault/proposal.md) | Vault sidebar, note creation, rendered preview, wiki backlinks |
| [add-note-management](openspec/changes/archive/2026-11-11-add-note-management/proposal.md) | Rename, reversible archive/restore, bounded content search |
| [add-desktop-visual-system](openspec/changes/archive/2026-11-11-add-desktop-visual-system/proposal.md) | Themes, component styles, layered shell, reading typography |
| [add-memory-evaluation](openspec/changes/archive/2026-11-11-add-memory-evaluation/proposal.md) | Correctness fixtures and controlled memory evaluation |

Implemented baselines are
[`openspec/specs/typed-records`](openspec/specs/typed-records/spec.md),
[`openspec/specs/workspace-transactions`](openspec/specs/workspace-transactions/spec.md),
[`openspec/specs/evidence-memory`](openspec/specs/evidence-memory/spec.md),
[`openspec/specs/memory-retention`](openspec/specs/memory-retention/spec.md),
[`openspec/specs/datalog-views`](openspec/specs/datalog-views/spec.md),
[`openspec/specs/memory-retrieval`](openspec/specs/memory-retrieval/spec.md),
[`openspec/specs/agent-memory-api`](openspec/specs/agent-memory-api/spec.md),
[`openspec/specs/document-authoring`](openspec/specs/document-authoring/spec.md),
[`openspec/specs/memory-evaluation`](openspec/specs/memory-evaluation/spec.md),
[`openspec/specs/memory-consolidation`](openspec/specs/memory-consolidation/spec.md),
[`openspec/specs/prolog-reasoning`](openspec/specs/prolog-reasoning/spec.md),
[`openspec/specs/workspace-interface`](openspec/specs/workspace-interface/spec.md),
[`openspec/specs/notes-vault`](openspec/specs/notes-vault/spec.md),
[`openspec/specs/note-management`](openspec/specs/note-management/spec.md), and
[`openspec/specs/desktop-visual-system`](openspec/specs/desktop-visual-system/spec.md);
their proposals live under `openspec/changes/archive/`.

## Run the desktop

```bash
nix run .
nix run . -- --workspace /tmp/mneme-vault
nix run .#desktop -- --scope user:default
nix run .#cli -- --help
```

`nix run .` launches the desktop notes shell and creates a workspace on first
run. The default workspace is `$MNEME_WORKSPACE` when set, otherwise
`$XDG_DATA_HOME/mneme`, otherwise `~/.local/share/mneme`. The default scope is
`user:default`; `--document <record-id>` opens one note. A missing or empty
workspace directory is initialized, while a non-empty directory without a
ledger is refused rather than overwritten. `nix run .#cli` exposes the command
line, MCP server, and evaluation harness from the same package.

## Develop with Nix

The [Nix flake](flake.nix) and [lockfile](flake.lock) pin Nixpkgs and the Rust
overlay. [rust-toolchain.toml](rust-toolchain.toml) selects Rust **1.99.1** with
Cargo, Clippy, rustfmt, rust-analyzer, and Rust sources. The shell includes Node 22
for OpenSpec **1.17.0**, SQLite, OpenSSL, pkg-config, Git, and just.
The pinned [Octet](https://github.com/OnixResearch/octet) flake supplies
`cargo-octet` in the shell; it is a development/CI tool, not an application
dependency.

```bash
nix develop
just setup
just check
just rust-test
just acceptance-dev
just specs
```

`just check` keeps the planning checks and adds Rust formatting and Clippy.
`just rust-test` runs the locked workspace tests and doctests. `just
acceptance-dev` runs the evaluation harness and reports passing, failing,
skipped and unimplemented capabilities without claiming completion; strict
`just acceptance` exits non-zero until every required suite exists.

### Octet lint gate

```bash
cargo octet check
nix run .#octet -- check
nix build .#checks.x86_64-linux.octet
nix build .#checks.x86_64-linux.octet-all
```

Octet is pinned by revision in `flake.lock` and provides two required
`nix flake check` gates over the full workspace with
`--all-targets --all-features`:

- `octet` runs the consumer deny profile in `dylint.toml` and must stay clean.
- `octet-all` registers all 72 lints (`dylint-all.toml`) and compares against
  the committed `octet-baseline.json`. New findings fail; the current baseline
  accepts 0 findings (0 identities; scoped structural exceptions). That baseline is explicit
  debt, not a clean result.

Octet is AGPL-3.0-or-later tooling used only as an external lint runner; its
source is not copied into Mneme.

The `mneme` binary can be exercised directly:

```bash
cargo run -p mneme-cli -- transport check fixtures/evaluation/typed-records/records/entity.json
cargo run -p mneme-cli -- record validate fixtures/evaluation/typed-records/records/entity.json
cargo run -p mneme-cli -- record digest fixtures/evaluation/typed-records/records/assertion-proposed.json
cargo run -p mneme-cli -- workspace init /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace commit /tmp/mneme-workspace command.json
cargo run -p mneme-cli -- workspace snapshot /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace recover /tmp/mneme-workspace
cargo run -p mneme-cli -- memory explain /tmp/mneme-workspace <assertion-id>
cargo run -p mneme-cli -- memory beliefs /tmp/mneme-workspace --scope project:cedar --at 2026-11-10T00:00:00Z
cargo run -p mneme-cli -- memory retain /tmp/mneme-workspace prune --scope project:cedar --actor author --idempotency-key prune-1 --source <source-id> --dry-run
cargo run -p mneme-cli -- document import /tmp/mneme-workspace docs/notes.adoc --scope project:cedar --actor author --idempotency-key doc-1 --dry-run
cargo run -p mneme-cli -- document preview /tmp/mneme-workspace <document-id>
cargo run -p mneme-cli -- eval run --allow-incomplete
cargo run -p mneme-desktop -- [--workspace DIR] [--scope user:default] [--document <document-id>]
```

These commands implement typed-record transport/validation/content identity, the
durable commit/read/recovery path, attributed evidence/belief explanation,
scoped retention planning/cleanup, and source-first document import/preview.
The desktop command opens the native notes shell: a vault sidebar with note
creation and quick filter, a source editor with a rendered AsciiDoc-subset
preview, `[[wiki-link]]` resolution with committed backlinks, and a context
panel with properties plus bounded tables, graphs, claim/evidence inspection,
proposal decisions, checkpoint/resume context, and cancellable recall. Without
`--document`, the first note in the scope opens. Prolog reasoning remains
active.

Optional direnv integration is supplied by `.envrc`; enable it with `direnv allow`
if you use direnv. See the [development guide](development.md) for checks,
platform coverage, the application package, and the difference between planning
checks and behavioral acceptance.

## Run the implementation loop

Read [the loop guide](docs/implementation-loop.md), then launch your installed
`omp` from this checkout inside `nix develop`. Enter this in OMP:

```text
/loop 100 --until 'bash scripts/loop-stop.sh' Read and execute prompts/implement-mneme.md. Resume the next dependency-ready implementation slice from repository state.
```

The [full prompt](prompts/implement-mneme.md) covers all twelve capabilities,
Rust/Nix builds, acceptance evidence, and recovery between iterations. The stop
condition distinguishes verified completion from a recorded blocker. A repeat
budget ending does not imply completion.

## Work with the specifications

Inside the Nix shell, use `just setup`, `npm run spec:list`, `npm run check`, and
`npm run spec:status`. OpenSpec remains pinned to **1.17.0** in the npm lockfile.

`npm run check` runs OpenSpec strict validation plus local link, capability, task,
and dependency checks. It validates the design artifacts, not a running system.
The wrapper uses the pinned local CLI with usage telemetry disabled. No global
OpenSpec installation or generated assistant skill is required.

## First implementation milestone

Build a small vertical slice: import one synthetic AsciiDoc document, commit its
exact source and typed evidence, query a simple derived view, recall with source
citations, correct the assertion, and forget the source without resurrection on
restart. The same operations should work through the core API and CLI before
adding MCP or a desktop shell.

Start with the record model, workspace, evidence, retention, and evaluation
scaffold. Add the minimum Datalog and lexical recall paths needed for the slice.
Prolog, embeddings, rich block editing, network collaboration, and model weight
training are outside that first milestone.

Before implementing overlapping memory policy, assess the existing OnixResearch
cores described in [reuse](docs/reuse.md). This repository introduces the
workspace and application boundary; it does not assume those cores are already
compatible or copy their source.
