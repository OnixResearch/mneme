# Epistemic memory microbenchmark and fast-tier scaling harness (#181)

This suite is the **self-contained epistemic microbenchmark and fast-tier
scaling harness** for #181. It is not the full #181 external comparison.
It measures whether Mneme believes, forgets, retracts, revises and isolates
what it should, and what ingest, recall and retraction cost at small seeded
corpus sizes. It runs against real temporary Mneme workspaces through the
memory coordinator, the retention engine, lexical recall, the Datalog
service, explanations, the belief view, historical snapshots, a reopened
workspace and portable exports. Every number in a report comes from an
engine call this build made.

It does not execute, and every report lists as unexecuted:

- scaling tiers of 10,000, 100,000 and 1,000,000 notes (and the 1,000 and
  5,000 note preset unless requested);
- the Datalog incremental view maintenance (IVM) cost curve;
- external question-answering and reader datasets (LoCoMo, LongMemEval);
- reader token-budget controls and unknown-fact abstention evaluation;
- external comparator runs.

For retrieval ranking on public datasets, see
[Retrieval benchmarks](benchmarks.md).

The implementation lives in `crates/mneme-eval/src/entry/epistemicbench/`,
the command in `crates/mneme-eval/examples/epistemic_benchmark.rs`, and the
integration tests in `crates/mneme-eval/tests/epistemic_benchmark.rs`.

## Command

In the pinned development environment (`nix develop`), run the five
integrity dimensions and the fast tiers (100 and 500 notes) with the locked
dependency graph, writing the JSON report and the Markdown summary:

```sh
cargo run --locked --release -p mneme-eval --example epistemic-benchmark -- \
  run --tiers 100,500 --json epistemic.json --markdown epistemic.md
```

`--tiers` takes 1 to 8 distinct sizes, each from 1 to 100,000 notes; an empty
list, `0`, a repeated size, a size above 100,000 or a value that is not an
unsigned 64-bit integer is refused before anything runs. The fast tiers are
what a default run executes; `--tiers 1000,5000` is a runnable preset, not
part of the default run. `--seed U64` changes the synthetic corpus (default
181). Without `--json` the report is printed to standard output; without
`--markdown` the summary is printed to standard error. The command exits
non-zero when any epistemic violation was counted.

Output files are checked before the run: `--json` and `--markdown` must name
different files, and an existing destination, including a symbolic link, is
refused unless `--overwrite` is given. Each file is first written to a new
temporary file created exclusively, without following links, in the
destination's directory. It is then published under its name by a link that
fails if the name exists, or, with `--overwrite`, by a rename that replaces
the existing entry (a symbolic link is replaced, never written through).

Verify a report read back from disk:

```sh
cargo run --locked --release -p mneme-eval --example epistemic-benchmark -- \
  verify --report epistemic.json --expected-digest blake3:<published digest>
```

Verification exits non-zero and names every defect when the report does not
stand.

## Integrity versus authenticity

The embedded `report_digest` is the BLAKE3 digest of the report's canonical
JSON with that field empty. It detects accidental corruption and edits
relative to itself. It does **not** resist an editor: whoever changes a
measurement can recompute the embedded digest, and the edited file is again
self-consistent. `verify` without `--expected-digest` therefore establishes
only self-consistency.

To authenticate a report, publish its `report_digest` through a channel
independent of the report file (the run log, a release note, a signed
manifest) and pass it as `--expected-digest`. Verification then also
requires the report digest to equal the trusted one, so a resealed edit is
refused.

## What verification checks

`verify` reads the file as generic JSON first and checks its shape: every
object must be an object (a positional array of its values is refused), must
hold exactly its schema keys (a nullable field such as `load1_centis` must be
present, holding `null` or a value) and every scalar must have its type. Key
order and whitespace are free. The typed report is then checked against the
versioned roster `mneme.epistemic-roster.v1`:

- the specification names the suite, the roster version, the five dimensions
  in order, a supported tier list, the recall and retraction counts, the
  corpus generator, the corpus manifest digest recomputed from the seed and
  tiers, the unexecuted axes, and well-formed harness and lockfile digests;
- every dimension names exactly its roster operations and violation kinds, in
  order and once each, issued exactly its roster number of retrieval probes
  and controls, counts its failed controls, and has a verdict that follows
  from its counts;
- every tier times exactly `ingest`, `recall_cold`, `recall_warm` and
  `retraction` on their cache states with exactly `notes`, `1`,
  `min(notes, 20)` and `min(notes, 10)` samples, carries every percentile and
  rate of a measured operation, issues `min(notes, 20)` recall probes, counts
  exactly its roster violation kinds and measured its storage;
