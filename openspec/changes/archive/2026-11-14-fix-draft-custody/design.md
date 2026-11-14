# Draft custody design

## Ownership and storage

The registered `.mneme-ui/drafts` participant stores each document below
`<document-hex>/<session-hex>/`. A session is a random 128-bit lowercase-hex
identity, unique per DraftStore. Each persisted version is an immutable
20-digit sequence ending in `.json`; its in-progress write uses the same
sequence ending in `.tmp`, and malformed persisted bytes use `.corrupt`.
`.owner.lock` is an empty regular file held under an exclusive advisory file
lock while a controller owns the session. Cloned controllers share the lease;
independent controllers cannot claim a locked session.

Clones also share the latest durable identity under one version mutex. A newer
edit removes only the preceding exact identity after its own file is durable;
adopting a background controller cannot strand a superseded session version.
Recovery refuses to replace text persisted meanwhile. Opening the same note in
the native shell refreshes its existing controller instead of copying its live
session into another one.

Saving takes the workspace shared eligibility guard first, verifies the pinned
generation, creates the unique temporary with create-new semantics, flushes its
bytes, atomically renames it to the final version, and flushes the session
directory. It never replaces another version. Only an exact owned candidate
whose persisted bytes still match its discovered digest may be removed.
Readers only inventory and read; they never delete a temporary or candidate.

## Reopen and conflict policy

Opening adopts a single final candidate when its session lock is available,
which avoids duplicate recovery copies after an ordinary restart. If another
controller still owns that session, the new controller receives an isolated
copy. With multiple independent candidates, opening leaves the committed source
visible and asks the UI to enumerate and explicitly select one. Recovery claims
an unlocked abandoned session or copies the selected candidate when a live
owner holds it. Discard/save completion affects only the candidate identity
owned by that controller; other sessions and newer versions remain recoverable.

The native **Find drafts** action inventories candidates off-thread and displays
their session, version, artifact kind and text preview. **Recover this exact
version** requires an empty current draft. An abandoned original is consumed
only after the recovery copy is durable; a live owner's original is preserved.
Inventory and recovery results never replace text typed during a background
command. Postcommit cleanup uses the current generation and reports cleanup
failure separately from the already committed mutation.

The legacy `<document>.json` record is validated and moved byte-for-byte into a
new owned session while the generation guard is held. A malformed legacy final
is moved to `<document>.json.corrupt`; source text remains unchanged. A selected
candidate is re-read and its stored digest checked before recovery. Existing
base-revision, idempotency, publication, and source compare-and-swap semantics
remain authoritative when a recovered draft is committed.

## Retention inventory and ordering

The desktop registers both `document-keyed-files` and
`document-session-files` roles at `.mneme-ui/drafts`. Planning records legacy
final/temp/quarantine paths and every known session final/temp/quarantine/lock
leaf. After the planned leaves are processed, the store independently scans a
bounded complete inventory and removes any known targeted-document artifact
that appeared after planning. It does not recursively delete directories.
Empty canonical target document/session directories may remain; their opaque
identifiers add no information beyond the forgotten record identity retained in
the ledger and are not draft artifacts.
Unrelated document artifacts are inspected and preserved. Unknown names,
unreadable entries, non-regular leaves, excessive counts/bytes, and symbolic
links or paths escaping the participant leave cleanup unavailable/incomplete.

Draft writes and ordinary commits acquire the shared `workspace.lock` before
any SQLite writer transaction. Retention commits, restore barriers, and direct
eligibility-generation advances acquire the exclusive file lock before the
SQLite writer lock. Thus a barrier waits for an in-flight guarded write and
then inventories it, or advances first and causes a stale writer to fail before
creating bytes. No generation-advance path takes the SQLite writer lock first.

## Scope limits

The participant certifies only its bounded managed files, not forensic media
erasure or arbitrary external copies. It does not resolve competing text,
commit drafts automatically, or weaken existing document revision/publication
conflict handling.
