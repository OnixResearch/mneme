# verified-decision-kernel Specification

## Purpose
The pure decision kernel, its checked-in Lean translation, the theorems proved
over that translation, and the gate that keeps the three in step.

## Requirements

### Requirement: Decisions live in a pure kernel

The workspace SHALL take commit admission, idempotent replay, publication,
purge, cleanup accounting, restore gating, scope isolation, assertion
lifecycle, acceptance status, completeness, budget, excerpt-window and
boundary-syntax decisions from `mneme-kernel`. Shells SHALL gather facts and
act on the kernel's decision; they SHALL NOT re-derive a kernel decision
inline.

#### Scenario: A shell needs a decision

- **WHEN** the workspace coordinator has read the stored command, the base revision and the erasure generation inside its commit transaction
- **THEN** it obtains the outcome from the kernel's commit decision
- **AND** it performs exactly the effect that decision names

### Requirement: The kernel is pure and extractable

`mneme-kernel` SHALL have no dependencies, SHALL NOT perform I/O, allocate,
read a clock or panic, and SHALL stay inside the Rust subset the pinned
extractor translates.

#### Scenario: The kernel stays extractable

- **WHEN** kernel source changes
- **THEN** the pinned extractor still translates the whole crate without an opaque or external definition
- **AND** the translation contains no axiom

### Requirement: The translation is bound to the source

The repository SHALL keep the Lean translation of `mneme-kernel` checked in.
The proof gate SHALL regenerate the translation with the pinned extractor and
SHALL fail when it differs from the checked-in copy in any byte.

#### Scenario: Kernel source drifts from the translation

- **GIVEN** a kernel function was edited without regenerating the translation
- **WHEN** the proof gate runs
- **THEN** it fails and names the translation as stale
- **AND** no proof result is reported

### Requirement: Every kernel decision has proved properties

Every public kernel function SHALL be the subject of at least one inventoried
Lean theorem over the translation. Theorems SHALL show that the function always
returns and SHALL state the property the consuming specification relies on.
Proof sources SHALL NOT contain `sorry`, `admit`, added axioms, `native_decide`
or opaque definitions, and every inventoried theorem SHALL depend only on
`propext`, `Classical.choice` and `Quot.sound`.

#### Scenario: A retry is answered from the stored command

- **WHEN** a command is already stored under the actor, scope and idempotency key
- **THEN** the proved commit decision is replay or idempotency conflict, never stale base or barrier advanced

#### Scenario: Changed content is never replaced

- **WHEN** the publication decision is to replace a working file
- **THEN** the observed content is proved equal to the content the committer expected

#### Scenario: Nothing passes from no evidence

- **WHEN** acceptance status is aggregated over an empty set of cases, suites or capabilities
- **THEN** the proved result is unimplemented and the acceptance gate is not satisfied

#### Scenario: Absence needs a complete answer

- **WHEN** absence is established
- **THEN** the answer is proved empty, exhaustive, over complete and correctly declared inputs, within every limit, at the pinned erasure generation

#### Scenario: Retraction is final

- **WHEN** an assertion's prior lifecycle is retracted
- **THEN** every transition is proved refused

#### Scenario: A theorem is added without an inventory row

- **WHEN** the proof gate finds a public theorem that the inventory does not list, or a public kernel function that no theorem covers
- **THEN** it fails and names the theorem or function

### Requirement: The gate is reproducible and states its limits

The repository SHALL provide one command that runs the complete proof gate with
the pinned extractor, Lean release and Aeneas library, prints a single verdict
line with the theorem and function counts, and exits non-zero on any failure.
Documentation SHALL state that the proofs cover the translation of the kernel
only: the extractor, the Lean kernel, the conversion of digests to kernel
words, and the shells that gather facts are trusted, not proved.

#### Scenario: The gate passes

- **WHEN** `just proofs` runs in the development shell on a clean tree
- **THEN** the translation is regenerated and found identical
- **AND** every inventoried theorem builds and passes the axiom audit
- **AND** the verdict line reports the counts

#### Scenario: A required tool is missing

- **WHEN** the extractor or the pinned Lean release is not available
- **THEN** the gate fails with the missing tool named
- **AND** it does not report a proof result
