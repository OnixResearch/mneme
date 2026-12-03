# candidate-slice-local-verification Specification

## Purpose
How exact candidate work versions are verified locally under versioned profiles with bounded, retained, drift-checked evidence that never grants trusted acceptance.

## Requirements

### Requirement: Exact candidate profile identity
The CLI SHALL bind each local verification to the exact candidate commit/tree and bounded source inventory, selected projected slice/work version, task/specification/mapping identities, and profile source digest. The full-product profile SHALL contain every admitted gate, including the explicit kernel-proof job, and SHALL remain distinct from bootstrap and slice profiles.

#### Scenario: Full profile retains kernel proof
- **WHEN** the full-product profile is constructed from admitted controller source
- **THEN** it SHALL contain all ten current gates and SHALL bind `node scripts/verify-core-dependency.mjs proofs` as a separate job

#### Scenario: Changed candidate cannot reuse a local result
- **WHEN** candidate files, work projection, selected task, profile, or tracked source set changes
- **THEN** verification SHALL refuse or report source drift rather than reuse an earlier passing observation

### Requirement: Bounded local gate observation
The CLI SHALL execute only the exact caller-pinned profile, drain output under its bound, enforce a monotonic timeout and operator cancellation, kill and wait for the process before another gate starts, and retain hashed logs plus exit/signal/timing data. Nonzero exit codes SHALL remain negative outcomes.

#### Scenario: Gate failure remains a negative outcome
- **WHEN** a Rust gate exits with code 101 while its wrapper exits successfully
- **THEN** the local observation SHALL record the Rust gate failure and SHALL NOT report all gates as passed

#### Scenario: Timeout or cancellation terminates the worker
- **WHEN** a gate exceeds its deadline, output limit, or receives operator cancellation
- **THEN** the runner SHALL terminate the process group, wait for its worker, preserve a non-passing disposition, and not start the next gate until termination is confirmed

### Requirement: Local observations never manufacture acceptance
Repository task checkboxes, profile files, log hashes, and local reports SHALL NOT create a trusted acceptance receipt. Candidate capture provenance and accepted evidence SHALL remain explicitly unavailable until their external owners provide those authorities.

#### Scenario: Local report has no trusted acceptance
- **WHEN** every local gate passes and its logs recheck successfully
- **THEN** the result SHALL remain `local-observation-only`, `accepted=false`, and receipt-free

#### Scenario: Host capture or Kiln executor is unavailable
- **WHEN** the caller supplies only a local candidate inventory or local logs
- **THEN** Mneme SHALL report the capture reference as unverified and SHALL NOT claim Kiln/Lattice qualification

### Requirement: Native UI candidate profile gate
The candidate verifier SHALL launch the production `mneme-desktop` against a synthetic folder vault under Xvfb, unset `WAYLAND_DISPLAY`, send real keyboard input through visible widgets, verify a persisted unsaved draft and a note saved by Ctrl+S, and retain an observable outcome. A save SHALL count as Ctrl+S's only when it lands sooner after the last keystroke than autosave's idle threshold allows. Missing or unstartable display infrastructure SHALL be reported as unavailable, never pass.

#### Scenario: Xvfb drives the production editor and draft lifecycle
- **WHEN** Linux and the Nix-provided Xvfb tools are available
- **THEN** the gate SHALL create a note, exercise keyboard focus and source editing, observe its persisted draft, save new text with Ctrl+S, and verify the note file contains that text before autosave could have saved it

#### Scenario: First launch opens an existing folder through the keyboard
- **WHEN** the gate starts the production desktop without arguments in a fresh data directory
- **THEN** it SHALL use the command palette and the focused folder path input to open a synthetic Markdown folder in place
- **AND** it SHALL verify that the notes are committed in `DIR/.mneme` and that the original note files keep their bytes

#### Scenario: Ctrl+S is ignored
- **WHEN** the desktop ignores Ctrl+S and only autosave writes the typed text
- **THEN** the gate SHALL fail because the save cannot be attributed to Ctrl+S

#### Scenario: Display tools are missing
- **WHEN** `Xvfb`, `xvfb-run`, or `xdotool` is absent from PATH, or Xvfb fails to start
- **THEN** candidate verification SHALL record the native UI gate as unavailable and SHALL NOT count it as passed

### Requirement: Installed package candidate profile gate
The candidate verifier SHALL build `.#default`, record and validate its Nix store path, verify both installed executables, and run the CLI and desktop help from that package with `env -i` and only temporary HOME, TMPDIR, and minimal PATH values. A host without Nix, or whose Nix cannot reach its store daemon, SHALL be reported as unavailable, never pass or fail.

#### Scenario: Installed binaries run outside the development runtime environment
- **WHEN** the package contains both executables
- **THEN** the gate SHALL initialize and inspect a temporary workspace and run `mneme-desktop --help` under the scrubbed environment, retaining the store path and bounded logs

#### Scenario: Installed recall still cites the committed source after restore
- **WHEN** the packaged CLI imports synthetic Markdown, recalls it through a scoped MCP session, and restores a scoped backup into a fresh workspace
- **THEN** the gate SHALL verify the cited source identity, exact revision and quoted bytes in both workspaces
- **AND** it SHALL refuse an out-of-scope recall and distinguish committed source bytes from an uncommitted working-file edit

#### Scenario: Installed binary is missing
- **WHEN** either packaged executable is absent or not executable
- **THEN** the installed-package gate SHALL fail and SHALL NOT report the package as passed

#### Scenario: Nix is unavailable
- **WHEN** `nix` is absent from PATH
- **THEN** candidate verification SHALL record the installed-package gate as unavailable

### Requirement: Candidate-only gates remain distinct from repository completion
The `slice` and `full-product` candidate profiles SHALL include the native UI and installed-package gates while keeping them separate from the completion controller's required gate array.

#### Scenario: Candidate profiles include the new gates without changing controller gates
- **WHEN** the candidate profile catalog is constructed
- **THEN** both candidate profiles SHALL bind `native-ui` and `installed-package`, and the repository completion controller SHALL retain its existing required-gate set
