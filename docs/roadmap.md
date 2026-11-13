# Roadmap and dependency plan

All nineteen product capabilities and seven tooling capabilities are
implemented and archived, including `extract-headless-engine`.
Weighted lexical ranking, weighted auxiliary fusion, BEIR benchmarks and image
attachments were archived on 2026-11-13. Ranking measurements are in
[Retrieval benchmarks](benchmarks.md). Phase numbers describe implementation order, not
dates, effort estimates or completed milestones, and a tooling capability never
counts as planned product scope. The machine-readable dependency inventory is
[plan.json](plan.json).

## Change dependencies

| Change | Capability | Required changes | Phase |
| --- | --- | --- | --- |
| [add-preserves-record-model](../openspec/changes/archive/2026-11-10-add-preserves-record-model/proposal.md) | `typed-records` | None | 0 |
| [add-memory-evaluation](../openspec/changes/archive/2026-11-11-add-memory-evaluation/proposal.md) | `memory-evaluation` | None; suites activate with each implementation | 0 |
| [add-canonical-workspace](../openspec/changes/archive/2026-11-10-add-canonical-workspace/proposal.md) | `workspace-transactions` | `add-preserves-record-model` | 1 |
| [add-evidence-memory](../openspec/changes/archive/2026-11-10-add-evidence-memory/proposal.md) | `evidence-memory` | `add-preserves-record-model`, `add-canonical-workspace` | 1 |
| [add-retention-and-retraction](../openspec/changes/archive/2026-11-10-add-retention-and-retraction/proposal.md) | `memory-retention` | `add-canonical-workspace`, `add-evidence-memory` | 1 |
| [add-asciidoc-documents](../openspec/changes/archive/2026-11-10-add-asciidoc-documents/proposal.md) | `document-authoring` | `add-preserves-record-model`, `add-canonical-workspace` | 1 |
| [add-datalog-views](../openspec/changes/archive/2026-11-10-add-datalog-views/proposal.md) | `datalog-views` | `add-canonical-workspace`, `add-evidence-memory` | 2 |
| [add-hybrid-recall](../openspec/changes/archive/2026-11-10-add-hybrid-recall/proposal.md) | `memory-retrieval` | `add-evidence-memory`, `add-datalog-views` | 2 |
| [add-agent-memory-api](../openspec/changes/archive/2026-11-10-add-agent-memory-api/proposal.md) | `agent-memory-api` | `add-evidence-memory`, `add-hybrid-recall`, `add-retention-and-retraction` | 3 |
| [add-workspace-ui](../openspec/changes/archive/2026-11-11-add-workspace-ui/proposal.md) | `workspace-interface` | `add-asciidoc-documents`, `add-datalog-views`, `add-hybrid-recall` | 3 |
| [add-memory-consolidation](../openspec/changes/archive/2026-11-11-add-memory-consolidation/proposal.md) | `memory-consolidation` | `add-evidence-memory`, `add-hybrid-recall`, `add-retention-and-retraction` | 4 |
| [add-prolog-reasoning](../openspec/changes/archive/2026-11-11-add-prolog-reasoning/proposal.md) | `prolog-reasoning` | `add-datalog-views`, `add-agent-memory-api` | 5 |
| [add-notes-vault](../openspec/changes/archive/2026-11-11-add-notes-vault/proposal.md) | `notes-vault` | `add-workspace-ui`, `add-asciidoc-documents` | 6 |
| [add-note-management](../openspec/changes/archive/2026-11-11-add-note-management/proposal.md) | `note-management` | `add-notes-vault`, `add-asciidoc-documents` | 6 |
| [add-desktop-visual-system](../openspec/changes/archive/2026-11-11-add-desktop-visual-system/proposal.md) | `desktop-visual-system` | `add-workspace-ui`, `add-notes-vault`, `add-note-management` | 6 |
| [add-desktop-launcher](../openspec/changes/archive/2026-11-11-add-desktop-launcher/proposal.md) | `desktop-launcher` | `add-notes-vault`, `add-desktop-visual-system` | 6 |
| [add-octet-lint-gate](../openspec/changes/archive/2026-11-11-add-octet-lint-gate/proposal.md) | `octet-lint-gate` (tooling) | `add-preserves-record-model` | 6 |
| [expand-octet-full-workspace](../openspec/changes/archive/2026-11-11-expand-octet-full-workspace/proposal.md) | `octet-workspace-gate` (tooling) | `add-octet-lint-gate` | 6 |
| [add-octet-all-lint-ratchet](../openspec/changes/archive/2026-11-11-add-octet-all-lint-ratchet/proposal.md) | `octet-all-lint-ratchet` (tooling) | `expand-octet-full-workspace` | 6 |
| [add-verified-decision-kernel](../openspec/changes/archive/2026-11-12-add-verified-decision-kernel/proposal.md) | `verified-decision-kernel` (tooling) | `add-canonical-workspace`, `add-evidence-memory`, `add-retention-and-retraction`, `add-memory-evaluation` | 7 |
| [add-external-retrieval-benchmarks](../openspec/changes/archive/2026-11-13-add-external-retrieval-benchmarks/proposal.md) | `external-retrieval-benchmarks` (tooling) | `add-canonical-workspace`, `add-evidence-memory`, `add-hybrid-recall`, `add-memory-evaluation` | 8 |
| [add-weighted-lexical-ranking](../openspec/changes/archive/2026-11-13-add-weighted-lexical-ranking/proposal.md) | `lexical-relevance` | `add-canonical-workspace`, `add-evidence-memory`, `add-retention-and-retraction`, `add-hybrid-recall`, `add-external-retrieval-benchmarks` | 9 |
| [add-beir-retrieval-benchmarks](../openspec/changes/archive/2026-11-13-add-beir-retrieval-benchmarks/proposal.md) | `beir-retrieval-benchmarks` (tooling) | `add-external-retrieval-benchmarks`, `add-weighted-lexical-ranking` | 10 |
| [add-weighted-rank-fusion](../openspec/changes/archive/2026-11-13-add-weighted-rank-fusion/proposal.md) | `auxiliary-rank-fusion` | `add-hybrid-recall`, `add-weighted-lexical-ranking`, `add-external-retrieval-benchmarks` | 10 |
| [add-image-attachments](../openspec/changes/archive/2026-11-13-add-image-attachments/proposal.md) | `image-attachments` | `add-canonical-workspace`, `add-evidence-memory`, `add-retention-and-retraction`, `add-asciidoc-documents`, `add-agent-memory-api`, `add-notes-vault` | 10 |
| [extract-headless-engine](../openspec/changes/archive/2026-11-13-extract-headless-engine/proposal.md) | `headless-engine-extraction` (tooling) | `add-verified-decision-kernel`, `add-agent-memory-api`, `add-image-attachments`, `add-weighted-rank-fusion` | 11 |

