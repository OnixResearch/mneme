## Decisions

The archive covers a single explicitly selected scope, not the open editor
state. A canonical manifest identifies a committed snapshot and enumerates
record revisions, introducing commit batches, source digests and retention
decisions. One body entry per digest carries exact retained bytes. The SHA-256
trailer detects accidental damage; it does not authenticate or encrypt the
backup. Do not archive to a path inside the workspace.

Restore resolves the original batches in order through engine admission so
records in the same commit can still refer to each other. A new genesis and
new commits preserve record/revision ids and eligible payloads, not workspace
revision ids. A gap left by an omitted revision relinks history and is reported.
Retention rows are installed before replay. Refuse an archive that would leave
unresolved references. Validate in a private sibling directory, then publish
with an atomic no-clobber rename. Unambiguous working-file paths are rebuilt
from retained sources, not from potentially edited working files.

## Limits

No drafts, sync or trust settings, workspace SQLite files, pending transfers,
or live merge. No protection from a backup made before a later forget; handling
older copies remains the operator's responsibility. Unsupported or out-of-scope
material is not silently restored under a different scope.
