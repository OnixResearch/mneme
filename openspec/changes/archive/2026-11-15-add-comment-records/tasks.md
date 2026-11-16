# Tasks: add-comment-records

## 1. Comment records

- [x] 1.1 Add a comment record kind to the engine with actor, scope, document, the pinned source revision, block or range, text, reply-to, mentions, status and `resolves`, with its view, exchange and retention handling; verify with the engine's comment, exchange and retention tests and its flake checks.
- [x] 1.2 Decide threads, replies, resolutions, the earlier-text mark, waiting comments, mentions, the text check and the decision status in the notes core; verify with its unit tests.
- [x] 1.3 Write, reply to, resolve and list comments for a note in the desktop's Comments tab without editing the note, refusing a second resolution; verify over real workspaces in the `ui/comments` suite and on the running desktop.

## 2. Review and sharing

- [x] 2.1 Turn imported comments into proposals, admit only proposed comments naming the calling agent through the agent API, and list waiting comments in the Inbox with Accept and Dismiss; verify with the engine's API test and the suite's import, agent and resolution cases.
- [x] 2.2 Export only named scopes and refuse a bundle carrying a scope its signer is not trusted for, naming it, through `mneme exchange` with a version-two trust file; verify with the engine's exchange tests and the suite's unaccepted-scope case.

## 3. Acceptance and records

- [x] 3.1 Register the `ui/comments` acceptance suite for comment records and scoped sharing; verify strict acceptance passes.
- [x] 3.2 Move the change from the optional inventory to the plan, update the documents and archive it with its baseline.
