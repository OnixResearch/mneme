# Run the Rust implementation loop

The complete recurring prompt is
[prompts/implement-mneme.md](../prompts/implement-mneme.md). It drives all twelve
OpenSpec capabilities through real Rust implementation, behavior checks, and
archival. This setup does not itself implement those capabilities.

The default work inventory is [plan.json](plan.json). Independently registered
[optional experiments](experiments.json) are described in [inets.md](inets.md)
and require separate selection; adding one does not expand baseline completion.

## Start

From the repository root:

```sh
nix develop
just setup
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
including real application acceptance and the default Nix build. Only success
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

## OpenSpec lifecycle

[plan.json](plan.json) remains the dependency inventory. It now supports an
explicit implementation lifecycle:

| Field | Allowed values / behavior |
| --- | --- |
| `state` | `proposal-only`, `active`, `complete` |
| `changes[].status` | `planned`, `in_progress`, `implemented`; omitted means `planned` |
| `changes[].archivePath` | Required only for implemented changes; exact `openspec/changes/archive/YYYY-MM-DD-<id>` |

Set state to `active` as implementation starts. Mark individual tasks only after
their behavior and checks exist. After a capability is complete and verified,
use the pinned OpenSpec CLI to archive it and sync its baseline specification.
Check the installed CLI's `archive --help` when selecting flags. Repair links in
README, roadmap, design documents, and archived artifacts as part of the move.

An `implemented` entry requires all numbered tasks completed, no remaining
active duplicate, the archived artifacts, and a populated capability baseline
retaining the archived requirement headings. Set plan state to `complete` only
after all twelve entries meet that contract. The checker rejects premature
archives, missing baselines, duplicate archives, and incomplete terminal plans.

Archival proves that the repository's workflow was followed; executable behavior
and coverage evidence are still required by the completion controller and review.

Optional experiments use the same lifecycle in a separate
[experiments.json](experiments.json), with `formatVersion: 1`, explicit
`completionScope: optional`, and their own `state`. Each entry declares `id`,
`capability`, `dependencies` and `status`; `archivePath` is required only after
implementation. They cannot take a baseline ID or capability, and required
changes cannot depend on them. Both inventories and their artifacts must
validate. Only registered, valid optional active/archive paths and their tasks
are excluded from the baseline completion audit; unknown paths remain errors.
An optional archive requires its own completed tasks and populated capability
baseline. Optional source and inventory edits still invalidate completion
evidence for the repository.

## Scope of completion

The prompt covers records, workspace transactions, evidence, retention, Datalog,
recall, consolidation, documents, CLI/MCP, the [Rats/Iced desktop UI](rats-integration.md), evaluation, and a
real optional Prolog adapter. Optional activation does not count as implementing
an adapter. Optional vector/external benchmark choices may remain disabled where
the specification permits, with actual evaluation decisions and honest capability
metadata. No paid API or private dataset is required for baseline operation.

The initial source-to-memory vertical slice comes first, but the loop must then
complete the remaining capabilities. Runtime implementation remains pending in
this setup commit. `verify` is expected to reject the current specification-only
state rather than announce false completion.

## Primary OMP references

- [Loop grammar](https://github.com/can1357/oh-my-pi/blob/e325ffc73ab86e03bdd20a91b77d8e2b3964c906/packages/coding-agent/src/modes/loop-limit.ts)
- [Condition exit codes](https://github.com/can1357/oh-my-pi/blob/e325ffc73ab86e03bdd20a91b77d8e2b3964c906/packages/coding-agent/src/modes/loop-condition.ts)
- [Loop settings and timeout](https://github.com/can1357/oh-my-pi/blob/e325ffc73ab86e03bdd20a91b77d8e2b3964c906/packages/coding-agent/src/modes/settings.ts)
- [Interactive scheduling](https://github.com/can1357/oh-my-pi/blob/e325ffc73ab86e03bdd20a91b77d8e2b3964c906/packages/coding-agent/src/modes/interactive-mode.ts)
- [CLI and session options](https://github.com/can1357/oh-my-pi/blob/e325ffc73ab86e03bdd20a91b77d8e2b3964c906/docs/cli-reference.md)
