# bounded-query-modes Specification

## Purpose
How bounded Prolog queries state their mode (ground test, find one, enumerate, collect), declared variables, request-bound readback and truthful completion and exhaustiveness.

## Requirements

### Requirement: Explicit mode results preserve completeness

The shared reasoning operation SHALL distinguish ground truth, one qualifying answer, bounded derivation enumeration and distinct-binding collection. A successful worker termination MUST NOT turn incomplete input or a capped result into exhaustive evidence.

#### Scenario: Missing ground fact in incomplete input

- **WHEN** a real engine exhausts a ground query over an explicitly incomplete authorized image
- **THEN** the result SHALL be unknown, not false
- **AND** the result SHALL remain non-exhaustive

#### Scenario: Independent query modes retain their result contract

- **WHEN** the same authorized input is queried using GroundTest, FindOne, Enumerate or Collect
- **THEN** the returned typed result SHALL identify that mode
- **AND** duplicate derivations SHALL count toward enumeration but not distinct-binding collection
