# Working on Mneme

Mneme is a Rust workspace in `crates/` with OpenSpec product specifications in
`openspec/`. The headless engine (backend libraries and kernel proofs) lives in
[OnixResearch/mneme-core](https://github.com/OnixResearch/mneme-core); this
repository consumes one exact engine revision, moved only with
`just pin-core <rev>`. [`docs/plan.json`](docs/plan.json) records the planned
changes and their status. Enter `nix develop`, then run `just check`.

## Domain rules

Every decision in the kernel table of [README.md](README.md#the-decision-kernel)
is taken from `mneme-kernel`: a shell gathers the facts and calls the decision
function instead of re-deriving the rule inline. Kernel changes belong in the
engine repository, with its proof translation regenerated there.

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
- The desktop uses the pinned [Rats integration](docs/rats-integration.md)
  (Ratcore and native `iced-widgets`).

Before changing a capability's behavior, read its archived proposal, design,
tasks and scenarios under `openspec/changes/archive/` and its baseline under
`openspec/specs/`. [Architecture](docs/architecture.md),
[dependency order](docs/roadmap.md) and [reuse boundaries](docs/reuse.md)
explain how the pieces fit.

## Engineering

- When a bug comes from a silent fallback, wildcard match, placeholder default,
  ignored result, unbounded growth, stringly-typed dispatch or swapped primitive
  arguments, encode the invariant in types (exhaustive matches, `#[must_use]`,
  newtypes, explicit constructors, bounded capacities) so the class cannot
  compile again.
- Keep pure domain logic, state transitions and policies in framework-free cores
  with clock, randomness, environment and I/O behind ports at the imperative
  shell; share a core instead of duplicating its rules.
- Never raise a recorded ceiling (suppression ceilings, Octet baselines) to fit
  a feature; restructure instead.
- Record exact source versions, commands and results for validation; a syntax
  check is not a functional verification.
- Examples and fixtures stay synthetic: no private data or real conversations.
  Check upstream source and license boundaries before copying code.

## Workflow

Planned capability behavior lives under `openspec/changes/`, archived behavior
under `openspec/changes/archive/` with its baseline in `openspec/specs/`.
Archive a change as soon as its implementation is verified. Cross-repository
campaigns live under `.cairn/changes/`. Completion is recorded only by
`node scripts/loop-state.mjs verify`; never weaken an acceptance check to reach
it. Loop work follows [the loop prompt](prompts/implement-mneme.md).

## Cross-repository work

- Fix a defect in an owned repository (`OnixResearch/*`, `onixcomputer/*`,
  `brittonr/*`) upstream, with regression tests merged to its `main`, then update
  this consumer and verify end to end. Leave no local monkey-patch or copied
  fallback behind.
- Orchestrate multi-stage or multi-tool workflows as typed Lattice Nickel DAGs
  (`*.ncl`), not Python or Bash glue; scripts stay single atomic steps. When
  Lattice cannot express a workflow, fix Lattice upstream.
