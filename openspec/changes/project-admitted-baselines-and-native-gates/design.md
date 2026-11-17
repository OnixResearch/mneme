## Context and goals

The projection already derives active work from plan entries that have explicit slice maps. That is the correct boundary for runnable work, but it leaves completed changes and capability baselines without a complete, machine-readable historical record. The candidate verifier already binds exact local sources and records bounded gate outputs; the missing checks are an actual Iced desktop interaction and the binaries produced by the Nix package.

This change extends those existing contracts without adding a second work database, marking repository completion, or treating a local verifier result as trusted acceptance.

## Projection design

The work document advances to schema version 3. It keeps active mapped slices unchanged and adds `baselineHistory`:

- `archivedChanges` records each archived change's package path and package/task-file digests, all archived task identities and versions, and the requirement/scenario identity references already bound to that package's spec digests.
- `capabilitySpecifications` records every `openspec/specs/*/spec.md` path and exact byte digest, with its stable requirement/scenario identities. `baselineObligations` carries the full identity/version records and is the referenced definition for each baseline identity.
- Stable identities derive from their source location and requirement/scenario/task identity; version digests also include exact source bytes. A changed spec/task source therefore changes the affected version, and a renamed heading becomes a distinct identity.
- Archived tasks must be checked and remain history; only explicit active slice-map entries can create slices. A fully archived plan therefore has an empty `slices` array.
- Capability inventory completeness is checked against the discovered plan/spec contents. No current change count is a code constant; twelve-change fixtures remain explicitly historical.
- Each archived task identity carries its own line digest (`lineSha256`); the change's `taskFileSha256` is the digest of the whole `tasks.md`.
- Optional experiments in `docs/experiments.json` stay outside admitted work but are validated as `scripts/experiments.mjs` validates them: reserved path names and dependency cycles are refused, an implemented experiment needs exactly one archive and no active directory, an unfinished one an active directory and no archive, and either must hold its `.openspec.yaml`, proposal, design, tasks and capability spec. An implemented experiment's baseline spec may sit in `openspec/specs/` beside the required ones.

## Candidate gate design

`candidateGates` is a second, explicitly separate array in `scripts/loop-state.mjs`. The Rust profile parser binds the existing ten completion-controller commands and the two candidate-only commands from their respective arrays. Slice and full-product candidate profiles include `native-ui` and `installed-package`; the completion controller's required gate array remains unchanged.

The native UI runner checks that `Xvfb`, `xvfb-run`, and `xdotool` are executable. Its CLI gate preflight maps missing tools to an `unavailable-platform` observation, which yields overall `unavailable` rather than pass. With tools available, it builds the real `mneme-desktop` binary in the candidate's pinned Cargo target, creates a synthetic Markdown folder vault and isolated home/XDG directories, unsets `WAYLAND_DISPLAY`, starts the app through `xvfb-run`, and sends real keyboard input to create a note, retrying Ctrl+N while the folder is still loading. Keys sent while focus is still moving (the note opening, the source toggle building its editor) are dropped, so instead of sleeping it replaces the editor's text with Ctrl+1, Ctrl+A and typing until a persisted draft of that note holds all of it, then waits for autosave to commit the draft; only idempotent keys repeat. It does this with a probe in the rendered view, presses the source toggle once, and does it again with the source text, observing the persisted unsaved draft. Finally it types fresh text and presses Ctrl+S at once. Autosave counts idle time in 500 ms ticks and saves at 2,000 ms, so it can save just over 1,500 ms after an edit; an attempt therefore counts only when the note holds the new text sooner than 1,500 ms after typing began. The desktop refuses a save while its previous command (an autosave) is still finishing, so after a 2 s settle an attempt that misses the window is left to autosave and retried with new text, at most three times; autosave alone can never pass. It reports the draft artifact, note path and save latency. A missing widget, input that never lands, a missing draft, or a save never attributable to Ctrl+S is a gate failure. A Linux host whose Xvfb fails to start exits with status 77, as does a host missing the tools.

The installed-package runner builds `.#default` with `--no-link --print-out-paths`, records and validates the resulting store path, then checks both expected executable files. It runs `mneme workspace init`, `mneme workspace status`, and `mneme-desktop --help` through `env -i` with only an empty PATH and temporary HOME/TMPDIR, from a temporary workspace. Missing binaries or any nonzero command result fails the gate; a host without `nix`, or whose Nix cannot reach its store daemon, exits with status 77.

Both runners cap their own subprocess output and let the existing Rust supervisor retain bounded logs and command disposition. The supervisor maps status 77 to `unavailable-platform` only for these two gates; any other gate's 77 stays a failure. Builds have no deadline of their own, so the supervisor's gate timeout records a slow build as `timed-out` and kills the gate's process group, which every subprocess stays in. A command the runners bound themselves (the Xvfb session, each `xdotool` call, the scrubbed binaries) is stopped together with every process it started, found through `/proc`. They add no Cargo dependency. Synthetic scratch state is removed after each run.

## Risks and limits

- Native UI execution is Linux/X11-specific. Missing Nix-provided display tooling, or an Xvfb that cannot start, is `unavailable`, not a successful UI result.
- Ctrl+S attribution is timing-based: on a host loaded enough that a real Ctrl+S save takes more than 1,500 ms, the gate fails rather than pass a save it cannot attribute.
- Xvfb drives production widgets but does not emulate a window manager or certify compositor/Wayland behavior.
- The local verifier still runs with the invoking user's privileges and has no Kiln acceptance authority or Lattice host capture.
- The new candidate-only gates do not alter the ten-gate repository completion controller; they are required when a candidate slice/full-product profile is explicitly run.
