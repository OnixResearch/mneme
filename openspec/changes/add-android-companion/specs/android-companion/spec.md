## ADDED Requirements

### Requirement: Android and desktop share the application shell

The Mneme desktop binary and Android companion SHALL use the same library-owned application state, update handling, note commands and view construction; Android SHALL NOT carry a separate implementation of note behavior.

#### Scenario: A note action has one application implementation

- **WHEN** the user opens, searches or captures a note on Android
- **THEN** the Android route uses the shared Mneme library state and command path that the desktop application uses

### Requirement: Android runs as a Gradle-free native Iced app

The Android companion SHALL launch the shared shell through a native Android activity using the repository's pinned Iced/Rats stack and SHALL be packageable as an APK without Gradle.

#### Scenario: The Android package launches

- **WHEN** the built APK is installed and opened on a physical Android device
- **THEN** the native activity starts the Mneme shared shell rather than a web-only or placeholder screen

### Requirement: The phone shell is one-pane and navigable

The Android UI SHALL show one primary route at a time: note list, open note or details. It SHALL expose an in-app Back action and honor Android system Back by returning to the preceding route, with the note list as the root route.

#### Scenario: Opening and leaving a note

- **WHEN** the user selects a note from the list and then presses Back
- **THEN** the note is shown in the one-pane view and Back returns to the list

#### Scenario: Opening and leaving note details

- **WHEN** the user opens details from a note and then presses Android Back
- **THEN** the details route closes and the previously open note is restored

### Requirement: Folder access is limited to the selected SAF tree

The Android companion SHALL obtain folder access through an explicit user selection in the Storage Access Framework and SHALL persist only the read/write grant for that selected tree. It SHALL perform folder-vault reads and writes in place within that tree, including the existing hidden `.mneme` workspace, and SHALL NOT request broad shared-storage access or silently copy the vault to a private mirror.

#### Scenario: The user grants one folder

- **WHEN** the user selects a folder and grants access
- **THEN** Mneme can reopen that folder vault using the persisted tree grant and does not enumerate or write outside it

#### Scenario: The selected tree grant is revoked

- **WHEN** Android no longer grants access to the selected tree
- **THEN** Mneme reports that access must be granted again, preserves the vault data, and does not fall back to a different folder or request general storage permission

#### Scenario: The provider cannot perform a required vault operation

- **WHEN** the selected document provider cannot perform a required bounded read or safe publication operation
- **THEN** Mneme reports the unsupported operation and refuses the unsafe write without changing files outside the selected tree

### Requirement: The companion reads and searches the folder vault

The note-list route SHALL use Mneme's existing folder-vault index and SHALL let the user search the selected vault using the existing search behavior. It SHALL respect folder-vault note-file and hidden-path rules.

#### Scenario: Search finds a selected-vault note

- **WHEN** a note in the selected folder matches the user's query
- **THEN** the note appears in the search results and can be opened from the one-pane list

### Requirement: Capture commits a normal folder-vault note

The Android companion SHALL let the user capture a new note into the selected folder vault through Mneme's existing note-creation and publication path. It SHALL apply the current title, path, size and conflict rules and SHALL NOT report capture as complete until the note is committed to the selected tree.

#### Scenario: A captured note is saved

- **WHEN** the user captures and commits a note
- **THEN** the note is listed in the selected folder vault and its ordinary note file is present there

### Requirement: Inbox items retain existing review decisions

The Android companion SHALL expose the selected vault's Inbox for review and SHALL preserve the existing item details, refusal states and explicit user decisions. It SHALL NOT auto-accept, discard or rewrite proposals, activity, merge markers or conflict copies as a side effect of opening the Inbox.

#### Scenario: A proposal is reviewed on the phone

- **WHEN** the user opens an Inbox proposal
- **THEN** its existing evidence and available review actions are shown, and the proposal changes only after the user takes an allowed action

### Requirement: Syncthing remains outside the app's authority

The Android companion SHALL write only to the user-selected folder and SHALL NOT configure or change Syncthing, accounts, peers or folder-sharing settings. Mneme SHALL NOT claim that a local capture has propagated to desktop unless the owner confirms that the selected folder is shared with that desktop and the capture is observed there after synchronization.

#### Scenario: A folder has not been confirmed as shared

- **WHEN** the owner has not confirmed that Syncthing shares the selected folder with desktop
- **THEN** Mneme may report the local capture as saved but does not claim cross-device synchronization

#### Scenario: An owner-confirmed Syncthing folder converges

- **WHEN** the owner confirms that the selected folder is shared with desktop and Syncthing completes synchronization
- **THEN** the committed capture's file is present in the corresponding desktop folder
