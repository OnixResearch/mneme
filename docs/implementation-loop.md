# Run the Rust implementation loop

The complete recurring prompt is
[prompts/implement-mneme.md](../prompts/implement-mneme.md). It drove the
admitted OpenSpec capabilities through real Rust implementation, behavior
checks, and archival. New selected changes are separately registered and must
not be inferred from historical completion. The same loop verifies the
application and its exact pinned engine dependency.

## Start

From the repository root:

```sh
nix develop
just check
omp
```

Inside the OMP interactive interface, paste:

```text
/loop 100 --until 'bash scripts/loop-stop.sh' Read and execute prompts/implement-mneme.md. Resume the next dependency-ready implementation slice from repository state.
```

This uses OMP's built-in loop. `100` is a bounded repeat budget, not a promise
that the application will finish in that many iterations. The initial prompt
runs before the stop condition is checked; current OMP counts subsequent
automatic submissions against the repeat budget. If the budget expires with
work remaining, inspect progress and start the same command again.

The command syntax was checked against official
[oh-my-pi source at e325ffc](https://github.com/can1357/oh-my-pi/tree/e325ffc73ab86e03bdd20a91b77d8e2b3964c906),
whose coding-agent package reports version 18.18.7. The parser supports
`/loop [count|duration] [--while|--until '<command>'] [prompt]`. `/loop` is an
interactive slash command, not an `omp --loop` or `omp loop` CLI subcommand.
If an older OMP installation rejects this grammar, check its local help/version
and update through your existing OMP installation method.

## What one iteration does

The agent reads the durable state and relevant OpenSpec artifacts, selects an
unfinished dependency-ready slice, implements working behavior in Rust, verifies
it, and records the next step. It preserves user changes and uses focused local
commits on an implementation branch. The source prompt specifies the actual
document, memory, inference, retention, UI, MCP, and evaluation obligations.

Progress lives in [implementation-progress.md](implementation-progress.md), task
lists, and [plan.json](plan.json). Terminal state and verification evidence live
in [implementation-state.json](implementation-state.json). Conversation history
is useful context but is not the only checkpoint.

## The stop condition

`bash scripts/loop-stop.sh` is a fast predicate. It does not run a cold Nix build
on each turn. OMP's default shell-condition timeout is 30 seconds, so expensive
builds belong in the explicit verification step.

| Repository condition | Predicate exit | Meaning |
| --- | --- | --- |
| Work remains or old completion evidence is stale | 1 | Continue implementing |
| Full verification passed for current sources | 0 | Stop with status `complete` |
| A detailed blocker has been recorded | 0 | Stop with status `blocked`, not complete |
| Invalid control state or checker failure | 2 or another error | OMP reports a gate error and stops |

OMP uses the exit code, not stdout, for `--until`. The controller normalizes
ordinary failed verification to pending work; a Rust test exit code of 101 must
not be passed straight through as the loop condition.

The agent must use this command to record completion:

```sh
node scripts/loop-state.mjs verify
```

It checks the full plan/archival contract and runs the fixed verification gates,
including the pinned engine's independent checks and actual kernel proofs,
real application acceptance and the default Nix build. Only success
records `complete`. Evidence is bound to a fingerprint of current source files;
source edits invalidate it. Mutable progress/state and generated outputs are
excluded from the fingerprint so recording a result does not invalidate itself.
This is an engineering completion guard, not a security boundary against an
agent deliberately editing the verifier. Review the actual code and tests.

A genuine blocker is recorded with:

```sh
node scripts/loop-state.mjs block 'Reason' 'Observed evidence' 'Exact next action'
```

After addressing it:

```sh
node scripts/loop-state.mjs resume
omp
```

Then paste the same `/loop` command. The prompt directs the agent to finish
independent work and try supported alternatives before declaring a blocker.

## Pause and resume OMP

Use `/loop` while a loop is active to disable repeats. Esc suspends the loop and
aborts the current streaming turn. In current OMP, the next manually submitted
prompt after suspension becomes the new recurring body; use the full launch
command above when restarting this workflow.

`omp --continue` resumes the recent session. You can also start a fresh session:
the prompt reads progress from the repository either way. Inspect the worktree
and blocker state before resuming. Do not assume a paused loop or an exhausted
budget produced a verified release.

## Hosted verification

GitHub Actions does not replace this controller. The
[verification workflow](../.github/workflows/verification.yml) runs
`node scripts/check-planning.mjs` for the Specifications gate on pull requests and pushes to
`main`. On `main`, after the Specifications job passes and when a read-only
`brittonr/rats` deploy key is configured as the `MNEME_RATS_DEPLOY_KEY`
repository secret, it runs the full `node scripts/loop-state.mjs verify`
controller. [Hosted verification](hosted-verification.md) names the gates in the
subset, the exact administrator setup and the public input URL rewrites.

## OpenSpec lifecycle

[plan.json](plan.json) remains the dependency inventory. It supports an
explicit implementation lifecycle:

| Field | Allowed values / behavior |
| --- | --- |
| `state` | `proposal-only`, `active`, `complete` |
| `changes[].status` | `planned`, `in_progress`, `implemented`; omitted means `planned` |
| `changes[].archivePath` | Required only for implemented changes; exact `openspec/changes/archive/YYYY-MM-DD-<id>` |

The plan moves from `proposal-only` to `active` to `complete` as work proceeds.
For a new change, set state to
`active` as implementation starts. Mark individual tasks only after their
behavior and checks exist. After a capability is complete and verified, use the
pinned OpenSpec CLI to archive it and sync its baseline specification. Check the
installed CLI's `archive --help` when selecting flags. Repair links in README,
roadmap, design documents, and archived artifacts as part of the move.

An `implemented` entry requires all numbered tasks completed, no remaining
active duplicate, the archived artifacts, and a populated capability baseline
retaining the archived requirement headings. Set plan state to `complete` only
after every entry meets that contract. The checker rejects premature archives,
missing baselines, duplicate archives, and incomplete terminal plans.

Archival proves that the repository's workflow was followed; executable behavior
and coverage evidence are still required by the completion controller and review.

## Scope of completion

The prompt covers records, workspace transactions, evidence, retention, Datalog,
recall, consolidation, documents, CLI/MCP, the [Rats/Iced desktop UI](rats-integration.md), evaluation, and a
real optional Prolog adapter. Optional activation does not count as implementing
an adapter. Optional vector/external benchmark choices may remain disabled where
the specification permits, with actual evaluation decisions and honest capability
metadata. No paid API or private dataset is required for baseline operation.

`verify` runs the fixed gates against the current source and records completion
only when they pass; it rejects a specification-only state rather than
announcing false completion. The last recorded run covers the committed source
in [implementation-state.json](implementation-state.json), and a source change
invalidates it.

## Versioned work and candidate-local observations

The Rust CLI adapter exposes three read/run interfaces after they appear in
`mneme implementation --help`:

```sh
mneme implementation project --root .
mneme implementation profile --root . slice
mneme implementation profile --root . full-product
```

`project` emits `mneme.openspec-work-projection` v3. It binds the current plan,
the shared `scripts/required-capabilities.mjs` inventory, active and archived
OpenSpec package sources, task lines, requirement/scenario identities, slice
maps, prerequisite work versions, and profile digests. Archived capabilities
remain historical baseline: `baselineHistory` binds every archived package and
task digest/identity and every current capability baseline spec digest and its
requirement/scenario identities. None becomes ready work; checked task boxes,
progress files, and premature archives never create accepted work. Missing or
ambiguous sources and dependency cycles fail closed.

Slice identities use the `mneme.openspec-work-version.v3` hash framing. Each
prerequisite contributes its change, task, and exact expected version. Changing
a prerequisite's source therefore changes downstream versions, including
transitive dependents, without changing unrelated versions. The projection
envelope is still v3, but earlier slice hashes are not current and must be
rediscovered.

The active capture changes carry `implementation-slices.json` maps. Each map
binds the package's declared dependencies to specific tasks, not to completion
of an entire prerequisite package. These maps allow the plan to be projected;
they do not supply the missing trusted prerequisite receipts. The projection's
Kiln handoff remains blocked because its admitted `WorkSourceKind` has no
native OpenSpec source. The exact field-by-field
comparison with Kiln's current `ImplementationWork`, `CandidateVerification`,
`CiFact`, and `CiCheck` contracts—including their limits and fields Mneme
deliberately does not synthesize—is in the archived
[projection design](../openspec/changes/archive/2026-11-14-project-versioned-openspec-work/design.md#handoff-and-limits).

`profile` emits the exact admitted gate commands and source pins for `bootstrap`,
`slice`, or `full-product`. The full-product profile retains all twelve profile
gates: the ten repository completion-controller gates, including the separate
`node scripts/verify-core-dependency.mjs proofs` kernel-proof job, and two
candidate-only gates. The slice profile also includes the kernel, native UI,
and installed-package checks. The two new candidate gates are declared
separately from the completion controller's required gate array, so they do not
change `node scripts/loop-state.mjs verify`'s gate set. On a host other than
x86_64-linux, proof execution is reported as unavailable, never as passed.

The candidate-only `native-ui` gate builds and launches the production
`mneme-desktop` in an Xvfb server against a synthetic folder vault. It unsets
`WAYLAND_DISPLAY` and sends real `xdotool` keyboard input to create a note
(retrying Ctrl+N while the folder is still loading). Keys sent while focus is
still moving are dropped, so instead of sleeping it replaces the editor's text
(Ctrl+1, Ctrl+A, typing) until a persisted draft of that note holds all of it,
then waits for autosave to commit the draft. It does this once with a probe in
the rendered view, presses Ctrl+E once, and again with the source text. Then it
types fresh text and presses Ctrl+S at once. Autosave counts idle time in
500 ms ticks and saves at 2,000 ms, so it can save just over 1,500 ms after an
edit; the gate passes only when the note holds the new text sooner than
1,500 ms after typing began. The desktop refuses a save while its previous
command is finishing, so an attempt that misses the window is left to autosave
and retried with new text, at most three times; autosave alone never passes.
`Xvfb`, `xvfb-run`, and `xdotool` must be available on
PATH. The gate exits with status 77 when a tool is missing or Xvfb fails to
start, and the profile runner records that as `unavailable`, never passed; only
the `native-ui` and `installed-package` gates may report status 77 this way.
The run is X11-only and is not a compositor/Wayland test.

The candidate-only `installed-package` gate builds `.#default`, retains and
prints its exact Nix store path, and verifies the `mneme` and `mneme-desktop`
executables. It runs `mneme workspace init`, `mneme workspace status`, and
`mneme-desktop --help` through `env -i`, with only an empty PATH and temporary
HOME/TMPDIR, to avoid inheriting the development shell's runtime environment.
A host without `nix`, or whose Nix cannot reach its store daemon, is reported
as `unavailable`.

Neither gate sets its own deadline on a build: the runner's gate timeout
applies, so a slow build is recorded as `timed-out` and the runner kills the
gate's whole process group. Where a gate does bound a command itself (the Xvfb
session, each `xdotool` call, the scrubbed binaries), it stops that command
together with every process the command started.

The local runner executes the profile's fixed build/test commands on the
invoking host with the invoking user's privileges; it is not a sandbox. Run it
only on a candidate you trust. Invocation requires an externally pinned source
inventory, profile, projection, selected slice ID, and work version. It does
not manufacture the host capture. Use `mneme implementation verify --help` and
`mneme implementation check --help` for the complete argument syntax. The
verification command requires:

- `--candidate-root`, `--candidate-inventory`, and
  `--candidate-inventory-sha256` for the externally captured candidate and its
  exact inventory bytes;
- `--profile-file` and `--profile-sha256` for one emitted profile;
- `--work-projection`, `--work-projection-sha256`, `--slice-id`, and
  `--work-version` for the exact current projected slice;
- `--artifact-dir` and `--report`, both outside the candidate source tree;
- optional `--cancel-file`, a path outside the candidate and artifact trees.

The profile, projection, and inventory digest arguments are SHA-256 of the
exact corresponding file bytes; slice ID and work version come from the
projection output. No sample candidate path or inventory is supplied because
the Lattice capture owner has not provided that interface.

The cancellation marker is optional. Creating it during a run requests
cancellation; the runner kills and waits for the current process group, records
a non-passing `cancelled` disposition, and does not start the next gate. Timeouts
and combined stdout/stderr overflow are likewise bounded and non-passing.
Successful commands retain separate logs, exact argv, exit/signal/timing data,
and source/profile/work identities. `mneme implementation check` rehashes the
report and logs and rechecks current candidate, projection, profile, and
environment bindings.

These are **local observations only**. The inventory's `captureReference` is a
caller-supplied reference that Mneme does not verify as a Lattice host capture;
all reports set `accepted=false` and contain no trusted receipt. Kiln #46 still
needs an independent profile executor/result mapper, and Lattice still needs
the host-owned capture and moved-target revalidation path. Until those owners
admit those integrations, a local `passed` result does not mean Kiln acceptance,
integration qualification, native UI evidence, or installed-application
verification. Do not create an inventory by hand and describe it as a trusted
capture.

## Primary OMP references

- [Loop grammar](https://github.com/can1357/oh-my-pi/blob/e325ffc73ab86e03bdd20a91b77d8e2b3964c906/packages/coding-agent/src/modes/loop-limit.ts)
- [Condition exit codes](https://github.com/can1357/oh-my-pi/blob/e325ffc73ab86e03bdd20a91b77d8e2b3964c906/packages/coding-agent/src/modes/loop-condition.ts)
- [Loop settings and timeout](https://github.com/can1357/oh-my-pi/blob/e325ffc73ab86e03bdd20a91b77d8e2b3964c906/packages/coding-agent/src/modes/settings.ts)
- [Interactive scheduling](https://github.com/can1357/oh-my-pi/blob/e325ffc73ab86e03bdd20a91b77d8e2b3964c906/packages/coding-agent/src/modes/interactive-mode.ts)
- [CLI and session options](https://github.com/can1357/oh-my-pi/blob/e325ffc73ab86e03bdd20a91b77d8e2b3964c906/docs/cli-reference.md)
