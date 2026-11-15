# Design: add-notes-first-surface

## Context

The workspace interface was built to prove engine behaviour: every panel named
the revision, erasure generation and scope it read, and the claim inspector
was reachable only from the engine workbench's graph. Proposals and agent
records were stored in the memory view, decided through the inspector, and
otherwise invisible.

## Goals

- A reader sees notes and plain words by default; every engine detail stays
  one action away and nothing is removed.
- A person sees what agents proposed and recorded, and decides a proposal in
  two clicks.
- The inbox's ordering and wording live in the pure core.

## Non-goals

- Notes created or edited through the agent API are not listed as activity;
  the memory view carries actors for episodes, assertions and decisions only.
- No notifications outside the window, and no live push: the inbox follows
  the revision checks the window already makes.
- The engine workbench, inspector and their engine vocabulary stay as they
  are, behind the Memory tab and the review card's Details.

## Decisions

### 1. The read

`ViewReader::inbox` opens one memory view of the current revision and reads
the scope's records: proposed assertions become proposals, labelled by their
subject entity's label; undecided assertions, decisions and episodes become
events with their actor and recorded time. An assertion with a decision is
reported by the decision, so an acceptance is not also an "asserted" line. A
record that does not parse is left out. `Vault::inbox` runs it with the
vault's actor, so the reader's own records are not activity.

### 2. Ordering and bounds

`mneme_notes::listing::inbox::pending` orders proposals newest first and keeps
200; `feed` drops the reader's actor, orders events newest first and keeps 50.
Both report the full count, so a cut list says so. `ago` words elapsed time
in whole minutes, hours or days, and a clock that moved backwards reads as
just now.

### 3. When the inbox is read

`ReadKind::Inbox` has its own generation and is not superseded by a note
switch, since the inbox belongs to the vault. A new note list reads it when it
was never read, when it is shown, or after the revision check found a change
made outside the window. Our own autosaves therefore do not read it again
while it is hidden. An erasure-generation change drops the inbox and its
message names why.

### 4. Deciding from the inbox

Review loads the existing claim inspector. The review card shows the claim,
proposer, lifecycle, up to three quoted evidence excerpts and Accept and Reject
through the existing decision command; Details shows the full inspector.
Before the decision is dispatched the card's claim text is remembered; once
the command commits, the card closes and the inbox shows "Accepted: …" or
"Rejected: …", and the list reloads with the note list.

### 5. Details on demand

The image attachment form shows after "Attach image…", or while its path or
message is set. The draft versions box shows after "Find draft versions…" or
while it holds an inventory or a message. Both are palette commands. The
revision and erasure generation of the open note stay in the note's footer,
so a view still names the generation it reflects.
