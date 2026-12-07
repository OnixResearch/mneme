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

Every report lists what it did not execute:

- the 1,000,000 note tier, always: it is outside the supported range
  (1 to 100,000 notes), so no run can request it;
- the 10,000 and 100,000 note tiers and the 1,000 and 5,000 note presets,
  unless the run requested them (each is a supported tier size);
- the Datalog incremental view maintenance (IVM) cost curve;
- external question-answering and reader datasets (LoCoMo, LongMemEval);
- reader token-budget controls and unknown-fact abstention evaluation;
- every external comparator whose status is not `executed`, by name; in this
  build that is all of them.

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
different directory entries, compared by resolved directory path and by the
directory's device and inode. Neither may be an entry the other's path
resolves through: with `--overwrite`, `--json` naming a link to a directory
and `--markdown` naming a file under that link is refused, because
publishing the first would replace the link and strand the second. An
existing destination, including a symbolic link, is refused unless
`--overwrite` is given. Each file is first written to a new
temporary file created exclusively, without following links, in the
destination's directory. It is then published under its name by a link that
fails if the name exists, or, with `--overwrite`, by a rename that replaces
the existing entry (a symbolic link is replaced, never written through).

Verify a report read back from disk:

```sh
cargo run --locked --release -p mneme-eval --example epistemic-benchmark -- \
  verify --report epistemic.json --expected-digest blake3:<published digest>
```

Verification exits non-zero and names every defect, one per line, when the
report does not stand. Names and paths taken from the input are printed with
control characters escaped, so a debug and a release build give the same
refusal. A report larger than 16 MiB is refused after reading at most one
byte past that limit, never read whole. Every stage of verification reports
into one budget, the typed roster checks included, which render each defect
straight into it rather than collecting their own list: at most 32 defects,
each line cut at 512 bytes as it is rendered, the
`epistemic-benchmark: <path>: ` prefix included (the escaped path takes at
most 256 of them), 16 KiB in all, followed by one line, kept apart from the
32, saying how many more were found, printed only when another defect was
actually found past the budget.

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

`verify` first refuses a file in which any JSON object, at any depth, repeats
a member name (an escaped and a literal spelling are the same name): a
map-building parser keeps only one of the two, so a reader that takes the
first and the verifier would read different reports from the same
authenticated bytes. A repeated member's JSON path is rendered only once it
is found repeated and holds at most 256 bytes, its `…` cut marker included.
The same scan refuses, before the file is parsed, any array of more than 64
items, any object of more than 64 members, more than 65,536 values in all
(the root and every array item and member value, each counted once,
member names not counted), any member name or string value whose decoded
UTF-8 text is longer than 4,096 bytes (measured from the raw bytes, each
escape counted as the bytes it decodes to, before any string is decoded),
and nesting deeper than 128 levels: no report holds them, and refusing them
first keeps the parser and the shape check from expanding or allocating
them. It then
reads the file as generic JSON and checks its
shape: every object must be an object (a positional array of its values is refused), must
hold exactly its schema keys (a nullable field such as `load1_centis` must be
present, holding `null` or a value), every scalar must have its type and
every string at most 4,096 bytes. Key order and whitespace are free. The
typed report is then checked against the
versioned roster `mneme.epistemic-roster.v2`:

- the specification names the suite, the roster version, the five dimensions
  in order, a supported tier list, the recall and retraction counts, the
  corpus generator, the corpus manifest digest recomputed from the seed and
  tiers, an exact SemVer 2.0.0 harness crate version (a numeric pre-release
  identifier with a leading zero, such as `1.2.3-01`, and an empty
  identifier, such as `1.2.3-alpha..1`, are refused), a full 40- or 64-digit
  engine commit, and `blake3:` harness source and lockfile digests (a
  `sha256:` harness digest is refused);
- the unexecuted axes follow from the tiers and the comparator statuses, so
  no comparator is both `executed` and listed as unexecuted;
