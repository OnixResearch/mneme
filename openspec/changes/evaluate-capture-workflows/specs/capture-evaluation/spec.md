## ADDED Requirements

### Requirement: Original corpus and independent truth are separate

The evaluator SHALL support private caller corpora and redistributable controls with exact asset digests and separate independent expected transcripts/locations. Recognizer inputs SHALL exclude private truth, queries, labels and corrections. Allowed vocabulary SHALL be recorded separately.

#### Scenario: Private expected transcript changes

- **WHEN** only independent truth changes
- **THEN** a frozen run is refused because its truth digest differs
- **AND** no expected text is passed to a recognizer

### Requirement: Held-out settings and artifact identities are frozen

The evaluator SHALL freeze development/held-out population, scoring rules, thresholds and model/runtime/adapter/preprocessing/decoding identities before inference. Changed pipelines SHALL have distinct named configurations. A missing adapter SHALL remain unavailable, never a successful fallback.

#### Scenario: A model is replaced at the same path

- **WHEN** model bytes differ from the frozen recognizer identity
- **THEN** execution is refused before qualification and no previous result is overwritten

### Requirement: Quality and product correctness are distinct

Reports SHALL retain speech word/name/number/silence/seek/coverage metrics, page character/word/region/order/formula metrics and correction edits. Vault and agent selection, exact source navigation, human correction visibility and evidence-root duplication SHALL be checked through production APIs separately from quality.

#### Scenario: A correct transcript cites the wrong page

- **WHEN** words match independent truth but locations name another page
- **THEN** word error MAY be zero while location/coverage checks fail

### Requirement: Reprocessing preserves selected corrections

Evaluation SHALL retain originals before recognition, correct selected located text through production stale-write guards and run a distinct reprocessing job. Raw machine reprocessing output SHALL be scored independently of selected human text, whose location and revision SHALL survive reopening.

#### Scenario: A new machine result follows a correction

- **WHEN** a corrected original is reprocessed and reopened
- **THEN** both searches select its human correction at the original location
- **AND** machine quality is scored from the reprocessing job's own output

### Requirement: Every attempt and unknown measurement is retained

Reports SHALL distinguish complete, partial, refused, unavailable and failed attempts and retain the complete planned and unit-attempt denominators. Unmeasured time/resources SHALL be unknown, not zero. Provider scores SHALL remain attributed telemetry and deterministic controls SHALL remain distinct from real inference.

#### Scenario: Recognition is unavailable

- **WHEN** a configured modality has no runnable recognizer
- **THEN** its planned attempt remains unavailable in the denominator
- **AND** no model-quality success or measured zero latency is reported

### Requirement: Lifecycle scenarios use real storage and jobs

Deterministic scenarios SHALL exercise production restart, competing runners, cancellation, malformed/oversized results, late completion, source correction, scope and forgetting. Stale or forgotten results SHALL NOT publish, and derivatives SHALL NOT supply independent corroboration.

#### Scenario: The process stops after dispatch

- **WHEN** a runner dies mid-unit and the workspace reopens
- **THEN** uncertain work remains explicit and does not silently repeat
- **AND** an explicit retry is evaluated separately

### Requirement: Large exchange obeys current barriers

Evaluation SHALL exercise two independent workspaces transferring originals larger than former source/bundle bounds through authenticated chunks, without syncing SQLite. Partial, corrupt, duplicate/reordered and delayed forgotten arrivals SHALL preserve exact original locations or remain unavailable.

#### Scenario: Forgotten chunks arrive late

- **WHEN** an original is forgotten during a partial transfer and old chunks later arrive
- **THEN** neither that original nor its derivative text becomes readable

### Requirement: Model decisions are scoped to reproducible evidence

Positive decisions SHALL require complete real held-out initial-modality evidence and passing lifecycle evidence bound to the same executed build/engine. Negative/inconclusive results SHALL remain reproducible. No result SHALL imply a universal handwriting default or completed physical evidence from generated controls.

#### Scenario: Only synthetic controls have run

- **WHEN** deterministic fixtures pass without real pinned speech/page evidence
- **THEN** the recorded decision cannot be continue or change-default
- **AND** defer MAY retain the missing prerequisites
