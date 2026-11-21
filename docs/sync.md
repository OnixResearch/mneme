# Sharing a vault between devices

Mneme keeps every device's workspace local. This document says how a vault is
shared between devices today, what travels and what stays, how conflicts are
settled, and the slices that follow. The first slice is implemented by
[add-vault-sync](../openspec/changes/archive/2026-11-14-add-vault-sync/proposal.md);
the later ones are designs.

## The model

A folder vault (`mneme-desktop --folder DIR`) keeps its notes as plain files in
`DIR` and its workspace in `DIR/.mneme`. The files are the shared part. Each
device opens the same folder with its own workspace, which imports the files
other devices changed about every six seconds, exactly as it imports edits
made by another editor on the same machine. A file-sync tool carries the files
between devices: Syncthing, git, Dropbox, Nextcloud, iCloud Drive or anything
else that copies files.

The workspace must not travel. It is a SQLite ledger and a content store that
one process at a time writes; a sync tool copying it between devices produces
conflicting copies inside it, and two devices writing one ledger corrupt
their histories. Each device rebuilds its own from the files.

## Setting up a shared folder

1. Put the vault folder under the sync tool on every device.
2. Keep `.mneme` out of the tool. The palette command **Keep the workspace out
   of git and Syncthing** adds `/.mneme` to the folder's `.gitignore` and
   `.stignore`, keeping every other line. Run it on each device that uses
   Syncthing: Syncthing does not sync `.stignore` itself. Dropbox has no ignore
   file; mark the directory ignored with its `com.dropbox.ignored` extended
   attribute. Tools without an ignore mechanism, iCloud Drive among them,
   cannot hold a vault until the exchange slice below exists.
3. Open the folder with `mneme-desktop --folder DIR` on each device.

## What travels and what stays

| Travels with the files | Stays in each device's workspace |
| --- | --- |
| Note text, Markdown and AsciiDoc | Revision history and the ability to go back |
| Front matter properties and `mneme-view` blocks | Recoverable drafts and unsaved changes |
| Links, tags, folders and archived notes (the `archive/` folder) | Claims, evidence, decisions and agent activity |
| Renames and moves, as moved files | Images attached through Mneme (`mneme-image:` references) |
| | Forgotten notes: a note deleted on one device is reported missing on the others and stays committed there |

## Conflicts

When two devices change one note before the tool has carried either change
across, Syncthing, Dropbox and Nextcloud keep the other device's version as a
copy beside the note:

| Tool | Copy of `Beds.md` |
| --- | --- |
| Syncthing | `Beds.sync-conflict-20260501-101010-ABCDEFG.md` |
| Dropbox | `Beds (Ann's conflicted copy 2026-05-01).md` |
| Nextcloud | `Beds (conflicted copy 2026-05-01 101010).md` |

Mneme does not import a copy as a note when the note it belongs to exists. The
Inbox lists it under **Changed on two devices** with the lines that differ
between the committed note and the copy, and three choices:

- **Keep this version** deletes the copy.
- **Use the other version** commits the copy's text as the note's next
  revision, rewrites the note's file, and deletes the copy. A note with unsaved
  changes is refused, so a draft is never overwritten.
- **Keep both** renames the copy to `Beds (other version).md`; the next sync
  imports it as a note of its own.

Open **Show differences** before choosing a version. The decision is bound to
that note revision and those exact bytes of the copy. Mneme refuses a stale
comparison and refreshes it. If the copy changes while **Use the other version**
is saving, the reviewed text can already be committed; the newer copy stays
for a new review. The final check moves the copy aside first, so cleanup never
unlinks a replacement at the old path. If a newer file prevents safe restoration
of a displaced copy, the error gives its `.mneme-quarantine-…` path. These steps
do not lock other editors out of files they already have open.

A git merge that stopped on a conflict leaves `<<<<<<<`, `=======` and
`>>>>>>>` lines in the file. Mneme imports the file like any other edit and
lists the note under **Unfinished merges**; editing the markers away and saving
removes it from the list. Markers inside fenced code are not counted.

### Limits of this slice

- Copies are recognised by the three name forms above. iCloud Drive's
  `Beds 2.md` and OneDrive's `Beds-LAPTOP.md` cannot be told apart from real
  note names, so they are imported as notes.
- A sync compares the first 20 copies; a copy larger than 512 KiB or not UTF-8
  text is listed without its differences. Only compared copies can be settled
  in the Inbox.
- Choosing a version replaces whole text. Merging the two versions line by line
  is done by hand: keep both, then copy the wanted lines across.
- Settling is a file operation on this device; the sync tool carries the
  result to the others.

## Later slices

### Memory exchange

Claims, evidence, decisions and agent activity are records in one workspace.
Sharing them needs an exchange the file layer cannot provide by copying the
ledger. Each device would export the records it created as signed bundles into
its own directory of a shared exchange folder, written only by that device, so
the sync tool never sees two writers of one file. Every device imports the
bundles of the others through the engine's authenticated import, which already
verifies signed assertion bundles. Records are immutable and content
addressed, so importing a bundle twice or in another order converges on the
same set. Two rules carry over from the engine and must hold across devices:
a retraction or decision travels as a record, never as an edit of an earlier
one; and a forgotten source travels as its deletion barrier, so a device that
still holds the source cannot resurrect it on the others. Record references to
notes resolve by path and content digest, because each device assigns its own
note identities.

### Three-way merge of note text

Both devices' histories hold the revision the two versions started from,
recognisable by its content digest. With that base, edits to different lines
merge without asking, and only overlapping edits come to the Inbox. This needs
the exchange above to find the base when the two devices never shared a
revision.

### Direct transport

The exchange folder can travel by any file-sync tool. A later transport could
carry the same bundles directly between a user's devices without a third-party
service; the bundle format stays the same.

### Not planned

A hosted sync service, and real-time co-editing of one note by several people.
