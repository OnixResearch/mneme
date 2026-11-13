# Primary references

Reviewed for this design on 2026-11-10. References support format and upstream
observations; they do not establish that Mneme implements a feature or achieves a
benchmark result. Live documentation can change; implementation work must pin
chosen dependencies and verify their actual contracts.

## Specification workflow

- [OpenSpec repository](https://github.com/Fission-AI/OpenSpec) and
  [CLI documentation](https://openspec.dev/docs/cli): change proposals, delta
  requirements, scenarios, design and tasks. This scaffold pins the npm CLI to
  `@fission-ai/openspec` **1.17.0** and uses the `spec-driven` schema.
- [OnixResearch contribution defaults](https://github.com/OnixResearch/.github/blob/main/CONTRIBUTING.md):
  follow each repository's selected workflow and bind verification claims to the
  actual source and tooling. Mneme uses OpenSpec because it was requested for this
  new repository; existing Cairn repositories are unaffected.

## Data and document formats

- [Preserves overview](https://preserves.dev/) and
  [data model](https://preserves.dev/preserves.html): labeled records, symbols,
  sequences, sets, dictionaries, bytes and numeric values. Graph references and
  application identity require an application-level convention.
- [Preserves text format](https://preserves.dev/preserves-text.html): a document
  contains one value, so a multi-record example uses a sequence. Symbols are not
  strings, and booleans are `#t` and `#f`.
- [Canonical binary representation](https://preserves.dev/canonical-binary.html):
  canonical serialization has restrictions, including exclusion of annotations.
  Canonical bytes support content identity, not stable entity identity or truth.
- [Preserves Schema](https://preserves.dev/preserves-schema.html) and
  [schema tools](https://preserves.dev/doc/schema-tools.html): schema definitions
  and parser/serializer generation. Cross-record integrity and lifecycle policy
  remain Mneme responsibilities.
- [Rust Preserves crate](https://docs.rs/preserves/latest/preserves/): candidate
  Rust serialization support. Version and supported value subset need a pilot.
- [Preserves media types](https://preserves.dev/preserves-media-types.html): `.pr`,
  `.prb` and `.prs` formats.
- [AsciiDoc documentation](https://docs.asciidoctor.org/asciidoc/latest/),
  [custom attributes](https://docs.asciidoctor.org/asciidoc/latest/attributes/custom-attributes/),
  [custom section IDs](https://docs.asciidoctor.org/asciidoc/latest/sections/custom-ids/)
  and [cross references](https://docs.asciidoctor.org/asciidoc/latest/macros/xref/):
  document structure and explicit linking conventions.
- [Include processing](https://docs.asciidoctor.org/asciidoc/latest/directives/include/):
  include expansion affects dependencies and source ownership.
- [Asciidoctor source maps](https://docs.asciidoctor.org/asciidoctor/latest/api/sourcemap/):
  block-start source locations do not provide a complete lossless representation
  of source metadata and inline formatting.
- [asciidoc-parser](https://docs.rs/asciidoc-parser/latest/asciidoc_parser/) and
  [Asciidork](https://github.com/jaredh159/asciidork): possible Rust tooling to
  evaluate against the supported document subset, rather than assume full
  Asciidoctor compatibility.

## Logic and query engines

- [Lion logic guide at the reviewed source revision](https://github.com/andrueandersoncs/lion/blob/65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab/README.md#logic),
  [engine implementation](https://github.com/andrueandersoncs/lion/blob/65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab/packages/core/src/logic/database.ts)
  and [Fold Map documentation](https://github.com/andrueandersoncs/lion/blob/65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab/packages/repl/README.md):
  candidate JSON rule/query language, bottom-up evaluation and program editor.
  The [assessment](lion-evaluation.md) separates documented guarantees, inspected
  implementation and narrow probes of `@lionlang/core@0.3.0`.
- [Cozo query documentation](https://docs.cozodb.org/en/latest/queries.html):
  Datalog dialect, rule evaluation and query options. Dialect features can change
  termination assumptions; Mneme still requires explicit resource bounds.
- [SWI-Prolog tabling](https://www.swi-prolog.org/pldoc/man?section=tabling),
  [incremental tabling](https://www.swi-prolog.org/pldoc/man?section=tabling-incremental)
  and [CLP(FD)](https://www.swi-prolog.org/man/clpfd.html): concrete facilities to
  evaluate for a later engine adapter. These do not imply the same facilities in
  Humanist's Scryer backend.
- [Flowstone](https://github.com/lawless-m/Flowstone) and
  [Humanist](https://github.com/mat-mgm/humanist): source review and exact reviewed
  commits are recorded in [reuse](reuse.md).

## Selected native UI

- [Rats pinned source](https://github.com/brittonr/rats/tree/6be26efd727611b10232fb6657653ea2b15ff651):
  the user-selected Ratcore and native Iced component foundation. See the
  [integration assessment](rats-integration.md) for exact sources, dependency
  family, downstream state ownership, native libraries, and evidence limits.

## Evidence, time and external memory

- [W3C PROV data model](https://www.w3.org/TR/prov-dm/): entities, activities and
  agents provide useful provenance vocabulary. Mneme does not claim PROV
  conformance or require RDF serialization in the initial proposal.
- [XTDB time concepts](https://docs.xtdb.com/about/time-in-xtdb.html): distinction
  between valid time and transaction/system time. The design adopts the
  distinction, not an XTDB storage dependency.
- [Graphiti](https://github.com/getzep/graphiti),
  [episode ingestion](https://help.getzep.com/graphiti/core-concepts/adding-episodes)
  and [search](https://help.getzep.com/graphiti/working-with-data/searching):
  a reference for episode-based temporal knowledge graphs and combined retrieval.
  It is not a mandatory dependency or a substitute for Mneme's source and
  retention contract.
- [Letta SDK memory](https://docs.letta.com/agent-sdk/memory) and
  [MemFS](https://docs.letta.com/concepts/memfs): a reference for persistent
  agent-visible memory and the division between continuously available and
  retrieved context. Mneme's typed memory model is a separate design.
- [OnixResearch memory-ir](https://github.com/OnixResearch/memory-ir): existing
  private pure cores and evaluation harness. The [reuse plan](reuse.md) separates
  repository-stated roles, directly inspected exports and unverified compatibility.

## Evaluation

- [LongMemEval paper](https://arxiv.org/html/2410.10813v2) and
  [repository](https://github.com/xiaowu0162/LongMemEval): memory evaluation split
  across indexing, retrieval and reading. Its experiments motivate preserving
  source episodes and evaluating extraction/summary strategies instead of assuming
  that replacing raw evidence improves recall.
- [LongMemEval-V2](https://github.com/xiaowu0162/LongMemEval-V2): reference tasks for
  agent trajectories, evolving state, workflows and environment details. Dataset
  question-answering performance is distinct from actual autonomous task success.
- [LMEB paper](https://arxiv.org/abs/2603.12572),
  [repository](https://github.com/KaLM-Embedding/LMEB) and
  [dataset](https://huggingface.co/datasets/KaLM-Embedding/LMEB): memory
  retrieval tasks with per-scene candidate sets, scored through MTEB with
  `pytrec_eval`; its dialogue tasks re-package LoCoMo, LongMemEval, REALTALK,
  TMD, ConvoMem and MemBench. Each dataset keeps its upstream licence.
- [rank_bm25](https://github.com/dorianbrown/rank_bm25) 0.2.2 `BM25Okapi`: the
  BM25 scorer LongMemEval's retrieval baseline uses and the one Mneme's
  benchmark harness ports.
- [Snowball English stemmer](https://snowballstem.org/algorithms/english/stemmer.html)
  and its Rust port [rust-stemmers](https://github.com/CurrySoftware/rust-stemmers)
  1.2.0: the stems lexical recall indexes. Lexical recall's BM25 uses the
  always-positive IDF form `ln(1 + (N − n + 0.5)/(n + 0.5))` that Lucene uses.

Mneme's evaluation proposal requires reproducible configurations, controlled
baselines, explicit failures and separate correctness/usefulness measurements.
Measured retrieval scores on LongMemEval and LMEB are in
[Retrieval benchmarks](benchmarks.md); they are rankings, not question-answering
accuracy.

## Retrieval fusion and images (reviewed 2026-11-13)

| Primary paper | Applicable result | Mneme decision and limit |
| --- | --- | --- |
| Cormack, Clarke and Büttcher, [Reciprocal Rank Fusion](https://plg.uwaterloo.ca/~gvcormac/cormacksigir09-rrf.pdf), SIGIR 2009 | Combines ranks with `sum(1/(k+rank))`; the authors fixed k=60 in a pilot. | Keep a versioned inspectable rank policy. The paper does not establish that a weak character matcher should have equal weight to BM25. |
| Bruch, Gai and Ingber, [An Analysis of Fusion Functions for Hybrid Retrieval](https://arxiv.org/abs/2210.11934), TOIS 2023 | RRF is parameter-sensitive; calibrated convex combinations outperformed it in the studied lexical/learned-semantic settings. | Freeze weights before new test data. Do not transfer their semantic-model effect sizes to Mneme's trigrams or claim quarter weighting is optimal. |
| Radford et al., [Learning Transferable Visual Models From Natural Language Supervision](https://arxiv.org/abs/2103.00020), 2021 | CLIP supports text/image retrieval, with limitations on counting, fine-grained recognition and distribution shift. | A future learned image mode needs a pinned model and an independent retrieval evaluation. Storing/rendering images is not CLIP-style search. |
| Zhai et al., [Sigmoid Loss for Language Image Pre-Training](https://arxiv.org/abs/2303.15343), 2023 | SigLIP trains pairwise text/image similarity without a global softmax. | Candidate future local image encoder; no model adoption or score-calibration claim follows from the paper alone. |
| Wei et al., [UniIR: Training and Benchmarking Universal Multimodal Information Retrievers](https://arxiv.org/abs/2311.17136), 2023 | M-BEIR tests multiple query/candidate modalities; modality bias can break mixed-pool retrieval. | Image retrieval must be a separately reported mode, not raw image cosine added to text scores. |
| Maharana et al., [Evaluating Very Long-Term Conversational Memory of LLM Agents](https://arxiv.org/abs/2402.17753), ACL 2024 | LoCoMo replaces images with captions for its QA evaluation, with OCR-related limitations. | A caption-only result is a text proxy. Captions are authored or derived evidence, not a substitute for retaining original image bytes. |
| Ren et al., [MemLens](https://arxiv.org/abs/2605.14906), 2026 | Multimodal long-term memory across 789 questions; its image ablation demonstrates dependence on visual evidence. | Strong next multimodal-memory evaluation once a vision reader exists. Current image attachments do not imply MemLens answer capability. |

The resulting implementation separates exact retained image bytes from authored
captions, keeps all image access subject to current scope/retention, and leaves
OCR, generated captions and semantic image vectors unimplemented rather than
silently substituting a text-only proxy. Future generated descriptions must cite
the exact source image and the generating model/configuration.
