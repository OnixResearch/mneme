## ADDED Requirements

### Requirement: Native UI candidate profile gate
The candidate verifier SHALL launch the production `mneme-desktop` against a synthetic folder vault under Xvfb, unset `WAYLAND_DISPLAY`, send real keyboard input through visible widgets, verify a persisted unsaved draft and saved note, and retain an observable outcome. Missing display infrastructure SHALL be reported as unavailable, never pass.

#### Scenario: Xvfb drives the production editor and draft lifecycle
- **WHEN** Linux and the Nix-provided Xvfb tools are available
- **THEN** the gate SHALL create a note, exercise keyboard focus and source editing, observe its persisted draft, save it, and verify the note file contains the typed text

#### Scenario: Display tools are missing
- **WHEN** `Xvfb`, `xvfb-run`, or `xdotool` is absent from PATH
- **THEN** candidate verification SHALL record the native UI gate as unavailable and SHALL NOT count it as passed

### Requirement: Installed package candidate profile gate
The candidate verifier SHALL build `.#default`, record and validate its Nix store path, verify both installed executables, and run the CLI and desktop help from that package with `env -i` and only temporary HOME, TMPDIR, and minimal PATH values.

#### Scenario: Installed binaries run outside the development runtime environment
- **WHEN** the package contains both executables
- **THEN** the gate SHALL initialize and inspect a temporary workspace and run `mneme-desktop --help` under the scrubbed environment, retaining the store path and bounded logs

#### Scenario: Installed binary is missing
- **WHEN** either packaged executable is absent or not executable
- **THEN** the installed-package gate SHALL fail and SHALL NOT report the package as passed

### Requirement: Candidate-only gates remain distinct from repository completion
The `slice` and `full-product` candidate profiles SHALL include the native UI and installed-package gates while keeping them separate from the completion controller's required gate array.

#### Scenario: Candidate profiles include the new gates without changing controller gates
- **WHEN** the candidate profile catalog is constructed
- **THEN** both candidate profiles SHALL bind `native-ui` and `installed-package`, and the repository completion controller SHALL retain its existing required-gate set
