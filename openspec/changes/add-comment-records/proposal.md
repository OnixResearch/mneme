# Add comment records and decide collaboration scope

## Why

Notion is built around shared workspaces with comments, mentions and
permissions. Mneme is local and single-user, and agents propose changes through
the Inbox ([#47](https://github.com/OnixResearch/mneme/issues/47)). This
proposal decides how far Mneme goes toward collaboration before anything is
built; it is registered as an optional proposal in
[experiments.json](../../../docs/experiments.json).

## What Changes

- **Decision:** Mneme stays single-writer per workspace. It adds no server, no
  accounts and no live co-editing; notes keep travelling as files through a
  folder sync, and records travel through the record exchange of
  [#39](https://github.com/OnixResearch/mneme/issues/39).
- Comments and mentions become records with provenance: actor, scope, the
  note revision and the text range or block they are about, and an optional
  reply-to. They are reviewed like proposals: a comment from another device or
  an agent arrives in the Inbox, and accepting it shows it beside the note.
- Scopes are the unit of sharing and permission: a device exchanges only the
  scopes it is configured to share, and imports only bundles whose scopes it is
  configured to accept, through the existing authenticated import.

## Capabilities

### New Capabilities

- `comment-records`: comments and mentions as reviewable records, shared by
  scope.

### Modified Capabilities

None until implemented.

## Impact

When implemented: a comment record kind in the engine, its Inbox review, a
comments margin in the rendered view, and scope settings for the record
exchange. Notes stay files; nothing changes how a note is edited.

## Dependencies

- [add-authenticated-import](../archive/2026-11-14-add-authenticated-import/proposal.md)
  supplies authenticated, scoped import.
- [add-vault-sync](../archive/2026-11-14-add-vault-sync/proposal.md) supplies the
  folder sync notes travel by and its Inbox review.
