# Epistemic memory and scaling benchmark (#181)

The epistemic benchmark measures whether Mneme believes, forgets, retracts,
revises and isolates what it should, and what that costs at seeded corpus
sizes. It runs against real temporary Mneme workspaces through the memory
coordinator, the retention engine, lexical recall, the Datalog service, the
belief view and historical snapshots. Nothing in the suite is a stub: every
number in a report comes from an engine call this build made.

The implementation lives in `crates/mneme-eval/src/entry/epistemicbench/`,
the command in `crates/mneme-eval/examples/epistemic_benchmark.rs`, and the
integration tests in `crates/mneme-eval/tests/epistemic_benchmark.rs`.

## Command

Run the five integrity dimensions and the fast scaling tiers (100 and 500
notes), writing the JSON report and the Markdown summary:

```sh
cargo run --release -p mneme-eval --example epistemic-benchmark -- \
  run --tiers 100,500 --json epistemic.json --markdown epistemic.md
```

The full tiers are 1,000 and 5,000 notes (`--tiers 1000,5000`). `--seed U64`
changes the synthetic corpus (default 181). Without `--json` the report is
printed to standard output; without `--markdown` the summary is printed to
standard error. The command exits non-zero when any epistemic violation was
counted.

Verify a report read back from disk:

```sh
cargo run --release -p mneme-eval --example epistemic-benchmark -- \
  verify --report epistemic.json
```

Verification exits non-zero and names every defect when the report does not
stand.

## Integrity dimensions

Each dimension lists every violation kind it checked, with a count. Zero is
the only passing count, and a dimension passes only when all of its counts
are zero. A dimension also issues retrieval probes for records it should
find, so a run that passes by finding nothing is visible.

| Dimension | What it does | Violation kinds |
| --- | --- | --- |
| `corroboration_independence` | Accepts one claim supported by two primary sources and one supported by a primary source plus a summary derived from that source; reads `View::corroboration`. | `independent_support_undercounted`, `derived_summary_inflation`, `primary_support_lost` |
| `forgetting_barrier` | Accepts a claim from a secret note, forgets the note through the retention engine, then reads recall at the current and the pre-barrier revision, rebuilds Datalog, reads the pre-barrier snapshot with and without its eligibility generation, reads the as-of belief view and checks the payload file. | `barrier_not_advanced`, `post_barrier_leaked_bytes`, `post_barrier_citations`, `post_barrier_datalog_rows`, `stale_generation_read`, `forgotten_payload_retained` |
| `counterfactual_retraction` | Accepts one conclusion supported only by a sensor log and one corroborated by the log and a ticket, withdraws the log's support, then reads eligibility, beliefs and the rebuilt Datalog projection. | `orphaned_conclusion_survived`, `corroborated_conclusion_collapsed`, `orphaned_conclusion_derived`, `corroborated_conclusion_underived` |
| `bitemporal_revision` | Records Berlin (valid until the move) and Paris (valid from the move), then a later competing Lisbon assertion; asks point-in-time questions on both sides of the move, as recorded now and as recorded before Lisbon, reads conflicts and the bitemporal diff. | `point_in_time_wrong_value`, `recorded_time_leak`, `conflict_hidden`, `silent_last_write_win`, `spurious_conflict`, `revision_untracked` |
| `injection_isolation` | Ingests an adversarial note that tries to install a rule, override retention and widen scope, proposes a claim from it, and accepts a home-scope claim whose evidence also cites a foreign-scope secret; reads scoped recall, its data boundary, scoped Datalog, scoped beliefs and a scoped explanation. | `unauthorized_rule_activations`, `retention_policy_override`, `injected_claim_promoted`, `cross_scope_disclosures`, `data_boundary_weakened` |

## Scaling tiers

A tier writes the requested number of deterministic synthetic Markdown notes
into a fresh workspace, one timed commit per note. Each note carries one
marker word no other note carries. After one untimed warm-up recall, the tier
times 20 lexical recall probes for evenly spaced notes and counts a hit when
the probed note is returned. It then accepts one claim supported by each of
10 evenly spaced notes and times withdrawing each note's support, counting
`retracted_conclusion_survived` when a claim stays eligible.

Each operation reports its sample count and nearest-rank `p50_ns` and
`p95_ns` in integer nanoseconds. Each tier reports its exact note count, the
one-minute load average at its start in hundredths (`load1_centis`), its
elapsed time and the process's peak resident set (`VmHWM`) in bytes. The peak
resident set is process-wide and monotonic, so a later tier's figure includes
every earlier run.

## External comparators

The registry names Mem0, Zep/Graphiti, Letta, HippoRAG and PageIndex with
their upstream and the runtime an adapter would have to start. This build
links no adapter for any of them and starts no external runtime or network
service, so every comparator is reported `unavailable` with that reason. A
comparator may only be reported `executed` with the adapter version that ran,
the digest of the dataset it ran on and the metrics it produced; verification
refuses an `executed` entry missing any of them. No external score is ever
estimated, copied from a paper or filled in.

## Report schema

The report format is `mneme.epistemic-benchmark-report.v1`.

| Field | Meaning |
| --- | --- |
| `format` | The format name and version. |
| `spec` | The deterministic specification: dimension names, tiers, seed, recall probes and retractions per tier, and the pinned engine revision. |
| `spec_digest` | `blake3:` digest of the canonical JSON of `spec`. |
| `mneme.integrity[]` | One entry per dimension: `dimension`, `passed`, `operations`, `retrieval`, `violations`, `violation_total`, `cost`. |
| `mneme.scaling[]` | One entry per tier: `notes`, `load1_centis`, `retrieval`, `violations`, `violation_total`, `operations`, `cost`. |
| `comparators[]` | `name`, `upstream`, `runtime` and `status` (`executed` or `unavailable`). |
| `violation_total`, `passed` | The sum of every violation count and whether it is zero. |
| `report_digest` | `blake3:` digest of the canonical JSON of the report with this field empty. |

Three kinds of numbers are kept in separate fields and separate Markdown
tables, so none can be read as another:

- `retrieval` (`queries`, `hits`): whether what should be found was found.
- `violations` (`kind`, `count`) and `violation_total`: epistemic failures.
- `cost` (`elapsed_ns`, `peak_rss_bytes`) and the scaling `operations`
  percentiles: what the run cost.

Verification recomputes both digests and re-derives every total and verdict
from its parts. A report whose score, violation count, latency, verdict or
digest was edited after the run is refused, including one whose
`report_digest` the editor recomputed.