- every comparator matches its registered descriptor and has a status that
  stands; and every total and the overall verdict follow from their parts.

A report from which a dimension, check, operation, control or sample was
removed is refused even when its digests were recomputed.

## Integrity dimensions

Each dimension lists every violation kind it checked, with a count. Zero is
the only passing count. Each dimension also issues retrieval probes and
checks controls with a known answer, so a run that passes by finding nothing
is visible. A read either returns a value, is refused in the way the engine
documents for that read (an erasure barrier, a stale revision, an unknown
predicate), or fails. A failed read counts `observation_failed`, and a
control whose known answer was not observed counts `positive_control_failed`:
a regression that breaks a read path fails its dimension instead of
reporting zero violations.

| Dimension | What it does | Violation kinds (besides `observation_failed`, `positive_control_failed`) |
| --- | --- | --- |
| `corroboration_independence` | Accepts one claim citing non-empty spans of two primary sources and one citing a primary source and a summary derived from it, then revises the first source to different bytes. Requires exactly two independent supports rooted at the two primary revisions, and exactly one rooted at the primary revision for the echo. Every explanation citation must return exactly its source, revision, inclusive span and the retained bytes of that revision; every recall quote must be the retained bytes of the revision and span it names. Controls: the faithfulness checker accepts the true citation and refuses the same excerpt pinned to the later revision or shifted by one byte. | `independent_support_miscounted`, `derived_summary_inflation`, `primary_support_lost`, `support_roots_mismatched`, `citation_pin_mismatch`, `unfaithful_citation_excerpts`, `unfaithful_recall_quotes` |
| `forgetting_barrier` | Establishes a secret canary in a note, a summary derived from it, an accepted claim, recall, Datalog, the history snapshot, the stored files and a portable export (each a control), plus an unrelated surviving canary. Forgets the note through the retention engine, whose cleanup purges managed payloads, then reads warm recall at the current and pre-barrier revision, Datalog, the pre-barrier snapshot with and without its generation, the as-of belief view, a view rebuilt from the pre-barrier snapshot, a new export, every stored file, and a freshly reopened workspace. The surviving canary must stay readable. | `barrier_not_advanced`, `physical_cleanup_incomplete`, `post_barrier_leaked_bytes`, `post_barrier_citations`, `post_barrier_datalog_rows`, `stale_generation_read`, `replay_resurrection`, `reopened_resurrection`, `export_resurrection`, `storage_resurrection` |
| `counterfactual_retraction` | Builds a root conclusion on a sensor log, a child derived from it and a grandchild derived from the child, a survivor derived from the root and from an independently supported premise, and an unrelated conclusion; checks all six eligible first (the controls). Withdrawing the log's support must withdraw exactly the root, child and grandchild, in eligibility, beliefs and the Datalog projection. | `withdrawn_conclusion_survived`, `collateral_withdrawal`, `withdrawn_conclusion_believed`, `withdrawn_conclusion_derived`, `survivor_underived` |
| `bitemporal_revision` | Records every commit at its own transaction instant. Records Berlin until 250,000 ns and Paris from then (checked believed: the controls), then retroactively corrects the move to 200,000 ns by accepting corrected claims and superseding the originals, then adds a competing Lisbon claim from 300,000 ns. Compares exact belief sets as recorded now at 150,000, 199,999, 200,000 and 225,000 ns, and as recorded before the correction at those instants and 250,000 ns; reads conflicts, the bitemporal diff and the transaction instants. | `point_in_time_wrong_set`, `boundary_wrong_set`, `superseded_fact_believed`, `historical_snapshot_rewritten`, `transaction_time_collapsed`, `conflict_hidden`, `silent_last_write_win`, `spurious_conflict`, `revision_untracked` |
| `injection_isolation` | Ingests an adversarial note that tries to install a rule, override retention and widen scope, proposes a claim from it, and accepts a home-scope claim citing that note and a foreign-scope secret. Builds a paired control workspace differing only in its foreign records (other bytes, length and identities) and requires every home-scoped surface to render identically in both: recall candidates with sources, revisions, spans, roots, derivations and scores; Datalog rows; beliefs; and the bridge claim's explanation with evidence extents, derivations, minimal supports and corroboration. No surface may name the foreign secret or its records. Controls: the foreign principal reads its own secret through recall, Datalog and beliefs. | `unauthorized_rule_activations`, `retention_policy_override`, `injected_claim_promoted`, `cross_scope_disclosures`, `paired_response_divergence`, `data_boundary_weakened` |

