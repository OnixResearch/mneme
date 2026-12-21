# Oracle verdicts and no-go retesting

First-class schema v7 `oracle-verdict` records (`RecordKind::OracleVerdict`,
`SchemaRegistry` v7) plus backward-compatible conventions on `entity` and
`relation` records and two standing Datalog rule bundles:

- **v1 (`mneme.oracle-verdicts`, version `1`):** [`examples/oracle-verdict-rules.json`](../examples/oracle-verdict-rules.json) (Issue [#100](https://github.com/OnixResearch/mneme/issues/100)), projecting both first-class schema v7 `oracle-verdict` records via `verdict/6` and legacy bridge relations.
- **v2 (`mneme.causal-skeleton`, version `2`):** [`examples/causal-skeleton-rules.json`](../examples/causal-skeleton-rules.json), a backward-compatible superset adding Structural Causal Model (SCM), Halpern–Pearl actual-causality, and Pearl–Bareinboim selection-diagram transportability derivations.

## Schema v7 `oracle-verdict` records

`RecordKind::OracleVerdict` (`ORACLE_VERDICT_SCHEMA_VERSION = 7`, constructed
via `mneme_memory::build_oracle_verdict` / `OracleVerdictOptions` and revised
via `mneme_memory::build_oracle_verdict_revision`) promotes oracle receipts from
untyped entity properties to a validated record kind:

| Field | Required | Meaning |
| --- | --- | --- |
| `oracle-kind` | yes | Producing oracle symbol matching `[a-z0-9][a-z0-9_.-]{0,63}` (`mneme_core::is_valid_oracle_kind`). |
| `artifact-digest` | yes | Subject digest (`sha256:<64 hex>` or `blake3:<64 hex>`, `mneme_core::is_valid_artifact_digest`). |
| `outcome` | yes | Closed symbol: `verified`, `falsified`, or `inconclusive` (`OracleVerdictOutcome`). |
| `hypothesis` | yes | Target hypothesis or asset `local-ref` / `pinned-ref`. |
| `artifact-sources` | yes | Set of `source-revision` references (`local-ref` or `pinned-ref`) cited as provenance. |
| `status` | yes | Epistemic lifecycle symbol: `proposed`, `accepted`, `rejected`, `superseded`, or `retracted` (`OracleVerdictStatus`). |
| `boundary-conditions` | no | Text (at most 16 KiB) describing boundary conditions under which the verdict holds. |
| `receipt` | no | Embedded canonical `ReproducibilityReceipt` (`subject-digest`, `git-rev`, `flake-lock-digest`, `command-spec-digest`, `seed-class`, `boundary-conditions`, `outcome`, `metrics-digest`). |

Epistemic, Datalog, and retention semantics for schema v7 `oracle-verdict`:

- **Direct `verdict/6` projection:** `mneme-datalog` projects active (`proposed`
  or `accepted`) schema v7 `oracle-verdict` records directly into canonical
  `verdict(V, Target, Outcome, ArtifactDigest, ToolchainDigest, EvalRev)` and
  `vault_verdict/7` alongside legacy episode/entity paths.
- **No implicit promotion:** Mined, model-produced, and `mneme lab ingest`
  verdicts carry `status = proposed`. `rejected`, `superseded`, and `retracted`
  verdicts are inactive: they are excluded from `verdict/6`, re-open
  `open_hypothesis`, and are withheld from `export-oracle-verdicts`.
- **Automatic `Forget` propagation:** When `mneme memory retain forget --source <id>`
  forgets any `SourceRevision` cited in `artifact-sources`, `mneme-retention`
  propagates `Forget` to dependent `oracle-verdict` records, suppressing and
  erasing them from `verdict/6`, re-opening affected hypotheses, and withholding
  them across historical exports.

## Entities (`entity-type`)

| Type | Meaning |
| --- | --- |
| `hypothesis` | A claim awaiting an external oracle. |
| `mechanism`, `failure_mode`, `context`, `blocker`, `unblocker` | Causal-skeleton nouns. An `unblocker` is any intervention (paper, tool, patch, or commit); a `context` entity represents an environmental or experimental condition. |
| `oracle_verdict` | *(Legacy v1–v6 compatibility)* An immutable verification receipt entity. `properties`: `oracle_kind`, `artifact_digest`, `outcome` (`verified`/`falsified`/`inconclusive`), `boundary_conditions` (text). Replaced for new producers by schema v7 `RecordKind::OracleVerdict`. |
| `target_context` | *(v2)* A target deployment or evaluation population to which an `oracle_verdict` may or may not transport. |

## Relations (`relation-type`, from → to)

### v1 relations (preserved)

| Type | Meaning |
| --- | --- |
| `precondition` | mechanism → context (condition it needs) |
| `failure_mode` | mechanism → failure mode (v1 alias for `causes_failure`) |
| `mitigation` | failure mode → unblocker that mitigates it |
| `verifies` / `falsifies` / `inconclusive_for` | verdict → hypothesis; must agree with the verdict's `outcome` property |
| `boundary_condition` | verdict → context it holds under |
| `denied_because` | hypothesis → blocker behind a no-go |
| `mitigates` | unblocker → blocker (or failure mode) |
| `retested_with` | hypothesis → unblocker already used to retest |

### v2 causal-skeleton relations (`mneme.causal-skeleton`)

All v2 relations use existing binary `relation` records with zero storage-format
break; every mined or model-produced record sets `properties.status = proposed`
(symbol).

| Type | Meaning |
| --- | --- |
| `implements` | hypothesis → mechanism that the hypothesis tests or relies on |
| `precondition` | mechanism → context (condition that must be satisfied for the mechanism to be validly tested) |
| `causes_failure` | mechanism (or condition) → failure mode (`failure_mode` from v1 is accepted equivalently) |
| `mitigates` | unblocker (intervention) → blocker or failure mode (`mitigation(F, X)` from v1 is accepted equivalently) |
| `enables` | unblocker (or condition) → context (condition established by `do(X)` or upstream causal link) |
| `invalidates` | unblocker (or condition) → context (condition broken/violated by `do(X)` or upstream causal link) |
| `verdict_context_satisfied` / `verdict_context_violated` / `verdict_context_unknown` | verdict → context, encoding ternary `verdict_context(Verdict, Condition, state)` with `state ∈ {"satisfied", "violated", "unknown"}` |
| `target_context_satisfied` / `target_context_violated` / `target_context_unknown` | target_context → context, encoding ternary `target_context(TargetCtx, Condition, state)` with `state ∈ {"satisfied", "violated", "unknown"}` |

Every mined or model-produced record sets `properties.status = proposed`
(symbol). Nothing here promotes belief; a verdict is a pointer to an external
receipt, and a candidate is a derived row for a human or reviewed job to act on.

## Derived relations

### v1 (`examples/oracle-verdict-rules.json`)

The bundle declares `entity/3`, `relation/3`, and `verdict/6` as complete base
predicates so every derived relation works identically over first-class schema
v7 `oracle-verdict` records (`verdict/6`) and legacy `relation/3` bridges:

| Relation | Rule |
| --- | --- |
| `falsified_under(M, C)` | `verdict(V, M, falsified, _, _, _)` or `falsifies(V, M)`, plus `boundary_condition(V, C)` |
| `open_hypothesis(H, Label)` | hypothesis entity, `not falsified(H)`, `not verified(H)` (covering both `verdict/6` and legacy bridges) |
| `unblocked_retest_candidate(H, B, X)` | `denied_because(H, B)`, `mitigates(X, B)`, `not retested(H, X)` |

Helper relations `falsified`, `verified`, `retested` keep the negation
stratified. Each row carries its rule id and premises in `supports`.

```sh
mneme memory query <workspace> --scope project:oracle-lab \
  --rules examples/oracle-verdict-rules.json --relation unblocked_retest_candidate
```

### v2 (`examples/causal-skeleton-rules.json`)

The v2 bundle preserves all v1 derived relations above and adds three formal
causal derivations evaluated within default Datalog work limits:

1. **Precondition-validity separation** — distinguishes falsifications that
   genuinely refuted a mechanism from runs whose preconditions were violated,
   unknown, or unrecorded:

   | Relation | Meaning |
   | --- | --- |
   | `verdict_context(V, C, State)` | Ternary view normalized from `verdict_context_{satisfied,violated,unknown}` (`"satisfied"` \| `"violated"` \| `"unknown"`). |
   | `untested_precondition(V, H, C)` | `falsifies(V, H)`, `implements(H, M)`, `precondition(M, C)`, and `C` was violated (`verdict_context(V, C, "violated")`) or not explicitly satisfied (`not precondition_satisfied(V, C)`). |
   | `valid_refutation(V, H)` | `falsifies(V, H)` with stratified `not any_violated_precondition(V, H)` — requires explicit satisfaction of every precondition of `H`'s mechanism. |

2. **Halpern–Pearl grounded sufficient interventions** — replaces the
   single-blocker fallacy of v1 `unblocked_retest_candidate` by requiring all
   conjunctive blockers to be mitigated with zero precondition conflicts:

   | Relation | Meaning |
   | --- | --- |
   | `remaining_blocker(H, X, B2)` | Candidate intervention `X` mitigates at least one blocker of `H`, yet `denied_because(H, B2)` remains unmitigated by `X`. |
   | `intervention_conflict(H, X, C)` | `implements(H, M)`, `precondition(M, C)`, and `invalidates(X, C)` — `do(X)` breaks a precondition required by `M`. |
   | `ready_retest_candidate(H, X)` | `X` mitigates at least one blocker of `H`, `not has_remaining_blocker(H, X)`, `not has_intervention_conflict(H, X)`, and `not retested(H, X)`. |
   | `precondition_restoring_intervention(V, H, X, C)` | `untested_precondition(V, H, C)`, `enables(X, C)`, `not has_intervention_conflict(H, X)`, and `not retested(H, X)`. |

3. **Selection-diagram transportability** — implements Pearl–Bareinboim
   $S$-node causal reachability checks from a verdict's context to a target
   context:

   | Relation | Meaning |
   | --- | --- |
   | `target_context(TargetCtx, C, State)` | Ternary view normalized from `target_context_{satisfied,violated,unknown}`. |
   | `active_s_node(V, TargetCtx, C)` | Explicit context discrepancy between `V` and `TargetCtx` where `verdict_context` and `target_context` disagree (`S1 != S2`) or both report `"unknown"`. |
   | `verdict_transports(V, M, TargetCtx)` | Verdict `V` on mechanism `M` transports to `TargetCtx` iff no `active_s_node` is or causally reaches (via `enables`, `invalidates`, `causes_failure`/`failure_mode`, `precondition`) a precondition or failure mode of `M`, no causal ancestor of `M` is `"unknown"` or unobserved on one side, and every precondition of `M` is observed in both `V` and `TargetCtx`. |

```sh
mneme memory query <workspace> --scope project:oracle-lab \
  --rules examples/causal-skeleton-rules.json --relation ready_retest_candidate

mneme memory query <workspace> --scope project:oracle-lab \
  --rules examples/causal-skeleton-rules.json --relation verdict_transports
```

A row means *a retest or transport is proposed*, not that absence of other
candidates is established. Run with an unbounded-enough limit and check
`status`/`exhaustive`.

## Fixtures and tests

- [`fixtures/oracle-verdicts/workspace-command.json`](../fixtures/oracle-verdicts/workspace-command.json): shared v1 + v2 synthetic workspace asserted by the `oracle_verdict_*` tests in [`crates/mneme-cli/tests/cli.rs`](../crates/mneme-cli/tests/integration/cli.rs).
- [`fixtures/oracle-verdicts/causal-skeleton-scenarios.json`](../fixtures/oracle-verdicts/causal-skeleton-scenarios.json): adversarial v2 scenarios (conjunctive blockers, precondition-invalidating interventions, violated/unknown/omitted preconditions, transitive causal-path and failure-mode $S$-nodes, and Why-Not explanations) asserted in [`crates/mneme-cli/tests/causal_skeleton.rs`](../crates/mneme-cli/tests/integration/causal_skeleton.rs).

## Training export

`mneme memory export-oracle-verdicts` is a read-only JSONL export of labeled
`(hypothesis, bridge, verdict)` tuples for reranker training (#85). The command
reads the committed record set directly and exports both first-class schema v7
`oracle-verdict` records (`RecordKind::OracleVerdict`) and legacy
`oracle_verdict` entity + bridge relation conventions.

```sh
mneme memory export-oracle-verdicts <workspace> --scope project:oracle-lab \
  [--output verdicts.jsonl] [--limit 10000] \
  [--revision <workspace-revision>] [--as-of 2026-01-01T00:00:00Z]
```

`--scope` selects the one scope exported. The pinned store has no
scope-constrained snapshot or record read (a `mneme-core` limitation queued
for Wave 2), so the exporter loads and integrity-checks the complete
authoritative snapshot, and the complete historical snapshot when one is
requested, and only then drops every record outside `--scope` before
validation. An out-of-scope record never contributes a tuple, a citation, or a
diagnostic, but the scope filter runs after the all-scope load: an unreadable
payload in another scope can still prevent the export, and a corrupt or
missing payload anywhere in the workspace fails that load as a store integrity
failure before the exporter sees any record. `--revision` pins the historical
content view and defaults to the workspace head. `--as-of` further limits that
view to records recorded at or before the given RFC 3339 instant. `--limit` is
between 1 and 100000; it bounds the detailed tuples emitted, not the
eligibility work, and closure evidence (below) is retained for every admitted
bridge even when its tuple is truncated. `--output` names a new file; an
existing file is refused and never replaced.

### Tuple contract

Each line is one `mneme.oracle-verdict-export.v1` object, sorted by hypothesis
record id, verdict record id, then bridge record id. Each exported entry comes
from either:

1. A first-class schema v7 `oracle-verdict` record (`RecordKind::OracleVerdict`)
   pointing at a `hypothesis` entity (`bridge.id == verdict.id`,
   `bridge.relation_type` derived from `outcome`, `status` taken directly from
   `OracleVerdictStatus`, embedded `receipt` rendered under `verdict.receipt`
   when present), or
2. A legacy `verifies`, `falsifies`, or `inconclusive_for` relation from an
   `oracle_verdict` entity to a `hypothesis` entity.

An entry is exported only when all of these hold:

- `oracle_kind` matches `[a-z0-9][a-z0-9_.-]{0,63}` (lowercase, at most 64
  bytes, validated with `mneme_core::is_valid_oracle_kind`).
- `artifact_digest` is `sha256:<64 lowercase hex>` or
  `blake3:<64 lowercase hex>` (validated with
  `mneme_core::is_valid_artifact_digest`).
- `outcome` is `verified`, `falsified`, or `inconclusive` (and for legacy
  bridges agrees with the bridge relation type); `boundary_conditions`, when
  present, is text.
- For schema v7 `oracle-verdict` records, `status` is active (`proposed` or
  `accepted`) in both the rendered view and the authoritative head; `retracted`,
  `rejected`, and `superseded` verdicts are withheld and never close their
  hypothesis.
- Every endpoint involved in the verdict, bridge, or its provenance decodes with
  the core typed reference decoder. A `local-ref` resolves to a record in the
  exported view; a `pinned-ref` additionally requires the named record
  revision to be one the current workspace still knows (a revision removed by
  retention is unknown), and its declared kind must match the record's kind. A
  bridge or hypothesis endpoint that pins a revision other than the revision
  the exported view holds withholds the entry: the exporter renders exactly one
  revision of an entity, so rendering the visible values under an older pin
  would attribute them to a different receipt.
- Every cited artifact source (embedded `artifact-sources` on a schema v7
  `oracle-verdict` and/or `artifact_source` relations in the pinned revision or
  in the current workspace state) is a present `source-revision` record in the
  exported scope that no retention suppression has touched.

Any other verdict or bridge is withheld and reported, never emitted. That
includes an endpoint that is external, typed unresolved, undecodable, or pinned
to an unknown revision: such a citation withholds the verdict instead of
disappearing from the walk as if the verdict carried no citation. An
`artifact_source` relation whose `from` is an identifiable typed unresolved
reference still names its verdict, so that verdict is withheld rather than
exported with an empty source list. The strict `workspace commit` path refuses
such a relation at admission; the exporter fails closed anyway for records
written by another producer.

### Provenance and forgetting

Retention eligibility is decided from authoritative current provenance, not
from the `--revision`/`--as-of` view. The exporter reads the current embedded
`artifact-sources` and `artifact_source` edges plus the retention suppression
ledger (`workspace.active_suppressions()`), so a citation added *after* the
verdict still binds a historical export: once the cited source is forgotten, an
export from before the citation existed withholds the verdict instead of
treating it as uncited. For schema v7 `oracle-verdict` records, `mneme-retention`
also propagates `Forget` from cited `SourceRevision` records directly to
dependent `OracleVerdict` records, erasing them from HEAD snapshots and
recording `Forgotten` suppressions that withhold historical exports. Provenance
that cannot be resolved - the verdict is absent from the current state, is
retracted/rejected/superseded, a cited record is no longer present, is not a
`source-revision`, is outside the exported scope, or is suppressed - withholds
the entry. `artifact_sources` in `provenance` are the authoritative cited source
identities, with the revision at which each was read. Suppressions are applied
at the cited revision: an identity-wide suppression covers every revision, while
a revision-scoped one covers only that revision.

`derived.open_hypothesis` is false when an admitted `verified` or `falsified`
bridge for the hypothesis exists. `derived.closed_by` names the first such
bridge in export order: its bridge record and revision plus the closing
verdict's record and revision, all cited in `provenance`. A truncated bridge
outside `--limit` still closes its hypothesis and is still named.

### Publication fence and output

Both the historical and authoritative snapshots are pinned to one eligibility
generation. Publication must be serialized with retention, so the exporter
opens the workspace read-write and takes the store's shared commit lock through
`Workspace::eligibility_guard(pinned generation)` immediately before
publishing, then rechecks the current revision while that guard is held. A
retention barrier (every forget) takes the exclusive workspace lock, so it
either waits for the guarded publication or advances the generation first and
makes the guard acquisition fail; a stale generation or a revision moved by an
ordinary commit refuses the command. A workspace this process cannot open
read-write is refused rather than published without the fence.

`--output` is prepared before the fence without ever naming a staging entry.
Where the platform supports it (Linux on a filesystem with `O_TMPFILE`), the
bytes are written and synced into an unnamed `O_TMPFILE` inode in the
destination directory, and publication makes one atomic no-clobber empty-path
hard link of the held descriptor; a post-link identity mismatch is reported and
the other writer's entry is left in place. Otherwise the bounded export stays
in memory, and only after the guard is held and the revision recheck passes is
the destination created `O_CREAT|O_EXCL|O_NOFOLLOW` and written and synced;
a failed write or sync reports the incomplete file and leaves it. No path ever
unlinks or removes a file or directory, so a refused fence creates nothing and
deletes nothing in the output directory. The published file has the private
`0600` mode (or a stricter one the umask imposed), and an existing file or
symlink is refused, never replaced or followed.

Stdout receives no bytes before the fence passes. With stdout, publication is
complete only once every byte has been written and flushed while the shared
lock is held; a downstream reader that has already consumed bytes cannot have
them recalled, because stdout is a stream rather than an atomic publish.

With `--output` the summary JSON is printed to stdout; without it the tuples go
to stdout and the summary to stderr. The summary carries `schema`, `scope`,
`workspaceRevision`, `eligibilityGeneration`, `asOf`, `output`, `tuples`,
`truncated`, `withheldCount` (total withheld bridges), and `withheld` (at most
1000 detailed diagnostics).

### Future work

Scope-limited historical reads (Wave 2) would let the exporter avoid loading
the complete snapshot before filtering; today an unreadable payload outside
`--scope` can still fail the export.
