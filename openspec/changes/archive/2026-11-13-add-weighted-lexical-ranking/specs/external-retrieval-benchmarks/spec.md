# External retrieval benchmarks

## MODIFIED Requirements

### Requirement: A same-harness baseline sees identical inputs

Every run SHALL rank the same documents for the same queries with an Okapi
BM25 baseline using the reference parameters (k1 1.5, b 0.75, epsilon 0.25),
once over the space-split tokens of the LongMemEval paper and once over the
terms Mneme's lexical index uses, as `mneme_recall::lexical_terms` produces
them.

#### Scenario: Baseline and Mneme are compared

- **WHEN** a report lists Mneme and BM25 scores for a query
- **THEN** both rankings come from the same corpus documents, query text and candidate set

#### Scenario: Mneme's terms change

- **GIVEN** Mneme's lexical terms became stems
- **WHEN** a run ranks a query with the same-term baseline
- **THEN** the baseline reads the stems from the function recall indexes with, so the two still see the same terms