## Phase 0: settle contracts and establish the harness

The [reuse assessment](reuse.md) was reviewed against actual source revisions.
The smallest mapping between Mneme records and the compatible existing
memory/identity cores was assessed per capability and the semantic mismatches
were recorded instead of forcing a dependency; no upstream source was imported.

This phase defined the first versioned Preserves schema, stable IDs, source
references, lifecycle states, time bounds, scope and JSON mapping, and set up
synthetic fixture loading and result reporting. The query envelope was fixed
before multiple adapters started inventing incompatible result shapes.

**Exit evidence:** lossless transport vectors, rejected malformed/cross-scope
references, deterministic encoding checks, and an explicit reuse/adapt/build
decision for each selected core. The evaluation harness can record a failing or
unimplemented capability without reporting it as passing.

## Phase 1: durable evidence and source documents

This phase implemented serialized commands, revision manifests, immutable blobs,
source import, assertion/support lifecycle and retention barriers. It integrated
source-first AsciiDoc editing and the document importer, keeping working-file
publication separate from query visibility.

**Exit evidence:** concurrent stale writers cannot lose updates; interruption at
each commit/publication boundary recovers coherently; citations remain pinned to
exact bytes; retraction distinguishes independent support; forgetting blocks
historical reads and replay before cleanup reports physical completion.

## Phase 2: the first useful memory slice

`mneme-datalog` implements a bounded native Rust rule profile, and `mneme-recall`
implements lexical plus optional structured and local trigram-vector retrieval.
Cozo was evaluated as a Rust engine candidate and is not a dependency; the
observed cases in the [Lion assessment](lion-evaluation.md) informed the rule
semantics, and Lion's JavaScript runtime stays outside the Rust product boundary.
Every build rebuilds from one committed snapshot. The CLI exercises the slice,
and the complete agent transport is phase 3.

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
are implemented, and the UI changes are archived after their acceptance suites
passed. The documented cross-interface exit evidence is recorded in the
[coverage map](implementation-coverage.md) and the acceptance suites.

The phase added the source editor, properties, tables, graph and explanation UI
using the selected Rats native Iced components. All interfaces use the same
command validation, query envelopes, retention barriers and conflict behavior.

**Exit evidence:** the same operation sequence through CLI, MCP and UI yields the
same logical revisions and scope decisions; failure and incomplete-result states
remain visible; an interrupted agent can resume from a cited checkpoint without
claiming an unobserved action succeeded.

## Phase 4: optional semantic recall and consolidation

The phase evaluated embeddings only against the existing lexical/structured
baseline and added evidence-linked summaries and reusable memory proposals with
explicit promotion, expiry and invalidation behavior.

**Exit evidence:** controlled ablations separate retrieval gains from reader
changes; copied summaries do not inflate independent support; source correction
and erasure propagate through consolidated outputs. Report regressions and cost.

## Phase 5: optional Prolog reasoning

The phase evaluated bounded engine adapters against the same snapshot/query
contract. Scryer and SWI were inspected independently; identical predicates,
termination behavior and tabling facilities were not assumed. No reasoning
engine obtains ambient filesystem, network, mutation or authorization
privileges.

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
