# Decision-workspace interchange evaluation

[#63](https://github.com/OnixResearch/mneme/issues/63) compares wire shapes; it
does not select a storage format. Keep the native decision graph and its
authorization rules. Only the typed JSONL arm preserved all facts on this fixture.

The [frozen manifest](../experiments/interchange-measure/fixtures/manifest.json)
pins the shipped decision-workspace contract, application source, engine,
universal-weave 0.13.1 revision and the exact synthetic fixture. The runner
validates the 6,543-byte fixture against the actual `Investigation` contract.
It has three alternatives, two attempts (one failed), two attributed local
decisions with a later `supersedes` link, evidence pins, and distinct support,
challenge and organizational relations. All arms start from the same bytes.

## Observed round trips

One pinned Linux release build, 16 warmups and 1,000 iterations per arm.
Latencies are medians for in-process encode and decode of this single fixture.
All four produced identical bytes on repeated encoding.

| Arm | Wire bytes | Encode (µs) | Decode (µs) | Typed facts lost |
| --- | ---: | ---: | ---: | --- |
| Typed JSONL with explicit parent/predecessor IDs | 5,869 | 25.097 | 40.375 | None |
| IndependentWeave with typed contents | 4,861 | 22.102 | 31.449 | Evidence pins, organization labels and all typed links; failure, rejection and `supersedes` fields survive |
| IndependentWeave with prose contents | 3,052 | 12.924 | 9.157 | Typed alternatives, attempts, decisions, evidence and relations; failure survives as prose only |
| Socketteer-style `id`/`text`/`children` nested JSON | 2,433 | 10.800 | 5.390 | Typed alternatives, attempts, decisions and non-parent links; shared assumption duplicated under its two parents |

Node fields that survive in a DAG do not imply edge types survive. In
particular, IndependentWeave's typed contents carry the successor's
`supersedes` field but not the separately typed supersession relation. The
[measured report](../experiments/interchange-measure/fixtures/measured-report.json)
has each missing and added fact, check flags, and run identity. The retained
projection replaces the workstation and report paths; the raw report's
SHA-256 is recorded beside it.

## Replay

Use a Git checkout containing the frozen application commit, the pinned
development shell, and the optional experiment's own locked dependencies:

```sh
cargo run --locked --release --features measure \
  --manifest-path experiments/interchange-measure/Cargo.toml -- \
  --iterations 1000 --report /tmp/interchange-report.json
```

The example uses the frozen engine revision even if the application's own pin
advances. It refuses checkout contract bytes that differ from the frozen
manifest. Mneme's default workspace does not build or run this experiment.
It has no persistence, command, native ADR or acceptance authority; an
interchange result cannot rewrite a choice or bypass revision, scope or
eligibility checks. These measurements say nothing about store performance
or integration with a Loom UI.
