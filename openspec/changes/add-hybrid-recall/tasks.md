# Tasks

## 1. Establish the recall contract and baseline

- [ ] 1.1 Define request/context, per-mode coverage, execution, freshness, exhaustiveness, and evidence-bundle types; verify fixtures distinguish indexed completeness from top-k completeness.
- [ ] 1.2 Assess memory-ir recall/planner/policy reuse and licensing boundaries before overlapping policy implementation; verify a written mapping covers epoch-bound selection, completeness, and budget semantics without assuming imports.
- [ ] 1.3 Implement lexical/raw-episode recall over accepted snapshots without embeddings; verify exact names, source spans, scoped filters, and empty-result semantics against a fixed fixture corpus.

## 2. Add versioned candidates and ranking

- [ ] 2.1 Add Datalog candidate requests while preserving relation coverage and derivations; verify that partial structured input cannot enable absence conclusions.
- [ ] 2.2 Implement coherent index selection and declared fallback; verify mismatched revisions are not fused and unavailable requested modes appear in degradation metadata.
- [ ] 2.3 Evaluate an optional local vector adapter with pinned model/configuration and erasure-aware publication; compare it with lexical recall under identical context and reader budgets before activation.
- [ ] 2.4 Implement versioned fusion, stable tie-breaking, and ancestry-aware diversity; verify copied summaries do not count as independent evidence or displace a relevant contradictory source solely through duplication.

## 3. Deliver bounded attributed context

- [ ] 3.1 Implement context packing and explicit truncation; verify every returned quote or row retains exact source identity and that insufficient budgets omit content without stripping provenance.
- [ ] 3.2 Implement temporal/status filtering and data-only output boundaries; verify unknown time is preserved and embedded instructions cannot alter scope, tools, or executable rule registration.

## 4. Enforce interruption and deletion semantics

- [ ] 4.1 Implement time/result budgets and cancellation; verify partial mode failure returns qualified positive candidates and never a successful absence claim.
- [ ] 4.2 Integrate authorization/retention barriers, cache invalidation, and delayed-job replay suppression; verify explicit forget blocks warm-cache/index/rebuild leaks while byte pruning retains eligible claim envelopes with unavailable evidence and no source quotations.
