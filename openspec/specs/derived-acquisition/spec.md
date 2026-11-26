# derived-acquisition Specification

## Purpose
Distinguish reproducible derived artifacts (`derived(source, backend, backend-version)`) from irreplaceable canonical originals on `source-revision` records while keeping prior v1–v5 records readable without migration.

## Requirements

### Requirement: Derived acquisition provenance on source revisions

`source-revision` records in schema version 6 SHALL support `acquisition: derived(source, backend, backend-version)` with a pinned `source-revision` reference, matching `derived-from` pin, and commit validation of the upstream `source-revision` in the same scope, while keeping v1–v5 `authored` and `imported` records readable without migration.

#### Scenario: Derived source revision references an existing upstream

- **GIVEN** a committed `source-revision` S1
- **WHEN** a schema v6 `source-revision` S2 is committed with `acquisition: derived(S1, pdftotext, "24.02.0")` and matching `derived-from: S1`
- **THEN** commit validation admits S2 and `SourceView` decodes its `DerivedAcquisition` and reproducible status.

#### Scenario: Derived source revision with missing upstream is refused

- **WHEN** a `derived` `source-revision` references a missing or dangling `source-revision` pin
- **THEN** commit validation rejects the batch.

#### Scenario: Prior authored and imported records remain readable

- **GIVEN** a v2 or v5 `source-revision` with `acquisition: authored` or `acquisition: imported`
- **WHEN** it is validated and decoded under the production schema registry
- **THEN** it succeeds without migration.
