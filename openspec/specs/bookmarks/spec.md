# bookmarks Specification

## Purpose

Bookmarks keep frequently used notes, headings, and sidebar searches at hand in the vault sidebar. Per-vault settings preserve them across restarts, and document IDs keep note bookmarks attached through renames.

## Requirements

### Requirement: Vault bookmarks retain navigation targets

The desktop SHALL store ordered note, heading and sidebar-search bookmarks in the active vault's `bookmarks` prefs section, using document ids for note identity. A heading bookmark SHALL use the heading holding the caret; a search bookmark SHALL retain its query and mode.

#### Scenario: Bookmark the heading holding the caret

- **WHEN** the reader runs the palette command while the caret is under a heading
- **THEN** the sidebar stores that heading with the open note's document id

#### Scenario: Restore a content search

- **WHEN** the reader opens a bookmarked full-content search
- **THEN** the shell runs the stored query against the current note index

### Requirement: Sidebar bookmarks follow current note identity

The sidebar SHALL list bookmarks in saved order, derive note titles from the current index, open notes or headings, and provide controls to move or remove every row. A missing or archived note SHALL be marked missing and remain removable.

#### Scenario: A note is renamed

- **WHEN** a bookmarked note is renamed without changing its document id
- **THEN** its bookmark shows the new title and opens that note

#### Scenario: A bookmarked note is forgotten

- **WHEN** the current index no longer contains the bookmarked document
- **THEN** the sidebar marks the bookmark missing and still offers removal

### Requirement: Bookmark settings stay outside the workspace

When a prefs store is available, the desktop SHALL persist bookmarks per vault through that store and SHALL NOT write bookmark settings inside the workspace. Without a store, bookmarks MAY last for the session only.

#### Scenario: Restart with the same configuration directory

- **WHEN** a bookmark is saved and the desktop opens the same vault with the same settings directory
- **THEN** the ordered bookmark is restored from the `bookmarks` section
