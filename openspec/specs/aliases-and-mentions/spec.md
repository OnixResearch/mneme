# aliases-and-mentions Specification

## Purpose

This capability uses note aliases as additional link targets and surfaces unlinked references to the open note. It lets a user turn one listed reference into a committed wiki link without overwriting a draft or stale source.

## Requirements

### Requirement: Aliases identify notes without guessing

The vault SHALL resolve parsed Markdown and AsciiDoc `aliases` values like note titles and SHALL include alias matches in switcher ranking and link completion; any alias collision with another alias or title SHALL be reported as ambiguous.

#### Scenario: Unique and ambiguous aliases

- **WHEN** one note has a unique alias and another alias is shared or equals a different note's title
- **THEN** the unique alias resolves to its owner and each collision is ambiguous

#### Scenario: Alias candidates identify their owner

- **WHEN** a switcher query or open wiki-link completion prefix matches an alias
- **THEN** the result names the note that owns that alias and completion inserts the matching alias

### Requirement: Links show bounded unlinked mentions

The Links tab SHALL show case-insensitive whole-word occurrences of the open note's title and aliases in other committed notes, outside wiki, Markdown and AsciiDoc links and code; it SHALL show the source note, line and excerpt and state when results are capped or incomplete.

#### Scenario: Code, links and longer words are excluded

- **WHEN** a note name occurs in prose, code, an existing link or a longer word
- **THEN** only the prose occurrence appears with its note, line and excerpt

#### Scenario: A capped scan reports its limit

- **WHEN** the bounded mention scan reaches its occurrence cap
- **THEN** the Links tab says that more mentions may exist

### Requirement: Linking a mention commits one guarded edit

The Link action SHALL replace only its listed occurrence with `[[Title]]` or `[[Title|original text]]`, commit through Vault and refresh the note list; it SHALL refuse a source with a draft or a stale revision or occurrence without changing that source.

#### Scenario: One listed occurrence is linked

- **WHEN** the source revision and bytes still match the listed mention and the source has no draft
- **THEN** one occurrence becomes a committed wiki link and the note list refreshes

#### Scenario: A draft or stale mention is refused

- **WHEN** the source has a recoverable draft or changed after the mention was listed
- **THEN** the Link action reports why it refused and preserves the source and draft

### Requirement: Renaming preserves links through aliases

The vault SHALL leave a wiki link whose target is a retained alias unchanged when its note is renamed, and SHALL continue resolving that alias to the renamed note.

#### Scenario: An alias link survives a rename

- **WHEN** a note is renamed while another note links through its alias
- **THEN** the alias link stays byte-for-byte unchanged and resolves to the renamed note