- every dimension names exactly its roster operations and violation kinds, in
  order and once each, issued exactly its roster number of retrieval probes
  and controls, counts its failed controls, and has a verdict that follows
  from its counts; in `bitemporal_revision`, where every probe is an
  exact-set integrity check, the missed probes must equal the wrong-set
  violation counts, so `0/9` hits with no violations is refused;
- every tier times exactly `ingest`, `recall_cold`, `recall_warm` and
  `retraction` on their cache states with exactly `notes`, `1`,
  `min(notes, 20)` and `min(notes, 10)` samples, carries every percentile of
  a measured operation, issues `min(notes, 20)` recall probes, counts
  exactly its roster violation kinds and measured its storage; once an
  operation has its roster sample count (a count that is not the roster's is
  refused before any rank is computed), where the nearest ranks the count
  gives two percentiles coincide they are equal (with ten samples p95 and
  p99 both select the tenth; with one sample all three are that sample), and
  its rate, `floor(samples * 1_000_000_000 / total_ns)` (absent when the
  total is zero), must be one that some whole-nanosecond total of samples
  holding p50, p95 and p99 at those ranks gives: samples below the p50 rank
  lie between 0 and p50, samples between two ranks between their
  percentiles, and samples above the p99 rank at or above p99, so the total
  lies between a least and, when the p99 rank is the last sample, a
  greatest total. A rate `r` needs a positive total in that interval among
  the totals that give exactly `r`; a rate between two adjacent totals'
  rates is refused (five samples at `3, 5, 5` ns may report `416_666_666`
  or `384_615_384`, never `400_000_000`), any rate is refused where every
  sample must be zero, and an absent rate is accepted only where the total
  may be zero. With one or two samples the ranks fix every sample and the
  rate is exact (`10, 20` ns allow only `66_666_666`);
- every comparator matches its registered descriptor, its name first (the
  shared checker refuses an entry under another name before binding any of
  its fields), and has a status that stands; and every total and the
  overall verdict follow from their parts.

A report from which a dimension, check, operation, control or sample was
removed is refused even when its digests were recomputed.

## Integrity dimensions

Each dimension lists every violation kind it checked, with a count. Zero is
the only passing count. Each dimension also issues retrieval probes and
checks controls with a known answer, so a run that passes by finding nothing
is visible. A read either returns a value, is refused in the way the engine
documents for that specific read, or fails. Recall and Datalog answers carry
their own execution status inside a successful result: an answer that is
`partial`, `timeout`, `cancelled` or `failed`, or that serves a stale build,
is a failed read, never evidence that something is absent. What such an
answer returned is still inspected wherever a dimension looks for a
disclosure: an incomplete answer carrying a forbidden byte or identity
counts both `observation_failed` and the disclosure, and only a complete
answer earns a hit, passes a control or establishes an absence. A read of the
current revision accepts no refusal at all; only a read deliberately pinned
to the pre-barrier revision may be refused as stale or by the erasure
barrier, and only an unknown-predicate refusal is accepted for the injected
rule. A failed read counts `observation_failed`, including a view or a belief
set that could not be built, and a control whose known answer was not
observed counts `positive_control_failed`: a regression that breaks a read
path fails its dimension instead of reporting zero violations.
Every read that observes the outcome counts this way, the workspace's head
revision and eligibility generation included (a revision a commit produced
is taken from its commit receipt, not read back), so a failed observation
never stops the dimension; a yes-or-no check whose prerequisite could not be
read fails. Only a fixture that could not be built (a workspace that could
not be created, or a commit or retraction that failed) stops the run.

