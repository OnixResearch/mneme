# Functional Epistemic Memory, Compositor & Op-Braked Agents Specification

## Purpose

Defines the head-rev pinned standing view derivation, deterministic compositor replay, and Datalog op-brake enforcement contracts for Derive-the-World Wave 13.

## Requirements

### Requirement: Head-Rev Pinned Standing Datalog Views & Retention Purge
`mneme-core` and `mneme` MUST derive columnar Datalog standing views and hybrid recall projections strictly from `head_rev`, enforce writer/reader version gates, and physically purge invalidated projections via `mneme-retention`.

#### Scenario: Vault rebase invalidates stale standing view
- **GIVEN** a Mneme vault advancing from revision `R1` to `R2`
- **WHEN** `mneme-datalog` and `mneme-retention` update standing views
- **THEN** all projections reference `R2`, obsolete `R1` projections are physically purged, and counterfactual blast-radius / Vein Platonic sparks reflect `R2` deterministically.

### Requirement: Op-Brake Enforcement & Skill-Cache Probation
`animus` agent-turn derivations MUST enforce dynamic Datalog verified op-brakes (`OP_BRAKE_GUARD=ENFORCED`) and trigger guarded skill-cache probation on silent shift.

#### Scenario: Unverified action or bypassed op-brake halts Wave 13
- **GIVEN** an Animus agent turn where dynamic Datalog op-brakes fail or are bypassed (`OP_BRAKE_GUARD!=ENFORCED`)
- **WHEN** the Wave 13 Lattice `Condition` gate evaluates the turn receipt
- **THEN** execution halts fail-closed and blocks `WAVE13_VERDICT=PASS`.

### Requirement: Deterministic Compositor Replay
`tile-sim` and `tile-hermit` MUST produce identical canonical lowercase BLAKE3 layout/frame digests across repeated deterministic resize and input schedules.

#### Scenario: Repeated tile-sim run matches canonical digest
- **GIVEN** a fixed `tile-sim` resize and DEC 2026 framing trace
- **WHEN** replayed twice
- **THEN** both runs produce bit-identical canonical lowercase BLAKE3 digests verified against the Nickel Digest contracts.
