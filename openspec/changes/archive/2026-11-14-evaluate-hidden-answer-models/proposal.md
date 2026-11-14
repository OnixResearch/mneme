## Why

The known-pattern reader deliberately receives expected answer text. It remains a useful recall contract, not evidence of reader or extractor quality. Issue #14 requires independent visible model inputs and private scoring.

## What Changes

- Add bounded source-only extraction and natural-language reader adapters over the shared supervised engine invocation contract.
- Execute no-memory, lexical, lexical-plus-trigram and optional lexical-plus-semantic conditions under fixed reader, corpus, task, scoring and budgets, with a separately identified oracle-evidence replay.
- Keep expected labels, future observations and other scopes outside adapter-visible input, while measuring observed answers, citations, uncertainty, serialized context bytes and available usage.
- Preserve known-pattern and authored-ingestion contracts with distinct run identities. Keep development and held-out fixtures separate.

## Capabilities

### New Capabilities

- `hidden-answer-evaluation`: privacy-separated executed reader/extractor measurement. This is assurance tooling, not an automatic acceptance authority.

## Impact

Prerequisites: `add-memory-evaluation` and `extract-headless-engine` supply the
comparison contracts and exact supervised backend dependency.

Rust `mneme-eval` experiment runners, explicit CLI experiment commands, synthetic fixtures and evaluation documentation. Operator-owned profiles select real workers; fixture content never selects an executable. No model-quality result follows merely from compilation or a scripted worker.
