# lexical-relevance Specification

## Purpose
How lexical recall matches and weights query terms: English stems, rarity
weighting from statistics over only the documents a request may read, and
phrase precedence.

## Requirements

### Requirement: Query terms are weighted by rarity

Lexical recall SHALL score a document by summing, over the distinct query terms
it contains, the term's inverse document frequency `ln(1 + (N − n + 0.5) / (n +
0.5))` times its BM25 term-frequency factor with k1 1.2 and b 0.25, where N is
the number of indexed documents and n the number that contain the term. A term
that occurs in fewer documents SHALL weigh more.

#### Scenario: A rare term outweighs common ones

- **GIVEN** five indexed documents that contain the words "what", "did" and "I", and one that contains "sourdough" and none of them
- **WHEN** lexical recall ranks "what did I bake with sourdough"
- **THEN** the document with "sourdough" ranks first

### Requirement: Inflected forms match

Lexical terms SHALL be the English Snowball stems of the lowercase
alphanumeric runs of a text, applied to documents and queries alike.

#### Scenario: A question finds a note that uses another form of its words

- **GIVEN** an indexed note that says "I joined the choir"
- **WHEN** lexical recall ranks "join choirs", which shares no exact word with it
- **THEN** the note is a lexical candidate

### Requirement: Ranking statistics come only from readable documents

Document frequencies, the document count and the mean document length SHALL be
computed from exactly the documents of the request's index: records in the
authorized scopes whose sources are still available. A document outside the
authorization, or a source that was forgotten, SHALL NOT change any score.

#### Scenario: Another scope does not change scores

- **GIVEN** two workspaces with the same documents in the requested scope, one of which also holds many documents with the query's terms in a scope the caller may not read
- **WHEN** the same lexical request is served by both
- **THEN** both return the same candidates in the same order with the same scores

#### Scenario: A forgotten source does not change scores

- **GIVEN** a workspace where a source containing the query's terms was forgotten, and a workspace that never held it
- **WHEN** the same lexical request is served by both
- **THEN** both return the same candidates in the same order with the same scores

### Requirement: An exact phrase still ranks first

The weighted sum SHALL be divided by the largest sum the query could reach, so
it lies between 0 and 1. A document whose lowercase text contains the whole
lowercase query SHALL score 1 more, so it ranks above every lexical candidate
that does not. Equal scores SHALL keep the stable identifier order.

#### Scenario: The phrase match outranks a heavier partial match

- **GIVEN** one document containing "garden shed" once and another that repeats "garden" and "shed" but never as "garden shed"
- **WHEN** lexical recall ranks "garden shed"
- **THEN** the phrase document ranks first

### Requirement: The index version names the weighting

Lexical mode reports SHALL name index version `mneme-lexical-bm25-v2`, so a
ranking can be traced to the term and weighting rules that produced it.

#### Scenario: A lexical response is inspected

- **WHEN** a lexical request is served
- **THEN** its lexical mode report names `mneme-lexical-bm25-v2`
