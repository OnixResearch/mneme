# Change Proposal: add-semantic-retrieval

## Problem

Mneme's opt-in vector mode uses character-trigram overlap. It can recover misspellings, but it is not a learned semantic representation. Issue #15 asks whether one frozen embedding model improves retrieval and downstream answers at measured cost without changing deterministic defaults or authorization, evidence, forgetting, and completeness semantics.

## Decision

Add an explicitly selected semantic recall mode backed by Mneme's shared bounded native invocation seam. Start with exact similarity over a bounded, authorized in-memory corpus. Bind the model artifact and revision, tokenizer, preprocessing and query/document prefixes, pooling, dimensions, normalization, similarity metric, runtime and invocation configuration. Validate response identity, item IDs/count/source mappings, dimensions, finite values, and nonzero vectors before ranking.

Semantic candidates reuse the existing indexed documents, evidence, quote extraction, fusion, and ancestry-aware packer. Their vectors remain in memory under the full snapshot/context and adapter identity; no persisted vector state is introduced. Semantic availability, failure, timeout, cancellation, and fallback remain explicit. Lexical remains the default and semantic scores cannot alter truth, assertion status, authorization, or independent-support counts.

## Capabilities

### New Capabilities

- `semantic-retrieval`: explicitly configured learned retrieval with bounded identity, eligibility and controlled evaluation.

## Implementation Scope

This change adds the production semantic adapter and its failure/boundary tests, the recall API's mode name, and a controlled semantic comparison using the issue #14 runner. It does not add approximate indexing, another memory store, persistent embeddings, semantic-only authority, or a default-mode change. Actual model measurement is reported only after the parent supplies and verifies the isolated pinned endpoint and configuration.

## Dependencies

Direct prerequisites: `add-hybrid-recall`, `add-weighted-rank-fusion`, and
`evaluate-hidden-answer-models`.

Depends on the existing committed-snapshot recall, weighted fusion, source eligibility barriers, and the shared `mneme_recall::inference` invocation seam. The hidden-answer evaluation runner is coordinated with issue #14; no reader, scoring, budget, or split changes may be attributed to semantic retrieval.
