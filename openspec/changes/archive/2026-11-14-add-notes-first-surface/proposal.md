# Add a notes-first surface

## Why

Mneme's window showed its engine to every reader: record identities beside
each link, scan statistics under the backlinks, an image-import form and a
draft-recovery box on every note, "COMMITTED" badges and a revalidation status
naming the erasure policy. Notion and Obsidian show the note. Agents that
record observations and propose claims through the agent API had no place in
the window where a person saw what they did or decided on their proposals
without opening the engine workbench and walking its graph.

## What Changes

- The note shows itself first. Links name the notes they open; the backlink
  coverage reads "All 12 notes were checked" or "Checked 500 of 10,000
  notes; more may link here"; the image form appears behind "Attach image…",
  and the draft versions box once asked for or once it has something to
  report; the badge reads "Saved" or "Unsaved"; a refresh after another
  actor's change says so in those words; the engine tab is named Memory; the
  header names the vault before its scope.
- An Inbox button in the sidebar shows how many proposed claims wait in the
  scope. The inbox lists them newest first with the claim in words, who
  proposed it, when and how much evidence it has; Review shows the claim, its
  quoted evidence and Accept and Reject with an optional reason, and the full
  inspector one click further. A decision closes the card, names what was
  decided and takes the proposal out.
- The inbox lists what other actors recorded: observations and other
  episodes, claims they proposed or asserted, and decisions, newest first.
  The reader's own records are left out.
- The inbox is read at startup, after a change made outside the window and on
  every change while it is shown. A note switch does not cancel it; an
  erasure-generation change drops it.

## Capabilities

### New Capabilities

- `notes-first-surface`: plain-language note chrome with engine details on
  demand, and the inbox of proposals and agent activity.

### Modified Capabilities

None.

## Impact

App only: `mneme_notes::listing::inbox` (ordering, bounds, wording),
`mneme_desktop::model::review` and `Vault::inbox` (the read),
`ReadKind::Inbox`, the inbox pane and review card, the on-demand note panels,
plain-language labels, and the `ui/inbox` acceptance suite. The engine is
unchanged.

## Dependencies

- [add-note-navigation](../2026-11-14-add-note-navigation/proposal.md)
  supplies the navigation state and the palette the inbox joins.
- [add-memory-consolidation](../2026-11-11-add-memory-consolidation/proposal.md)
  supplies proposed claims and their decisions.
- [add-agent-memory-api](../2026-11-10-add-agent-memory-api/proposal.md)
  supplies the agents whose records the activity lists.
