# Tasks: add-plugin-host

All tasks describe future implementation and verification. This proposal is
registered as optional in `docs/experiments.json`; no task is complete until
its behavior runs and is verified.

## 1. Host

- [ ] 1.1 Choose and pin a WebAssembly runtime with fuel, memory and deadline limits; verify a looping, allocating and trapping plugin is stopped and reported.
- [ ] 1.2 Define the host interface and manifest with the capabilities of the design; verify a plugin cannot reach anything it was not granted.

## 2. Extension points

- [ ] 2.1 Run palette commands, view layouts and importers from granted plugins off the UI thread; verify over a real vault.
- [ ] 2.2 Deliver plugin changes as Inbox proposals with the plugin's provenance; verify nothing commits without the reader.

## 3. Acceptance and records

- [ ] 3.1 Register an acceptance suite for grants, limits and proposals; verify strict acceptance passes.
- [ ] 3.2 Move the change from the optional inventory to the plan, update the documents and archive it with its baseline.
