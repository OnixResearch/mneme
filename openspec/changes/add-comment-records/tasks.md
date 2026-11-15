# Tasks: add-comment-records

All tasks describe future implementation and verification. This proposal is
registered as optional in `docs/experiments.json`; no task is complete until
its behavior runs and is verified.

## 1. Comment records

- [ ] 1.1 Add a comment record kind with actor, scope, document, revision, range or block, text, reply-to and mentions, in the engine with its kernel decisions; verify with engine tests.
- [ ] 1.2 Write, resolve and list comments for a note in the desktop without editing the note; verify through the shell's update loop.

## 2. Review and sharing

- [ ] 2.1 Review comments from other actors in the Inbox before they are shown; verify over a real workspace.
- [ ] 2.2 Export and import comments per scope through the record exchange and authenticated import, refusing unaccepted scopes and unknown signers; verify two workspaces converge in either order.

## 3. Acceptance and records

- [ ] 3.1 Register an acceptance suite for comment records and scoped sharing; verify strict acceptance passes.
- [ ] 3.2 Move the change from the optional inventory to the plan, update the documents and archive it with its baseline.
