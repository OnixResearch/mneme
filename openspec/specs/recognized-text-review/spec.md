# recognized-text-review Specification

## Purpose
Recognized text review makes what was said in a note's audio memos and written on its pages part of the vault. Search finds recognized text at its time interval or page region. The Media tab plays a passage, outlines a region, compares alternatives, and corrects a passage next to its original. A correction becomes the searched text while the machine output stays pinned, and no recognized text is ever accepted as a claim.

## Requirements

### Requirement: Notes reference media by pinned targets

A note SHALL reference a retained medium with a pinned target, `mneme-audio:<source>/<revision>` or `mneme-image:<source>/<revision>`, in a Markdown embed or an AsciiDoc image macro.

A note SHALL reference at most 64 media, and each pin SHALL count once. A target followed by other text SHALL name no medium.

The preview SHALL show an audio reference as audio, not as a missing image. HTML and PDF exports SHALL name an audio reference as not exported.

#### Scenario: An audio memo in a note

- **WHEN** a note embeds an audio target
- **THEN** its preview shows an audio block that opens the Media tab, and its HTML export says the audio is not exported instead of reporting a missing image

### Requirement: Vault search finds recognized text at its location

Vault search SHALL cover the selected recognized text of each medium a note references, read at the same committed revision as the note list.

A recognized match SHALL list the passages that contain the phrase. Each passage SHALL carry its segment's location on the original and whether it is machine output or a correction.

Machine text SHALL be searched as text and SHALL NOT commit or accept a claim.

#### Scenario: A phrase in a transcript

- **WHEN** a note embeds an audio memo whose transcript contains a phrase, and the reader searches for the phrase
- **THEN** the note is found with a passage at the phrase's interval, and agent recall cites the same interval of the same capture

#### Scenario: A phrase on a handwritten page

- **WHEN** a note embeds a page whose recognized text contains a phrase, and the reader searches for the phrase
- **THEN** the passage carries the phrase's page region, and opening it outlines that region on the page

#### Scenario: Machine text is not a claim

- **WHEN** recognized text that states a fact is searched and opened
- **THEN** no assertion is committed and the text stays labelled as machine output

### Requirement: The Media tab shows originals, texts and locations truthfully

The Media tab SHALL show each medium the open note references with:

- whether its original is retained;
- its selected texts, labelled as machine output or a person's correction;
- partial coverage, and invalidated alignment;
- its alternatives, kept distinct from the selected text.

A passage without a location SHALL NOT seek or outline anything. An unavailable original SHALL be reported with its reason.

#### Scenario: Invalidated alignment and a missing original

- **WHEN** a text's alignment is invalidated, or its original is pruned or erased
- **THEN** its passages show no location, nothing plays or is outlined, and the original is reported as unavailable with the reason

### Requirement: Audio plays one passage

Playing a focused audio passage SHALL play its original from the passage's start and stop at its end. Nothing after the end SHALL play.

Where no audio output exists, playback SHALL report that instead of playing.

#### Scenario: Playing a passage

- **WHEN** the reader focuses the passage at 1.0–4.0 s and plays it
- **THEN** the original sounds from 1.0 s to 4.0 s and then stops

### Requirement: Corrections become the selected text and keep the machine output

Correcting a passage SHALL commit a new text revision against the revision shown. The commit SHALL keep every other passage's location, and SHALL be refused as a conflict when a newer revision exists.

The correction SHALL become the selected, searched text. The machine output it replaced SHALL stay readable at its pin, and SHALL be shown on request.

Choosing an alternative SHALL be a correction of it.

#### Scenario: Correcting a misrecognized word

- **WHEN** the reader corrects a passage and searches for the corrected wording
- **THEN** the note is found with the passage labelled as a correction at its original location, the replaced wording is no longer found, and citations of the machine output still resolve at its pin

#### Scenario: Correcting a text that changed

- **WHEN** the passage shown, its text or the selection changed after it was shown, and the reader saves a correction or chooses an alternative
- **THEN** the save is refused as a conflict, the tab shows the current text, and the typed correction stays with its passage there, or stays visible to be copied and cannot be saved when the passage is gone

### Requirement: Late results never overwrite corrections or join another note

A recognition result that completes after a correction SHALL NOT displace the correction.

A review read or a correction started for one note SHALL NOT be applied to a different open note.

#### Scenario: A late machine result

- **WHEN** a new machine result for a corrected part arrives
- **THEN** the correction stays selected and the result is listed as an alternative

#### Scenario: Another note is opened

- **WHEN** the reader opens another note while a review read or an unsaved correction belongs to the first
- **THEN** the read is dropped and the correction is discarded rather than applied to the new note

### Requirement: Scope, forgetting and partial recognition are explicit

Search and the Media tab SHALL show only recognized text in the vault's scope. They SHALL NOT show text derived from a forgotten capture. They SHALL label partial recognition with its coverage.

#### Scenario: A capture from another scope

- **WHEN** a note references a capture recorded in a scope the vault does not read
- **THEN** search does not find its text and the tab reports its original as unavailable

#### Scenario: Partial recognition

- **WHEN** a recognizer covered only part of a capture
- **THEN** the text is searched and labelled with how much of the capture it covers

### Requirement: The review is usable from the keyboard

Alt+7 SHALL open the Media tab. Alt+. and Alt+, SHALL move between passages. Alt+L SHALL play or stop the focused passage. Alt+E SHALL open the correction of the focused passage with the keyboard in its editor, and Enter SHALL save it.

All five chords SHALL be remappable like other shortcuts.

#### Scenario: Correcting without a pointer

- **WHEN** the reader presses Alt+7, Alt+. and Alt+E, types a correction and presses Enter
- **THEN** the correction is committed for the focused passage
