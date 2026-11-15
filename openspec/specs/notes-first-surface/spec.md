# notes-first-surface Specification

## Purpose
A window that shows the note in plain words, with engine details one action
away, and an inbox where a person reviews the claims agents proposed, decides
each with an optional reason, and sees what other actors recorded.

## Requirements

### Requirement: The note shows itself first

The note pane SHALL show the note's title, path, actions and a saved or unsaved
state in plain words; the image attachment form and the draft versions box
SHALL appear only when asked for or when they have something to report, and
the note's revision and erasure generation SHALL remain visible beside it.

#### Scenario: Details appear when asked for

- **WHEN** a note opens and the reader then chooses to attach an image and to find draft versions
- **THEN** the form and the box were absent at first and appear after each request

### Requirement: Links read as notes

The links panel SHALL name the note each resolved link opens, say plainly when
a link names no note or more than one, and state the backlink coverage in
words that never present a partial scan as complete.

#### Scenario: A partial scan says more may link

- **WHEN** the backlink scan covers fewer notes than the scope holds
- **THEN** the panel says how many it checked and that more may link here

### Requirement: Proposals wait in an inbox

The window SHALL show how many proposed claims wait in the scope and list
them, newest first and bounded, each with its claim in words, its proposer,
its age and its evidence count; proposals of other scopes SHALL NOT appear.

#### Scenario: Two agents propose

- **WHEN** two agents commit proposals about a labelled entity in the scope and another scope holds proposals too
- **THEN** the inbox lists the scope's two claims by the entity's label, newest first, and nothing else

### Requirement: A proposal is decided from the inbox

Reviewing a proposal SHALL show its claim, proposer, quoted evidence and
decision controls with an optional reason; once a decision commits, the review
SHALL close, name the decision and the claim, and the proposal SHALL leave the
inbox.

#### Scenario: Accepting from the inbox

- **WHEN** the reader reviews a proposal and accepts it
- **THEN** the inbox says it was accepted and no longer lists it

### Requirement: Other actors' activity is listed

The inbox SHALL list the episodes, proposed or asserted claims and decisions
recorded in the scope by actors other than the reader, newest first and
bounded; a decided claim SHALL be reported by its decision.

#### Scenario: The reader's own records are left out

- **WHEN** two agents and the reader record observations
- **THEN** the activity lists the agents' observations, newest first, and not the reader's

### Requirement: The inbox follows the vault

The inbox SHALL be read at startup, after a change made outside the window and
on every change while it is shown; opening another note SHALL NOT cancel the
read, and an erasure-generation change SHALL drop the inbox until it is read
again.

#### Scenario: An agent's proposal arrives while the window runs

- **WHEN** an agent commits a proposal while the window is open on a note
- **THEN** the next revision check raises the Inbox count without a restart
