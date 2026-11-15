# Design: add-paste-and-drop

## Context

Image import read one file path from a form, committed the image, appended its
macro to the end of the note without an undo step, and rebased the draft. iced
delivers dropped files as window events and reads only text from the
clipboard; at most one workspace command runs at a time.

## Goals

- Drop or paste an image and see it in the note where the caret is.
- Never lose a dropped file because a command was running.

## Non-goals

- Attaching files other than PNG and JPEG images.
- Dragging rendered parts or images to reorder them.

## Decisions

### 1. What a file is

`notes::transfer::classify` sorts a file by extension, without letter case:
PNG and JPEG images, Markdown and AsciiDoc notes (the folder scan's own rule),
and everything else.

### 2. A queue and one batched command

A dropped or pasted image joins a queue. When no command runs and an
available note is open, every queued image is imported by one `ImageImport`
command, each image committed on the revision the previous one left; the
command stops at the first failure and reports the images it kept. After every
command result the shell starts the queue again, so images dropped during an
import or a save are attached when it finishes.

### 3. Where images go

`outline::insert_part` adds the images' macro lines, separated by blank lines,
as a part of their own after the part that holds the caret, or at the end when
the rendered view has no part open, and keeps every other byte. The insertion
is one edit of the current editor text through the undo history, and the
rendered view closes the open part so the images show. The draft is then
rebased on the images' revision, as before.

### 4. Pasting

The editors' paste key binding sends a paste message instead of reading text.
The shell asks the system clipboard, through `arboard`, for copied files
first and then an image, encoded as PNG after a pixel bound equal to the
import's; copied files are taken in as drops. When the clipboard holds
neither, or cannot be read, the window's own clipboard text is pasted into the
editor on screen.

### 5. Note files

A dropped note file under the folder vault's folder opens the note at that
path; one elsewhere is imported by `Vault::import_note`, which creates a note
named after the file and commits the file's UTF-8 text as its first edit.

### 6. Reporting

Image outcomes are written beside the attach form while it is open and to the
status line otherwise, so dropping or pasting never opens the form.
