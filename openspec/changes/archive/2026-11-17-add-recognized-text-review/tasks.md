# Tasks: add-recognized-text-review

## 1. Engine and notes core

- [x] 1.1 Consume mneme-core `5cd68ef`. The engine selects each capture part's text, run coverage, and capture locations, and recall searches only selected texts. Verify with the engine's capture-text tests and flake checks at that revision.
- [x] 1.2 Parse pinned media references and canonical media targets in the notes core, carry selected recognized text on catalog notes, and return located search passages with skip reasons. Verify with the notes core's unit tests.
- [x] 1.3 Correct one aligned segment while moving every other span, refusing overlapping segments and removing the corrected segment's alignment when its replacement is empty. Verify with the notes core's unit tests.

## 2. Desktop review surface

- [x] 2.1 Read recognized text into the catalog and the media review from a full-history view at the document read's revision, refusing a mixed read as a conflict. Verify with the `ui/recognized-text` suite.
- [x] 2.2 Add the Media tab:
  - originals with their availability;
  - texts labelled machine, corrected, partial or unaligned;
  - alternatives with comparison and choice;
  - pages with the focused region outlined.

  Verify with the suite and on the running desktop under Xvfb.
- [x] 2.3 Open search passages and recall citations at their location; add Alt+7, Alt+., Alt+, and Alt+E. Verify with the shell's keyboard test and on the running desktop.
- [x] 2.4 Play one audio passage and stop at its end, on Linux and other non-Android desktops. Verify on the running desktop: a capture of a private PipeWire sink holds exactly the passage's 1.0–4.0 s tone.
- [x] 2.5 Correct a segment, or choose an alternative, against the revision shown, and keep the replaced machine output readable. Verify with the suite's correction case and on the running desktop, where the corrected wording is found and the replaced wording is not.
- [x] 2.6 Drop review reads and corrections that belong to another note. Verify with the shell tests for another note's reads, a refused save and a corrected passage's new revision.
- [x] 2.7 Show an audio reference as an audio block in the preview, and name it as not exported in HTML and PDF exports. Verify with the export test and on the running desktop.

## 3. Acceptance and records

- [x] 3.1 Register the `ui/recognized-text` suite (seven cases) for `recognized-text-review` and move the recorded evaluation baselines to the new fixture manifest. Verify that strict acceptance passes.
- [x] 3.2 Add the change to the plan, update the documents and archive it with its baseline.
