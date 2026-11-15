# web-clipper Specification

## Purpose

Lets a user explicitly capture a web page as a new Markdown note in Mneme. It records the final source URL and capture time, while keeping HTML import reusable without fetching.

## Requirements

### Requirement: A page fetch is explicit and bounded
The desktop SHALL fetch only after a user submits a URL using an operator-configured absolute executable through the bounded worker seam, with an 8 KiB URL limit, 512 KiB body limit and 30-second deadline; missing configuration SHALL perform no fetch and explain how to configure it.

#### Scenario: No fetcher is configured
- **WHEN** the user chooses Clip URL without a fetcher configuration
- **THEN** Mneme explains where to configure one and starts no worker or note command

### Requirement: Invalid page responses are refused
The desktop SHALL accept only successful HTTP status, a valid final HTTP(S) URL and HTML or XHTML content within the body limit, and SHALL explain why a response is refused.

#### Scenario: An oversized HTML response is returned
- **WHEN** the fetcher returns more than 512 KiB of HTML
- **THEN** Mneme refuses the response and displays the size-limit reason

### Requirement: Captured HTML becomes readable Markdown
The pure importer SHALL prefer readable article content, omit navigation, scripts, styles, asides and footers, decode entities and convert headings, paragraphs, lists, emphasis, code, quotations, links and images to Markdown; images SHALL remain links and never be downloaded.

#### Scenario: An article includes links and an image
- **WHEN** HTML contains an article with a heading, relative link and image
- **THEN** the Markdown keeps the heading, resolves both URLs against the final page URL and renders the image as a link

### Requirement: A capture creates one new source note
Each successful capture SHALL create one new Markdown note through the canonical vault creation path, titled from the page and carrying the final URL as `source` and RFC 3339 capture time as `captured`; it SHALL NOT edit an existing note.

#### Scenario: A redirected page is captured
- **WHEN** the fetcher returns a final URL and readable HTML
- **THEN** a new note records that final URL and capture time in front matter

### Requirement: HTML import is reusable
The import function SHALL accept HTML, final URL and capture time without performing network access; a browser extension MAY call the same function and is not part of this change.

#### Scenario: HTML is supplied by another producer
- **WHEN** a caller supplies HTML, its page URL and a capture time
- **THEN** the same Markdown and metadata are produced without invoking a fetcher
