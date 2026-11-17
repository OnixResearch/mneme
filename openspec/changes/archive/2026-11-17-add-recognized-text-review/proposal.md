# Review, search and correct recognized media text

## Why

The engine records captured media, the text a recognizer produced from them,
corrections, and where each passage lies on its original
([mneme-core #3](https://github.com/OnixResearch/mneme-core/issues/3)), and
chooses one selected text for each recognized part of a capture. The
application showed none of it. A note that embeds a voice memo or a
handwritten page could not be searched by what was said or written, and a
citation into a recording could not be played. A misrecognized word could not
be fixed next to its original
([#50](https://github.com/OnixResearch/mneme/issues/50)).

## What Changes

- **Media references.** A note references a retained medium with a pinned
  target, `mneme-audio:<source>/<revision>` or
  `mneme-image:<source>/<revision>`, in a Markdown embed or an AsciiDoc image
  macro.
  - The preview shows an audio reference as an audio block that opens the
    Media tab.
  - HTML and PDF exports name an audio reference as not exported instead of
    reporting a missing image.
- **Search.** Vault search covers the selected recognized text of each medium
  a note references, read from the same committed revision as the note list.
  - A hit carries located passages: the time interval or page region, and
    whether the text is machine output or a correction.
  - Machine text is searched as text and never accepted as a claim.
- **Media tab.** A **Media** tab (Alt+7) shows each original:
  - its texts, labelled machine or corrected, partial or unaligned, with
    alternatives that can be compared and chosen;
  - pages with the focused region outlined;
  - audio that plays one passage and stops at its end (Alt+L).

  Alt+. and Alt+, move between passages. A search passage or a recall citation
  opens the tab at its location.
- **Corrections.**
  - A passage is corrected in place (Edit or Alt+E, then Enter) as a new
    revision that keeps every other passage's location, committed only while
    the revision shown is current.
  - Choosing an alternative is a correction of it.
  - A corrected text keeps the machine output it replaced, shown on request.
  - A result for a note that is no longer open is dropped.
- **Unavailable media.** Scope, forgetting, pruned or missing originals,
  invalidated alignment and partial recognition are reported instead of
  hidden or guessed.

## Capabilities

### New Capabilities

- `recognized-text-review`: search, review, play and correct the recognized
  text of media a note references.

### Modified Capabilities

None.

## Impact

- **Notes core (`mneme-notes`):**
  - media references and targets;
  - recognized text on catalog notes;
  - located search passages with skip reasons;
  - correction of one aligned segment.
- **Desktop:**
  - the Media tab and the audio preview block;
  - recognized text in the catalog;
  - five chords: Alt+7, Alt+., Alt+,, Alt+L and Alt+E;
  - playback through rodio. Playback is not available on Android; the
    Linux build inputs gain ALSA and pkg-config.
- **Evaluation:** the `ui/recognized-text` acceptance suite with seven cases.
- **Engine pin:** consumes mneme-core `5cd68ef`, which adds recognized-text
  selection and the part of a capture each run covers.
- **Not in this change:** media that is still transferring between devices.
  That needs a transfer state from large media exchange
  ([mneme-core #5](https://github.com/OnixResearch/mneme-core/issues/5)).

## Dependencies

- [add-evidence-memory](../2026-11-10-add-evidence-memory/proposal.md)
  supplies source revisions, evidence pins and the derivations recognized
  text is read through.
- [add-workspace-ui](../2026-11-11-add-workspace-ui/proposal.md)
  supplies the desktop's context tabs and recall citations.
- [add-notes-vault](../2026-11-11-add-notes-vault/proposal.md) supplies the
  notes that reference media.
- [add-vault-index](../2026-11-14-add-vault-index/proposal.md) supplies the
  per-revision catalog that carries recognized text.
- [add-search-operators](../2026-11-15-add-search-operators/proposal.md)
  supplies vault search, which now returns recognized passages.
- [add-keyboard-access](../2026-11-15-add-keyboard-access/proposal.md)
  supplies the remappable chords the Media tab adds to.
- [add-export-publish](../2026-11-15-add-export-publish/proposal.md)
  supplies the HTML and PDF exports that name audio references.
