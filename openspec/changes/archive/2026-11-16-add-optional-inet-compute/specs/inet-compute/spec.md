# Optional Interaction-Net Compute

## Purpose

Decide, with measurements, whether Mneme should adopt an interaction-net backend for small pure integer scores. The experiment runs one frozen synthetic score through direct Rust, Noble's packed graph evaluator and Noble's revision-3 net on identical rows, and records an adoption decision. It never enables a backend.

## ADDED Requirements

### Requirement: Optional scope without a product path
The `inet-compute` capability SHALL remain an optional experiment registered in `docs/experiments.json`. It SHALL NOT add required obligations, change required owners or gates, or be called by any recall, ranking or memory operation.

#### Scenario: Required completion is unchanged
- **WHEN** the required plan and its verification gates are evaluated
- **THEN** they SHALL neither include nor depend on this experiment, and no product command SHALL run the interaction-net adapter

### Requirement: Pinned program, graph and executable
A measurement SHALL bind the frozen score source `7*x + 3*y`, its Noble-extracted graph, Noble's source revision, the executable's canonical path and SHA-256, the net contract, lowering, rule and representation revisions, and declared limits. It SHALL refuse any mismatch before running and SHALL re-extract the graph from the source with the pinned executable, requiring exactly the bound graph.

#### Scenario: An artifact is substituted
- **WHEN** the request names another source, or the source, graph or executable differs from its bound digest or path
- **THEN** the measurement SHALL refuse to run

#### Scenario: A graph is outside the admitted profile
- **WHEN** a graph contains an operation other than input, constant and wrapping add, subtract or multiply, refers to a later node, or lacks exactly two inputs and one output
- **THEN** admission SHALL refuse it as unsupported

### Requirement: Identical rows and an independent oracle
Every arm SHALL score the identical ordered rows, and every result SHALL be compared with an oracle computed exactly in `i128`. Only a complete readback, one normal row per input in input order from the expected graph and evaluator, SHALL count.

#### Scenario: A readback is incomplete or reordered
- **WHEN** Noble's output omits, repeats, reorders or adds a row, names another graph or evaluator, or carries a malformed value
- **THEN** the attempt SHALL be invalid and contribute no scores

#### Scenario: A feature is outside the score's domain
- **WHEN** a row has a feature outside `0..=1_000_000`
- **THEN** the host SHALL refuse it before any arm runs, never clamping it

### Requirement: Full-width controls on both evaluators
Controls whose sums, differences and products overflow, and the pair `2^53` and `2^53 + 1`, SHALL run through both Noble evaluators and SHALL match the modulo-2^64 oracle exactly.

#### Scenario: Arithmetic wraps at the signed boundary
- **WHEN** a control adds 1 to `i64::MAX`
- **THEN** both evaluators SHALL return `i64::MIN`

#### Scenario: Integers exceed a double's exact range
- **WHEN** a control's operands are `2^53` and `2^53 + 1`
- **THEN** the results SHALL keep every bit and the operands SHALL stay distinct

### Requirement: Distinct failure outcomes
An unavailable executable, exhausted interaction fuel, a passed deadline, cancellation, an exceeded output cap, an out-of-domain feature and an unsupported operation SHALL each report its own outcome and the boundary it was found at. A deadline or cancellation SHALL stop the process's whole group and return. No failure SHALL produce a score.

#### Scenario: A deadline passes while a child holds the output pipe
- **WHEN** a call's deadline passes and a background process still holds its output open
- **THEN** the call SHALL report a timeout promptly

#### Scenario: The net breaks an invariant
- **WHEN** Noble exits with a reject whose code is `E-NET-REFUSED` or `E-NET-INTERNAL-INVALID`
- **THEN** the attempt SHALL be an invalid computation, not a refused input

### Requirement: Measured costs and a recorded decision
The report SHALL record, for workloads of 4, 256 and 8,192 rows, each arm's first and repeated costs from the start of an attempt until its scores exist, failed attempts, the harness build, scratch-directory cleanup and the metrics it does not observe. The adoption decision SHALL be recorded with the measurement, and no backend SHALL be enabled after a NO-GO.

#### Scenario: The net is slower than the alternatives
- **WHEN** the net's repeated cost exceeds the packed evaluator's and direct Rust's on the same rows
- **THEN** the recorded decision SHALL be NO-GO, and losses SHALL be retained rather than hidden