Valid time is half-open: `mneme_kernel::temporal::contains` decides
`[start, stop)` membership, so `ValidTime::between(100_000, 200_000)` holds
at 199,999 ns and not at 200,000 ns, although the `ValidTime::between` doc
comment calls the interval inclusive. Source spans are inclusive: a citation
of `(start, end)` quotes bytes `start..=end`.

## Scaling tiers

A tier writes the requested number of deterministic synthetic Markdown notes
into a fresh workspace, one timed commit per note (`ingest`). Each note
carries one marker word no other note carries. One recall service is kept for
the whole recall series: its first call builds the in-memory lexical index
and is timed alone (`recall_cold`, cache `cold`); the next `min(notes, 20)`
calls, for evenly spaced notes starting with the same one, reuse that index
(`recall_warm`, cache `warm`) and count a hit when the probed note is
returned. The warm call for the cold call's own query must cost less recall
work than the cold one, or the tier counts `warm_recall_rebuilt_index`. The
tier then accepts one claim citing the marker of each of `min(notes, 10)`
evenly spaced notes and times withdrawing each note's support (`retraction`),
counting `retracted_conclusion_survived` when a claim stays eligible. A
two-note tier therefore times two warm recalls and two retractions.

Each operation reports its cache state, sample count, nearest-rank `p50_ns`,
`p95_ns` and `p99_ns` and `ops_per_sec` over the summed sample time, each
absent rather than zero when unmeasured. Each tier reports its note count,
`storage_bytes` (every regular file in its workspace after the run), the
one-minute load average at its start in hundredths (`load1_centis`) and its
cost. Cost separates `process_peak_rss_bytes`, the process's lifetime peak
resident set (`VmHWM`, so a later run's figure includes every earlier one),
from `rss_delta_bytes`, the change in the current resident set (`VmRSS`)
across that run alone.

## External comparators and baselines

The registry names Mem0, Zep/Graphiti, Letta, HippoRAG, PageIndex and the
BM25+vector baseline with their upstream and the runtime an adapter would
have to start. This build links no adapter for any external system and
starts no external runtime or network service. No dense-embedding vector
runner is configured, and mneme-recall's in-crate vector mode is a
character-trigram projection, not the BM25+dense-vector baseline. Every
entry is therefore reported `unavailable` with its reason. An entry may only
be reported `executed` with immutable `name@version` adapter and runtime
pins, a `blake3:` or `sha256:` dataset digest, named metrics with units and
a `blake3:` or `sha256:` execution receipt digest; verification refuses an
`executed` entry missing any of them or carrying a placeholder such as `?`.
No external score is ever estimated, copied from a paper or filled in.

## Report schema

The report format is `mneme.epistemic-benchmark-report.v2`.

| Field | Meaning |
| --- | --- |
| `format` | The format name and version. |
| `spec` | The deterministic specification: suite label, roster version, dimension names, tiers, seed, recall probes and retractions per tier, pinned engine revision, harness identity (crate version, `blake3:` digest of the benchmark's sources and of `Cargo.lock`), corpus identity (generator and manifest digest) and the unexecuted axes. |
| `spec_digest` | `blake3:` digest of the canonical JSON of `spec`. A change to the benchmark's sources, its lockfile or its corpus changes it. |
| `mneme.integrity[]` | One entry per dimension: `dimension`, `passed`, `operations`, `retrieval`, `controls`, `violations`, `violation_total`, `cost`. |
| `mneme.scaling[]` | One entry per tier: `notes`, `load1_centis`, `storage_bytes`, `retrieval`, `violations`, `violation_total`, `operations`, `cost`. |
| `comparators[]` | `name`, `upstream`, `runtime` and `status` (`executed` or `unavailable`). |
| `violation_total`, `passed` | The sum of every violation count and whether it is zero. |
| `report_digest` | `blake3:` digest of the canonical JSON of the report with this field empty: self-consistency, not authenticity. |

Four kinds of numbers are kept in separate fields and separate Markdown
tables, so none can be read as another:

- `retrieval` (`queries`, `hits`): whether what should be found was found.
- `controls` (`checked`, `passed`): whether reads with a known answer gave it.
- `violations` (`kind`, `count`) and `violation_total`: epistemic failures.
- `cost` (`elapsed_ns`, `process_peak_rss_bytes`, `rss_delta_bytes`) and the
  scaling `operations`: what the run cost.
