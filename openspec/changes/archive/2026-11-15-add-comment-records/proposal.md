# Add comment records and share by scope

## Why

Notion is built around shared workspaces with comments, mentions and
permissions. Mneme is local and single-user, and agents propose changes through
the Inbox ([#47](https://github.com/OnixResearch/mneme/issues/47)). This change
decides how far Mneme goes toward collaboration and builds that much:
discussion beside a note, review of what others write, and sharing chosen by
scope.

## What Changes

- **Decision:** Mneme stays single-writer per workspace. It adds no server, no
  accounts and no live co-editing; notes keep travelling as files through a
  folder sync, and records travel through the signed record exchange.
- Comments and mentions become records with provenance: actor, scope, the note,
  the text revision they are about, an optional block or range, an optional
  reply-to, the actors they mention, and a status. A comment never edits its
  note; a reply and a resolution are later records.
- The desktop gets a **Comments** tab beside a note to write, reply to and
  resolve comments, and marks a comment written about an earlier text.
- Comments from another device or from an agent arrive proposed and wait in
  the Inbox until the reader accepts or dismisses them; the agent API admits
  only a proposed comment naming the calling agent.
- Scopes are the unit of sharing: `mneme exchange export` sends only the
  scopes it names, each trusted peer lists the scopes accepted from it, and a
  bundle carrying any other scope is refused with the scope named.

## Capabilities

### New Capabilities

- `comment-records`: comments and mentions as reviewable records beside a note,
  shared by scope.

### Modified Capabilities

None. The record exchange's scope rules are part of this capability's
baseline.

## Impact

The engine gains the comment record kind (schema version 4), its view, its
exchange and retention handling, the agent API's review rule for comments, and
scoped export and trust in the record exchange; a bundle may now carry no
records. The application gains comment rules in the notes core, the vault's
comment operations, the Comments tab, waiting comments in the Inbox, scoped
`mneme exchange` commands with a version-two trust file, and the `ui/comments`
acceptance suite. Notes stay files; nothing changes how a note is edited.

## Dependencies

- [add-authenticated-import](../2026-11-14-add-authenticated-import/proposal.md)
  supplies authenticated, scoped import.
- [add-vault-sync](../2026-11-14-add-vault-sync/proposal.md) supplies the
  folder sync notes travel by and its Inbox review.
- [add-record-exchange](../2026-11-15-add-record-exchange/proposal.md)
  supplies the signed exchange comments travel through.
- [add-workspace-ui](../2026-11-11-add-workspace-ui/proposal.md)
  supplies the desktop note panels and the Inbox.
- [add-agent-memory-api](../2026-11-10-add-agent-memory-api/proposal.md)
  supplies the agent API agents comment through.
