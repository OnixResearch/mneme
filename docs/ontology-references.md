# Foundational upper-ontology references

Design reference for [issue #81](https://github.com/OnixResearch/mneme/issues/81).
This document maps Mneme's core record and temporal primitives (`entity`,
`relation`, `assertion`, `episode`, `revision`, and bitemporal intervals)
against three established formal-ontology traditions so schema extensions and
Datalog validation rules share a consistent vocabulary. These are conceptual
alignment notes; Mneme does not require OWL/RDF serialization or external
reasoners.

## Referenced frameworks

1. **BFO SNAP/SPAN (Basic Formal Ontology)** — Grenon & Smith; Arp, Smith &
   Spear (`arXiv:1602.03501`, [https://arxiv.org/abs/1602.03501](https://arxiv.org/abs/1602.03501)).
   Partitions reality at the top level into **continuants** (SNAP: enduring
   entities present wholly at each instant, with identity persisting through
   change) and **occurrents** (SPAN: processes, events, and temporal regions
   that unfold across time and have temporal parts).
2. **DOLCE (Descriptive Ontology for Linguistic and Cognitive Engineering)** —
   WonderWeb Deliverable D18 (Masolo et al.). Adopts a descriptive,
   multiplicative stance separating **endurants** (ED: physical and
   non-physical objects), **perdurants** (PD: events, processes, and states),
   **qualities** (Q) with **qualia** (QL) values, and **abstracts** (AB). Its
   multiplicative principle explicitly distinguishes co-located or perspectival
   entities (for example, a byte-addressed file snapshot vs. the conceptual
   document vs. the domain entity it describes).
3. **Spivak & Kent Ologs (Ontology Logs)** — *Ologs: A Categorical Framework
   for Knowledge Representation* (`arXiv:1102.1889`,
   [https://arxiv.org/abs/1102.1889](https://arxiv.org/abs/1102.1889)). Models a
   domain as a category where **objects** (boxes) represent types phrased as
   singular indefinite noun phrases (`an entity`, `a source revision`),
   **morphisms** (arrows) represent functional aspects (`has source`), and
   **commutative diagrams** state structural facts and path-equivalence
   constraints.

## Mapping Mneme primitives

| Mneme primitive | Authoritative fields (`mneme-core`) | BFO SNAP/SPAN | DOLCE (WonderWeb D18) | Spivak Olog interpretation | Modeling boundary in Mneme |
| --- | --- | --- | --- | --- | --- |
| `entity` (`RecordKind::Entity`) | `entity-type`, `label`, `properties` | Independent or generically dependent **continuant** (SNAP) | **Endurant** (ED: physical or non-physical object) | Object (box): `an entity` typed by `entity-type` | Stable identity (`RecordId`) persisting across revisions; attributes that change over time belong on `assertion` or versioned revisions rather than mutating identity. |
| `relation` (`RecordKind::Relation`) | `relation-type`, `from`, `to`, `properties` | Relational quality / participation or dependence link between continuants and/or occurrents | Relational quality or participation predicate linking ED/PD | Span `R -> A`, `R -> B` (reified arrow when many-to-many; functional morphism when single-valued) | Typed directed edge projected into `relation/3`; domain/range and subproperty constraints are checked by OWL-EL-to-SHACL Datalog shapes ([datalog-evaluation.md](datalog-evaluation.md)). |
| `assertion` (`RecordKind::Assertion`) | `subject`, `predicate`, `value`, `stance`, `lifecycle`, `origin`, `asserted-by`, `valid-time`, `evidence`, `superseded-by` | Generically dependent **information content entity** (SNAP) indexing a state of affairs over a temporal region | Non-physical cognitive/epistemic endurant carrying a quality/quale attribution (`value`) | Object `an assertion` with functional morphisms `about -> subject`, `has stance -> stance`, `has lifecycle -> lifecycle`, `valid during -> valid-time` | Never conflated with bare truth: preserves `stance`, `lifecycle` (`proposed`/`accepted`/`disputed`/`superseded`/`retracted`), attribution, and `evidence` roots. |
| `episode` (`RecordKind::Episode`) | `actor`, `episode-type`, `occurred` (`ValidTime`), `summary`, `source` | **Occurrent** / process or event (SPAN) occupying a temporal region | **Perdurant** (PD: event or process with temporal parts) | Object `an episode` with functional morphisms `performed by -> actor`, `occupies -> temporal interval` | Records concrete occurrences (oracle runs, lab ingests, user interactions, verification steps) rather than enduring objects. |
| `revision` (`RevisionId`, `predecessor`, `WorkspaceRevisionId`) | Immutable envelope `revision_id`, optional `predecessor`, workspace commit `sequence` | **Occurrent** history / commit-transition chain over SNAP snapshots | Temporal slice / perdurant evolution of vault state | Morphism `supersedes: Revision -> Revision` forming a partial order (DAG / linear commit log) | Append-only audit lineage; edits create new revisions rather than rewriting historical bytes, and retention barriers fence stale projections. |
| Bitemporal intervals (`valid-time` vs. workspace revision time) | `<valid-time start end>` / `<valid-time unknown>` on `assertion`/`episode`/`retention-directive`; monotone commit `sequence` & HLC on workspace | **Valid time** = SPAN 1D temporal region where the asserted condition holds in the world; **transaction time** = SPAN instant when the vault recorded the information entity | **Valid time** = temporal location of a perdurant/state; **transaction time** = epistemic observation time in the cognitive agent | Product indexing `(Assertion, ValidInterval) -> TruthValue` parameterized by `WorkspaceRevision` | Explicitly separates *when a fact held* (`valid-time`, queried via `--at` and DatalogMTL/Allen operators) from *when the vault knew it* (pinned `WorkspaceRevisionId`). |

## Olog schema sketch of Mneme core links

Mneme's single-target `Reference` fields in `mneme-core` directly realize Olog
functional morphisms, while many-to-many `relation/3` records correspond to
reified spans:

```text
  [a document] --describes--> [an entity]
       |                           ^
  has retained bytes          subject of
       v                           |
  [a source revision] <--cites-- [an evidence] --supports--> [an assertion]
       ^                                                           |
   produced by                                               valid during
       |                                                           v
  [an episode] ---------occurred during------------------> [a valid-time interval]
```

Commutative Olog path constraints (for example, that every `domain(P, C)` or
`range(P, C)` morphism lands inside the declared target object type, and that
`continuant` and `occurrent` subtypes remain disjoint) compile directly into
stratified `mneme-datalog` validation shapes via `mneme datalog compile-ontology`
without an external reasoner.

## Design rules derived from these references

1. **Keep continuants and occurrents distinct.** Model enduring artifacts
   (`repo`, `file`, `symbol`, `paper`, `person`) as `entity` records and
   time-bounded happenings (`oracle-verdict` runs, benchmark executions,
   review sessions) as `episode` records.
2. **Preserve DOLCE-style multiplicity across representation layers.** Keep
   `SourceRevision` (immutable content-addressed bytes), `Document` (authored
   view), `Entity` (domain referent), and `Assertion` (attributed defeasible
   claim) separate so revising a note or retracting an assertion never
   corrupts source bytes or entity identity.
3. **Never collapse valid time into transaction time.** Historical beliefs
   learned late (retroactive assertions) and beliefs later retracted both rely
   on independent `valid-time` intervals and workspace commit revisions.

## Related documents

- [Datalog engine evaluation](datalog-evaluation.md): `mneme-datalog` profile,
  DBSP/FlowLog IVM, Warded Datalog+- expressivity boundary, and OWL-EL-to-SHACL
  shape compilation.
- [Primary references](references.md): W3C PROV, XTDB bitemporal concepts, and
  core data format specifications.
