## Ownership and inputs

`ExperimentFixture` separates visible sources, entities and questions from evaluator-owned expected labels and withheld sources. Source-only extraction receives eligible bytes and opaque host entity handles; reader inputs contain a natural-language question and the actual bounded production recall context. Expected answers are joined after invocation. Oracle replay uses exactly the same reader contract with eligible cited source extents, not an answer pattern.

## Identity and comparison

Reports bind exact visible-input and captured-output digests, model artifact/revision/tokenizer, prompt/schema/settings, worker command and invocation bounds. The no-memory, lexical, lexical-plus-trigram and lexical-plus-semantic arms share questions, source population, reader, context policy, scoring, split and limits. Missing and incomplete arms remain explicit and cannot supply a passing comparison. Context text accounting and complete serialized reader-input sizes are retained separately. Source-only extraction reports proposed values, never acceptance or successful authored ingestion.

## Evidence and non-claims

Frozen synthetic development and held-out fixtures exercise corrections, copied/independent sources, conflicts, unknown and unscored questions, and withheld future/cross-scope data. Consumer regressions cover label-independent input digests, observed worker output, malformed/fabricated citations, unsupported answers and truncation. Actual model runs remain separate from hermetic checks; their results and limitations must be recorded before archive. These cases do not establish broad model quality, natural-language entailment or statistical transfer to external datasets.
