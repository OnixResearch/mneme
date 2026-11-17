# Design: add-recognized-text-review

## Context

mneme-core `5cd68ef` records three things:

- a capture, with its media type and extent;
- recognition runs, each with the exact capture bytes it read, the part of the
  capture it covers, a coverage count, and its output text revision;
- aligned segments, each a byte span of that text with a location on the
  capture.

A person's correction is a new revision of the text record. The engine also
decides which text is selected for each recognized part of a capture:
`View::capture_selections`. That decision follows four rules:

- An available text is preferred to an unavailable one.
- A correction is preferred to machine output.
- A complete text is preferred to a partial one.
- A later revision is preferred to an earlier one.

Recall searches only selected texts, so a late or reprocessed machine result
never displaces a correction. Two texts that cover overlapping but different
parts both stay selected.

The application consumes this through the exact engine pin. It does not decide
selection itself.

## Decisions

### Notes reference media by pinned targets

A note embeds a medium as `![title](mneme-audio:<source>/<revision>)` or
`image::mneme-image:<source>/<revision>[title]`.

- **Parsing.** `mneme_notes::linking::media` parses references in source
  order, each capture once whatever it is embedded as, at most 64 per note.
  A reference is bounded by link or macro syntax, a quote or whitespace on
  both sides, so a target inside a word or URL names nothing. `parse_target` accepts a whole
  embed target only in its canonical form, so a target followed by other text
  names no medium.
- **Preview.** The preview reuses its image block for both kinds and renders
  an audio target as an audio block with a button to the Media tab.
- **Exports.** HTML and PDF exports name the recording as not exported: HTML
  writes `Audio not exported: <title>`, and the PDF counts audio omissions
  apart from image omissions.

### The catalog carries recognized text from one revision

Vault search runs over the note catalog, which now carries each note's
selected recognized texts:

- the text and its revision pin;
- whether it is corrected, and whether its alignment is invalidated;
- its segments with their capture locations;
- its coverage.

**Which view reads them.** A correction's bytes are reached through its
predecessor revisions. A document session's view does not hold those, so the
recognized text is read from the engine's full-history view instead, fenced to
the document read's eligibility generation.

**Consistency.** If the two reads see different workspace revisions, the read
is refused as a conflict instead of mixing them.

**Cost.** The full-history view is built only when some note references a
medium, so a vault without media pays nothing.

A text from another scope never reaches the catalog. A note whose medium has no
selected readable text gets a skip reason, not an empty match.

### Search returns located passages

A note matches through its body or its recognized text.

- **Passages.** A recognized match lists the passages that contain the
  phrase. Each passage carries:
  - the segment's text;
  - the location of the segment on the capture (time interval, page region or
    ink strokes);
  - whether it is a correction.
- **Lines.** Unaligned stretches are searched line by line, as note text is.
  A line whose match no single segment holds, such as two terms of a
  `line:` query in neighbouring segments, is a passage of its own, located
  only when exactly one segment overlaps it. **Show more passages** pages
  them.
- **Unaligned matches.** A text whose alignment was invalidated still
  matches, with passages that have no location. The UI then has nothing to
  seek to or outline.
- **Partial recognition.** A partial text is labelled with its coverage.

### The Media tab reads one note at one revision

The tab shows a `Review`: each medium the open note references, with its
original's availability, extent, pixel frame, selected texts and alternatives.

**Stale reads.**

- A review read for another note is dropped when it arrives.
- Opening another note clears the panel, an unsaved correction, playback and
  the shown machine output.

**Navigation.**

- A search passage or a recall citation opens the note when needed, then
  focuses the passage at its location. A citation of a passage aligned to a
  processed copy of the capture is placed on the capture a note references
  through the copy's transforms.
- Alt+. and Alt+, step through the selected passages in capture order.

**Page originals.**

- The page is drawn with the focused region outlined on a canvas over it.
- The canvas uses the shared `canvas_frame`, whose clip reaches back to the
  window origin. The pinned tiny-skia backend translates a canvas clip twice,
  so a frame clipped to the canvas's own size draws nothing away from the
  window origin.

### Playback is bounded to the passage

Audio plays through rodio on the default output device, opened on first use.

- **Bounds.** Playback seeks to the passage start, and the source is cut at
  the passage end, so nothing after the passage plays while the 200 ms
  position poll is pending.
- **Failures.** A time no decoder can reach is refused rather than
  converted with a panic. A machine without an output device reports it.
- **Android.** Android builds compile a player that reports playback as
  unavailable.
- **Build inputs.** The flake adds ALSA and pkg-config to the Linux build
  inputs.

### Corrections keep alignment and never act on stale state

A correction replaces the text of one aligned segment.

- **Alignment.**
  - Every other segment keeps its text, and its span moves by the length the
    edit added or removed.
  - Overlapping segments are refused, because editing one would move the
    other's boundary.
  - An empty replacement removes the segment's alignment.
- **Commit.** The new revision and re-pinned segments are committed against
  the revision the panel shows. A newer revision turns the save into a
  conflict, and the correction is kept for the person to retry.
- **Alternatives.** Choosing an alternative commits it as a correction, so it
  wins the engine's selection.
- **Stale state.** A correction names the passage's span as shown, and a
  choice names the selection shown; either changed since is a conflict. The
  typed correction stays until its commit succeeds, a failed save reads the
  note's media again, and why it was not saved is shown beside it.
- **Passages found again.** Every read finds the focused passage and the
  passage being corrected again: in the same text revision or a newer one of
  the same record, by where it lies on the original, else by its span. A
  correction whose passage cannot be found again stays visible with what was
  typed, to be copied, and cannot be saved.
- **Machine output.** The machine output a correction replaced stays readable
  at its own pin for every citation that named it. The panel shows it on
  request ("Show machine output"). Search never sees it, because search reads
  only selected texts.

### Recognition is not acceptance

Recognized text is evidence about what was said or written. Searching or
correcting it never commits a claim, and the panel says so. Later summaries or
interpretations of a medium would be separately labelled derived records.

## Non-goals

- Running recognizers, importing or recording audio
  ([#51](https://github.com/OnixResearch/mneme/issues/51),
  [#52](https://github.com/OnixResearch/mneme/issues/52)).
- Ink capture ([#54](https://github.com/OnixResearch/mneme/issues/54)) and
  live dictation ([#55](https://github.com/OnixResearch/mneme/issues/55)).
- Transfer of large media between devices, and a "still transferring" state
  ([mneme-core #5](https://github.com/OnixResearch/mneme-core/issues/5)).
- Playback on Android.
