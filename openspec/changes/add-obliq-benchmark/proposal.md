# Add OBLIQ benchmark

## Why

Mneme's retrieval measurements cover conversational memory and SciFact, but
not oblique queries whose relevant attributes are implicit or structural.
OBLIQ-Bench supplies five independent tasks and per-query exclusions for
source-related analogues. Its gold labels and pooled judgments are different
scoring conditions and must not be combined.

## What Changes

Add `mneme eval benchmark obliq` for one caller-selected task and one qrels
condition from a local dataset copy. Bind the immutable dataset revision,
corpus, queries, selected qrels, exclusions and preprocessing to report hashes.
Run the existing BM25 and native deterministic retrieval arms, apply task
exclusions before scoring/truncation, preserve upstream IDs, and report complete
per-query retrieval metrics and status.

## Capabilities

### New Capabilities

- `obliq-benchmark`: input-bound, per-query excluded retrieval runs over named
  OBLIQ-Bench tasks, with independent gold and pooled score conditions.

### Modified Capabilities

None. The existing benchmark report format gains optional identity fields for
OBLIQ without changing other adapter output.

## Impact

Adds one `mneme-eval` adapter and one `mneme eval benchmark` profile. It does not
add dataset files, network download behavior, model calls, oracle-evidence
injection or new retrievers. Full corpus and explicitly reduced corpus runs have
different report identities. Results are retrieval measurements, not answer
accuracy or reasoning quality.

## Dependencies

- [add-external-retrieval-benchmarks](../archive/2026-11-13-add-external-retrieval-benchmarks/proposal.md)
- [add-beir-retrieval-benchmarks](../archive/2026-11-13-add-beir-retrieval-benchmarks/proposal.md)
