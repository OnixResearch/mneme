# Working on Mneme

## Current state

This is a specification repository for a new product. The initial runtime is not
implemented. Active OpenSpec changes describe intended behavior; they are not
evidence that features, performance targets, or formal properties already hold.

## Read first

- [README.md](README.md)
- [Architecture](docs/architecture.md)
- [Roadmap and dependency order](docs/roadmap.md)
- [OnixResearch reuse boundaries](docs/reuse.md)
- The proposal, design, tasks, and scenarios for the change being implemented.

## Workflow

Use the OpenSpec workflow requested for this repository. This does not migrate
other OnixResearch projects away from their own Cairn or OpenSpec workflows.
All planned behavior currently lives under `openspec/changes/`. Archive a change
and populate `openspec/specs/` only after its implementation and relevant
verification exist. Keep unrelated changes separate.

Use the pinned OpenSpec version from package-lock.json:

```sh
npm ci --ignore-scripts --no-audit --no-fund
npm run check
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

## Implementation guidance

Prefer a deterministic functional core with an imperative storage/tool shell.
Prototype one vertical slice before introducing both reasoning runtimes, distributed
synchronization, or a visual block editor. Record exact source versions, commands and
results for validation. Keep private fixtures, credentials and real conversations out
of the repository. Examples must remain synthetic.

Do not copy upstream application code into this repository without checking the
actual source and its license boundaries. Reference material is not an implementation
dependency, and a successful syntax check is not a functional verification.
