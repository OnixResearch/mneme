# Note editing

## MODIFIED Requirements

### Requirement: Source highlighting

The editor SHALL highlight the open note in its own format. For an AsciiDoc
note it SHALL highlight titles, headings, attribute and block attribute lines,
block titles, list markers, checklist boxes, block delimiters, verbatim and
comment block content, admonition labels, links, block macros, strong, emphasis
and monospace text, and SHALL treat text inside listing, literal, passthrough
and comment blocks as block content until the same delimiter closes the block.

#### Scenario: Markup inside a listing block is verbatim

- **WHEN** a listing block contains text that would otherwise be strong
- **THEN** that line is highlighted as verbatim, not strong

## ADDED Requirements

### Requirement: Markdown source highlighting

For a Markdown note the editor SHALL highlight front matter, headings, list and
quote markers, checklist boxes, fences and fenced text, rules, comments, links,
images, tags, strong, emphasis and code, and SHALL treat fenced text as
verbatim until a fence of the same character at least as long closes it.

#### Scenario: Markup inside a Markdown fence is verbatim

- **WHEN** a Markdown note's fenced code contains text that would otherwise be emphasis
- **THEN** that line is highlighted as verbatim, and the closing fence ends the block