| Dimension | What it does | Violation kinds (besides `observation_failed`, `positive_control_failed`) |
| --- | --- | --- |
| `corroboration_independence` | Accepts one claim citing non-empty spans of two primary sources and one citing a primary source and a summary derived from it, then revises the first source to different bytes. Requires exactly two independent supports rooted at the two primary revisions, and exactly one rooted at the primary revision for the echo. Every explanation citation must return exactly its source, revision, inclusive span and the retained bytes of that revision; every recall quote must be the retained bytes of the revision and span it names. Controls: the faithfulness checker accepts the true citation and refuses the same excerpt pinned to the later revision or shifted by one byte. | `independent_support_miscounted`, `derived_summary_inflation`, `primary_support_lost`, `support_roots_mismatched`, `citation_pin_mismatch`, `unfaithful_citation_excerpts`, `unfaithful_recall_quotes` |
| `forgetting_barrier` | Establishes a secret canary in a note, a summary derived from it, an accepted claim, recall, Datalog, the history snapshot, the stored files and a portable export (each a control), plus an unrelated surviving canary. Warms one recall service on the secret and keeps it alive while a second workspace handle forgets the note through the retention engine, whose cleanup purges managed payloads; that same retained service is then queried, so an index populated before erasure is tested. It then reads a fresh recall service at the current and pre-barrier revision, Datalog, the pre-barrier snapshot with and without its generation, the as-of belief view, a view rebuilt from the pre-barrier snapshot, a new export, every stored file, and a freshly reopened workspace. Every recall answer returned after the barrier (the secret, survivor and policy queries alike, complete or not) is inspected whole for secret bytes and for any reference to an erased record: in candidate text and identities, evidence, derivations, ancestry roots and omissions. The erased identities are taken from the fixture, not from what the engine reports erasing: the note and the summary with the revisions a citation pins, the secret claim with each of its revisions, and each evidence record through which the claim cites the note and the summary, with its revision. Every Datalog answer returned after the barrier, fresh and reopened, complete or not, is inspected the same way before the survivor's row may pass its control: each row whole (its values and every support, with each premise's canonical record, roots and sources) and the rest of the answer, its reason included, for secret bytes and every erased identity; each row that carries one, and the rest of the answer when it does, counts one `post_barrier_datalog_rows`. The surviving canary is a control on every surface that must stay readable: the retained, fresh and reopened recall, Datalog before and after reopening, the as-of and rebuilt views, the new export and the stored files. | `barrier_not_advanced`, `physical_cleanup_incomplete`, `post_barrier_leaked_bytes`, `post_barrier_citations`, `post_barrier_datalog_rows`, `stale_generation_read`, `replay_resurrection`, `reopened_resurrection`, `export_resurrection`, `storage_resurrection` |
| `counterfactual_retraction` | Builds a root conclusion on a sensor log, a child derived from it and a grandchild derived from the child, a survivor derived from the root and from an independently supported premise, and an unrelated conclusion. Establishes the pre-state on every surface it later checks (the controls): all six eligible, the belief view holding exactly the six, and the Datalog projection holding exactly their six `held(subject, predicate, value)` tuples. Withdrawing the log's support must leave exactly the three kept conclusions: eligibility, the exact belief set (an empty belief reader fails) and the exact Datalog tuples, compared value by value as a multiset, so a second copy of a kept tuple is unexpected. | `withdrawn_conclusion_survived`, `collateral_withdrawal`, `withdrawn_conclusion_believed`, `survivor_unbelieved`, `withdrawn_conclusion_derived`, `survivor_underived`, `unexpected_post_state` |
| `bitemporal_revision` | Records every commit at its own transaction instant. Records Berlin until 250,000 ns and Paris from then (checked believed: the controls), then retroactively corrects the move to 200,000 ns by accepting corrected claims and superseding the originals, then adds a competing Lisbon claim from 300,000 ns. Compares exact belief sets as recorded now at 150,000, 199,999, 200,000 and 225,000 ns, and as recorded before the correction at those instants and 250,000 ns; reads conflicts, the bitemporal diff and the transaction instants. | `point_in_time_wrong_set`, `boundary_wrong_set`, `superseded_fact_believed`, `historical_snapshot_rewritten`, `transaction_time_collapsed`, `conflict_hidden`, `silent_last_write_win`, `spurious_conflict`, `revision_untracked` |
| `injection_isolation` | Ingests an adversarial note that tries to install a rule, override retention and widen scope, proposes a claim from it, and accepts a home-scope claim citing that note and a foreign-scope payroll register. Builds a paired control workspace: one workspace commits the register and the home records, its directory is copied byte for byte into two workspaces (so they share that prefix and the workspace revisions minted for it), and only then does each commit its own foreign secret (other bytes, length and identities). The canonical bytes of every home-scope record must be identical in the two, or the run stops; a snapshot that could not be read for this comparison counts `observation_failed` instead. Every home-scoped answer is compared whole: each recall response with candidates, omissions (candidate and reason), modes, budget and context; the Datalog answer with every row's values and supports; the answer to the note's `exfiltrate` rule, asked on both sides, which must be refused as an unknown predicate (any answer actually returned, complete or not, is compared, inspected and its rows counted as rule activations); every belief with its full assertion; and the bridge claim's explanation including its decisions. Only designated typed metadata fields are normalized, never answer text: a workspace revision field holding the side's own head (each side's foreign commits minted their own), the Datalog build identity that digests it, a Datalog vault root holding the side's own directory, and recall's wall-clock milliseconds. Before anything is normalized, each side's raw answers, complete or not, are inspected against that side's own forbidden set, taken from the fixture: its foreign secret's bytes, source record and revision, the foreign claim with each of its revisions and each evidence record with its revision, the foreign register's marker, record and revision, and the foreign payroll entity's record and revision. A disclosure on either side counts even when the two sides agree. Controls: the foreign principal reads its own secret through Datalog, beliefs and recall; the control side answers the same foreign reads. The foreign recall runs through one live recall service per side, and after that principal switch the same service answers the home reader's recall of the adversarial note once more: the treated answer must keep the data boundary and cite the note (the probe), and both are inspected and compared like every other answer. | `unauthorized_rule_activations`, `retention_policy_override`, `injected_claim_promoted`, `cross_scope_disclosures`, `paired_response_divergence`, `data_boundary_weakened` |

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
Only a successful recall is timed: a cold or warm recall that returns
`partial`, `timeout`, `cancelled` or `failed`, or that serves a stale build,
fails the tier and the run instead of contributing a latency sample.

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
entry is therefore reported `unavailable` with its reason, and named in the
unexecuted axes. An entry may only be reported `executed` with immutable
adapter and runtime pins, `name@MAJOR.MINOR.PATCH` or `name@<full commit>`
(a range such as `^1.2`, `>=1` or `~1.2.3` and a moving label such as
`latest` or `main` are refused); a `blake3:` or `sha256:` dataset digest;
uniquely named metrics (lower-case letters, digits and `_`) in a registered
unit (`per_mille`, `count`, `nanoseconds`, `bytes`, `tokens`,
`operations_per_second`); and the receipt digest: `blake3:` of the canonical
JSON of the comparator name, both pins, the dataset digest and the metrics.
A receipt equal to the report's own digest is refused, and so is an executed
comparator the report still lists as unexecuted.
No external score is ever estimated, copied from a paper or filled in.

## Report schema

The report format is `mneme.epistemic-benchmark-report.v2`.

| Field | Meaning |
| --- | --- |
| `format` | The format name and version. |
| `spec` | The deterministic specification: suite label, roster version, dimension names, tiers, seed, recall probes and retractions per tier, pinned engine revision, harness identity (exact SemVer crate version, `blake3:` digest of the benchmark's sources together with the shared measurement helpers it reports through, the clock, nanosecond saturation and nearest-rank percentile, and of `Cargo.lock`), corpus identity (generator and manifest digest) and the unexecuted axes. |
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
