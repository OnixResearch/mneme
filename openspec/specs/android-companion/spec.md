# android-companion Specification

## Purpose
The Android companion runs Mneme's library on a phone: it opens a folder vault that a sync tool shares, lists, reads, searches and captures notes in a one-pane layout with Back, and reviews the Inbox, while each folder's workspace stays in the app's private storage.

## Requirements

### Requirement: Android and desktop run on one library

The desktop binary and the Android companion SHALL run from the `mneme-desktop`
library. The desktop shell's state, update and view SHALL live in the library,
and the phone's one-pane presentation SHALL list, search, capture, open the
Inbox and decide proposals through the same library vault and review code; the
Android crate SHALL NOT implement note behavior of its own.

#### Scenario: A phone action uses the library vault

- **WHEN** the user captures a note on the phone
- **THEN** the note is created through the library's folder-vault commit path and appears in its note listing

### Requirement: Android runs as a Gradle-free native app

The Android companion SHALL start through a NativeActivity on the pinned Iced
fork and SHALL be packaged as a signed APK without Gradle.

#### Scenario: The APK starts on a phone

- **WHEN** the APK built by `tools/build-mneme-android.sh` is installed and opened on a physical phone
- **THEN** the phone shell starts and shows the configured folder vault or the access screen

### Requirement: The phone shell is one-pane with Back

The phone SHALL show one route at a time and SHALL return to the previous route
on its Back button and on Android's system Back, with the note list as the root.

#### Scenario: Leaving details and a note

- **WHEN** the user opens a note, opens its details and presses Back twice
- **THEN** the details close to the note and the note closes to the list

### Requirement: The workspace stays outside the synced folder

The phone SHALL keep each folder's workspace in the app's private storage, keyed
by the folder path, and SHALL read and publish notes in the folder itself. It
SHALL NOT create a workspace, lock or temporary workspace directory in the
folder.

#### Scenario: Opening a synced folder

- **WHEN** the phone opens a folder holding note files
- **THEN** the folder holds only its own files and one workspace with a ledger exists in app storage

### Requirement: Folder access is granted by the user

The phone SHALL open a folder on shared storage only with Android's all-files
access. Without it, the phone SHALL explain why access is needed and offer the
system grant page for this app; it SHALL NOT fall back to another folder.

#### Scenario: Access is missing

- **WHEN** the configured folder cannot be read
- **THEN** the access screen explains the permission and offers the grant page, and no vault is opened

### Requirement: The phone reads, searches and captures

The phone SHALL list the folder's notes, open a note's source and details,
search with the library's bounded search, and capture a new note whose file is
written into the folder.

#### Scenario: Search finds a synced note

- **WHEN** a note in the folder matches the query
- **THEN** the phone lists it among the search results

#### Scenario: A capture is a note file

- **WHEN** the user saves a capture with a title and body
- **THEN** a note file holding the body is in the folder and the list shows one more note

### Requirement: The Inbox keeps its review decisions

The phone SHALL show the vault's Inbox, proposals, activity and conflict copies
and SHALL change a proposal only when the user accepts or rejects it.

#### Scenario: Opening the Inbox

- **WHEN** the user opens the Inbox
- **THEN** its proposals, activity and conflict copies are shown and nothing is decided
