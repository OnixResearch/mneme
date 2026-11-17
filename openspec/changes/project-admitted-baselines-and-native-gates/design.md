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

## Candidate gate design

`candidateGates` is a second, explicitly separate array in `scripts/loop-state.mjs`. The Rust profile parser binds the existing ten completion-controller commands and the two candidate-only commands from their respective arrays. Slice and full-product candidate profiles include `native-ui` and `installed-package`; the completion controller's required gate array remains unchanged.

The native UI runner checks that `Xvfb`, `xvfb-run`, and `xdotool` are executable. Its CLI gate preflight maps missing tools to an `unavailable-platform` observation, which yields overall `unavailable` rather than pass. With tools available, it builds the real `mneme-desktop` binary in the candidate's pinned Cargo target, creates a synthetic Markdown folder vault and isolated home/XDG directories, unsets `WAYLAND_DISPLAY`, starts the app through `xvfb-run`, and sends real keyboard input to create a note, focus the source editor, type text, observe the persisted unsaved draft, and save. It reports the draft artifact and saved note path. A missing widget, ignored input, missing draft, or missing saved content is a gate failure.

The installed-package runner builds `.#default` with `--no-link --print-out-paths`, records and validates the resulting store path, then checks both expected executable files. It runs `mneme workspace init`, `mneme workspace status`, and `mneme-desktop --help` through `env -i` with only an empty PATH and temporary HOME/TMPDIR, from a temporary workspace. Missing binaries or any nonzero command result fails the gate.

Both runners cap their own subprocess output, enforce timeouts, and let the existing Rust supervisor retain bounded logs and command disposition. They add no Cargo dependency. Synthetic scratch state is removed after each run.

## Risks and limits

- Native UI execution is Linux/X11-specific. Missing Nix-provided display tooling is `unavailable`, not a successful UI result.
- Xvfb drives production widgets but does not emulate a window manager or certify compositor/Wayland behavior.
- The local verifier still runs with the invoking user's privileges and has no Kiln acceptance authority or Lattice host capture.
- The new candidate-only gates do not alter the ten-gate repository completion controller; they are required when a candidate slice/full-product profile is explicitly run.
