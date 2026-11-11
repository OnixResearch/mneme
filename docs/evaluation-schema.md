# Evaluation run and adapter schemas

Status: 2026-11-11. These are versioned evaluation contracts, not benchmark
results. The fixture and report formats remain defined in `mneme-eval` and
`fixtures/evaluation/manifest.json`; this note records the backend-adapter and
run-manifest additions.

## Fixture and report envelopes

- Fixture manifest: `mneme.evaluation-fixtures`, version `1`.
- Fixture file: `mneme.fixture-file`, version `1`.
- Required capabilities: `mneme.required-capabilities`, version `1`.
- Report: `mneme.evaluation-report`, version `1`.

A registered suite with no runner or fixture is reported `unimplemented`; a
failed case is reported `failed`; a skipped case is reported `skipped`. None of
these states contributes a pass.

## Backend adapter descriptor

`mneme.backend-adapter` version `1` names the exact adapter and its bounds:

```json
{
  "format": "mneme.backend-adapter",
  "version": 1,
  "adapter": "mneme-lexical",
  "sourceRevision": "pinned-source-revision",
  "license": "AGPL-3.0-or-later",
  "availability": { "state": "available" },
  "capabilities": ["lexical"],
  "maxItems": 8,
  "maxContextBytes": 4096,
  "maxTimeMs": 500
}
```

Availability states are `available`, `unavailable` with a reason, and
`unlicensed` with a reason. `available` only means the adapter may be invoked;
it is not a passing result. `unavailable` maps to `skipped` and `unlicensed` maps
to `unimplemented` when a required run needs that adapter.

## Run manifest

`mneme.run-manifest` version `1` binds a run to its exact fixture manifest and
reader condition:

```json
{
  "format": "mneme.run-manifest",
  "version": 1,
  "runId": "run-1",
  "fixtureManifestDigest": "sha256:...",
  "backend": { "...": "backend adapter descriptor" },
  "reader": {
    "identity": "reader",
    "sourceRevision": "pinned-reader-revision",
    "instructionsDigest": "sha256:...",
    "contextBudgetBytes": 4096,
    "temperature": "0"
  },
  "split": "held-out",
  "seed": 7,
  "maxTimeMs": 1000,
  "notes": null
}
```

Validation refuses unsupported versions, empty identities/revisions/licenses,
zero bounds, missing unavailable/unlicensed reasons, a non-`sha256:` fixture
manifest digest, and empty run/split fields. The `RunManifest` type round-trips
through versioned JSON. A run record does not replace the report: reports carry
per-suite and per-case status, while the run manifest records the comparison
condition.

## Boundaries

These schemas do not download external datasets, call a reader, or claim an
evaluation result. They do not make an unavailable adapter pass. LongMemEval and
LongMemEval-V2 adapters remain optional and must carry pinned revisions,
preprocessing, and data-use constraints when they are implemented.
