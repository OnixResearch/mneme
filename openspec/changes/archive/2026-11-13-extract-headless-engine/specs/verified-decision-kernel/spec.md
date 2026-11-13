## MODIFIED Requirements

### Requirement: The translation is bound to the source

The pinned `OnixResearch/mneme-core` engine repository SHALL keep the Lean
translation of `mneme-kernel` checked in. The proof gate SHALL regenerate the
translation with the pinned extractor and SHALL fail when it differs from the
checked-in copy in any byte. Mneme SHALL invoke that gate against the same
engine revision its application compiles, not a local duplicate or a different
upstream checkout.

#### Scenario: Kernel source drifts from the translation

- **GIVEN** a kernel function was edited without regenerating the translation
- **WHEN** the proof gate runs
- **THEN** it fails and names the translation as stale
- **AND** no proof result is reported.

### Requirement: The gate is reproducible and states its limits

The engine SHALL provide one complete proof-gate command using the pinned
extractor, Lean and Aeneas library, printing one verdict line with
theorem/function counts and exiting nonzero on failure. Mneme SHALL run it for
its exact engine via `just proofs` and the completion workflow. Documentation
SHALL limit the claim to the kernel translation and identify the extractor,
Lean kernel, digest-to-word conversion and fact-gathering shells as trusted,
not proved.

#### Scenario: The gate passes

- **WHEN** `just proofs` runs in Mneme's development shell
- **THEN** it verifies the same pinned engine revision the application compiles
- **AND** the translation is regenerated and found identical
- **AND** every inventoried theorem builds and passes the axiom audit
- **AND** the verdict line reports the counts.

#### Scenario: A required tool is missing

- **WHEN** the extractor or the pinned Lean release is not available
- **THEN** the gate fails with the missing tool named
- **AND** it does not report a proof result.
