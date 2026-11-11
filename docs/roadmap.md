# Roadmap and dependency plan

`typed-records`, `canonical-workspace`, `evidence-memory`, `memory-retention`,
`datalog-views`, `memory-retrieval`, `agent-memory-api`, `document-authoring`,
`workspace-interface`, `memory-evaluation`, `memory-consolidation`, and
`prolog-reasoning` are implemented and archived; all twelve planned capabilities
are complete. Phase numbers describe implementation order, not dates,
effort estimates or completed milestones. Capabilities can be delivered in small
slices while their broader change remains open. The machine-readable dependency
inventory is [plan.json](plan.json).

## Change dependencies

| Change | Capability | Required changes | Phase |
| --- | --- | --- | --- |
| [add-preserves-record-model](../openspec/changes/archive/2026-11-10-add-preserves-record-model/proposal.md) | `typed-records` | None | 0 |
| [add-memory-evaluation](../openspec/changes/archive/2026-11-11-add-memory-evaluation/proposal.md) | `memory-evaluation` | Scaffold first; suites activate with each implementation | 0 onward |
| [add-canonical-workspace](../openspec/changes/archive/2026-11-10-add-canonical-workspace/proposal.md) | `workspace-transactions` | `add-preserves-record-model` | 1 |
| [add-evidence-memory](../openspec/changes/archive/2026-11-10-add-evidence-memory/proposal.md) | `evidence-memory` | `add-preserves-record-model`, `add-canonical-workspace` | 1 |
| [add-retention-and-retraction](../openspec/changes/archive/2026-11-10-add-retention-and-retraction/proposal.md) | `memory-retention` | `add-canonical-workspace`, `add-evidence-memory` | 1 |
| [add-asciidoc-documents](../openspec/changes/archive/2026-11-10-add-asciidoc-documents/proposal.md) | `document-authoring` | `add-preserves-record-model`, `add-canonical-workspace` | 1 |
| [add-datalog-views](../openspec/changes/archive/2026-11-10-add-datalog-views/proposal.md) | `datalog-views` | `add-canonical-workspace`, `add-evidence-memory` | 2 |
| [add-hybrid-recall](../openspec/changes/archive/2026-11-10-add-hybrid-recall/proposal.md) | `memory-retrieval` | `add-evidence-memory`, `add-datalog-views` | 2 |
| [add-agent-memory-api](../openspec/changes/archive/2026-11-10-add-agent-memory-api/proposal.md) | `agent-memory-api` | `add-evidence-memory`, `add-hybrid-recall`, `add-retention-and-retraction` | 3 |
| [add-workspace-ui](../openspec/changes/archive/2026-11-11-add-workspace-ui/proposal.md) | `workspace-interface` | `add-asciidoc-documents`, `add-datalog-views`, `add-hybrid-recall` | 3 |
| [add-memory-consolidation](../openspec/changes/archive/2026-11-11-add-memory-consolidation/proposal.md) | `memory-consolidation` | `add-evidence-memory`, `add-hybrid-recall`, `add-retention-and-retraction` | 4 |
| [add-prolog-reasoning](../openspec/changes/archive/2026-11-11-add-prolog-reasoning/proposal.md) | `prolog-reasoning` | `add-datalog-views`, `add-agent-memory-api` | 5, optional |

## Phase 0: settle contracts and establish the harness

Review the [reuse assessment](reuse.md) against actual source revisions. Prototype
the smallest mapping between Mneme records and compatible existing memory/identity
cores. Record semantic mismatches instead of forcing a dependency.

Define the first versioned Preserves schema, stable IDs, source references,
lifecycle states, time bounds, scope and JSON mapping. Set up synthetic fixture
loading and result reporting. Fix the query envelope before multiple adapters
start inventing incompatible result shapes.

