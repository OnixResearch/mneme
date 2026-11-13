# auxiliary-rank-fusion Specification

## Purpose
Bound character-trigram influence alongside stronger lexical evidence while
preserving full-strength auxiliary retrieval when lexical matches are absent,
with a versioned and inspectable rank policy.

## Requirements

### Requirement: Approximate matches have bounded influence

When a nonempty lexical ranking participates, recall SHALL combine rankings
with k=60 reciprocal-rank contributions and weights 1 for lexical and
structured modes and 0.25 for character-trigram mode. It SHALL preserve raw
scores, weighted contributions, a versioned policy identity, and stable ties.

#### Scenario: Fuzzy distractor competes with lexical evidence

- **GIVEN** lexical evidence and a distractor preferred only by character similarity
- **WHEN** mixed-mode recall ranks them
- **THEN** lexical evidence receives four times the same-rank trigram contribution.

### Requirement: Auxiliary retrieval remains usable without lexical matches

When lexical mode contributes no candidates or is not requested, vector
contributions SHALL retain full strength. Mode failures and omissions SHALL
remain disclosed and lexical-only behavior SHALL remain unchanged.

#### Scenario: Misspelling has no lexical match

- **GIVEN** a query with no lexical match but a matching character-trigram candidate
- **WHEN** mixed-mode recall runs
- **THEN** the vector candidate remains available with full-strength contribution.
