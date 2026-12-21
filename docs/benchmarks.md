# Retrieval benchmarks

Status: measured 2026-11-13 with `mneme eval benchmark`
([`external-retrieval-benchmarks`](../openspec/specs/external-retrieval-benchmarks/spec.md)).
The tables are for lexical index `mneme-lexical-bm25-v2`, which weights English
stems by rarity ([`lexical-relevance`](../openspec/specs/lexical-relevance/spec.md)).
The [first runs](#first-runs-unweighted-lexical-ranking), with the unweighted
`mneme-lexical-token-v1` score, are kept for comparison. These are ranking
measurements on public benchmarks. They are not question-answering accuracy and
are not comparable with LongMemEval or LoCoMo QA leaderboards.

Epistemic integrity (whether memory believes, forgets, retracts, revises and
isolates what it should) and fast-tier ingest, recall and retraction costs are
measured by the separate
[epistemic memory microbenchmark](epistemic-benchmarks.md).

The first LongMemEval and LMEB tables retain the equal-weight `rrf-k60-v1`
fusion measurements. Current weighted-fusion results and the independent
SciFact transfer check are in [Weighted auxiliary fusion](#weighted-auxiliary-fusion).

## Sustained workload

The synthetic driver in `crates/mneme-eval/examples/sustained.rs` measures
retained-workspace behavior, not retrieval quality. It accepts three operations
(`seed`, `measure`, `mixed`) and the checked-in configuration
`fixtures/evaluation/workloads/sustained.json`: 4,000 live records, 20 extra
historical revisions, two 4,096-byte sources, one scope, 40 repetitions, and
four mixed-workload cycles. With the pinned development toolchain, run each
phase against its own workspace and report file:

```bash
cargo run --locked -p mneme-eval --example sustained -- seed \
  fixtures/evaluation/workloads/sustained.json /tmp/mneme-seed /tmp/seed.json
cargo run --locked -p mneme-eval --example sustained -- measure \
  fixtures/evaluation/workloads/sustained.json /tmp/mneme-measure /tmp/measure.json
cargo run --locked -p mneme-eval --example sustained -- mixed \
  fixtures/evaluation/workloads/sustained.json /tmp/mneme-mixed /tmp/mixed.json
```

These commands reproduce the driver's phase interface, not the retained A/B
experiment's exact alternating orchestration. That run's source-bound argv,
binary hashes, runtime identity, per-invocation reports and all samples are in
`/home/brittonr/.cache/mneme-bench/sustained/2026-11-14T00-20-20-722Z/manifest.json`.
Its frozen rule, summary and decision are retained alongside it in
`decision.json` and `primary-summary.json`.

The mixed trace exercises source/episode/proposed-claim recording, acceptance,
correction, checkpoints, recall, explanation, deterministic proposed
consolidation, forgetting, and cleanup resume. The retained run completed all
66 seed/measure/mixed process invocations successfully. The rejected candidate
was a commit-only `CommitSnapshot`: it retained full-record digests checked
against the transaction's ledger rows and decoded envelopes or valid cached
facts, then reused unchanged envelopes and digests without changing canonical
manifest encoding. Baseline profiling had measured prior-snapshot construction
at 33.7–52.1 ms and manifest construction at 25.4–46.6 ms for 4,000 records;
those instrumented diagnostics are distinct from the uninstrumented A/B.

Before candidate execution, the rule required each storage medium to improve
pooled warm-private single-record commit median by at least 10% and regress p95
by no more than 10%, over three alternating baseline/candidate pairs with all
samples retained. Each arm/medium had 120 commit samples. The tested
commit-only manifest-reuse candidate improved medians on both media, but the
frozen decision was **reject** because the ZFS p95 limit failed:

| Medium | Baseline median / p95 (ms) | Candidate median / p95 (ms) | Median improvement | p95 change | Rule |
| --- | ---: | ---: | ---: | ---: | --- |
| tmpfs | 113.017 / 139.141 | 88.182 / 104.549 | 21.97% | -24.86% | pass |
| ZFS | 129.086 / 152.351 | 111.505 / 180.195 | 13.62% | +18.28% | fail |

This is a rejection of the measured candidate, not an adopted optimization; the
candidate was removed and no manifest-reuse implementation is claimed. The
recorded host load was observed but not controlled, so the measurements do not
establish that the code alone caused the ZFS tail regression.

The history materializer is independently bounded by
`MAX_HISTORY_REVISIONS = 1_000_000` in the engine's
`crates/mneme-store/src/coordinator/mod.rs`. It refuses an over-budget history
before decoding the next envelope, rather than returning a partial history
map. Engine regression
`history_bound_refuses_before_decoding_an_over_budget_payload` verifies both
the exact-boundary result and pre-decode refusal using a deliberately missing
over-budget blob. This bound is not a performance claim.

The driver reports executable and lockfile identities, timings, success/outcome,
ledger/WAL sizes and process peak RSS. Its explicitly unmeasured counters are
allocator calls/bytes, cold kernel-cache state, per-phase bytes read/hashed,
and SQLite VM steps/cache hits; the A/B manifest likewise notes these
instrumentation gaps. The kernel block cache was not dropped, host CPU/memory
load was not controlled, and recorded WAL/ledger sizes are final sizes rather
than peak traffic. The optimization's performance acceptance for issue #17
therefore remains **unmet**; the rejected candidate and this measurement do not
close that issue. The frozen design and acceptance context are in
[`scale-retained-workloads`](../openspec/changes/archive/2026-11-14-scale-retained-workloads/design.md).

### Operation-local scratch candidate

The new candidate reuses temporary canonical-encoding buffers inside one
commit's manifest build. It does not cache record digests across commits or
change the manifest format. The isolated source snapshot `readonly-source.ldCmzL`
uses engine baseline `cfd7c548`, driver source `caa0cb9`, and the retained scratch
patch. Byte/digest reuse regressions and 59 store tests passed, including stale
base, idempotent replay and injected publication faults. That isolated
prototype did not change the production engine at the time.

The [frozen rule](../openspec/changes/archive/2026-11-14-scale-retained-workloads/design.md#frozen-acceptance-rule)
is unchanged: at least 10% lower pooled median and no more than 10% higher p95,
on each of tmpfs and ZFS, using three alternating pairs per medium. The
predeclared start condition is one-minute load below 4. Allocation sampling is
a prerequisite diagnostic, not the latency comparison.

| Warm single-record commit counter, median of five | Historical instrumented baseline | Isolated scratch prototype |
| --- | ---: | ---: |
| Bytes allocated | 83,076,079 | 71,563,791 |
| Allocation calls | 1,805,893 | 1,501,558 |
| Bytes allocated during canonical encoding | 34,606,908 | 22,325,276 |

The clone and canonical-hash byte counters matched at every sample index.
Peak retained encoding scratch was 6,406 bytes within a manifest build. The
allocation receipt `allocations.pUgMGq/profile.json` has SHA-256
`f7acf723056b06f07ded73174178b6d76c9131cb07374657fc78a07e29179581`.
The baseline was measured earlier; this is not a matched timing comparison
or a measured claim about live heap, throughput, or total memory.

Later engine revisions already contain operation-local encoder scratch reuse
([`6983575`](https://github.com/OnixResearch/mneme-core/commit/69835759f2d74d853765a801cf45750f8fbc6f77))
and the dictionary sizing correction
([`9c70af9`](https://github.com/OnixResearch/mneme-core/commit/9c70af9dc523072769860e3dc8e161f922d73bff)).
Their presence in a production pin is not a performance qualification.
The retained matched setup compares `9e412dab` with `9c70af9` using the same
`c1b76534` driver. Its `paired-final/qualify.sh frozen` verifies the source and
binary digests and admits the tmpfs/ZFS comparison only below a one-minute
load of 4. The companion `decide.mjs` requires all 66 phases and applies the
frozen budget separately to both media. A newer desktop build's note switching
and saving latencies are separate observations, not that comparison.

Actual release-driver builds for both arms are retained under
`~/.cache/mneme-bench/sustained/readonly-source.ldCmzL/paired-build.gZ6NnM`.
Their binary digests, exact source inventory, metadata and build logs are
recorded there. The matched runner refuses other binaries or source drift.
Start load was 4.60, so only the pipeline pilot was admitted. All six
seed/measure/mixed invocations completed on tmpfs, three for each binary.
The `2026-11-22T03-33-06-790Z-pilot/manifest.json` SHA-256 is
`2b095e843f165846bce5d852e43796608dde5337e604023a0b78ae2678c62625`.
This is a pipeline check, not a performance result or an adoption decision.

Use the later matched build, rather than the earlier prototype, for the
`9e412dab` versus `9c70af9` comparison:

```bash
pair="$HOME/.cache/mneme-bench/scaling-scratch-main.tgT23J"
bash "$pair/paired-final/qualify.sh" frozen
```

After a successful run, pass the `manifest.json` from the printed `ROOT` to
`node "$pair/decide.mjs"`. The frozen decision does not accept a pilot receipt.

#### Frozen latency result

The first eight-minute wait recorded 49 readings above the start limit
(6.20–14.84). In the next attempt the watcher saw 3.94, but the runner saw 5.29
after Nix shell startup and refused. Neither attempt collected latency
samples. Their admission and refusal records are under `sustained/` in the
local `~/.cache/mneme-bench` cache (`admission-9c70af9.nwoixdO5` and
`admission-9c70af9.GTxlJJPl`).

The completed run initialized the pinned Nix shell before waiting, then
executed the unchanged runner. It started at one-minute load 3.94 on aspen3;
phase-boundary readings ranged from 2.84 to 3.94. All 66 phases completed
without failure, including the five ZFS sensitivity cells (live records,
history, source count, source bytes, scopes). The primary comparison pools
120 warm-private single-record commits per arm and medium from three
alternating pairs, using nearest-rank quantiles.

| Medium | Baseline p50 | Scratch p50 | Change | Baseline p95 | Scratch p95 | Change |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| tmpfs | 65.444 ms | 59.661 ms | −8.84% | 71.969 ms | 68.270 ms | −5.14% |
| ZFS | 78.328 ms | 81.115 ms | +3.56% | 95.861 ms | 93.254 ms | −2.72% |

**Verdict: reject.** Both media met the p95 budget, but neither reached the
required 10% median reduction. This comparison does not qualify scratch reuse
as the performance improvement required by
[#17](https://github.com/OnixResearch/mneme/issues/17). The issue stays open;
this measurement does not change the engine pin.

Raw phase reports and logs are retained under
`sustained/2026-12-02T22-06-54-561Z-frozen` in the benchmark cache. The run's
`manifest.json` SHA-256 is
`80f1edf8475d2f2c5794c00dcee8e6af9099705dbf22d7102ce980b10f365bfc`;
`verdict.json` SHA-256 is
`cb1f794c7c9b01e60d8696a5adaf911bd89e9f2368e622a7e2539bd9840afa23`.
The wrapper, exact launch arguments, toolchain receipts, and admission log
are in `sustained/admission-warm-9c70af9.VJ94KCjg`.

### Desktop controller observation on ZFS

A release build of the desktop controller from application `1fd6c881`, engine
`9d3c899b`, and Rats `6be26efd` opened a synthetic folder containing 10,000
Markdown notes. The harness timed each call, then checked the returned note or
reopened the committed revision and checked its published working bytes. Each
endpoint completed five warmups and 20 measured calls; p50 and p95 use nearest
rank, excluding warmups.

| Endpoint | p50 | p95 |
| --- | ---: | ---: |
| `Vault::open_note` | 0.766 s | 0.982 s |
| `WorkspaceController::apply(SaveDraft)` | 3.208 s | 3.529 s |

One-minute host load ranged from 13.72 to 17.46. These are observed controller
latencies under load, not input-to-render measurements, an A/B comparison, or
evidence of a regression from the earlier desktop run. The raw receipt
`desktop-loaded-zfs.eXw7rjRZ/raw.jsonl` under the local `mneme-bench` cache has
SHA-256 `ebc9bd3dc1f5cf94f316a81e0387b26ded0ac594ab0513d647ef7a6f97983a2c`.

### Packaged keyboard and publication pilot

The `a3af7304` package (engine `9d3c899b`) ran against isolated 1,000- and
10,000-note Markdown vaults on ZFS under Xvfb. Alt+Down was timed to the
first rendered destination barcode, confirmed by a second capture. Ctrl+S
was timed to the ledger's `published` intent and exact working-file bytes.
After timing, the packaged CLI confirmed that the source revision advanced
and matched the workspace revision and BLAKE3 digest of those bytes.

| Notes | Key to visible note, 3 samples (range) | Ctrl+S to publication, 2 samples (range) |
| ---: | ---: | ---: |
| 1,000 | 0.341–0.601 s | 0.346–1.808 s |
| 10,000 | 0.922–1.125 s | 1.466–1.494 s |

This was a loaded-host pilot, not an admitted quiet-host run: one-minute
load around measured endpoints ranged from 29.67 to 39.70. The endpoint does
not time the UI acknowledgment. If publication took more than 1.5 s from
the end of typing, the timing alone does not rule out autosave. These
sample counts do not establish tail latency or a product regression. Raw
events, screenshots, exact argv and binary/script hashes are retained in
`first-journey-profile/native/large-vault-pilot.GAhP8AEr` under the local
`mneme-bench` cache (`raw.jsonl` SHA-256
`e5a35a4bcfc0f780f08db9147539ffbcc31c92082a6bea28d58acac5c0d0cd96`).

A separate instrumented build of the same source traced eight controller calls
after two warmups at each size. Median `open_note` was 68 ms and 900 ms;
one workspace snapshot accounted for 53 ms and 734 ms. Median `save_draft`
was 366 ms and 3,362 ms, with three full snapshots per save (719 ms median
per snapshot at 10,000 notes). At 10,000 notes, commit preparation alone had a
664 ms median, including 347 ms for the prior snapshot and 209 ms to build
the manifest. Working-file publication was 1.5 ms. A separate refresh loaded
another snapshot (706 ms median); this is a controller refresh, not a paint
measurement. A selected history-page lookup was below 0.1 ms per call, but
the endpoint still loaded a full snapshot. Nested medians are not additive.
One-minute load was 14.28–23.38 across these measured controller calls. The
stage traces and call counts are retained in
`first-journey-profile/stages/zfs-desktop-diagnostic.TMJ4z0N8`.

### Admitted packaged desktop run

Packaged app `eb197efb` (engine `6917da342c`) ran against synthetic ZFS
Markdown vaults under isolated Xvfb. Each timed endpoint started below 4.0
one-minute load; load was sampled, not controlled. Startup and note switch
used the confirmed painted destination barcode. The save clock stopped at a
terminal publication intent with the exact working-file bytes; CLI preview
then matched the advanced source revision, workspace revision and digest.

| Notes | Startup p50 / p95 (3) | Alt+Down to destination paint p50 / p95 (20) | Ctrl+S to durable publication p50 / p95 (20) |
| ---: | ---: | ---: | ---: |
| 1,000 | 0.560 / 0.585 s | 0.188 / 0.213 s | 0.107 / 0.123 s |
| 10,000 | 5.584 / 5.711 s | 0.682 / 0.751 s | 1.333 / 3.242 s |

No endpoint failed. Six 10,000-note publications fell outside the conservative
autosave exclusion window; the endpoint measures keypress to publication, not
the UI acknowledgement or proof of the initiating command in those samples.
The separate controller trace above points to repeated full workspace snapshots
and commit preparation, not the final working-file publication, as the scaling
cost. It is not a stage breakdown of this packaged run or a before/after test.
Raw samples and package/script digests are retained under the local `mneme-bench`
cache at `first-journey-profile/native/quiet-package.iOansxRy`; the run's
`raw.jsonl` SHA-256 is
`9faf4f2005c053ddec301e0cd95ca61670fa2faa2f25181effcc3382056cecbe`.

### Verified parent blob journal candidate

A separate loaded-host diagnostic with 4,000 live records put median commit
time at 84.8 ms: building the prior snapshot and constructing the new manifest
were the largest timed preparation stages. The source folds the parent blob
journal there, during manifest construction, and again while writing the delta.
The trace did not time those folds separately.

Experimental engine `c85d4bb1` retains the already-verified digest set for
one commit. It reuses the set for legacy digest selection and the next
journal delta. The write still checks the base revision, erasure generation,
and physical blob presence. The candidate does not change the on-disk format
or carry state across commits. All 169 store tests passed; both arms passed
the six-invocation functional pilot. Neither result qualifies performance.

The matched arm binaries, exact source inventory and preregistered rule live
in `first-journey-profile/parent-journal-frozen.2IAHCs2E` under the local
`mneme-bench` cache. The control is published engine `6917da342c`; both use the
same `c1b76534` driver and the unchanged tmpfs/ZFS workload and budgets. The
candidate is not published or used by the application.

The frozen run started at one-minute load 3.92 and all 66 commands completed.
The original scorer refused the receipt because v1's `executableSha256` and
`cargoLockSha256` fields actually contain BLAKE3 digests. The retained scorer
erratum (`identity-erratum.mwIDNZAU`) verifies both digests against the original
bytes, with SHA-256 still binding the locked builds and raw reports. It scored
the same 120 warm-private commits per arm and medium, unchanged thresholds,
and no rerun. The frozen run manifest SHA-256 is
`5826bba48cab525357d64592224d7c6fd7b26117d281e5bc27623031877e8840`.

| Medium | Baseline p50 / p95 | Candidate p50 / p95 | Median gain |
| --- | ---: | ---: | ---: |
| tmpfs | 69.833 / 78.494 ms | 65.942 / 75.304 ms | 5.6% |
| ZFS | 86.050 / 100.754 ms | 82.044 / 96.816 ms | 4.7% |

The candidate failed the 10% median requirement on both media, despite
improving p95. ZFS sensitivity cells were mixed: medians improved with 1,000
live records and 1 MiB sources, but worsened with 400 historical revisions,
32 sources, and eight scopes. These cells do not affect the decision.

### Verified save base: comparison plan

The control is app `c33ad69be78e` with engine `6917da342cb8`. The candidate
uses the same app and one engine change: document preparation and commit
validation share a store-issued base snapshot for one save. The coordinator
still checks the head, scope, eligibility generation and blob presence before
writing. Both Nix packages use the same local-only instrumentation: it tags
accepted manual and automatic commands and observes when the shell applies
the save result. Tests and raw receipts are retained separately from the app
source; the application pin does not change for this experiment.

At each of 1,000 and 10,000 notes, copy one synthetic ZFS vault imported by
the shipped binary to all four sessions. Use the same edit sequence within
each pair, with control/candidate then candidate/control order. Discard the
first save of each session as warmup; time the next ten, giving 20 paired
saves per size. Require one-minute load below 4.0 at each dispatch. First
exercise manual and idle autosave attribution on a separate 32-note pilot;
pilot timings never enter the comparison.

Time XTest Ctrl+S to the ledger's terminal `published` intent and exact
working bytes, and independently to the shell accepting that command's
result (not paint). Join the dispatch, draft key, committed revision, source
digest and acknowledgement; a timeout, admission failure or inconsistent
witness withholds the comparison rather than excluding a row. Report
nearest-rank p50 and p95 for both endpoints and the paired differences.

The desktop screening rule is **GO for release review** only if both
10,000-note p50s improve by at least 10%, neither 1,000-note p50 rises by
more than 10%, and neither endpoint's p95 rises by more than 10% at either
size. Otherwise do not adopt this candidate on these measurements. This
does not qualify the separate frozen #17 retained-workload gate.

**Instrument amendment.** With the shipping timers enabled, the first run
stopped in the 10,000-note control session: sample 5 was dispatched by
autosave, not by the injected Ctrl+S. Its partial receipt is retained and
unscored (`raw.jsonl` SHA-256
`a456525b669f0a214e81ab69b28822593ae747a95b53a5a00a958873cbfa71f7`).
The trace proves the accepted origin but does not say why the manual command
was not accepted. The shipped app can use the same command slot for periodic
folder sync, refresh and autosave.

Run one new **single-writer** comparison. Both instrumented packages pause
the periodic autosave and revalidation subscriptions during the timed sessions
only. Keep real editor input, Ctrl+S, controller reads, commit, file publication
and result adoption. Before timing, each bench arm must hold an idle draft for
at least three seconds and then publish it via Ctrl+S. Keep the original paired
fixture sizes, order, sample counts, load limit, endpoints and scoring rule.
No row from the first run is reused. The new results isolate manual-save cost;
they do not price saves contending with folder sync or measure pixel paint.

#### Single-writer result

Engine candidate `08a55f72a4` passed the desktop screen against `6917da342c`
with the same instrumented `c33ad69be7` app source in both Nix packages.
All 80 timed saves matched the accepted manual dispatch to the ledger command,
exact published bytes and shell acknowledgement. The 32-note pilot kept each
of four idle drafts unsaved for three seconds, then saved each with Ctrl+S.
One-minute load at admitted saves, including warmups, ranged from 1.26 to 3.96.

| Notes | Ctrl+S to publication p50 / p95, control → candidate | Ctrl+S to shell acknowledgement p50 / p95, control → candidate |
| ---: | ---: | ---: |
| 1,000 | 112 / 126 → 92 / 104 ms | 205 / 225 → 186 / 207 ms |
| 10,000 | 1,110 / 1,323 → 846 / 979 ms | 2,235 / 2,778 → 1,956 / 2,346 ms |

At 10,000 notes, publication and acknowledgement medians decreased 23.7%
and 12.5%; the paired median differences were −257 ms and −284 ms.
Publication was faster in 20 of 20 pairs and acknowledgement in 17 of 20.
At 1,000 notes the paired median differences were −17 ms and −18 ms,
with 19 and 17 faster pairs, respectively. The targeted engine checks
passed 397 tests across store, memory and document crates, including
base-revision, scope and generation refusals and interrupted publication.

The package and script hashes, exact argv and raw results are in
`first-journey-profile/save-base-67b0d7db/manual-lane/quiet-run` under the
local `mneme-bench` cache. The admitted `raw.jsonl` SHA-256 is
`54f5f08bf71cd8ad7a9155171a092a858aff2ad77b08d492734bfafb9da6e024`.
These timings describe the instrumented pair, not an unmodified release
binary. The #17 retained-workload engine gate remains separate.

## Flat-curve scaling gate (#169)

The tracked driver `crates/mneme-eval/examples/first_journey_stages.rs` (logic
and tests in `crates/mneme-eval/src/entry/scalingstages/` and
`crates/mneme-eval/tests/first_journey_stages.rs`) is the tracked successor
to the scratch stage harness above; unlike it, it does not patch the engine.
It seeds a synthetic folder vault of any size up to the 100,000-note index
cap, times the five first-journey operations through the desktop's own
`Vault` and `WorkspaceController`, and scores one report of each of the
1,000-, 10,000- and 100,000-note tiers in a single combined gate. Seed and
measure each tier in its own empty folder: `measure` adds saved revisions to
its target notes and refuses a vault that has changed since it was seeded.

```bash
set -eu
cargo build --locked --release -p mneme-eval --example first-journey-stages
driver="${CARGO_TARGET_DIR:-target}/release/examples/first-journey-stages"
for N in 1000 10000 100000; do
  "$driver" seed --vault "/path/vault-$N" --notes "$N" --seed 169 --json "seed-$N.json"
done
for N in 1000 10000 100000; do
  "$driver" measure --vault "/path/vault-$N" --warmup 2 --samples 10 \
    --json "measure-$N.json"
done
"$driver" gate --tier-1k measure-1000.json --tier-10k measure-10000.json \
  --tier-100k measure-100000.json --json gate.json
```

The last command's exit status is the gate's one verdict.

`seed` writes deterministic notes (SplitMix64 from `--seed`): YAML front
matter with tags, a title, headings, prose and wiki-links, spread over 64
folders. The desktop's folder sync imports them in its own commits of at most
500 files. A history set of about 1,000 notes (every note below 1,000 notes,
every `N / 1000`-th note above) then receives three edits, each imported by
another folder sync, so every tier carries the same history work. `seed` then
writes the seed binding beside the vault, `/path/vault-$N.first-journey-seed.json`:
canonical JSON with the binding schema version, the generator seed, the note
count, the history parameters and `vault_starting_revision`, the vault's
committed revision read from its ledger.

Before it opens the vault or times anything, `measure` checks that the binding
is canonical, that `--warmup` plus `--samples` does not exceed the history set
(targets step through the set with a stride coprime to its size, so none
repeats), and that the vault's committed revision still equals
`vault_starting_revision`. The revision is read with
`Workspace::open_read_only`, so the check runs no recovery, WAL setup or
migration and refuses a stale vault without writing to its ledger. A vault
that an earlier `measure` edited is refused. The report records the binding
and its SHA-256. It then runs `--warmup` plus `--samples` calls of each
operation:

| Operation | Timed call |
| --- | --- |
| `startup_recovery` | `Vault::ensure_folder` on the seeded folder, including startup recovery |
| `open_note` | `Vault::open_note` of the next history-set note in the deterministic target sequence |
| `save` | `WorkspaceController::apply(SaveDraft)` of a one-line edit, on the controller `open_note` returned, to `committed` and `published` |
| `refresh` | `WorkspaceController::apply(Refresh)` on the same controller after that save |
| `history_page` | `Vault::history_page` of the first page of that note |

Each result is checked after its clock stops: the open source equals the
working file, the save published the edited bytes, refresh and history see
the saved revision. Every call records its duration in integer nanoseconds,
the one-minute load read just before it (integer hundredths, rounded down),
its target note and `snapshot_builds`. Call `i` of `open_note`, `save`,
`refresh` and `history_page` targets the same note: history member
`i × stride mod members`, where the stride is the first value from 397 up
that is coprime to the history set's size. The sequence depends only on the
note count and the number of calls, not on the generator seed. The p50 and
p95 are nearest-rank over the measured calls.

Two engine-hook items are pending the Wave 2 mneme-core#169 stage hooks.
The pinned engine has no hook for either:

- **Timed snapshot counts.** No hook counts the snapshot materializations
  inside a timed call, so `snapshot_builds` is `unknown_pending_engine_hook`,
  never `0`. The gate holds reports to that: a call recording any observed
  count, `{"observed": 0}` included, makes its report invalid, because the
  pinned driver cannot have measured it.
- **Engine-internal stage events.** No hook records stage events inside the
  timed endpoints, so the stage breakdowns below are diagnostics taken after
  the timed calls, not the median call's own breakdown.

Stage breakdowns are diagnostics, taken after every timed call has finished,
for the median call of each operation; each names its method and lists what
it leaves out. `startup_recovery`, `open_note`, `refresh` and `history_page`
replay the public engine calls the desktop makes (`workspace_open`,
`recovery`, `publication_recovery`, `snapshot`, `read`, `suppressions`,
`history_lookup`, `recheck`) and count the replayed calls that read a full
snapshot by the pinned engine's contract; `Workspace::recover` always re-reads
the snapshot from disk. The replays omit, among other work, the controller's
scope check and entity projection and the history page's lookups per
retained source pin. The `save` diagnostic is one extra save of the median
call's note on a controller opened with `WorkspaceController::open_with_config`
and a clock and fault injector that only observe, so the engine's first clock
read and its fault points (`AfterBlobStaging`, `BeforeCommitTransaction`,
`AfterCommit`, `BeforeFileReplace`, `AfterFileReplace`) split it into
`save.document`, `commit.prepare`, `commit.manifest`, `commit.transaction`,
`publication.prepare`, `publication.replace` and `save.finish`. That
controller has its own record cache and runs startup recovery, unlike the
timed save's, and the diagnostic does not count snapshot builds.

The report's `host.build` binds the executable to its source.
`executable_sha256` is the digest of the binary that ran; every other field
is compiled into that binary by `crates/mneme-eval/build.rs`:

- `compiled_engine_rev` and `cargo_lock_blake3`: the engine revision the
  lockfile pins, and the lockfile's BLAKE3.
- `build_source_rev` and `build_source_dirty`: the app's git HEAD and whether
  its working tree differed from it: a modified tracked file, an untracked
  file, or an ignored file that is not build or tool output, outside
  `vendor/` (which the rats reading below covers).
- `rats_rev` and `rats_dirty`: the same for the `vendor/rats` repository the
  desktop's path dependencies compile from, over its whole working tree:
  every tracked file, including `themes/` and `meteorite/`, which rats
  crates compile from outside their own directories, and every untracked
  file, ignored or not, so a source Cargo would compile that the pinned
  revision does not hold (such as a new `ratcore/build.rs`, even one listed
  in `.git/info/exclude`) makes the tree dirty: Cargo compiles a file
  whatever git's ignore rules say. Only ignored build and tool output does
  not: a `target/`, `node_modules/`, `.direnv/`, `.lake/`, `.mneme-loop/` or
  `.pi/` directory, or a `nix build` `result` link, that sits beneath no
  `src/`, `examples/`, `tests/` or `benches/` directory and holds no
  `Cargo.toml`. The app's reading alone does not cover them.

  For both trees a modified tracked file is found from its bytes, not from
  git's index: the script (`crates/mneme-eval/build/provenance.rs`) hashes
  every file HEAD's tree records (outside the app's `vendor/`) as a git
  blob, the bytes of a regular file or the target of a symlink, and
  requires the object name `git ls-tree` gives it. A tracked file marked
  `assume-unchanged` or `skip-worktree`, which `git status` passes over, a
  missing one, or one whose kind changed reads as dirty. A tree holding a
  submodule, or a SHA-256 repository, reads as `unknown`.
- `rats_pinned_rev`: the rats revision `flake.nix` pins.
- `source_origin`: `git` when the revisions were read from the checkouts' own
  repositories, `build_input` when the builder supplied them and each
  repository's clean HEAD confirmed them, `unverified_build_input` when the
  builder supplied them without git to confirm at least one, `unknown`
  otherwise.

The script reruns on any change under `crates/`, to `Cargo.toml`,
`Cargo.lock` or `flake.nix`, to anything, tracked or untracked, under a
top-level `vendor/rats` entry that is not ignored or a symlink (anything
under `vendor/rats` when it has no repository of its own), to either
repository's HEAD, branch ref, index or `info/exclude`, and to either
override below. A builder that compiles immutable inputs without git, such
as a Nix sandbox, sets `MNEME_APP_REV` and `MNEME_RATS_REV` to the full
revisions those inputs were fixed by; both must be set together, each must
be a full lowercase revision, and where git is also available each must
equal that repository's clean HEAD, or the build fails. Where git is not
available the script cannot check the source bytes against the supplied
revision: it records that tree's cleanliness as `unknown` and `source_origin`
as `unverified_build_input`, so the build's provenance is a diagnostic, never
confirmed clean source. A build without git and without both overrides
records every revision and cleanliness reading as `unknown`.

The report also records `host.host_id`, the SHA-256 of a tool-specific prefix
and the host's `/etc/machine-id` (so reports from one host match without
publishing the machine id); the storage serving the timed I/O, read from
`/proc/self/mountinfo` for both the vault root (`host.filesystem`, the note
files) and its `.mneme` ledger directory (`host.ledger_filesystem`, the
commits), with symlinks resolved: `host.storage_split`, whether the two are on
different mounts or devices or any other mount sits beneath either of them
(a dataset at `.mneme/blobs`, which serves the blobs a timed commit stages,
or at any directory inside the vault), and `host.storage_id`, the SHA-256 of a
tool-specific prefix and the file system type and source (for ZFS, the
dataset) of both mounts, so tiers on one storage layout match without
publishing a dataset name; the platform; and the timestamp. `seed` captures
them after the import, once the ledger exists. The current report version
is 7, the first report version that guarantees byte-level tree verification
of tracked inputs: its `build_source_dirty` and `rats_dirty` readings come
from hashing every file HEAD's tree records, not from git's index. The gate
refuses version 6 and earlier reports: a version 6 report does not guarantee
that verification (some drivers that emitted it hashed the tree, earlier ones
trusted `git status`), so its clean reading can miss a tracked file marked
`assume-unchanged` or `skip-worktree`, and three of them from one binary
could match each other on source bytes its build never checked. Matching
`executable_sha256` values show that one binary ran, not that its builder
checked the bytes. Version 6 was the first report version that guaranteed the
nested-mount scan, so version 5 and earlier reports can also miss a child
mount such as a dataset at `.mneme/blobs` in `host.storage_split`.

### Frozen scaling rule

The rule is `FROZEN_RULE` in `entry/scalingstages/policy.rs`, fixed before any
100,000-note measurement. `measure` prints the checks its own tier answers as
diagnostics and exits zero whenever the measurement ran; only `gate` decides
the rule. `gate` takes one report per tier and exits zero only if every check
below passes. A missing, unreadable or invalid tier fails the gate, so a
passing 100,000-note tier cannot mask a failing or absent 10,000-note one.

| Check | Threshold |
| --- | --- |
| Valid report, each tier | format and version; the tier's note count; the seed binding and its digest, with `vault_starting_revision` in the canonical form `WorkspaceRevisionId::to_hex` writes (32 lowercase hex digits); `executable_sha256`, `cargo_lock_blake3` and any `host_id` or `storage_id` exactly 64 lowercase hex digits, with `storage_id` recorded exactly when `storage_split` is; `compiled_engine_rev`, `build_source_rev`, `rats_rev` and `rats_pinned_rev` each a full lowercase git revision or `unknown`; no cleanliness reading without its revision, and a `source_origin` the revisions do not contradict; all five operations exactly once, with their endpoints; `warmup + samples` calls each, no more than the tier's history set, with contiguous sample indices and the warmups first; no target on `startup_recovery`, and on every other call exactly the note the deterministic sequence derived from the tier's note count names at that position; `snapshot_builds` `unknown_pending_engine_hook` on every call; p50, p95, median sample, admitted counts and `admitted` equal to the values recomputed from the calls |
| Comparable tiers | the same `executable_sha256`, engine, source origin, build source, `vendor/rats` revision, cleanliness and pin, lockfile and platform, and the same warmup, samples, admission load, generator seed and seed schema in all three reports |
| p50 ratio, each of the five operations | `p50_ns(100,000) <= 2 × p50_ns(1,000)`, with all three tiers, the 1,000-note baseline included, on one identified `host_id`, on one identified `storage_id` (which binds both the vault root's and the ledger's dataset), each with its vault root and `.mneme` ledger on one mount and no other mount beneath either (`storage_split` is `false`), and both on ZFS; within the limit across hosts or storage layouts (another ZFS pool, a ledger on another dataset, or a child dataset such as `.mneme/blobs`, included), from an unidentified host or storage, with a split or unknown root/ledger layout, or with either off ZFS is `diagnostic`, not a pass |
| Save tail | save `p95_ns <= 50,000,000` (50 ms) at 10,000 and at 100,000 notes, measured with the vault root and its `.mneme` ledger on one ZFS mount and no other mount beneath either; within the limit on another or an unknown file system, or with a split (a nested mount included) or unknown layout, is `diagnostic`, not a pass |
| Admission | one-minute load `< 4.00` before every call of all three tiers, warmups included |
| Provenance, each tier | a known engine revision; a known, clean build source (`build_source_dirty` is `false`); and a known, clean `vendor/rats` working tree (`rats_dirty` is `false`) at `rats_pinned_rev`; an unknown, dirty or unpinned source, or revisions supplied without git to confirm them (`unverified_build_input`), is `diagnostic`, not a pass. A qualifying run builds with `vendor/rats` pointing at a clean checkout of the flake's rats pin |

Every comparison is on integers (nanoseconds and hundredths of a load); only
printed values are rounded.

### Diagnostic receipts at app `95cca75e`, engine `50aa72f2`

These receipts came from the driver as first committed (report version 1),
before the corrections above, and are kept as diagnostics. They do not
satisfy the gate, which refuses them as an older report version.

The driver commit `95cca75e` sits on app `6cc53bb6`, which pins engine
`50aa72f2`. A release binary (SHA-256
`0f1f0791a2df54ea2760809031173acc87b353195cd7b4937c9d5472961a8ae7`) ran on
2026-12-07 against ZFS vaults with two warmups and ten samples. Seeding took
7.7 s for 1,000 notes and 72.8 s for 10,000. Every timed call at both sizes
was admitted; the one-minute load ranged from 2.65 to 3.37.

| Operation | 1,000 p50 / p95 | 10,000 p50 / p95 | p50 ratio |
| --- | ---: | ---: | ---: |
| `startup_recovery` | 132 / 144 ms | 1,259 / 1,323 ms | 9.5× |
| `open_note` | 56 / 63 ms | 696 / 906 ms | 12.4× |
| `save` | 237 / 254 ms | 2,685 / 2,779 ms | 11.3× |
| `refresh` | 56 / 66 ms | 746 / 805 ms | 13.2× |
| `history_page` | 56 / 71 ms | 711 / 761 ms | 12.6× |

The 10,000-note run **fails** the save-tail check: p95 is 2,779 ms against
50 ms. At 1,000 notes the save p95 is already 254 ms.

**Errata.** The retained receipt bytes are unchanged; read them with these
corrections:

- `startup_recovery` reports `snapshot_builds: 0`. That is wrong:
  `Workspace::recover` at `50aa72f2` calls `snapshot_from_disk()`
  unconditionally (`mneme-store/src/coordinator/publishing.rs:79`), so every
  startup recovery reads at least one full snapshot.
- The snapshot counts and stages of the read operations came from replays
  made right after each timed call, not from the timed calls. The replays
  omitted the controller's scope check and entity projection and the history
  page's lookups per retained source pin, and they warmed the shared record
  cache between timed calls.
- `save` and `refresh` were timed on a second controller the driver opened
  with `open_with_config` (its own record cache, full startup recovery), not
  on the controller `open_note` returned, so they did not time the desktop's
  path.
- `app_rev` and `app_dirty` were read from the checkout at run time. The
  binary digest identifies what ran, but the binary's modification time
  precedes the `95cca75e` commit, so the receipts do not establish that it
  was built from a clean `95cca75e`.

Median-call stages at 10,000 notes, with 1,000 notes in parentheses (replays
and hooked-save intervals of the old driver, subject to the errata):

- `open_note`, `refresh` and `history_page` each replay one full snapshot
  read: 670 (52), 705 (53) and 613 (50) ms. The history lookup itself is
  0.22 (0.11) ms.
- `startup_recovery` replays `Workspace::recover` at 972 (104) ms.
- `save`: `save.document` 699 (56) ms, `commit.prepare` 17 (3.3) ms,
  `commit.manifest` 244 (29) ms, `commit.transaction` 159 (26) ms,
  `publication.prepare` 0.6 (0.5) ms, `publication.replace` 1.9 (0.9) ms and
  `save.finish` 1,564 (122) ms. Working-file replacement stayed below 2 ms at
  both measured sizes; whether it stays flat is for the 100,000-note tier to
  show. `save.document` is about one replayed snapshot long and `save.finish`
  about two; that they are snapshot builds is an inference from the replayed
  snapshot cost, not an observed count.

The receipts are in `first-journey-profile/gate-169` under the local
`mneme-bench` cache: `measure-1000.json` (SHA-256
`6933982169effdd3a28ba1afa3c797717cd127cea7cda7393569d82fc9a30a27`),
`measure-10000.json`
(`b55ec2f2e458f2e242b48a1e841ef8eb816635059dd4f26cbde8710594779dda`), the seed
receipts and the binary. They are local files, not published artifacts.

The 1,000- and 10,000-note tiers have not been measured again with the
corrected driver. The corrected runs were not attempted because both
preflight readings of the one-minute load, 4.23 and 7.10, exceeded the 4.00
admission limit. Those two readings say nothing about the load between them.

### 100,000-note tier: unmeasured at `50aa72f2`

No 100,000-note result exists for engine `50aa72f2`, and this document claims
no three-tier coverage. At inspection, a 100,000-note seeding attempt had
imported 69,000 documents and left neither a seed receipt nor a measurement.
Each commit at `50aa72f2` costs time linear in the whole record set, because
the manifest is flat, so importing a vault in bounded commits grows
quadratically with its size; mneme-core#56 tracks commits in
O(changed · log N). The driver supports the tier: `MAX_NOTES` is 100,000,
`gate` requires its report, and the tests exercise the gate's 100,000-note
checks with synthetic reports. The #169 verdict waits on a seeded, admitted
100,000-note run by the same binary as the other two tiers.

### Scaling verification audit at app `8b7feab0`, engine `921ec40` (2026-12-10)

Measured 2026-12-10 on `aspen3` (`x86_64-linux`, 32 vCPUs, ZFS dataset
`zroot/cache` single-mount `storage_split: false`, plus `tmpfs` under `/tmp`)
using release binaries compiled from clean `OnixResearch/mneme@8b7feab0760daeee301157db5ded8e818adc62a0`,
pinned `OnixResearch/mneme-core@921ec40a67ec509ccc0414698b3b7be54f30716a`
(`Cargo.lock` BLAKE3 `e1bca99d0426cd8f9dbd72680ac2368ef854cd99e4493a73f832e377800069d5`),
and clean flake-pinned `vendor/rats@6be26efd727611b10232fb6657653ea2b15ff651`.
Host one-minute load was elevated throughout due to concurrent fleet workloads
(`17.3–87.2`, above the `< 4.00` admission limit), so these runs are
**diagnostic** for admission; however, the structural `1k -> 10k` slopes and
stage shares are unambiguous and fail the frozen `#169` gate before admission
is even considered.

#### First-journey stage profiler (`#169`, ZFS, `warmup=2`, `samples=10`)

Commands:

```bash
cargo build --locked --release -p mneme-eval \
  --example first-journey-stages --example sustained --example epistemic-benchmark
driver="$HOME/.cache/mneme-bench/audit-921ec40/bin/first-journey-stages"
"$driver" seed --vault "$HOME/.cache/mneme-bench/audit-921ec40/vault-1000" --notes 1000 --seed 169 --json seed-1000.json
"$driver" measure --vault "$HOME/.cache/mneme-bench/audit-921ec40/vault-1000" --warmup 2 --samples 10 --json measure-1000.json
"$driver" seed --vault "$HOME/.cache/mneme-bench/audit-921ec40/vault-10000" --notes 10000 --seed 169 --json seed-10000.json
"$driver" measure --vault "$HOME/.cache/mneme-bench/audit-921ec40/vault-10000" --warmup 2 --samples 10 --json measure-10000.json
"$driver" gate --tier-1k measure-1000.json --tier-10k measure-10000.json --json gate.json
```

Binary SHA-256: `df9b3cf8aefe5b90df397d780f4128384df5b17bce9dd669c637b206acf6670c`.
Seeding took `10.58 s` (`import_ns` `1.92 s`, `history_ns` `8.60 s`) at 1,000
notes and `71.37 s` (`import_ns` `43.72 s`, `history_ns` `27.40 s`) at 10,000
notes (`import_ns` grew `22.7×` for `10×` notes). The 100,000-note tier was not
executed because quadratic import scaling (`200` 500-note batches each calling
`DocumentContext::load`) exceeds the 15-minute run bound and every operation
already violates the `<= 2×` slope at 10,000 notes.

| Operation | 1,000 p50 / p95 (ms) | 10,000 p50 / p95 (ms) | 10k / 1k p50 ratio | `#169` threshold | Result |
| --- | ---: | ---: | ---: | --- | --- |
| `startup_recovery` | 58.276 / 61.048 | 396.522 / 437.078 | 6.8× | `<= 2×` at 100k | **FAIL** |
| `open_note` | 20.904 / 25.387 | 224.699 / 325.672 | 10.7× | `<= 2×` at 100k | **FAIL** |
| `save` | 147.728 / 180.721 | 1,818.824 / 2,502.122 | 12.3× | `<= 2×` at 100k; p95 `<= 50 ms` | **FAIL** (`50×` over tail) |
| `refresh` | 21.185 / 25.667 | 225.933 / 321.037 | 10.7× | `<= 2×` at 100k | **FAIL** |
| `history_page` | 21.855 / 26.330 | 206.347 / 302.261 | 9.4× | `<= 2×` at 100k | **FAIL** |

One-minute host load was `57.21 -> 52.95` (`admitted 0/12`) at 1,000 notes and
`23.29 -> 14.08` (`admitted 0/12`) at 10,000 notes. Combined gate verdict:
`scaling gate passed: false` (`save_p95` Fail `2,502.1 ms > 50 ms`, `admission`
Fail, `report_valid` 100k Fail, `provenance` Diagnostic prior to the
`provenance.rs` fix noted below).

Median-call stage diagnostics at 10,000 notes (1,000 notes in parentheses):

- `save` (HookedSave): `save.document` `289.3` (`23.3`) ms, `commit.prepare`
  `18.9` (`5.8`) ms, `commit.manifest` `11.2` (`3.3`) ms, `commit.transaction`
  `2.9` (`1.9`) ms, `publication.prepare` `0.43` (`0.32`) ms,
  `publication.replace` `0.63` (`0.61`) ms, **`save.finish` `2,040.7` (`145.3`) ms**.
  The `mneme-core#56` Merkle-map commit itself dropped from `423 ms` (`50aa72f2`)
  to `34.0 ms` (`commit.* + publication.*`), a **12.4× improvement**, while
  `save.document` (`12.4×`) and `save.finish` (`14.0×`) remain linear in `N`.
- `open_note` (Replay): `snapshot` `227.1` (`16.4`) ms, `read` `0.105` (`0.046`) ms.
- `refresh` (Replay): `snapshot` `1,553.7` (`101.4`) ms, `read` `0.130` (`0.053`) ms.
- `history_page` (Replay): `snapshot` `171.2` (`14.3`) ms, `history_lookup` `0.541` (`0.331`) ms.
- `startup_recovery` (Replay): `workspace_open` `1.36` (`0.93`) ms, `recovery` `1,012.7` (`66.7`) ms.

Root causes confirmed in source:

1. **`mneme-doc::Documents` still materializes full `O(N)` `DocumentContext` on every single-document read and save (`mneme-core`):**
   - `mneme-core/crates/mneme-doc/src/lib.rs:1742-1748` (`commit_new_save`) calls `base.snapshot()` + `DocumentContext::from_snapshot` (`index_documents` builds three `O(N)` `BTreeMap`s across all records) -> drives `save.document` (`289 ms` at 10k).
   - `mneme-core/crates/mneme-doc/src/lib.rs:1752,3275` (`revision_from_outcome`) calls `DocumentContext::load(self.workspace, Some(outcome.revision))` on the newly committed revision (cache miss, loading all `2N` records from SQLite and indexing all `N` notes) -> drives `save.finish` (`2,041 ms` at 10k).
   - `mneme-core/crates/mneme-doc/src/lib.rs:3283,655-704` (`current_reads` / `DocumentContext::load`) clones/reads the full `Snapshot` and runs `index_documents` over all `N` notes -> drives `open_note` and `refresh`.
2. **`mneme-store::Workspace::recover` still scans `O(N)` membership and Merkle map nodes on startup (`mneme-core`):**
   - `mneme-core/crates/mneme-store/src/coordinator/publishing.rs:75-155` runs `known_blob_digests` + `cleanup_orphans` and `require_head_manifest` (`manifest_record_set` + `reconstructed_manifest`), reading in proportion to the head's record set -> drives `startup_recovery` (`6.8×` from 1k to 10k).
3. **`mneme-desktop` controller and history paths still request full snapshots (`mneme`):**
   - `crates/mneme-desktop/src/model.rs:788,1257,1415-1438` (`complete_draft_save -> cache_committed_view -> load_document`) calls `Documents::current_reads()` and `views::entities::project_snapshot(snapshot, scope)` (scanning all `2N` records) on every open, refresh, and save.
   - `crates/mneme-desktop/src/notes.rs:2009,2050-2059` (`read_history_page`) calls `workspace.snapshot()?` and linearly scans `snapshot.records` instead of calling `workspace.current_snapshot_handle()?.get(document)` (already exposed by `mneme-core@921ec40`).
4. **`mneme-eval/build/provenance.rs` false-dirty bug (fixed in this audit):**
   - `provenance.rs:107-125` passed `:(exclude)vendor` to `git status --ignored=matching`, which still emits `!! vendor/`, causing every checkout holding `vendor/rats` to record `build_source_dirty: true`. Fixed to honor `is_excluded(path, excluded)` for ignored entries with a regression test in `crates/mneme-eval/tests/first_journey_stages.rs`.

#### Sustained workload (`#17`, 4,000 live records, `fixtures/evaluation/workloads/sustained.json`)

Measured with `sustained` (`seed`, `measure`, `mixed`) on both `tmpfs` and ZFS
(single-arm measurement under load `21.1` for `measure`, `17.3` for ZFS `mixed`;
not a paired quiet-host `< 4.00` A/B run):

| Operation (`measure`, 40 reps) | tmpfs p50 / p95 (ms) | ZFS p50 / p95 (ms) | Prior quiet baseline (`9e412dab`) tmpfs / ZFS p50 |
| --- | ---: | ---: | ---: |
| `single-record-commit (warm-private)` | **5.429 / 8.124** | **13.961 / 22.028** | 65.444 / 78.328 ms (**-91.7% / -82.2%**) |
| `identical-replay (warm-private)` | 0.105 / 0.149 | 0.139 / 0.237 | — |
| `snapshot (shared-cache-new-handle)` | 31.245 / 51.814 | 39.127 / 143.914 | — |
| `snapshot (warm-private, post-commit miss)` | 227.422 / 341.819 | 270.191 / 421.099 | — |
| `histories (warm-private)` | 53.928 / 71.715 | 65.294 / 88.386 | — |

On `sustained mixed` (4 cycles, 36 samples), tmpfs completed with 0 failures
(`record-source-episode-claim` p50 `146.8 ms`, `recall` `168.5 ms`,
`consolidation` `495.1 ms`). An initial ZFS `mixed` run at load `74.4` hit the
1,000 ms recall time budget during `mixed-consolidation-0` (`1,160 ms`,
returning `status: Partial`, `committed: []`); re-running ZFS `mixed` at load
`17.3` completed all 36 samples cleanly (`record-source-episode-claim` p50
`95.2 ms`, `recall` `102.7 ms`, `consolidation` `237.3 ms`, `cleanup-resume`
`0.084 ms`). Store-layer `#56` Merkle commits clearly clear `#17`'s `>= 10%`
median reduction target by `5.6×–12.1×`, awaiting a quiet-host (`load < 4.00`)
paired 66-phase qualification receipt to formally close `#17`.

#### Epistemic integrity and recall scaling (`#181`, `#60`)

Command: `epistemic-benchmark run --tiers 100,500,1000 --json epistemic-1k.json --markdown epistemic-1k.md`
(report digest `blake3:bc978c10c0cd22d6a6f782b0357facc323edae0b62c71e7e92b3387be4ff732e`,
host load `75.9–87.2`). All five integrity dimensions (`corroboration_independence`,
`forgetting_barrier`, `counterfactual_retraction`, `bitemporal_revision`,
`injection_isolation`) and all three scaling tiers passed with **0 epistemic
violations** (`warm_recall_rebuilt_index = 0`, 20/20 recall hits per tier):

| Notes | `ingest` p50 / p95 (ms) | `recall_cold` (ms) | `recall_warm` p50 / p95 (ms) | `retraction` p50 / p95 (ms) | Storage (MiB) |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 14.128 / 56.321 | 68.135 | 5.723 / 8.324 | 30.694 / 32.594 | 5.90 |
| 500 | 49.065 / 113.559 | 103.299 | 3.833 / 4.365 | 181.193 / 227.152 | 16.43 |
| 1,000 | 84.748 / 189.869 | 111.896 | **2.525 / 3.011** | 99.380 / 111.691 | 34.12 |

Warm recall (`mneme-core#60`) is flat and fast (`2.53 ms` p50 at 1,000 notes,
`376 ops/s` even under load `75.9`, down from `16–25 ms` on 475–873 docs before
`#60`). However, `ingest` (`mneme_memory::Engine::commit`) grows linearly with
corpus size (`14.1 -> 49.1 -> 84.7 ms`) because `mneme-core/crates/mneme-memory/src/service.rs:589,603`
(`Engine::commit_inner`) still calls `self.workspace.snapshot()?` and
`view_context(self.workspace, &snapshot)?` before every batch commit.

#### Datalog `blast_radius` and standing views (`#55`, `#61`, `#168`)

- Release `mneme-datalog` `provenance_scaling` (10/10 pass, `6.03 s`) at `mneme-core@921ec40`:
  `blast_radius` chain work scales strictly with derived rows (`8.06–8.48` work/row),
  not depth: `n=50` (`1,225` rows, `work=10,389`), `n=100` (`4,950` rows, `work=40,789`),
  `n=200` (`19,900` rows, `work=161,589`, query `677.3 ms`), `n=400` (`79,800` rows, `work=643,189`).
- Release `mneme-datalog` `standing_views` (13/13 pass, `1.19 s`): single-record
  delta advance executes `6` work units vs `5,000` for full rebuild (**833× reduction**).
- Repository index of `mneme@8b7feab0` (`1,796` files, `152,271` records, indexed in
  `31.03 s`, `2.23 GiB` RSS): default-budget `blast_radius` fails closed (`status: timeout`,
  `exhaustive: false`, `work: 1`, `20.28 s`, `2.62 GiB` RSS); the four non-`blast_radius`
  predicates (`untested_public_api` `1,423` rows, `dependency_cycle` `6`, `cross_repo_clone`
  `0`, `stale_doc_ref` `0`) complete exhaustively (`work: 941,827`, `3.67 GiB` RSS,
  `30.2–44.9 s` at load `21.7`).

#### Closeout verdict matrix (`#169`, `#17`, `#173`, `#172`, `#182`)

| Issue | Gate / Criterion | Measured verdict at `mneme-core@921ec40` | Decision |
| --- | --- | --- | --- |
| `#169` | Flat-curve gate (`1k/10k/100k`, `<= 2×` p50, save p95 `<= 50 ms`, `load < 4`) | **FAIL** (`10k/1k` ratios `6.8×–12.3×`; save p95 `2,502 ms`; 100k unrun; load `> 4`) | Gate working (with `provenance.rs` fix); curve NOT flat |
| `#17` | Sustained 4k warm-private commit (`>= 10%` median gain, `<= +10%` p95 on tmpfs & ZFS) | **DIAGNOSTIC PASS** (`-91.7%` tmpfs, `-82.2%` ZFS; p95 `-88.7%` / `-77.0%`) | Needs quiet-host (`load < 4`) 66-phase paired run to formally close |
| `#173` | Operations cost what they change, not vault size | **PARTIAL / OPEN** (store commit, recall warm, Datalog IVM/provenance flat; desktop open/save/refresh/history/startup & memory ingest still `O(N)`) | **Keep open** until `mneme-doc`, `Workspace::recover`, `mneme-desktop`, and `Engine::commit_inner` stop full-snapshot reads |
| `#172` | Hold new capabilities until `#169` passes | **HOLD REMAINS ACTIVE** (`#169` failed) | Recommend owner **keep hold** until desktop/doc O(N) tail is eliminated |
| `#182` | Roadmap tracker (Waves 1–14) | Core features landed; `#17`, `#173`, `#172` scaling closeout still open | **Keep open** pending `#173` / `#172` |

Local receipts retained under `~/.cache/mneme-bench/audit-921ec40` (and `/tmp/mneme-sustained-921ec40`
for tmpfs): `seed-1000.json` (`43de27889ff26436cc074ed9e8e4b595a399c8ef708de8650cb687e80ff27289`),
`measure-1000.json` (`755196940aec881a422b2006f507bff1c3a62040d0aec8e70d066a78e5bb78ca`),
`seed-10000.json` (`dfe230d358907944b9c281e1ce2c178172c347c0c17f40d0c04939ca49a7070c`),
`measure-10000.json` (`f18da36e649aebe4da19d4caac36a2dd665d7d9334627848e03c281c256ca02f`),
`gate.json` (`d4db9988781af742dd6c1d1640a403413775f6719143288757473dc06d109841`),
`epistemic-1k.json` (`3b8140012e1a1e4b17d5f64a307117b952ac08d67ae1797461ca6b015c2cff3a`),
`sustained-zfs/measure.json` (`456e90072fec34a3a84a282d506a999cdf58134971602de8779c8fefe87ea4d0`),
`sustained-zfs/mixed-2.json` (`a9bb6ff178f44229fef02415223e9ef518d1e32447e1b4b850fdb846a197ec95`),
tmpfs `measure.json` (`65f23cc8351d8ac9a6471b3f956361b2f79988fced6c3287d7b2450bc35d9a42`),
and tmpfs `mixed.json` (`2c2d1b8fb0d07b1aededc99a0ba07accba09d9f93d36c8f43bcd9d52e0a01316`).

### Wave 15 Flat-Curve Verification (`mneme@a5ff51d3`, `mneme-core@96f0815`, 2026-12-10)

Measured 2026-12-10 on `aspen3` (`x86_64-linux`, 32 vCPUs, ZFS dataset
`zroot/cache` single-mount `storage_split: false`, plus `tmpfs` under `/tmp`)
using `--release` binaries compiled from clean
`OnixResearch/mneme@a5ff51d387e2ebd0ce7500a9ca1b0129a99a7d26`, pinned
`OnixResearch/mneme-core@96f0815ac4ff6745559761ce25e7af573f8adbd7`
(`Cargo.lock` BLAKE3 `7ebf631a95ee2cd2c565d12e556ea28a07babff48ec9e5ade02e3e2e6a876482`),
and clean flake-pinned `vendor/rats@6be26efd727611b10232fb6657653ea2b15ff651`
(`provenance: Pass` on every measured `#169` tier). Host one-minute load
remained above the `< 4.00` quiet-host admission cap (`6.03–8.53` across timed
endpoints), so admission checks are **diagnostic** rather than formally
admitted.

Wave 15 eliminated all four `O(N)` full-snapshot scan bottlenecks diagnosed in
Wave 14 (`mneme-store` O(1) clean-head `Workspace::recover` + lazy Merkle
`SnapshotHandle`, `mneme-doc` targeted `DocumentHandle`, `mneme-memory`
delta-scoped `Engine::commit_inner`, and `mneme-desktop` `HeadPin` /
`current_record` point reads).

#### Wave 15 first-journey stage profiler (`#169`, ZFS, `warmup=2`, `samples=10`)

Commands:

```bash
CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release -p mneme-eval \
  --example first-journey-stages --example epistemic-benchmark --example sustained
RUN="$HOME/.cache/mneme-bench/w15-96f0815"
driver="$RUN/bin/first-journey-stages"
"$driver" seed --vault "$RUN/vault-1000" --notes 1000 --seed 169 --json "$RUN/seed-1000.json"
"$driver" measure --vault "$RUN/vault-1000" --warmup 2 --samples 10 --json "$RUN/measure-1000.json"
"$driver" seed --vault "$RUN/vault-10000" --notes 10000 --seed 169 --json "$RUN/seed-10000.json"
"$driver" measure --vault "$RUN/vault-10000" --warmup 2 --samples 10 --json "$RUN/measure-10000.json"
timeout --signal=TERM 600 "$driver" seed --vault "$RUN/vault-100000" --notes 100000 --seed 169 --json "$RUN/seed-100000.json"
"$driver" gate --tier-1k "$RUN/measure-1000.json" --tier-10k "$RUN/measure-10000.json" --json "$RUN/gate.json"
```

Binary SHA-256: `9ade8b4e3ebf138a93e4c8e03f60950c1e5b053560f715dd8807f62f00269b31`.
Seeding took `14.11 s` (`write_ns` `0.02 s`, `import_ns` `2.50 s`, `history_ns`
`11.59 s`) at 1,000 notes and `66.98 s` (`write_ns` `0.18 s`, `import_ns`
`41.14 s`, `history_ns` `25.65 s`) at 10,000 notes (`import_ns` grew `16.43×`
for `10×` notes, or `1.64×` per 500-note batch). The 100,000-note seeding
attempt was cleanly aborted at the 600 s cap (`exit 124`, host load `6.34` at
start) after importing **57,000 / 100,000 notes** (`114 / 200` 500-note batches,
`114,000` open membership rows), with `ledger.sqlite3` reaching `1.32 GiB`
(`1,418,612,736` bytes plus `45.4 MiB` WAL) and `merkle_map_nodes` reaching
`267,666` rows (`1.10 GiB`, avg `4,122` bytes/node). Per-batch commit duration
in `vault-100000` grew from `1.15 s` (batch 1, 500 notes) to `1.98 s` (batch 10,
5k), `2.85 s` (batch 20, 10k), `3.13 s` (batch 40, 20k), `4.49 s` (batch 55,
27.5k), `11.61 s` (batch 100, 50k), and `9.71 s` (batch 114, 57k).

| Operation | Wave 14 10k p50 / p95 (ms) | Wave 15 1k p50 / p95 (ms) | Wave 15 10k p50 / p95 (ms) | Wave 15 10k/1k p50 ratio | Wave 14 -> Wave 15 10k speedup | `#169` threshold | Result |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- |
| `startup_recovery` | 396.522 / 437.078 | 1.002 / 1.127 | **0.945 / 1.388** | **0.94×** | **419.6×** | `<= 2×` at 100k | **FLAT (1k–10k)** |
| `open_note` | 224.699 / 325.672 | 0.903 / 1.035 | **0.944 / 0.983** | **1.05×** | **238.0×** | `<= 2×` at 100k | **FLAT (1k–10k)** |
| `save` | 1,818.824 / 2,502.122 | 10.668 / 15.309 | **23.013 / 25.616** | **2.16×** | **79.0×** (`97.7×` p95) | `<= 2×` at 100k; p95 `<= 50 ms` | **p95 PASS** (`25.6 ms`); ratio `2.16×` |
| `refresh` | 225.933 / 321.037 | 0.862 / 1.022 | **0.943 / 1.004** | **1.09×** | **239.6×** | `<= 2×` at 100k | **FLAT (1k–10k)** |
| `history_page` | 206.347 / 302.261 | 1.368 / 1.552 | **1.617 / 1.719** | **1.18×** | **127.6×** | `<= 2×` at 100k | **FLAT (1k–10k)** |

One-minute host load was `8.53 -> 8.17` (`admitted 0/12`) at 1,000 notes and
`6.70 -> 6.57` (`admitted 0/12`) at 10,000 notes. Combined gate output:
`scaling gate passed: false` (`provenance` **Pass** on 1k & 10k; `report_valid`
**Pass** on 1k & 10k; `save_p95` at 10k **Pass** at `25,616,043 ns <= 50,000,000 ns`;
`report_valid` / `p50_ratio` / `save_p95` on 100k **Fail** due to 100k seed
timeout; `admission` **Fail** due to host load `> 4.00`).

Median-call `HookedSave` stage diagnostics at 10,000 notes (1,000 notes in
parentheses) vs Wave 14:

| `save` stage (`HookedSave`) | Wave 14 10k (ms) | Wave 15 1k (ms) | Wave 15 10k (ms) | Wave 15 10k/1k |
| --- | ---: | ---: | ---: | ---: |
| `save.document` | 289.3 | 2.654 | 5.406 | 2.04× |
| `commit.prepare` | 18.9 | 2.805 | 6.646 | 2.37× |
| `commit.manifest` | 11.2 | 1.413 | 7.741 | **5.48×** |
| `commit.transaction` | 2.9 | 1.541 | 2.032 | 1.32× |
| `publication.prepare` | 0.43 | 0.260 | 0.319 | 1.23× |
| `publication.replace` | 0.63 | 0.534 | 0.588 | 1.10× |
| `save.finish` | 2,040.7 | 2.001 | 4.723 | 2.36× |

Remaining scaling bottlenecks diagnosed in source:

1. **Uncached `merkle_map_nodes` walks and SQLite page-cache spill on `save` (`mneme-core`):**
   - `startup_recovery` (`0.94×`), `open_note` (`1.05×`), `refresh` (`1.09×`), and `history_page` (`1.18×`) stay completely flat around `0.9–1.6 ms` because `mneme-desktop` routes them through `Workspace::current_record` (`record_membership` primary-key index) without walking `merkle_map_nodes`.
   - Every `save` stage that still grew `2.0×–5.5×` walks `merkle_map_nodes` (which grew `16×` in bytes from `7.06 MiB` at 1k to `112.7 MiB` at 10k, exceeding SQLite's default 2 MiB page cache):
     - `mneme-core/crates/mneme-store/src/coordinator/planning.rs:717-747` (`plan_incremental`) and `searchtree.rs:430-438,579-746`: `commit.manifest` (`1.413 -> 7.741 ms`, `5.48×`) runs 2 `record_tree` + ~6 `blob_tree` walks/rebuilds against `merkle_map_nodes`, decoding and re-verifying every ~15-entry node on each path.
     - `mneme-core/crates/mneme-store/src/coordinator/planning.rs:523-527` (`incremental_base`): `commit.prepare` (`2.805 -> 6.646 ms`, `2.37×`) walks `record_tree` for each touched record before staging blobs.
     - `mneme-core/crates/mneme-doc/src/lib.rs:765,2252,3769` (`TargetedContext::open`, `commit_new_save`, `revision_from_outcome`) and `mneme-store/src/coordinator/reads.rs:1282-1290,1633` (`SnapshotHandle::get` -> `serve_v2_record`): `save.document` (`2.654 -> 5.406 ms`, `2.04×`) and `save.finish` (`2.001 -> 4.723 ms`, `2.36×`) walk `merkle_map_nodes` with a fresh uncached `MapTree` per `get()` call even when reading the live head revision (whereas `mneme-desktop`'s `load_scoped_document` in `save.finish` only takes `~0.9 ms`).
2. **Batch import `merkle_map_nodes` amplification and per-document uncached reads blocking 100k seeding (`mneme-core` + `mneme-desktop`):**
   - `mneme-core/crates/mneme-store/src/coordinator/planning.rs:724-747` + `searchtree.rs:579-629`: `apply_record` and `apply_blobs` upsert 500-note batches (`2,000` random keys) one key at a time, writing `~2,350` immutable Merkle nodes (`~9.7 MiB`) per 500-note batch (`267,666` rows / `1.10 GiB` after 114 batches = 57k notes) and re-encoding shared upper-level nodes on every key instead of performing a sorted batch tree update.
   - `mneme-core/crates/mneme-doc/src/lib.rs:2050-2063,2079-2091` (`Documents::import_working_files` / `commit_batch`): calls `SnapshotHandle::get` (`serve_v2_record`) 500–1,000+ times per batch with a fresh uncached `MapTree` per call against the `1.32 GiB` SQLite file.
   - `crates/mneme-desktop/src/notes.rs:426-431` (`Vault::sync_folder`): fixed `500`-file `FOLDER_IMPORT_BATCH` commits create 200 sequential full-height Merkle-tree snapshots for 100k notes.
3. **Diagnostic `Replay` harness staleness (`mneme-eval`, does not affect timed p50/p95 or gate verdict):**
   - `crates/mneme-eval/src/entry/scalingstages/diagnostics.rs:202-204,229` still replays pre-Wave-15 `Documents::current_reads()` (`1,038 ms` / `1,401 ms` at 10k) and `workspace.snapshot()` (`132 ms` at 10k) after the timed calls, even though the timed desktop endpoints themselves now complete in `0.94–1.62 ms`. (`startup_recovery` Replay calls `workspace.recover()` directly and matched the flat curve at `0.858 ms` at 1k -> `1.073 ms` at 10k.)

#### Wave 15 epistemic integrity and recall scaling (`#181`, `#60`)

Command:

```bash
"$HOME/.cache/mneme-bench/w15-96f0815/bin/epistemic-benchmark" run \
  --tiers 100,500,1000 \
  --json "$HOME/.cache/mneme-bench/w15-96f0815/epistemic-1k.json" \
  --markdown "$HOME/.cache/mneme-bench/w15-96f0815/epistemic-1k.md"
```

Report digest: `blake3:d08aaaaa39f30fc823cc31eb409c65bf5ba196b89e6253e267c4e98f51b860d2`
(host load `6.13`; entire 5-dimension + 3-tier run finished in `~4 s`). All
five epistemic integrity dimensions and all three scaling tiers passed with
**0 epistemic violations**, `warm_recall_rebuilt_index = 0`, and `20/20` recall
hits per tier:

| Notes | Wave 14 `ingest` p50 (ms) | Wave 15 `ingest` p50 / p95 (ms) | `recall_cold` (ms) | `recall_warm` p50 / p95 (ms) | `retraction` p50 / p95 (ms) | Storage (MiB) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 14.128 | **0.843 / 1.201** (`1,153 ops/s`) | 9.684 | **0.606 / 0.647** (`1,639 ops/s`) | 9.898 / 11.265 | 6.38 |
| 500 | 49.065 | **1.098 / 1.425** (`917 ops/s`) | 45.460 | **1.313 / 1.536** (`727 ops/s`) | 34.452 / 36.982 | 17.10 |
| 1,000 | 84.748 | **1.175 / 1.851** (`818 ops/s`) | 90.637 | **2.170 / 2.525** (`437 ops/s`) | 72.728 / 81.018 | 34.78 |

Delta-scoped `Engine::commit_inner` (`mneme-core@90475a0c`) flattened `ingest`
from `14.128 -> 49.065 -> 84.748 ms` (`6.0×`) to **`0.843 -> 1.098 -> 1.175 ms`**
(`1.39×` across `10×` notes, **72.1× faster** at 1,000 notes, `818 ops/s`).
Warm recall stays well below `5 ms` (`2.170 ms` p50 / `2.525 ms` p95 at 1,000
notes, `437 ops/s`). Note that `retraction` (`9.9 -> 34.5 -> 72.7 ms`) still
scales with corpus size because retraction and counterfactual verification
evaluate full belief views.

#### Wave 15 sustained workload (`#17`, 4,000 live records, `fixtures/evaluation/workloads/sustained.json`)

Commands:

```bash
SUST="$HOME/.cache/mneme-bench/w15-96f0815/bin/sustained"
CFG="fixtures/evaluation/workloads/sustained.json"
for DIR in /tmp/mneme-sustained-w15-96f0815 "$HOME/.cache/mneme-bench/w15-96f0815/sustained-zfs"; do
  "$SUST" seed "$CFG" "$DIR/ws-seed" "$DIR/seed.json"
  cp -a "$DIR/ws-seed" "$DIR/ws-measure" && "$SUST" measure "$CFG" "$DIR/ws-measure" "$DIR/measure.json"
  cp -a "$DIR/ws-seed" "$DIR/ws-mixed"   && "$SUST" mixed   "$CFG" "$DIR/ws-mixed"   "$DIR/mixed.json"
done
```

Single-arm measurement under one-minute host load `6.24 -> 6.29 -> 6.03` (not a
paired quiet-host `< 4.00` 66-phase A/B run). All `321/321` `measure` samples
and `36/36` `mixed` samples passed with `0` failures on both `tmpfs` and ZFS:

| Operation (`measure`, 40 reps) | Wave 14 tmpfs / ZFS p50 (ms) | Wave 15 tmpfs p50 / p95 (ms) | Wave 15 ZFS p50 / p95 (ms) | vs quiet baseline `9e412dab` (`65.444 / 78.328 ms` p50) |
| --- | ---: | ---: | ---: | ---: |
| `single-record-commit (warm-private)` | 5.429 / 13.961 | **2.436 / 3.318** | **5.452 / 7.199** | **-96.3% / -93.0%** p50 (**-95.4% / -92.5%** p95) |
| `identical-replay (warm-private)` | 0.105 / 0.139 | 0.058 / 0.073 | 0.061 / 0.096 | — |
| `snapshot (shared-cache-new-handle)` | 31.245 / 39.127 | 13.532 / 19.092 | 16.683 / 20.366 | — |
| `snapshot (warm-private)` | 227.422 / 270.191 | 77.279 / 98.282 | 91.904 / 132.182 | — |
| `histories (warm-private)` | 53.928 / 65.294 | 24.984 / 31.705 | 30.716 / 35.819 | — |

On `sustained mixed` (4 cycles, `36/36` passed on both media, `0` failures):
`record-source-episode-claim` p50 dropped to `7.939 ms` on `tmpfs` (Wave 14:
`146.8 ms`) and `13.041 ms` on ZFS (Wave 14: `95.2 ms`); `acceptance` `4.566` /
`8.741 ms`; `correction` `5.308` / `8.307 ms`; `checkpoint` `4.026` /
`4.429 ms`; `recall` `68.477` / `81.397 ms`; `consolidation` `102.712` /
`129.959 ms`; `forget` `90.719` / `113.181 ms`; `cleanup-resume` `0.035` /
`0.043 ms` (peak RSS `107.4 MiB` tmpfs / `106.5 MiB` ZFS).

#### Wave 15 closeout verdict matrix (`#169`, `#17`, `#173`, `#172`, `#182`)

| Issue | Gate / Criterion | Measured verdict at `mneme@a5ff51d3`, `mneme-core@96f0815` | Decision |
| --- | --- | --- | --- |
| `#169` | Flat-curve gate (`1k/10k/100k`, `<= 2×` p50, save p95 `<= 50 ms`, `load < 4`, clean provenance) | **FAIL** (`provenance`: **PASS**; 10k `save_p95`: **PASS** `25.616 ms <= 50 ms`; `startup_recovery`/`open_note`/`refresh`/`history_page` flat at `0.94×–1.18×` and `0.9–1.6 ms`; fails on 100k seed timeout at `57k/100k` notes, `save` 10k/1k ratio `2.16× > 2.0×`, and host load `> 4.00`) | **Keep open**; fix `merkle_map_nodes` batch upsert + `MapTree` / SQLite cache + live-head `TargetedContext` reads, then re-run admitted 3-tier gate under `load < 4.00` |
| `#17` | Sustained 4k warm-private commit (`>= 10%` median gain, `<= +10%` p95 on tmpfs & ZFS) | **DIAGNOSTIC PASS** (`-96.3%` tmpfs, `-93.0%` ZFS p50; `-95.4%` / `-92.5%` p95; `36/36` mixed pass on both media) | Needs quiet-host (`load < 4.00`) 66-phase paired run to formally close |
| `#173` | Operations cost what they change, not vault size | **SUBSTANTIALLY MET / OPEN** (all four Wave 14 `O(N)` snapshot scans eliminated: `startup_recovery`, `open_note`, `refresh`, `history_page`, and memory `ingest` are flat; remaining growth is `merkle_map_nodes` cache spill on `save` (`2.16×` at 10k) and 100k batch seeding, plus epistemic `retraction`) | **Keep open** until `save` clears `<= 2×` across `1k -> 100k` and 100k seeding completes cleanly |
| `#172` | Hold new capabilities until `#169` passes | **HOLD REMAINS ACTIVE** (`scaling gate passed: false` until 100k tier + `save` slope + `load < 4.00` pass) | Recommend owner **keep hold** until `#169` emits `scaling gate passed: true` |
| `#182` | Roadmap tracker (Waves 1–15) | Wave 15 flat-curve cuts achieved `72×–420×` speedups; `#169`, `#17`, `#173`, `#172` closeout remains open pending 100k Merkle-node polish & quiet-host run | **Keep open** pending `#169` / `#17` / `#173` / `#172` |

Local receipts retained under `~/.cache/mneme-bench/w15-96f0815` (and
`/tmp/mneme-sustained-w15-96f0815` for `tmpfs`): `seed-1000.json`
(`eacaed1a18a6740de188c6a2c3ca40eccbf3995404043224d0ed231e75f42a12`),
`measure-1000.json` (`771b9134c8cad2394de2a051c7a5fd4c967def8628889aea45757ad6fcd628ec`),
`seed-10000.json` (`d8a9ec90d6022ac3cdb3aaa9e981dc82f6adacbe7803ae2391dd8403ff3b92b8`),
`measure-10000.json` (`e726bedb402949341ecbf2dac1aba604e690adbdcd27802dd8a506f078028c6b`),
`gate.json` (`5f0e00a628afcc29e93535b5ce9943ece9cabe6b5272af5965fd3f0d101b116e`),
`epistemic-1k.json` (`ce7dedfea90d30512ddb94891aa2487e30579bb533e71e04d505b320efa7ea9f`),
`sustained-zfs/measure.json` (`73bb0eebe468b428cb7fef6f79f976f1b4192a772da6a0bd10b38eb10fe15810`),
`sustained-zfs/mixed.json` (`5eb6b9c04ae329f422243cb46c7dfbc3faee129252f250e0a7031e4fa09681`),
tmpfs `measure.json` (`576ba70cb9042452fc8e3d695ef7dc320a9ea921f74a69ebf160ddc0adf4a410`),
and tmpfs `mixed.json` (`ac1027ed605b3123833c40ca8731174a24c7edca74d8f94c12dde34d25b95816`).

### Wave 18 Three-Tier 100k Scaling Verification (`mneme@022f2a16`, `mneme-core@c04ed08d`, 2026-12-10)

Measured 2026-12-10 on `aspen3` (`x86_64-linux`, 32 vCPUs, ZFS `zroot/cache`
single-mount `storage_split: false` and `tmpfs` `/tmp`) using `--release`
binaries compiled from `OnixResearch/mneme@022f2a161ae75bef66aa022bcd8b670e3986e9b6`
and pinned `OnixResearch/mneme-core@c04ed08dfff10e8a8a40a73eea81bccc29e2f4d2`
(adding `records_revision_id` and `revisions_hlc` indexes, at-rest `MMZ2` zstd
`merkle_map_nodes` compression, zero-alloc `manifestv2` parsing, `LEFT JOIN blobs`,
and cached `DocumentView` reuse).

**Host & provenance disclosure:** Competing `lean` and `rustc` jobs on `aspen3`
pushed one-minute host load to `29.47–32.80` during `#169` (`41.04` during `#17`),
so `admission` failed on all three `#169` tiers and ZFS `commit.transaction` fsync
latency spiked (`23.5 ms` at 1k, `25.5 ms` at 100k). Additionally, the shared
`vendor/rats` checkout was at `3445a1f953c69864d136596f9bce9a3d81a4b32e+dirty`
instead of flake pin `6be26efd727611b10232fb6657653ea2b15ff651`, marking
`provenance: diagnostic`. This run is therefore an honest loaded-host diagnostic,
not a quiet-host qualification.

#### Wave 18 first-journey stage profiler (`#169`, ZFS, `warmup=2`, `samples=10`)

Binary SHA-256 (`first-journey-stages`):
`d58d84174231b3647a4f8216c5140fcb98b8e18644a057de434b78f132e8852f`.

Seeding footprints on ZFS (note `1.5 GiB` 100k ledger — **~2× smaller** than
Wave 17's `2.96 GiB`, and `10k` seeded in `33 s` / `82 MiB` vs `64.1 s` / `155.4 MiB`):

| Tier | `write_ns` | `import_ns` | `history_ns` | Final `ledger.sqlite3` |
| ---: | ---: | ---: | ---: | ---: |
| 1,000 | `0.02 s` | `1.53 s` | `6.40 s` | `11 MiB` (vs `15.27 MiB` W17) |
| 10,000 | `0.18 s` | `19.57 s` | `12.60 s` | `82 MiB` (vs `155.36 MiB` W17) |
| 100,000 | `2.19 s` | `1,155.96 s` | `294.64 s` | **`1.5 GiB`** (vs `2.96 GiB` W17) |

Three-tier latency and gate results on ZFS (`load1 = 29.47–32.80`):

| Operation | 1,000 p50 / p95 (ms) | 10,000 p50 / p95 (ms) | 100,000 p50 / p95 (ms) | `replayed_snapshot_reads` (1k/10k/100k) | `#169` gate result |
| --- | ---: | ---: | ---: | :---: | --- |
| `startup_recovery` | 4.075 / 12.060 | 2.899 / 3.338 | **1.434 / 1.807** | **`0 / 0 / 0`** | **PASS** `p50_ratio` (`<= 2×`) |
| `open_note` | 1.867 / 3.439 | 1.387 / 1.953 | **3.455 / 6.082** | **`0 / 0 / 0`** | **PASS** `p50_ratio` (`<= 2×`) |
| `save` | 32.355 / 145.568 | **14.625 / 28.880** | 72.449 / 255.881 | `null` (`HookedSave`) | 10k `save_p95` **PASS** (`28.88 <= 50 ms`); 100k `p50_ratio` & `save_p95` **FAIL** (ZFS fsync under load 31) |
| `refresh` | 2.134 / 2.972 | 1.327 / 1.672 | **3.189 / 5.941** | **`0 / 0 / 0`** | **PASS** `p50_ratio` (`<= 2×`) |
| `history_page` | 5.706 / 38.259 | 4.966 / 5.885 | **10.984 / 26.353** | **`0 / 0 / 0`** | **PASS** `p50_ratio` (`<= 2×`, improved from Wave 17 fail) |

- All four replayed operations (`startup_recovery`, `open_note`, `refresh`,
  `history_page`) now report **`replayed_snapshot_reads = 0`** across 1k, 10k,
  and 100k notes and **pass `p50_ratio <= 2×`** through 100,000 notes.
- At 10k notes, `save` dropped from `23.709 / 37.044 ms` (Wave 17) to
  **`14.625 / 28.880 ms`** (`commit.prepare` `2.119 ms`, `commit.manifest`
  `1.720 ms`, `save.document` `2.563 ms`, `commit.transaction` `2.827 ms`).
- On `mneme-core@c04ed08d`'s isolated `mneme-doc` `scaleprofile` benchmark
  (same host, no competing `lean` I/O), 100k `save(shared)` measured `4.260 ms`
  (`1.52×`), 100k `save(cold)` `4.941 ms` (`1.54×`), 100k `history_page`
  `1.134 ms` (`1.40×`), and 100k import `104.2 s` (`1,420 MiB` ledger).
- **Combined `gate.json` verdict:** `passed: false` (**9/17 Pass, 5 Fail, 3 Diagnostic** —
  fails on 100k `save` `p50_ratio` and `save_p95`, plus `admission` on 1k/10k/100k;
  `provenance` diagnostic on `vendor/rats`). `#169`, `#17`, `#173`, `#172`, and
  `#182` remain open pending a clean-`vendor/rats`, quiet-host (`load1 < 4.00`)
  qualification run.

#### Wave 18 sustained workload (`#17`, 4,000 live records, loaded host `load1 = 41.04`)

Binary SHA-256 (`sustained`):
`2d820dd519993b2bf7ff6d81b86bd05eaaab4b9f1eeeecd6f31a9d42cd8c5b4b`. All `23/23`
`seed`, `321/321` `measure`, and `36/36` `mixed` samples succeeded (`0` failures);
`measure` ledger shrank from `6.87 MiB` (Wave 17) to **`4.82 MiB`** (`5,050,368 B`,
WAL `0 B`, peak RSS `74.4 / 75.4 MiB` tmpfs/ZFS):

| Operation (`measure`, 40 reps, `load1 = 41.04`) | tmpfs p50 / p95 (ms) | ZFS p50 / p95 (ms) |
| --- | ---: | ---: |
| `single-record-commit (warm-private)` | **2.275 / 3.524** (`-98.0%` vs `113.0 ms`) | **12.821 / 63.516** (loaded ZFS) |
| `identical-replay (warm-private)` | 0.088 / 0.126 | 0.126 / 0.250 |
| `snapshot (shared-cache-new-handle)` | 25.732 / 33.182 | 31.333 / 46.774 |
| `histories (warm-private)` | 34.838 / 56.210 | 50.907 / 85.231 |

Local receipts retained under `~/.cache/mneme-bench/w18-c04ed08d` (and
`/tmp/mneme-sustained-w18-c04ed08d`): `seed-1000.json`
(`1847f519d4ce88a026ddb32fb9bbb92d866a0afc70eb71d670b6493c1f4a9975`),
`measure-1000.json` (`133ff8217d41b7c8447ecb8f409e9063fb690cc2e9e6aefd1b820caa2c9a96fe`),
`seed-10000.json` (`99246f23db01c22ad0c593f4642c98abbb62753e0219b2ee128840efc11acae3`),
`measure-10000.json` (`eb2fa7f21922094cc8704d98bd63b17ae6e17c4ccf9d825ae05281eeae09f306`),
`seed-100000.json` (`3a947be8befd4c66925ee4c0329936543b1ca42a98c05d03f00a4d03baffffd6`),
`measure-100000.json` (`b631c5032708cc5b2b5c377f2442a2c53fe7a1dd21820b736c5730d964439a49`),
`gate.json` (`7a186e8e3db40c674849d7f43ec8cd4d60fd973bac5492e7a335748e0e127de5`),
`sustained-zfs/measure.json` (`6d7c53186cfd4fe1f7aa01bf782140b726fbe2c13a0818c82748dd00528eedb2`),
`sustained-zfs/mixed.json` (`dc2e7412abfc4430e3aa01f20e3ad3bb4f0b23837d19650ea713810a1d788ce2`),
tmpfs `measure.json` (`9b7c2c7cd297862591330ce6a146744e7466365aea5971007e9558c16ca30414`),
and tmpfs `mixed.json` (`120d2daf20b9e82668e9c615825a668a77defc6b7b520c619535027cbd155449`).

### Wave 17 Full Three-Tier 100k Scaling Verification (`mneme@d440b164`, `mneme-core@2033ef0c`, 2026-12-10)

Measured 2026-12-10 on `aspen3` (`x86_64-linux`, 32 vCPUs, ZFS dataset
`zroot/cache` single-mount `storage_split: false`, plus `tmpfs` under `/tmp`)
using `--release` binaries compiled from clean
`OnixResearch/mneme@d440b1649c461586763ecd6825797342ef15315d`, pinned
`OnixResearch/mneme-core@2033ef0c08315071da5459bb4b64a5d715dec0e2`
(`Cargo.lock` BLAKE3 `fc328f996412f7fb009f289e92bfa400d3f548d01a78bcb13577dbf9fd964d6f`),
and clean flake-pinned `vendor/rats@6be26efd727611b10232fb6657653ea2b15ff651`
(`provenance: pass`, `report_valid: pass`, and `comparable: pass` across all
three `#169` tiers). Host one-minute load remained above the `< 4.00` quiet-host
admission limit (`8.69–15.61` across timed `#169` calls; `8.22–10.06` during
`#17`), so admission fails on all three `#169` tiers and the `#17` numbers are
single-arm observations rather than a paired quiet-host A/B qualification.

This run completes the **first full 1,000 / 10,000 / 100,000-note three-tier
measurement and combined `gate` evaluation** on ZFS.

#### Wave 17 first-journey stage profiler (`#169`, ZFS, `warmup=2`, `samples=10`)

Commands:

```bash
CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release -p mneme-eval \
  --example first-journey-stages --example sustained
RUN="$HOME/.cache/mneme-bench/w17-2033ef0c"
mkdir -p "$RUN/bin"
cp "$PWD/target/release/examples/first-journey-stages" "$RUN/bin/first-journey-stages"
cp "$PWD/target/release/examples/sustained" "$RUN/bin/sustained"
driver="$RUN/bin/first-journey-stages"
for N in 1000 10000 100000; do
  "$driver" seed --vault "$RUN/vault-$N" --notes "$N" --seed 169 --json "$RUN/seed-$N.json"
  "$driver" measure --vault "$RUN/vault-$N" --warmup 2 --samples 10 --json "$RUN/measure-$N.json"
done
"$driver" gate \
  --tier-1k "$RUN/measure-1000.json" \
  --tier-10k "$RUN/measure-10000.json" \
  --tier-100k "$RUN/measure-100000.json" \
  --json "$RUN/gate.json"
```

Binary SHA-256: `c5cd32f301fa1b5c24cbe1885475f56f59cecf7dc510da67617138f583ca0c1d`.
Wall-clock seeding durations and ledger footprints on ZFS:

| Tier | Wall-clock `seed` | `write_ns` | `import_ns` | `history_ns` | Final `ledger.sqlite3` |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | `12.13 s` | `0.02 s` | `1.78 s` | `10.31 s` | `15.27 MiB` |
| 10,000 | `64.14 s` | `0.18 s` | `38.40 s` | `25.51 s` | `155.36 MiB` |
| 100,000 | **`1,580.51 s`** (`26m 20.5s`) | `2.04 s` | `1,411.56 s` | `166.67 s` | `2.96 GiB` (`583,369` `merkle_map_nodes`, `2.36 GiB`) |

Three-tier latency and gate results on ZFS (`1k` load `15.61`, `10k` load
`10.63–10.78`, `100k` load `8.69–8.93`):

| Operation | 1,000 p50 / p95 (ms) | 10,000 p50 / p95 (ms) | 100,000 p50 / p95 (ms) | 10k/1k p50 | 100k/1k p50 | `replayed_snapshot_reads` (1k/10k/100k) | `#169` gate result |
| --- | ---: | ---: | ---: | ---: | ---: | :---: | --- |
| `startup_recovery` | 0.962 / 1.712 | 2.052 / 4.757 | **1.302 / 1.938** | 2.13× | **1.35×** | `1 / 1 / 1`\* | **PASS** `p50_ratio` (`<= 2×`) |
| `open_note` | 0.866 / 1.114 | 1.518 / 2.591 | **1.690 / 2.310** | 1.75× | **1.95×** | **`0 / 0 / 0`** | **PASS** `p50_ratio` (`<= 2×`) |
| `save` | 9.648 / 24.683 | 23.709 / **37.044** | **47.591 / 56.927** | 2.46× | **4.93×** | `null` (`HookedSave`) | 10k `save_p95` **PASS**; 100k `p50_ratio` **FAIL** & 100k `save_p95` **FAIL** (`56.927 > 50 ms`) |
| `refresh` | 0.894 / 1.067 | 1.411 / 1.844 | **1.635 / 2.399** | 1.58× | **1.83×** | **`0 / 0 / 0`** | **PASS** `p50_ratio` (`<= 2×`) |
| `history_page` | 1.352 / 1.809 | 2.532 / 3.410 | **2.888 / 4.163** | 1.87× | **2.14×** | **`0 / 0 / 0`** | **FAIL** `p50_ratio` (`2.888 ms > 2.704 ms`, `+6.8%` over `2×`) |

\* **Replay diagnostic confirmation:** `open_note`, `refresh`, and
`history_page` all confirmed **`replayed_snapshot_reads = 0`** across 1k, 10k,
and 100k notes after the Wave 17 `diagnostics.rs` update (`0a498270`), with
replayed stages completing in `0.6–1.6 ms` even at 100,000 notes.
`startup_recovery` still reports `replayed_snapshot_reads = 1` solely because
`crates/mneme-eval/src/entry/scalingstages/diagnostics.rs:184` (`replay_startup`)
hardcodes `reads_snapshot: true` on `recovery` with a pre-Wave-15 comment, even
though `Workspace::recover` is now O(1) (`1.291 -> 1.283 -> 1.194 ms` across
1k/10k/100k).

**Combined `gate` JSON verdict:** `passed: false` (**11/17 Pass, 6/17 Fail**):

- **Pass (11):** `report_valid` (1k, 10k, 100k), `comparable`, `provenance`
  (1k, 10k, 100k), `p50_ratio` for `startup_recovery` (`1,301,612 <= 1,923,016 ns`),
  `open_note` (`1,690,328 <= 1,731,858 ns`), and `refresh`
  (`1,635,346 <= 1,787,402 ns`), and `save_p95` at 10k
  (`37,044,254 <= 50,000,000 ns`).
- **Fail (6):** `p50_ratio` for `save` (`47,591,384 > 19,295,860 ns`, `4.93×`),
  `p50_ratio` for `history_page` (`2,888,216 > 2,703,636 ns`, `2.14×`),
  `save_p95` at 100k (`56,927,157 > 50,000,000 ns`), and `admission` on all
  three tiers (`1561`, `1078`, `893` centis vs `< 400` limit).

Median-call `HookedSave` stage diagnostics across `1k -> 10k -> 100k`:

| `save` stage (`HookedSave`) | 1k (ms) | 10k (ms) | 100k (ms) | 10k/1k | 100k/1k |
| --- | ---: | ---: | ---: | ---: | ---: |
| `save.document` | 1.957 | 4.408 | 7.701 | 2.25× | **3.93×** |
| `commit.prepare` | 2.434 | 4.175 | **24.090** | 1.72× | **9.90×** |
| `commit.manifest` | 2.324 | 6.648 | 8.881 | 2.86× | **3.82×** |
| `commit.transaction` | 2.061 | 2.578 | 3.568 | 1.25× | 1.73× |
| `publication.prepare` | 0.290 | 0.319 | 0.318 | 1.10× | 1.10× |
| `publication.replace` | 0.541 | 0.706 | 0.610 | 1.30× | 1.13× |
| `save.finish` | 2.032 | 2.495 | 3.292 | 1.23× | 1.62× |

At 100,000 notes, `publication.prepare`, `publication.replace`,
`commit.transaction`, and `save.finish` remain flat (`1.10×–1.73×`). The
remaining `save` tail and 100k seeding cost (`26m 20s`, `2.96 GiB` ledger) are
dominated by `commit.prepare` (`24.09 ms`, `9.90×`), `commit.manifest`
(`8.88 ms`, `3.82×`), and `save.document` (`7.70 ms`, `3.93×`) walking uncached
`merkle_map_nodes` (`583,369` rows / `2.36 GiB`) in SQLite.

#### Wave 17 sustained workload (`#17`, 4,000 live records, `fixtures/evaluation/workloads/sustained.json`)

Commands:

```bash
SUST="$HOME/.cache/mneme-bench/w17-2033ef0c/bin/sustained"
CFG="fixtures/evaluation/workloads/sustained.json"
for DIR in /tmp/mneme-sustained-w17-2033ef0c "$HOME/.cache/mneme-bench/w17-2033ef0c/sustained-zfs"; do
  "$SUST" seed "$CFG" "$DIR/ws-seed" "$DIR/seed.json"
  cp -a "$DIR/ws-seed" "$DIR/ws-measure" && "$SUST" measure "$CFG" "$DIR/ws-measure" "$DIR/measure.json"
  cp -a "$DIR/ws-seed" "$DIR/ws-mixed"   && "$SUST" mixed   "$CFG" "$DIR/ws-mixed"   "$DIR/mixed.json"
done
```

Binary SHA-256: `79f270322437162f648828a1f2395b635b6e87138975f7a980f8acd8dff15852`.
Single-arm host measurement (not the paired 66-phase quiet-host A/B harness) at
one-minute host load `10.06 -> 8.43 -> 8.22`. All `23/23` `seed`, `321/321`
`measure`, and `36/36` `mixed` samples succeeded with `0` failures on both
media:

| Operation (`measure`, 40 reps) | tmpfs p50 / p95 (ms) | ZFS p50 / p95 (ms) | vs historical baseline (`113.017 / 129.086 ms` p50; `139.141 / 152.351 ms` p95) | vs quiet baseline `9e412dab` (`65.444 / 78.328 ms` p50) |
| --- | ---: | ---: | ---: | ---: |
| `single-record-commit (warm-private)` | **1.463 / 1.880** | **4.661 / 5.530** | **-98.7% / -96.4%** p50 (**-98.6% / -96.4%** p95) | **-97.8% / -94.0%** p50 |
| `identical-replay (warm-private)` | 0.050 / 0.064 | 0.061 / 0.089 | — | — |
| `snapshot (shared-cache-new-handle)` | 12.521 / 14.835 | 17.702 / 20.568 | — | — |
| `snapshot (warm-private)` | 76.728 / 102.372 | 94.107 / 111.459 | — | — |
| `histories (warm-private)` | 23.624 / 29.059 | 30.135 / 36.657 | — | — |

Memory and storage footprints: `seed` ledger `5.59 MiB` (`5,865,472` B), WAL
`0` B, peak RSS `35.2 MiB` (tmpfs) / `35.9 MiB` (ZFS); `measure` ledger
`6.87 MiB` (`7,204,864` B), WAL `0` B, peak RSS `76.3 MiB` (`78,088` KiB,
tmpfs) / `72.9 MiB` (`74,660` KiB, ZFS); `mixed` ledger `6.80 MiB`
(`7,131,136` B), WAL `0` B, peak RSS `111.1 MiB` (`113,728` KiB tmpfs /
`113,756` KiB ZFS). On `mixed` (`36/36` pass, `0` failures):
`record-source-episode-claim` `6.928` / `11.169 ms`, `acceptance` `2.770` /
`6.695 ms`, `correction` `2.354` / `6.029 ms`, `checkpoint` `1.138` /
`2.597 ms`, `explain` `97.770` / `124.939 ms`, `recall` `68.632` / `85.340 ms`,
`consolidation` `97.523` / `130.330 ms`, `forget` `86.575` / `120.249 ms`,
`cleanup-resume` `0.030` / `0.049 ms` (tmpfs / ZFS p50).

#### Wave 17 closeout verdict matrix (`#169`, `#17`, `#173`, `#172`, `#182`)

| Issue | Gate / Criterion | Measured verdict at `mneme@d440b164`, `mneme-core@2033ef0c` | Decision |
| --- | --- | --- | --- |
| `#169` | Flat-curve gate (`1k/10k/100k`, `<= 2×` p50, save p95 `<= 50 ms`, `load < 4`, clean provenance) | **FAIL** (`passed: false`, `11/17` checks pass: `report_valid`, `comparable`, `provenance`, 10k `save_p95` `37.044 ms`, and 100k/1k `p50_ratio` on `startup_recovery` `1.35×`, `open_note` `1.95×`, `refresh` `1.83×` all **PASS**; fails on `save` 100k/1k `4.93×`, `save_p95` 100k `56.927 > 50 ms`, `history_page` 100k/1k `2.14×`, and `admission` load `8.69–15.61 >= 4.00`) | **Keep open**; eliminate `merkle_map_nodes` cache spill in `commit.prepare` / `commit.manifest` / `save.document` (and batch upsert for 100k seeding), fix `diagnostics.rs:184` `replay_startup` `reads_snapshot`, then run admitted 3-tier gate at `load < 4.00` |
| `#17` | Sustained 4k warm-private commit (`>= 10%` median gain, `<= +10%` p95 on tmpfs & ZFS) | **DIAGNOSTIC PASS** (`1.463 / 1.880 ms` tmpfs, `4.661 / 5.530 ms` ZFS: `-98.7% / -96.4%` vs historical `113.0 / 129.1 ms`, `-97.8% / -94.0%` vs quiet `9e412dab`; `321/321` measure & `36/36` mixed pass) | Needs quiet-host (`load < 4.00`) 66-phase paired A/B run to formally close |
| `#173` | Operations cost what they change, not vault size | **PARTIAL / OPEN** (`startup_recovery`, `open_note`, `refresh` confirmed `<= 2×` up to `100,000` notes with `0` replayed snapshots; `history_page` `2.14×` at `2.89 ms`; `save` still `4.93×` (`47.6 ms` p50, `commit.prepare` `9.90×`) and 100k seeding takes `1,580.5 s` with `2.36 GiB` `merkle_map_nodes`) | **Keep open** until `save` and `history_page` pass `<= 2×` at 100k and `save_p95 <= 50 ms` at 100k |
| `#172` | Hold new capabilities until `#169` passes | **HOLD REMAINS ACTIVE** (`scaling gate passed: false`) | Recommend owner **keep hold** until `#169` emits `passed: true` |
| `#182` | Roadmap tracker | First complete 3-tier 100k ZFS benchmark landed (`3/5` ops flat at 100k, `#17` `28×–77×` faster than historical baseline); `#169`, `#17`, `#173`, `#172` remain open for final `commit.prepare` / Merkle-cache cut and quiet-host admission | **Keep open** pending `#169` / `#17` / `#173` / `#172` |

Local receipts retained under `~/.cache/mneme-bench/w17-2033ef0c` (and
`/tmp/mneme-sustained-w17-2033ef0c` for `tmpfs`): `seed-1000.json`
(`147a714e498fffec183f4d292d692bd1539d14913be55697bfe2aee38cd53d47`),
`measure-1000.json` (`8c63bf8a6cbebef959d7d288e9283efb17217ce16040b3e913c842e9a18ce9ab`),
`seed-10000.json` (`b4411920331d6b5df8cbf3f6d89d48468042ec37f1a517a70ca036359bff1073`),
`measure-10000.json` (`c57de0f44896ba12ed48ad5a572716e8a8943a04e13147e47b6f18e92d0be724`),
`seed-100000.json` (`b55c36bff86463af752cc73189e62a2702d1d38023212a6fee56e03a5e9c7053`),
`measure-100000.json` (`e69ac59ac34477efbe12c010cdc4db44b7660eba30b40d626d58cbc6c88b0f01`),
`gate.json` (`48291887a86669b362c8e34cf3e0bf61cf95353a285e87c22368c378bf2853da`),
`sustained-zfs/measure.json` (`c2b3fa35f58e23b2db9f4de77d380e70feeebeabb4aeb14da2f858712154c794`),
`sustained-zfs/mixed.json` (`b3c1b3c0bce6129abf3c0d5f461e36fccd31d4c4524ee9234a1d24dd16e23cd2`),
tmpfs `measure.json` (`a4f4895e82675df62b7ad58e2f79d3398a3d123b269c9871dfabc931f06efce2`),
and tmpfs `mixed.json` (`0b67ab481c5c07ba02788c5fa28bf3761dbdc3b26e73a51996c10df60c95df80`).

## What is measured

Every LongMemEval question and every LMEB scene gets a fresh scratch workspace.
Its documents are committed in one commit as source revisions, and production
recall ranks them for the query text. The ranking is scored against the
benchmark's evidence labels with ports of the reference metric code. No reader,
judge or online model takes part.

| Retriever | What ranks the documents |
| --- | --- |
| `mneme-lexical` | Recall, lexical mode: BM25 (k1 1.2, b 0.25) over English stems, statistics from the scene's own index, plus 1 for the exact phrase |
| `mneme-vector` | Recall, vector mode: cosine over hashed character trigrams (not a learned embedding) |
| `mneme-fused` | Recall, both modes combined by reciprocal-rank fusion (`rrf-k60-v1`) |
| `bm25-split-space` | Okapi BM25 ported from `rank_bm25` 0.2.2 (k1 1.5, b 0.75, epsilon 0.25) over `str.split(" ")` tokens, the LongMemEval paper's baseline |
| `bm25-mneme-terms` | The same BM25 over Mneme's lexical terms, read from `mneme_recall::lexical_terms` |

`bm25-mneme-terms` sees exactly the terms `mneme-lexical` sees, so the gap
between those two rows is the scoring alone. For LMEB, "Official BM25" is the
benchmark's own `bm25.py` (bm25s with English stopwords and stemming), run
separately; it is a reference row, not part of the Mneme harness.

## Reproduce

The data is not in the repository. Take local copies at the pinned revisions:

```bash
REV=98d7416c24c778c2fee6e6f3006e7a073259d48f
curl -fLO "https://huggingface.co/datasets/xiaowu0162/longmemeval-cleaned/resolve/$REV/longmemeval_s_cleaned.json"
sha256sum longmemeval_s_cleaned.json   # d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442

huggingface-cli download --repo-type dataset KaLM-Embedding/LMEB \
  --revision f9d4294be4a24b8c16d6bfb59d56a6fec4bd95c0 \
  --include 'Dialogue/*' --local-dir lmeb
```

Then run, for each granularity and each LMEB dialogue task:

```bash
mneme eval benchmark longmemeval --data longmemeval_s_cleaned.json \
  --dataset-revision "huggingface.co/datasets/xiaowu0162/longmemeval-cleaned@$REV" \
  --granularity session --ranked-depth 0 --report longmemeval-s-session.json
mneme eval benchmark lmeb --task-dir lmeb/Dialogue/LoCoMo \
  --dataset-revision huggingface.co/datasets/KaLM-Embedding/LMEB@f9d4294be4a24b8c16d6bfb59d56a6fec4bd95c0 \
  --report lmeb-LoCoMo.json
```

`--retrievers` selects a subset, `--limit` ranks only the first queries (the
report then says it is incomplete), and `--ranked-depth 0` keeps whole
rankings. Each report records the size and SHA-256 of every file it read, the
reference harness revision its protocol follows, and every query's ranking and
metrics ([report schema](evaluation-schema.md#benchmark-reports)). Runs are
deterministic: two full runs of the first binary agreed on all 110,780 query
and retriever pairs, three runs of the current binary agreed on every lexical
ranking of 150 questions of two tasks, and the rankings of the retrievers the ranking
change did not touch (`bm25-split-space`, `mneme-vector`) are identical across
the two binaries for all 22,156 queries.

## LongMemEval_S

Cleaned release, 500 questions. The reference harness leaves out 30 abstention
questions and 51 questions whose evidence has no labelled user turn, so 419 are
averaged; the excluded rows remain in each report. Recall_all is the share of
questions whose evidence documents are all ranked within the cut-off; NDCG uses
the reference's own discount.

### Session level

| Retriever | Recall_all@5 | NDCG@5 | Recall_all@10 | NDCG@10 |
| --- | ---: | ---: | ---: | ---: |
| `bm25-split-space` | 0.742 | 0.772 | 0.823 | 0.794 |
| `bm25-mneme-terms` | 0.854 | 0.884 | 0.931 | 0.900 |
| `mneme-lexical` | 0.852 | 0.874 | 0.924 | 0.890 |
| `mneme-vector` | 0.621 | 0.662 | 0.749 | 0.701 |
| `mneme-fused` | 0.742 | 0.791 | 0.909 | 0.827 |

### Turn level

| Retriever | Recall_all@5 | NDCG@5 | Recall_all@10 | NDCG@10 | Recall_all@50 | NDCG@50 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `bm25-split-space` | 0.489 | 0.531 | 0.592 | 0.564 | 0.768 | 0.603 |
| `bm25-mneme-terms` | 0.661 | 0.693 | 0.754 | 0.719 | 0.909 | 0.748 |
| `mneme-lexical` | 0.671 | 0.694 | 0.745 | 0.717 | 0.902 | 0.745 |
| `mneme-vector` | 0.494 | 0.558 | 0.575 | 0.589 | 0.790 | 0.631 |
| `mneme-fused` | 0.582 | 0.635 | 0.687 | 0.666 | 0.876 | 0.701 |

### Session NDCG@10 by question type

| Question type | Questions | `bm25-split-space` | `bm25-mneme-terms` | `mneme-lexical` | `mneme-vector` | `mneme-fused` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| knowledge-update | 72 | 0.934 | 0.974 | 0.971 | 0.859 | 0.946 |
| multi-session | 121 | 0.732 | 0.877 | 0.871 | 0.672 | 0.803 |
| single-session-assistant | 5 | 0.800 | 1.000 | 1.000 | 1.000 | 1.000 |
| single-session-preference | 30 | 0.584 | 0.704 | 0.642 | 0.354 | 0.528 |
| single-session-user | 64 | 0.903 | 0.994 | 0.994 | 0.814 | 0.949 |
| temporal-reasoning | 127 | 0.768 | 0.874 | 0.863 | 0.651 | 0.785 |

## LMEB dialogue tasks

nDCG@10, the mean of the per-subset means as MTEB reports a task. Every query
is ranked over the candidate documents of its scene.

| Task | Queries | Official BM25 | `bm25-split-space` | `bm25-mneme-terms` | `mneme-lexical` | `mneme-vector` | `mneme-fused` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| LoCoMo | 1976 | 0.422 | 0.264 | 0.419 | 0.417 | 0.327 | 0.387 |
| LongMemEval | 500 | 0.771 | 0.602 | 0.723 | 0.728 | 0.418 | 0.574 |
| REALTALK | 679 | 0.370 | 0.216 | 0.371 | 0.355 | 0.294 | 0.342 |
| TMD | 2134 | 0.207 | 0.146 | 0.204 | 0.179 | 0.210 | 0.203 |
| ConvoMem | 5867 | 0.559 | 0.506 | 0.580 | 0.634 | 0.598 | 0.643 |
| MemBench | 10000 | 0.589 | 0.447 | 0.620 | 0.578 | 0.542 | 0.581 |

LMEB's LongMemEval task ranks about 475 sessions per question (user turns, each
document prefixed with its date), about ten times the LongMemEval_S haystacks,
so it is harder than the LongMemEval_S runs above. Recall@10 and capped recall
are in the reports.

For scale, the [LMEB paper](https://arxiv.org/abs/2603.12572) (Table 16,
without instructions) reports 15 embedding models whose median nDCG@10 is 0.408
on LoCoMo, 0.696 on LongMemEval, 0.383 on REALTALK, 0.211 on TMD, 0.584 on
ConvoMem and 0.696 on MemBench. Those runs were not repeated here.

## Change from the unweighted ranking

Paired difference in NDCG@10 between the current and the first runs, per query
on identical inputs, with a 95% bootstrap interval (2,000 resamples, stratified
by subset for LMEB).

| Run | `mneme-lexical` | `mneme-fused` | `mneme-lexical` − `bm25-mneme-terms` | `mneme-fused` − `mneme-lexical` |
| --- | --- | --- | --- | --- |
| LongMemEval_S sessions | +0.121 [+0.101, +0.142] | +0.044 [+0.030, +0.058] | −0.010 [−0.018, −0.003] | −0.063 [−0.079, −0.046] |
| LongMemEval_S turns | +0.166 [+0.144, +0.189] | +0.057 [+0.043, +0.073] | −0.002 [−0.013, +0.008] | −0.051 [−0.069, −0.034] |
| LMEB LoCoMo | +0.139 [+0.125, +0.154] | +0.057 [+0.047, +0.066] | −0.003 [−0.011, +0.007] | −0.030 [−0.040, −0.020] |
| LMEB LongMemEval | +0.301 [+0.264, +0.336] | +0.103 [+0.078, +0.129] | +0.006 [−0.013, +0.024] | −0.154 [−0.183, −0.127] |
| LMEB REALTALK | +0.098 [+0.078, +0.119] | +0.043 [+0.031, +0.057] | −0.016 [−0.030, −0.002] | −0.013 [−0.028, +0.001] |
| LMEB TMD | +0.007 [−0.001, +0.014] | −0.008 [−0.016, +0.000] | −0.025 [−0.033, −0.016] | +0.023 [+0.015, +0.032] |
| LMEB ConvoMem | +0.003 [−0.003, +0.008] | −0.001 [−0.005, +0.003] | +0.054 [+0.049, +0.059] | +0.009 [+0.005, +0.013] |
| LMEB MemBench | +0.139 [+0.134, +0.143] | +0.078 [+0.075, +0.082] | −0.042 [−0.045, −0.039] | +0.003 [−0.000, +0.006] |

The weights were chosen on a Python replica of the score that reproduced all
21,575 per-query results of the first runs (see the
[design](../openspec/changes/archive/2026-11-13-add-weighted-lexical-ranking/design.md)).
It predicted every current `mneme-lexical` NDCG@10 to within 0.0005. b was chosen
on these same benchmarks; there is no held-out set.

## Cost

Median and 95th-percentile wall time of one ranking call, and of committing a
scene's workspace and building its index (once per scene, not per query).
Release build, one thread, scratch workspaces on tmpfs, AMD Ryzen AI Max+ 395.
These figures are from the first runs, on a quieter host; medians moved by up
to 1.7 times between two runs of the same reports, so treat them as indicative.

| Run | Documents per scene | BM25 p50 ms | Mneme lexical p50 ms | Mneme fused p50 ms | Mneme fused p95 ms | Commit and index p50 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| LongMemEval_S session | 48 | 0.03 | 2.52 | 2.66 | 3.49 | 21.64 |
| LongMemEval_S turn | 244 | 0.08 | 6.41 | 7.14 | 10.90 | 40.16 |
| LMEB LoCoMo | 602 | 0.12 | 16.64 | 18.89 | 28.61 | 97.81 |
| LMEB LongMemEval | 475 | 0.47 | 22.70 | 26.37 | 42.37 | 163.15 |
| LMEB REALTALK | 873 | 0.16 | 25.24 | 28.50 | 70.47 | 144.18 |
| LMEB TMD | 634 | 0.18 | 21.55 | 25.00 | 38.72 | 104.39 |
| LMEB ConvoMem | 85 | 0.05 | 3.14 | 3.39 | 9.37 | 19.38 |
| LMEB MemBench | 93 | 0.03 | 4.76 | 5.18 | 13.42 | 32.04 |

The weighted ranking was timed against the first binary in an interleaved A/B:
three rounds of each binary, lexical mode, the first 150 questions of
LongMemEval_S turns and of LMEB LongMemEval, with a host load average near 20.
The medians overlapped in every pairing: per query 10.3–13.6 ms against
11.4–16.4 ms on turns and 44.8–61.7 ms against 48.5–65.8 ms on LMEB
LongMemEval; commit and index 55–71 ms against 57–79 ms and 307–392 ms against
284–367 ms. No cost of stemming or weighting was measurable at that noise
level.

The BM25 rows rank token lists already in memory. Each recall call loads the
pinned workspace view and packs quoted excerpts with their provenance; where
inside recall the time goes was not profiled.

## Agreement with the reference code

The reference implementations were run outside the repository with Python
3.12.15, NumPy 1.26.4, `rank_bm25` 0.2.2, `bm25s` 0.3.16, PyStemmer 3.1.0 and
`pytrec_eval` 0.5, using LongMemEval's `eval_utils.py` and `run_retrieval.py`
at `9e0b455f` and LMEB's `bm25.py` and `metric.py` at `a02ae842`.

- **Metrics.** Every per-query metric in the eight current reports was
  recomputed from the report's own ranking: LongMemEval's `evaluate_retrieval`
  and `evaluate_retrieval_turn2session`, `pytrec_eval` `ndcg_cut` and
  `recall`, and LMEB's `R_cap`. Across 1,699,830 comparisons the largest
  difference was 1.1e-16 (2.2e-16 for the first runs). Every ranked LMEB
  document belonged to its query's scene, and no ranking was empty.
- **BM25.** `bm25-split-space` reproduces the reference `flat-bm25` run on
  LongMemEval_S. The largest difference over every aggregate is 1.4e-5; the two
  rankings differ only in the order of tied scores, which NumPy's unstable sort
  breaks differently.

| Metric | Reference `flat-bm25` | `bm25-split-space` |
| --- | ---: | ---: |
| session recall_all@5 | 0.742243 | 0.742243 |
| session ndcg_any@5 | 0.771505 | 0.771505 |
| session recall_all@10 | 0.823389 | 0.823389 |
| session ndcg_any@10 | 0.793928 | 0.793928 |
| turn recall_all@10 | 0.591885 | 0.591885 |
| turn ndcg_any@10 | 0.564060 | 0.564060 |
| turn recall_all@50 | 0.768496 | 0.768496 |
| turn ndcg_any@50 | 0.603243 | 0.603248 |

## Reading the results

- **Lexical recall now ranks with BM25.** Over the same terms, `mneme-lexical`
  is statistically tied with `bm25-mneme-terms` on LongMemEval_S turns, LoCoMo
  and LMEB's LongMemEval, ahead on ConvoMem (+0.054), and behind by 0.010 to
  0.042 on the other four runs. It is above the official LMEB BM25 on ConvoMem
  and within 0.043 of it on the other five tasks.
- **Rarity weighting did most of the work.** In the replica it recovered most
  of the gap before stemming was added. The largest gains were +0.301 on LMEB's
  LongMemEval sessions and +0.166 on LongMemEval_S turns. Preference questions
  rose from 0.373 to 0.642, still the weakest LongMemEval type.
- **TMD and ConvoMem did not move.** TMD asks about time ("what did we discuss
  167 days ago?"), which no word weighting answers. On ConvoMem the evidence
  turns are longer than the others, which the old score happened to favour;
  the mild length normalisation (b 0.25) kept that advantage.
- **Fusion now costs ranking quality.** With lexical stronger, adding the
  trigram vector through reciprocal-rank fusion lowers NDCG@10 on four runs (by
  up to 0.154), raises it on TMD and ConvoMem, and makes no significant
  difference on REALTALK and MemBench. Every product default
  (the agent API, consolidation and the desktop recall panel) uses lexical mode
  alone; fused mode is opt-in.

## Weighted auxiliary fusion

Policy `weighted-rrf-k60-lex4-vector1-v2` keeps k=60 and weights lexical and
structured rankings by 1. Character-trigram ranking receives weight 0.25 when
a nonempty lexical ranking participates, otherwise 1. The quarter weight and
acceptance rule were fixed before inspecting SciFact test results. Product
defaults remain lexical-only; no learned embedding or vision model was added.

NDCG@10 through production recall:

| Run | Scored queries | Equal RRF | Weighted RRF | Lexical only |
| --- | ---: | ---: | ---: | ---: |
| LongMemEval_S sessions | 419 | 0.8270 | 0.8735 | 0.8898 |
| LongMemEval_S turns | 419 | 0.6659 | 0.7036 | 0.7170 |
| BEIR SciFact test | 300 | 0.5815 | 0.6391 | 0.6786 |

The two LongMemEval runs reproduce the frozen development replay and keep
lexical/vector rankings unchanged. Their per-query metrics agree with the
reference implementation within 1.1e-16. They are not held-out comparisons.

SciFact ranks every query against all 5,183 abstracts, with title and text
concatenated. All 22,500 per-query metric comparisons against `pytrec_eval`
and capped-recall arithmetic agree exactly. An independent rank replay
reproduces all 300 production weighted rankings, then evaluates equal RRF
and a deterministic shuffled-vector control on the same candidates.

| SciFact paired contrast | Mean NDCG@10 difference | Bootstrap 95% interval |
| --- | ---: | --- |
| Weighted − equal RRF | +0.0576 | [+0.0376, +0.0781] |
| Weighted − lexical | −0.0395 | [−0.0638, −0.0159] |
| Weighted − shuffled-vector fusion | +0.0365 | [+0.0066, +0.0640] |

These use 2,000 paired resamples, seed 20261113. The frozen acceptance rule
was a nonnegative mean change from equal RRF and an interval lower bound no
worse than −0.01: **passed**. Lexical-only still wins. The six LMEB tasks were
not rerun for this fusion change; their earlier equal-RRF rows remain labelled
above. NFCorpus remains untouched, not another tuning set.

For SciFact, `bm25-split-space` scores 0.5162 NDCG@10, `bm25-mneme-terms`
0.6786, and character-trigram-only 0.4560. This evaluates text evidence
ranking, not claim verification or image understanding.

```bash
mneme eval benchmark beir --data-dir beir/scifact --split test \
  --dataset-revision beir/scifact-536e14446a0ba56ed1398ab1055f39fe852686ecad24a6306c80c490fa8e0165 \
  --ranked-depth 0 --report scifact.json
```

The report binds `corpus.jsonl` to SHA-256
`dec31c8182f3d744c7d2c09423756fd1d17cbef75808db13ba01cc0aab4d1ac6`,
`queries.jsonl` to `8ff84a7c903f722981cd8d595c022660140c51867b27608a6d4910db86080313`,
and `qrels/test.tsv` to `0864bb985e0ca2367ba217977e72004d549054b2b06666ed9d4825ac7c21284c`.
The external reference checker creates a fresh `pytrec_eval` 0.5 evaluator per
ranking: reusing one with comma-separated cutoffs dropped all but the first
cutoff after its first call. Missing metric keys fail rather than count as zero.

## Additional benchmark selection (2026-11-13)

The following are new evaluation targets, not scores for unexecuted systems.

| Benchmark | Task and available data | Decision |
| --- | --- | --- |
| [BEIR SciFact](https://github.com/beir-cellar/beir/wiki/Datasets-available) | 300 judged claims, 5,183 scientific abstracts; nDCG@10 and recall. BEIR's test is the original SciFact development split, not its hidden test. | New unseen-domain ranking check through the BEIR adapter; full corpus, no test-set parameter tuning. |
| [MemLens](https://arxiv.org/abs/2605.14906) / [release](https://huggingface.co/datasets/xiyuRenBill/MEMLENS/tree/afa101a1907cc37db40b50d649547964387b96b7) | 789 multimodal-memory questions at four context lengths; per-turn images and captions. Answer scoring requires a vision reader and judge. | Best next memory-specific image benchmark. Attachment rendering alone cannot answer it. |
| [M-BEIR](https://huggingface.co/datasets/TIGER-Lab/M-BEIR/tree/023f7cc5425e15e3c93f6146f7295c28eae767dc) | Eight multimodal tasks, about 190K queries and a 5.6M global pool; released images occupy about 169 GB. | Useful later for a real image retrieval mode; too broad to treat caption search as equivalent. Source-dataset licenses remain applicable despite the aggregate card's license. |
| [ViDoRe V3](https://arxiv.org/abs/2601.08620) | Visual-document pages with images, extracted Markdown, graded qrels and multilingual queries. | Separate pixel retrieval from text retrieval over extracted Markdown; the latter is an explicitly derived-text baseline. |
| [Flickr30k](https://shannon.cs.illinois.edu/DenotationGraph/) 1K test | 1,000 images, five captions each; text-to-image and image-to-text Recall@1/5/10. Non-commercial research terms and underlying image rights apply. | A held-out-caption proxy can exercise caption search, but is not comparable with CLIP image retrieval. No images downloaded for this change. |
| [Mem-Gallery](https://arxiv.org/abs/2601.03515) | Multimodal conversation scenarios with 1,490 images; model/judge-driven evaluation. | Research candidate, not executable baseline image support. No result claimed. |

SciFact's [authoritative license](https://github.com/allenai/scifact/blob/master/LICENSE.md)
assigns CC BY 4.0 to claims and annotations and ODC-By 1.0 to abstracts. Older
mirrors quote conflicting/non-commercial terms; the data stays outside this
repository and is not redistributed. The official BEIR archive has MD5
`5f7d1de60b170fc8027bb7898e2efca1` and locally verified SHA-256
`536e14446a0ba56ed1398ab1055f39fe852686ecad24a6306c80c490fa8e0165`.

See [primary research](references.md#retrieval-fusion-and-images-reviewed-2026-11-13)
for the rank-fusion and image-model evidence guiding these choices.

## Host-pinned model experiments (2026-11-14)

These runs execute the hidden-answer reader (#14), the opt-in semantic arm
(#15) and the bounded model extractor and consolidation comparison (#16) on the
synthetic development fixture (`evaluation/reader-experiment.json`: 5
questions, 4 sources) and held-out fixture
(`evaluation/reader-experiment-held-out.json`: 4 questions, 3 sources). Each
split has one unscored question, so 4 and 3 questions are scored.

Configuration was frozen before either split ran, with no prompt or
hyperparameter search: llama.cpp `cd959ba` (runtime SHA-256 `ea37d0f4…`),
CPU only, 4 threads, no prompt cache. The reader and extractor model is Ornith
1.0 9B Q8_0 (revision `3296bc7a`, artifact `sha256:d0e4bebaa8b3…`); the
embedding model is nomic-embed-text v1.5 f16 (revision `0188c9bf`, artifact
`sha256:f7af6f66802f…`). The binary SHA-256 is `2a188eec…`. The run directory
`~/.cache/mneme-bench/issue-models-20261113/runs-2026-11-14T04-14-12-529Z`
retains the binary, both source trees, model configs, runtime argv, all six
content-free reports and `summary.json`. The host was also compiling other work,
so wall times are recorded costs, not performance claims.

### Reader arms

| Split | Arm | Correct / scored | Shown context bytes | Serialized context bytes | Reader wall time (s) | Tokens |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| development | no memory | 1/4 | 0 | 10 | 56.7 | 1,075 |
| development | lexical | 2/4 | 934 | 3,726 | 127.1 | 2,354 |
| development | lexical + trigram | 2/4 | 934 | 3,726 | 129.3 | 2,354 |
| development | lexical + semantic | 2/4 | 934 | 3,726 | 140.5 | 2,359 |
| development | oracle evidence | 3/4 | | | | |
| held-out | no memory | 1/3 | 0 | 8 | 40.3 | 861 |
| held-out | lexical | 2/3 | 287 | 1,824 | 76.0 | 1,569 |
| held-out | lexical + trigram | 2/3 | 287 | 1,824 | 73.0 | 1,569 |
| held-out | lexical + semantic | 2/3 | 287 | 1,824 | 79.6 | 1,569 |
| held-out | oracle evidence | 2/3 | | | | |

Every arm completed, and no citation failed exact resolution. On the
development split, each memory arm produced two cited wrong answers (counted as
unsupported); on held-out, none. The no-memory correct answer on each split is
the correctly abstained unknown question.

Semantic retrieval returned the same reader context and outcomes as lexical on
both splits. Embedding cost was 5 document builds (534.8 ms, 550 tokens) and 5
queries (108.0 ms, 52 tokens) on development, and 4 builds (549.9 ms, 272
tokens) and 4 queries (82.6 ms, 41 tokens) on held-out. The cache never hit,
because each question uses a fresh workspace.

**Decision (#15): stop; semantic stays opt-in and lexical stays the default.**
Semantic showed no benefit at extra cost. These fixtures are too small to
separate the retrieval arms, so this is an inconclusive no-benefit result, not
evidence that semantic retrieval cannot help.

### Source-only extraction and consolidation

All 28 supervised extractor calls returned `malformed`: 18 on development (8,802
tokens, 676.3 s) and 10 on held-out (4,858 tokens, 347.8 s). No proposal was
parsed, and the extractor reports withhold value-extraction metrics.

A separate diagnostic request on the first development source (retained beside
the reports) shows why. The model wrapped its object in a Markdown ```` ```json ````
fence even though `response_format` is `json_object`, wrote an empty
`uncertainty`, and gave an inclusive span end past the 49-byte source.

| Split | Arm | Status | Correct / scored | Known correct | Unknown correct | Pending proposals | Extractor tokens | Model time (s) |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| development | source-only lexical | complete | 2/4 | 1/3 | 1/1 | 0 | | |
| development | deterministic | complete | 2/4 | 1/3 | 1/1 | 18 | | |
| development | model | failed (`consolidation-failed`) | | | | 0 | 3,060 | 241.3 |
| held-out | source-only lexical | complete | 2/3 | 1/2 | 1/1 | 0 | | |
| held-out | deterministic | complete | 2/3 | 1/2 | 1/1 | 10 | | |
| held-out | model | failed (`consolidation-failed`) | | | | 0 | 2,539 | 220.2 |

Deterministic proposals stayed pending: hypothesis stance, unknown valid time,
no acceptance. Visible source digests were identical before and after
consolidation in every arm. Each model job stopped at its first malformed
attempt (one call per question), committed nothing and retained its measured
usage and elapsed time.

**Decision (#16): stop; deterministic consolidation stays the default.** The
frozen extractor configuration produced no schema-valid output. Requalifying it
needs constrained structured decoding or an adapter change chosen on
development data, followed by a fresh held-out run. Deterministic consolidation
did not change downstream answers relative to source-only recall on these
fixtures.

### Qwen3.8-27B candidate qualification (2026-11-16)

Issue #19's owner did not authorize a live model run. The device-free candidate
profile is `fixtures/evaluation/evaluation/qwen38-profile.json` (bundle
`mneme-qwen3.8-27b-requalification/v1`, digest
`sha256:5453aeadcdedb2f539c0ce09242c615a82ebc9ff6a6c7f2c3097dfcfcd673e14`).
It binds Unsloth's Qwen3.8-27B UD-Q4_K_M GGUF at revision
`4af51b3542f775b0a8e4b310bfb3f17e01c306c9`, SHA-256
`1bce504dfecd84153666928a41d8a66706f0158d3a317bc5196b72819d7dc529`, size
16,564,259,744 bytes, its embedded tokenizer, the loaded GGUF chat-template
digest, and llama.cpp `cd959bae99ff4bed22bef2604f45241c09bbb8c8` plus the exact
server/worker argument templates. Reader and extractor profiles separately
bind the production prompt/schema/settings digests: the reader's decoding
string and 4,096-byte context bound are the reader runner's, and the
extractor's are the production extractor's
(`mneme.extractor-decoding/v1;temperature=0;top_p=1;seed=42;max_tokens=512`,
JSON-object response format); a test checks that each string hashes to the
digest production uses. The reader control remains separately identified at
temperature 0, top-p 1, seed 42, 256 output tokens, JSON-object output.

The selected runtime's pinned [`common/arg.cpp`](https://github.com/ggml-org/llama.cpp/blob/cd959bae99ff4bed22bef2604f45241c09bbb8c8/common/arg.cpp#L3685-L3701)
supports `--reasoning off` and sets `enable_thinking=false`; this option
support is source-verified, not a claim about observed model behavior. The
artifact was not loaded. The extractor requests JSON-object output, as
production does; the profile does not claim schema-constrained output.
Generate the retained profile-only report without invoking a worker:

```sh
mneme eval qualify-qwen-candidate \
  --profile fixtures/evaluation/evaluation/qwen38-profile.json \
  --report /tmp/qwen38-qualification-run.json
```

The retained report is `INCONCLUSIVE`: it carries the historical source-only
and deterministic development/held-out outcomes as Ornith controls, not
matched Qwen arms, each with its own retained run's costs: the deterministic
arm took 115,932,793 µs (development) and 79,012,045 µs (held-out) including
12,309,961 ns and 9,803,568 ns of consolidation, against 117,127,184 µs and
78,875,705 µs for source-only. The development split is task family
`cedar-correction-and-unknown` and the held-out split
`birch-artifact-correction-held-out`. The report also preserves the 28-call
Ornith malformed-output failure (676,337,433 µs and 347,778,225 µs of model
time). A test checks that the committed report is exactly what the generator
produces. The Qwen live arm is blocked with reason
`live run not authorized by the owner`; no Qwen usage, latency, schema/citation
outcome, semantic support, accepted proposal or cost was observed. No fresh
held-out task family exists; conflicting same-shape distractors, unrelated or
revoked scopes, and unsupported claims have no Qwen evaluation. No usefulness
claim is made, and deterministic consolidation remains the default.

## Optional interaction-net experiment (2026-11-16)

**Decision (#5): NO-GO.** Noble's interaction net computes Mneme's frozen score
exactly, but it is slower than Noble's own packed evaluator on the same rows
and four orders of magnitude slower than direct Rust. No backend is enabled;
recall, ranking and memory operations never call the adapter.

The score is `7*x + 3*y` over features in `0..=1_000_000`
([`fixtures/inet/`](../fixtures/inet/request.json)). The executable is Noble
`62bc01091fea653e2f9e6df7572e7989944c71c6`, built from its flake's
`packages.noble` with the check phase disabled (its `live_slot_capture_legacy`
test stats `$HOME`, which the build sandbox lacks), at
`/nix/store/s6qivi81m0a6lpjfzmip7a3mrqvkj1wr-noble-0.0.0/bin/noble`, SHA-256
`97e98ca72e6ac02d1ef3bfc7319d261b70a2c959cc594d091f35a0165865acf3`. Each arm
scored the same rows; every attempt was timed until its scores existed, and
every result matched an independent `i128` oracle. Each Noble attempt is a
fresh process, so it includes process start, graph loading, evaluation and
readback; the direct arm runs in process. Median of four repeated attempts,
in microseconds:

| Rows | Direct Rust | Noble packed | Noble net | Net ÷ packed |
|-----:|------------:|-------------:|----------:|-------------:|
| 4 | 0 | 2,181 | 2,195 | 1.0 |
| 256 | 1 | 2,609 | 5,743 | 2.2 |
| 8,192 | 12 | 25,796 | 113,327 | 4.4 |

At 4 rows process start dominates both Noble arms. The net performed 6
interactions per row. An earlier, unretained run of the same harness on a
busier host measured the net at 6.1 times the packed evaluator's cost at
8,192 rows; the host load was 16 for the retained run.

Full-width controls (wrapping add, `y - x`, wrapping multiply and a fan-out
composition, on rows whose sums, differences and products overflow and on the
pair `2^53`, `2^53 + 1`) returned exactly the modulo-2^64 results on both Noble
evaluators. Every probe reported its own outcome: a missing executable
`unavailable`, one unit of fuel `exhausted` (exit 5), a one-millisecond
deadline `timeout`, cancellation `cancelled`, a one-byte output cap
`invalid`, and at the host's admission an out-of-domain feature `refused` and
an unsupported operation `unsupported`.

```sh
mneme eval inet --request fixtures/inet/request.json \
  --noble-bin /nix/store/s6qivi81m0a6lpjfzmip7a3mrqvkj1wr-noble-0.0.0/bin/noble \
  --repetitions 5 --report inet-measurement.json
```

The retained report is
`/home/brittonr/.cache/mneme-bench/inet/2026-11-16/inet-measurement.json`
(SHA-256 `26d8fee71f5dc10a9dc085768079fc6a23d5260cb87ce2f634553416445d5a34`),
from a release build of `47088235afa850c10cbeafeeb0be84c018aabcfd`. Not
measured: peak process RSS, Noble's per-phase timings, an OS-page-cache-cold
start, an LLVM arm and a real Mneme workload. The finite controls do not prove
a universal graph-to-net correspondence.

### Counterfactual provenance interaction-net kill gate (2026-11-26)

**Decision (#5): NO-GO (permanent closure).** Scalar arithmetic remains
permanently `NO-GO`. To test Mneme's actual shared-DAG workload without cold
subprocess stdio overhead, [`crates/mneme-eval/src/inet/counterfactual.rs`](../crates/mneme-eval/src/inet/counterfactual.rs)
implements an in-process bounded-arena Lafont Interaction Combinator reducer
(`Con`/`Dup`/`Era` plus exact integer epistemic bottleneck semiring gates
`(u64, ⊕ = max, ⊗ = min, 0 = 0, 1 = 1_000_000)`) alongside a memoized
topological Rust DAG baseline and `consumer::decision::superseded` admission
checks (`Snapshot`, `Schema`, `Authorization`, `Erasure`).

**Confluence & parity verification** ([`crates/mneme-eval/tests/inet_counterfactual.rs`](../crates/mneme-eval/tests/integration/inet_counterfactual.rs)):
1,000 randomized active-pair reduction schedules (`Lifo`, `Fifo`, and 998
deterministic PRNG schedules) on a shared counterfactual provenance net (`K=16`)
yielded 0 parity mismatches against an independent oracle, identical canonical
normal-form BLAKE3 digest (`5cf6b8b31d8fa330`), and identical exact
`interaction_fuel` (`1,383`) across all 1,000 schedules, confirming Lafont's
one-step diamond property.

**Pre-registered speedup gate** (`cargo test --release -p mneme-eval --test inet_counterfactual -- --nocapture`,
500-node layered justification DAG, 64 source leaves, 2 retractions per
scenario, 5 repetitions median, pre-registered adoption bar `>= 2.0x` speedup
vs memoized Rust DAG at `K >= 64` with 0 parity drift):

| Nodes | Scenarios (`K`) | Memoized Rust DAG median (µs) | In-process INet median (µs) | Speedup (DAG ÷ INet) | Exact `interaction_fuel` | Peak live arena nodes | Parity mismatches | Gate (`>= 2.0x`) |
|------:|----------------:|------------------------------:|----------------------------:|---------------------:|-------------------------:|----------------------:|------------------:|-----------------:|
| 500 | 16 | 7 | 705 | 0.0106x | 22,641 | 6,729 | 0 | Fail |
| 500 | 64 | 32 | 3,576 | 0.0090x | 108,177 | 28,521 | 0 | Fail |
| 500 | 256 | 125 | 12,937 | 0.0097x | 382,979 | 96,928 | 0 | Fail |

Removing subprocess startup lowered INet cost by an order of magnitude compared
to the external Noble runner, and `Con`/`Dup` sharing avoided recomputing
unaffected sub-DAGs with zero parity drift. However, flat topological evaluation
over a contiguous `Vec<u64>` evaluates 500 exact `min`/`max` gates per scenario
in L1 cache (~0.49 µs/scenario), whereas arena-rewriting active pairs and
`Con`/`Dup` commutation diamonds along the dirty cone cost ~34 ns per
interaction (~100x slower than memoized Rust at `K = 64` and `K = 256`). Under
the pre-registered `>= 2.0x` gate at `K >= 64`, `#5` is permanently closed as
**NO-GO** and no interaction-net backend graduates out of `mneme-eval`.

## Measurement limits

- Ranking only. Answer accuracy needs a reader and a judge, which these runs
  do not use.
- Each question or scene is a fresh workspace with a single source revision per
  document. A long-lived vault that mixes many histories, entities, claims and
  forgotten records is not what these benchmarks measure.
- The stemmer is English; text in other languages is stemmed by English rules.
- LongMemEval_M (about 500 sessions per question, 2.7 GB) was not run
  directly; LMEB's LongMemEval task is of similar size per question.
- The LongMemEval paper reports retrieval on LongMemEval_M with the original
  release; these runs use the cleaned release, so the paper's tables are not a
  baseline for them.

## First runs: unweighted lexical ranking

NDCG@10 with `mneme-lexical-token-v1`, which scored a document by the share of
distinct query words it contains plus 0.5 for the exact phrase, over unstemmed
lowercase words. `bm25-alphanumeric` was BM25 over those unstemmed words. The
`bm25-split-space` and `mneme-vector` results are identical to the current
tables.

| Run | `bm25-alphanumeric` | `mneme-lexical` | `mneme-fused` |
| --- | ---: | ---: | ---: |
| LongMemEval_S sessions | 0.882 | 0.769 | 0.783 |
| LongMemEval_S turns | 0.680 | 0.551 | 0.609 |
| LMEB LoCoMo | 0.384 | 0.278 | 0.331 |
| LMEB LongMemEval | 0.715 | 0.428 | 0.471 |
| LMEB REALTALK | 0.337 | 0.257 | 0.299 |
| LMEB TMD | 0.203 | 0.173 | 0.210 |
| LMEB ConvoMem | 0.559 | 0.631 | 0.644 |
| LMEB MemBench | 0.544 | 0.440 | 0.502 |

## OBLIQ-Bench (2026-11-17)

OBLIQ-Bench measures retrieval of latent or implicit attributes: shared proof
techniques, writing style, or what a set of tweets reveals about their author.
It does not measure answer accuracy. The local snapshot is the dataset's v1.1
revision `dianetc/OBLIQ-Bench@e5014c0371b0a8d03ce6c2a5b5ccbd4c0df5023c`
(CC-BY-4.0; Tchuindjo, Shah and Khattab,
[OBLIQ-Bench](https://arxiv.org/abs/2605.06235), 2026).

Three tasks ran over their full corpora:

| Task | Corpus documents | Queries | Judgment conditions |
| --- | ---: | ---: | --- |
| Math analogues | 3,508 | 151 | gold, pooled |
| Twitter (descriptive) | 72,122 | 281 | gold, pooled |
| Writing analogues | 10,389 | 512 | gold (the task ships no pooled judgments) |

Each run applies the task's per-query exclusions before ranked-depth truncation
and scoring. Gold and pooled judgments are **separate conditions**. They share
the corpus, queries, candidate input and rankings, but use their own qrels and
preprocessing digests, so a pooled score is not an improvement over a gold one.
Every row averages over all of a task's queries, and a failed ranking counts as
zero rather than leaving the denominator.

Values are query means of Recall@10/50/100 and nDCG@10/50, followed by the
median per-query ranking time.

| Task | Judgments | Retriever | R@10 | R@50 | R@100 | nDCG@10 | nDCG@50 | p50 ms |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Math | gold | `bm25-split-space` | 0.0166 | 0.0503 | 0.0873 | 0.0180 | 0.0298 | 7.4 |
| Math | gold | `bm25-mneme-terms` | 0.0415 | 0.1343 | 0.1858 | 0.0489 | 0.0783 | 16.3 |
| Math | gold | `mneme-lexical` | 0.0465 | 0.1183 | 0.1840 | 0.0482 | 0.0694 | 240.9 |
| Math | gold | `mneme-vector` | 0.0337 | 0.0801 | 0.1079 | 0.0309 | 0.0478 | 275.5 |
| Math | gold | `mneme-fused` | 0.0437 | 0.1247 | 0.1853 | 0.0454 | 0.0689 | 299.2 |
| Math | pooled | `bm25-split-space` | 0.0214 | 0.0511 | 0.0893 | 0.0230 | 0.0339 | 8.8 |
| Math | pooled | `bm25-mneme-terms` | 0.0467 | 0.1443 | 0.1964 | 0.0592 | 0.0917 | 19.3 |
| Math | pooled | `mneme-lexical` | 0.0471 | 0.1282 | 0.1926 | 0.0535 | 0.0792 | 188.2 |
| Math | pooled | `mneme-vector` | 0.0403 | 0.0900 | 0.1153 | 0.0408 | 0.0596 | 218.1 |
| Math | pooled | `mneme-fused` | 0.0471 | 0.1313 | 0.1922 | 0.0522 | 0.0792 | 235.9 |
| Twitter | gold | `bm25-split-space` | 0.0000 | 0.0001 | 0.0012 | 0.0000 | 0.0001 | 342.6 |
| Twitter | gold | `bm25-mneme-terms` | 0.0002 | 0.0016 | 0.0037 | 0.0004 | 0.0009 | 347.4 |
| Twitter | gold | `mneme-lexical` | 0.0002 | 0.0014 | 0.0022 | 0.0003 | 0.0007 | 3,606.0 |
| Twitter | gold | `mneme-vector` | 0.0000 | 0.0016 | 0.0026 | 0.0000 | 0.0006 | 4,173.7 |
| Twitter | gold | `mneme-fused` | 0.0002 | 0.0014 | 0.0020 | 0.0003 | 0.0007 | 4,569.8 |
| Twitter | pooled | `bm25-split-space` | 0.0018 | 0.0034 | 0.0057 | 0.0019 | 0.0025 | 297.7 |
| Twitter | pooled | `bm25-mneme-terms` | 0.0040 | 0.0080 | 0.0146 | 0.0035 | 0.0050 | 206.0 |
| Twitter | pooled | `mneme-lexical` | 0.0016 | 0.0061 | 0.0098 | 0.0016 | 0.0032 | 3,223.3 |
| Twitter | pooled | `mneme-vector` | 0.0000 | 0.0017 | 0.0038 | 0.0000 | 0.0007 | 3,674.5 |
| Twitter | pooled | `mneme-fused` | 0.0016 | 0.0068 | 0.0097 | 0.0021 | 0.0039 | 4,046.9 |
| Writing | gold | `bm25-split-space` | 0.0768 | 0.1736 | 0.2561 | 0.0933 | 0.1305 | 409.2 |
| Writing | gold | `bm25-mneme-terms` | 0.0644 | 0.1619 | 0.2275 | 0.0771 | 0.1158 | 478.3 |
| Writing | gold | `mneme-lexical` (incomplete) | 0.0374 | 0.1218 | 0.1792 | 0.0408 | 0.0761 | 913.0 |
| Writing | gold | `mneme-vector` (incomplete) | 0.0323 | 0.0839 | 0.1155 | 0.0391 | 0.0601 | 1,169.0 |
| Writing | gold | `mneme-fused` (incomplete) | 0.0418 | 0.1266 | 0.1810 | 0.0478 | 0.0820 | 1,368.9 |

**The Writing run is incomplete.** The Mneme rankings failed for 95 of its 512
queries, and every one of those queries is longer than recall's 4,096-byte query
bound. The shortest is 4,099 bytes, while the longest completed query is 4,071
bytes. The adapter records these queries as failed, not as semantic misses: they
count as zero in the 512-query rows above, and the report says `result:
incomplete`. On the 417 queries within the bound, every arm ranked completely:

| Writing, gold, 417 queries within recall's query bound | R@10 | R@100 | nDCG@10 |
| --- | ---: | ---: | ---: |
| `bm25-split-space` | 0.0710 | 0.2415 | 0.0845 |
| `bm25-mneme-terms` | 0.0611 | 0.2213 | 0.0722 |
| `mneme-lexical` | 0.0459 | 0.2200 | 0.0501 |
| `mneme-vector` | 0.0397 | 0.1418 | 0.0480 |
| `mneme-fused` | 0.0514 | 0.2223 | 0.0587 |

How to read these:

- **Math.** Mneme's lexical ranking matches BM25 over Mneme's terms
  (gold nDCG@10 0.0482 against 0.0489) and is far better than whitespace BM25.
- **Twitter.** Retrieving an author's latent traits from tweets is close to
  impossible for every lexical and character-trigram arm; no arm reaches 0.015
  Recall@100.
- **Writing.** Whitespace BM25 leads both on all queries and on the 417 within
  the bound. The same BM25 over Mneme's normalized terms also trails it
  (nDCG@10 0.0771 against 0.0933), so normalization itself loses some of the
  style evidence that surface forms carry.
- **Vector.** The local character-trigram vector arm is the weakest arm on
  every task. It is not a learned semantic model.
- **Cost.** Mneme's lexical ranking takes 2–15 times the median time of BM25
  over the same terms (Writing 1.9×, Twitter 10.4×, Math 14.8×). Each Mneme
  ranking runs the production recall path over a scratch workspace.

The retained reports hold the full per-query rows, retriever statuses, input
digests and ranked identifiers at depth 100. They are
`~/.cache/mneme-bench/obliq/final/obliq-<task>-<judgments>.json` from the
release binary with SHA-256
`b3510cd6c4d14f70ce7bc57ee2396825dcf242f20f513b0a9668fde66a18e9de`. The
dataset stays in `~/.cache/mneme-obliq-data/`, and no corpus text is checked
in.

| Report | Candidate input | Preprocessing | Exclusions |
| --- | --- | --- | --- |
| Math gold | `88b30114c80593b2eb7db66b47da463abaa2dbf96ac0b3761f451593deaeb928` | `9fa8ef402bd88ca7b1bababd96dee313513646a83dd8db4c6e641aa8bfaad4f2` | `945de7a423bdc390d247056c01f3790678f325a7406b52a2a06cf695cfd4f765` |
| Math pooled | `88b30114c80593b2eb7db66b47da463abaa2dbf96ac0b3761f451593deaeb928` | `63a83677362bb966673266336f64006e7f3d37c1e815df78a84a16881a203ad0` | `945de7a423bdc390d247056c01f3790678f325a7406b52a2a06cf695cfd4f765` |
| Twitter gold | `dc89196ff36d29b7b33acbaf485e06cf3ae75ac6f59e67819452701f7c40c5d7` | `cc06b77bf51241a5948e6def77e2e0e85bc7a1dd9a60136def257a04c7a0d64a` | `44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a` |
| Twitter pooled | `dc89196ff36d29b7b33acbaf485e06cf3ae75ac6f59e67819452701f7c40c5d7` | `26afb5ca2e8033ab298f01cc57b9e76cf888e659c246cc4b0319a5fed45a5730` | `44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a` |
| Writing gold | `743ba0ea991b343d3df55d6dc1a9afa47e4870237117c1fe6eb720f414124093` | `3f2764eaa9a6b49f5c68939c279eefcb3bd5f18bf395a829a82cf181c00d909d` | `2a6fc67250219b546195a4f541b8c14a3f55da1140710081404f11a25406e57e` |

The first two Twitter runs failed with "SQLite error: unable to open database
file". SQLite had placed its sort spill files under `/var/tmp`, on a full ZFS
pool. With `TMPDIR=/tmp SQLITE_TMPDIR=/tmp` both reruns completed. The failed
reports are kept aside, not mixed into these results.

To reproduce, build the release CLI in the pinned Nix shell and run each task
and judgment condition. The judgments value is `gold` or `pooled`, and
Writing has gold only:

```bash
cargo build --locked --release -p mneme-cli
export TMPDIR=/tmp SQLITE_TMPDIR=/tmp
R=e5014c0371b0a8d03ce6c2a5b5ccbd4c0df5023c
target/release/mneme eval benchmark obliq --data-dir ~/.cache/mneme-obliq-data/$R \
  --task math --judgements gold --corpus-scope full --dataset-revision $R \
  --ranked-depth 100 --report obliq-math-gold.json
```

The runs make no reader, judge, model or oracle-evidence call, and each report
says so.

## Code-analysis standing bundle at repository scale (#168)

Measured 2026-12-08 on `OnixResearch/mneme@5055a9ef` with pinned engine
`OnixResearch/mneme-core@0819287d13cc54e35544e295e98ad52c9b777ff2`
(lazy provenance DAG and `StandingViews`, `mneme-core#55`), using the release
binary built via `cargo build --release --locked -p mneme-cli` against an
ephemeral workspace under `/tmp/mneme-168-bench/vault`.

### Repository index corpus

```bash
mneme workspace init /tmp/mneme-168-bench/vault
mneme code index /tmp/mneme-168-bench/vault . --scope project:code --repo mneme
```

| Metric | Measured value |
| --- | ---: |
| Indexed git revision | `5055a9efe9bfe6698ee82080c011bebc0a4ebb31` |
| Files indexed | `1,721` (`727` `.md`, `596` `.rs`, `215` `.json`, `115` `.yaml`, `19` `.mjs`, `11` `.toml`, `38` other) |
| Committed records | `135,748` (`21,964` `Entity`, `112,063` `Relation`, `1,721` `SourceRevision`) |
| `calls` edges / nodes / max depth | `40,074` edges / `15,388` nodes / depth `35` |
| `imports` edges / nodes / max depth | `636` edges / `633` nodes / depth `6` |
| Index wall time | `23,654.0 ms` (`23.7 s`) |
| Index peak RSS | `2,094,192 KiB` (`2.00 GiB`) |

### Whole `examples/code-analysis-rules.json` under default budgets

Command (defaults: `--max-work 100000 --max-time-ms 2000 --max-result-rows 1000 --max-supports-per-fact 8 --max-recursion-depth 32 --limit 100`):

```bash
mneme memory query /tmp/mneme-168-bench/vault \
  --scope project:code \
  --rules examples/code-analysis-rules.json \
  --relation <REL>
```

| Predicate | Status | Exhaustive | Rows | Work | Wall time | Peak RSS |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| `blast_radius` | `timeout` | `false` | `0` | `1` | `18,518.9 ms` | `2,516,496 KiB` (`2.40 GiB`) |
| `untested_public_api` | `timeout` | `false` | `0` | `1` | `18,080.9 ms` | `2,514,764 KiB` (`2.40 GiB`) |
| `dependency_cycle` | `timeout` | `false` | `0` | `1` | `16,696.5 ms` | `2,514,064 KiB` (`2.40 GiB`) |
| `cross_repo_clone` | `timeout` | `false` | `0` | `1` | `17,041.2 ms` | `2,515,928 KiB` (`2.40 GiB`) |
| `stale_doc_ref` | `timeout` | `false` | `0` | `1` | `15,632.4 ms` | `2,515,100 KiB` (`2.40 GiB`) |

Default budgets fail explicitly (zero silent truncation) because loading the
135,748-record snapshot alone exceeds `max_time_ms = 2,000`, and the full
transitive `blast_radius` closure requires `2,374,416` rows at recursion depth
`35` (exceeding default `max_result_rows = 1,000`, `max_recursion_depth = 32`,
and `max_work = 100,000`).

### Whole `examples/code-analysis-rules.json` under repository-scale budgets

Command:

```bash
mneme memory query /tmp/mneme-168-bench/vault \
  --scope project:code \
  --rules examples/code-analysis-rules.json \
  --relation <REL> \
  --max-work 500000000 \
  --max-time-ms 600000 \
  --max-result-rows 3000000 \
  --max-supports-per-fact 1 \
  --max-recursion-depth 64 \
  --limit 3000000
```

| Predicate | Status | Exhaustive | Absence | Rows | Build work | Wall time | Peak RSS |
| --- | --- | --- | --- | ---: | ---: | ---: | ---: |
| `blast_radius` (exhaustive) | `complete` | `true` | `false` | `2,374,416` | `23,662,491` | `303,816.5 ms` (`303.8 s`) | `55,400,072 KiB` (`52.83 GiB`) |
| `blast_radius` (`--limit 100` probe) | `complete` | `false` (`truncated: true`) | `false` | `100` | `23,662,491` | `225,813.5 ms` (`225.8 s`) | `37,412,584 KiB` (`35.68 GiB`) |
| `untested_public_api` | `complete` | `true` | `false` | `1,072` | `23,662,491` | `226,233.5 ms` (`226.2 s`) | `29,699,900 KiB` (`28.32 GiB`) |
| `dependency_cycle` | `complete` | `true` | `false` | `6` | `23,662,491` | `208,747.4 ms` (`208.7 s`) | `30,134,100 KiB` (`28.74 GiB`) |
| `cross_repo_clone` | `complete` | `true` | `true` | `0` | `23,662,491` | `184,313.7 ms` (`184.3 s`) | `30,364,460 KiB` (`28.96 GiB`) |
| `stale_doc_ref` | `complete` | `true` | `true` | `0` | `23,662,491` | `193,615.1 ms` (`193.6 s`) | `30,365,592 KiB` (`28.96 GiB`) |

### Independent BFS cross-check

An independent breadth-first search over the exact `calls` relations in
`ledger.sqlite3` (`40,074` directed edges over `15,388` nodes, BFS wall time
`2,733.5 ms`) produced `2,374,416` `(Symbol, Caller)` reachability pairs at
maximum depth `35`. Streaming the exhaustive `blast_radius` JSON output from
`mneme memory query` matched the BFS ground truth row-for-row:

- Datalog rows returned: `2,374,416` (`2,374,416` unique pairs, `0` duplicates)
- BFS ground-truth pairs: `2,374,416`
- Missing from Datalog: `0`
- Extra in Datalog: `0`
- `dependency_cycle` cross-check over `imports` (`636` edges, `1,501` `dep_reach` pairs, depth `6`): `6` cycle pairs in both Datalog and BFS.

### Budget and memory notes

- Evaluating the four non-`blast_radius` predicates without the two
  `blast_radius` rules (`--max-work 5000000 --max-time-ms 60000 --max-result-rows 200000 --limit 200000`)
  completes exhaustively in `20.1–22.4 s` with `work = 830,872` and peak RSS
  `3.35 GiB`, returning identical row counts (`1,072`, `6`, `0`, `0`).
- `--max-supports-per-fact 1` is required for `blast_radius` at this scale:
  the default `8` re-queues existing pairs into semi-naive `round_deltas` as
  additional derivation paths are discovered (`is_provenance_grew`), multiplying
  join work and memory.
- `mneme_datalog_repl` keeps the same conservative defaults as
  `mneme memory query` (`max_work = 100,000`, `max_time_ms = 2,000`,
  `max_result_rows = 1,000`, `max_supports_per_fact = 8`,
  `max_recursion_depth = 32`, `max_total_work = 500,000`, `max_rules = 64`,
  `max_total_rows = 10,000`), while permitting callers to raise limits
  explicitly up to bounded server ceilings (`max_work = 500,000,000`,
  `max_time_ms = 600,000`, `max_result_rows = 5,000,000`,
  `max_supports_per_fact = 64`, `max_recursion_depth = 256`,
  `max_total_work = 1,000,000,000`, `max_rules = 256`,
  `max_total_rows = 10,000,000`), failing closed with `limit` above ceiling.