**Exit evidence:** lossless transport vectors, rejected malformed/cross-scope
references, deterministic encoding checks, and an explicit reuse/adapt/build
decision for each selected core. The evaluation harness can record a failing or
unimplemented capability without reporting it as passing.

## Phase 1: durable evidence and source documents

Implement serialized commands, revision manifests, immutable blobs, source import,
assertion/support lifecycle and retention barriers. Integrate source-first
AsciiDoc editing and a minimal document importer. Keep working-file publication
separate from query visibility.

**Exit evidence:** concurrent stale writers cannot lose updates; interruption at
each commit/publication boundary recovers coherently; citations remain pinned to
exact bytes; retraction distinguishes independent support; forgetting blocks
historical reads and replay before cleanup reports physical completion.

## Phase 2: the first useful memory slice

Add a bounded Rust Datalog adapter and lexical/structured recall. Compare a
Rust-compatible engine such as Cozo with a small native profile if useful; use
the observed cases in the [Lion assessment](lion-evaluation.md) as conformance
fixtures. Lion's JavaScript runtime is outside the Rust product boundary. Rebuilding from a full committed
snapshot is acceptable initially. Use the core API through a thin CLI to exercise
the entire slice; the complete agent transport change is phase 3.

**End-to-end acceptance scenario:**

1. Import [the synthetic document](../examples/project.adoc) and bind an entity ID.
2. Commit a source revision, episode and explicitly attributed assertion.
3. Derive a simple relation and recall it with its exact source citation.
4. Correct the assertion with a stale-write check; retain the historical record.
5. Add an independent support and retract one support; explain the result.
6. Forget the source; restart and rebuild indexes; verify it cannot reappear.
7. Repeat under another scope and confirm no content, count or explanation leak.

**Exit evidence:** reproducible fixtures and a baseline report for that scenario,
including partial/timeout behavior. No embeddings or Prolog are required.

## Phase 3: agent and human interfaces

The versioned CLI/MCP command contract and the native Rats/Iced desktop workspace
are implemented; `add-workspace-ui` is archived after its acceptance suites
passed. The phase still requires the documented cross-interface exit evidence
sequence, so it is not claimed complete here.

Complete the versioned CLI/MCP command contract and add the source editor,
properties, tables, graph and explanation UI using the selected Rats native
Iced components. All interfaces use the same command
validation, query envelopes, retention barriers and conflict behavior.

**Exit evidence:** the same operation sequence through CLI, MCP and UI yields the
same logical revisions and scope decisions; failure and incomplete-result states
remain visible; an interrupted agent can resume from a cited checkpoint without
claiming an unobserved action succeeded.

## Phase 4: optional semantic recall and consolidation

Evaluate embeddings only against the existing lexical/structured baseline. Add
evidence-linked summaries and reusable memory proposals with explicit promotion,
expiry and invalidation behavior.

**Exit evidence:** controlled ablations separate retrieval gains from reader
changes; copied summaries do not inflate independent support; source correction
and erasure propagate through consolidated outputs. Report regressions and cost.

## Phase 5: optional Prolog reasoning

Evaluate bounded engine adapters against the same snapshot/query contract.
Inspect Scryer and SWI independently; do not assume identical predicates,
termination behavior or tabling facilities. No reasoning engine obtains ambient
filesystem, network, mutation or authorization privileges.

**Exit evidence:** deterministic fixture explanations where promised, enforced
cancellation/resource bounds, explicit partial results, and proposals committed
only after ordinary command validation. Datalog and Prolog cannot form an
uncontrolled live feedback loop.

## Deferred decisions

The desktop foundation is fixed to [Rats Ratcore and Iced](rats-integration.md).
Exact storage layout, hashing/domain framing, schema language tooling, logic
engine, tokenizer, embedding model and packaging are implementation
decisions to resolve with small compatibility experiments. The public behavior
requirements should survive swapping those adapters. Network sync, CRDT editing,
multi-user service hosting and a lossless rich block editor need new proposals.
