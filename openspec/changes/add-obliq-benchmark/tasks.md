# Tasks: add-obliq-benchmark

## 1. Adapter and CLI

- [ ] 1.1 Load each named task's local corpus, queries, selected qrels and task exclusions with duplicate/reference validation and input hashes.
- [ ] 1.2 Run existing BM25 and deterministic recall arms without exposing qrels to candidate generation or index construction.
- [ ] 1.3 Apply exclusions before metrics/ranked-depth truncation and report original document IDs, condition, scope and protocol digests.
- [ ] 1.4 Add `mneme eval benchmark obliq` task, judgment-condition and corpus-scope options.

## 2. Regression evidence

- [ ] 2.1 Add hand-calculated exclusion/metric fixtures and malformed/duplicate identity and qrel refusal tests.
- [ ] 2.2 Prove changed private labels do not alter candidate identity, index construction or rankings.
- [ ] 2.3 Verify report condition/revision/scope separation and complete query denominators.

## 3. Real run and documentation

- [ ] 3.1 Run at least one real task using BM25 and a native deterministic arm at the exact upstream revision.
- [ ] 3.2 Record command, revision, input protocol and measured results with reproduction steps.
- [ ] 3.3 Strictly validate this OpenSpec change and run the application checks.
