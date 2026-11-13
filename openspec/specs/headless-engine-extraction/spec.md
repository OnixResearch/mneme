# headless-engine-extraction Specification

## Purpose
Independent ownership of the headless engine, immutable Cargo/Nix application
dependencies, and preservation of Rust, lint, kernel-proof and product
acceptance coverage across the repository boundary.

## Requirements

### Requirement: The engine is independently owned and usable

The private engine repository SHALL own the eleven backend libraries and their
tests and kernel proofs, preserve their relevant Git history and expose an
independent pinned build and verification workflow. It SHALL NOT depend on
Mneme's desktop or CLI. Mneme SHALL retain only its application crates and
SHALL NOT retain duplicate authoritative backend source copies.

#### Scenario: A headless consumer builds the engine

- **WHEN** the engine's locked workspace checks run from its own checkout
- **THEN** all eleven libraries and their tests are built without Rats, Iced or a Mneme sibling checkout
- **AND** their crate names and public contracts remain unchanged.

### Requirement: The application compiles one immutable engine revision

Every application engine dependency SHALL select the same exact published
engine commit. Cargo and Nix SHALL resolve that identity consistently. Private
repository access SHALL NOT embed credentials in build inputs or require
sandbox access to a user's SSH agent.

#### Scenario: Mneme builds without a sibling repository

- **GIVEN** a fresh Mneme checkout with authorized access to its pinned dependencies
- **WHEN** its Cargo and Nix build paths run
- **THEN** the engine is resolved from the pinned private repository
- **AND** no local backend source copy or sibling path replaces that dependency.

### Requirement: Extraction does not reduce verification coverage

The engine SHALL retain its Rust test and lint coverage and actual kernel
proof gate. Mneme's completion workflow SHALL verify that same engine revision
and retain all product acceptance suites. Failure or unavailable engine checks
MUST NOT be reported as application completion.

#### Scenario: The extracted engine is verified by the consumer

- **WHEN** Mneme's completion controller runs
- **THEN** the selected engine's Rust/lint checks and source-bound kernel proof gate run successfully
- **AND** the unchanged product acceptance suites exercise the migrated application.
