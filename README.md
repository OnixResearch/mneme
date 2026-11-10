# Mneme

**A shared knowledge workspace for people and durable external memory for agents.**

Mneme is an OnixResearch design project for combining editable documents, typed
knowledge, evidence, relational views, and bounded reasoning in one local
workspace. A person can read and correct the same memory that an agent recalls,
with each claim linked to its sources, time, scope, and revision.

**Status: specification only.** This repository contains twelve OpenSpec change
proposals, architecture decisions, synthetic examples, and documentation checks.
There is no application binary, implemented memory service, or benchmark result
yet. All implementation tasks remain open.

## Proposed architecture

| Layer | Responsibility | Initial direction |
| --- | --- | --- |
| Documents | Human-authored prose, stable anchors, source references | AsciiDoc source editor and preview |
| Typed records | Entities, relations, episodes, assertions, evidence, checkpoints | Versioned Preserves application schema |
| Workspace | Commit revisions, coordinate writes, recover, export | Rust core; SQLite manifests and immutable blobs |
| Relational views | Backlinks, tables, graph traversal, derived relations | Datalog adapter; evaluate Cozo and Lion |
| Recall | Find eligible evidence and build bounded context | Lexical plus structured retrieval; optional vectors |
| Reasoning | Explore bounded queries and produce explicit proposals | Optional Prolog adapter after the core is stable |
| Interfaces | Read and change one consistent workspace | CLI, local stdio MCP, and a desktop UI |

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
- [Primary references and source review](docs/references.md)
- [Synthetic document and memory example](examples/README.md)
- [Contributor and agent guidance](AGENTS.md)

## OpenSpec changes

Each change includes a proposal, design, normative requirements and scenarios,
and an unchecked implementation task list.

| Change | Capability |
| --- | --- |
| [add-preserves-record-model](openspec/changes/add-preserves-record-model/proposal.md) | Typed records, identity, schema evolution, JSON transport |
| [add-canonical-workspace](openspec/changes/add-canonical-workspace/proposal.md) | Committed snapshots, write coordination, recovery |
| [add-evidence-memory](openspec/changes/add-evidence-memory/proposal.md) | Sources, assertions, support, time, scope |
| [add-retention-and-retraction](openspec/changes/add-retention-and-retraction/proposal.md) | Retraction, forgetting, erasure, replay suppression |
| [add-datalog-views](openspec/changes/add-datalog-views/proposal.md) | Versioned rules, relational views, query completeness |
| [add-hybrid-recall](openspec/changes/add-hybrid-recall/proposal.md) | Scoped lexical, structured and optional semantic retrieval |
| [add-memory-consolidation](openspec/changes/add-memory-consolidation/proposal.md) | Evidence-linked summaries and reusable memory candidates |
| [add-prolog-reasoning](openspec/changes/add-prolog-reasoning/proposal.md) | Optional bounded reasoning and proposed plans |
| [add-asciidoc-documents](openspec/changes/add-asciidoc-documents/proposal.md) | Source ownership, anchors, includes, safe preview |
| [add-agent-memory-api](openspec/changes/add-agent-memory-api/proposal.md) | Record, recall, explain, revise, resume, forget |
| [add-workspace-ui](openspec/changes/add-workspace-ui/proposal.md) | Notes, properties, tables, graph, evidence inspection |
| [add-memory-evaluation](openspec/changes/add-memory-evaluation/proposal.md) | Correctness fixtures and controlled memory evaluation |

These are proposed capabilities under `openspec/changes/`. The
[baseline spec directory](openspec/specs/README.md) is intentionally unpopulated:
archiving a change before implementation would misrepresent the project's state.

## Work with the specifications

Use Node.js 22.12.0 or newer. OpenSpec is pinned to **1.17.0** in the lockfile.

```bash
npm ci --ignore-scripts --no-audit --no-fund
npm run spec:list
npm run check
npm run spec:status
```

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
