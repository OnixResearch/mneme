# Design: add-web-clipper

## Context

Mneme has no HTTP/TLS client and must not acquire one for page capture. The
application already has a bounded, supervised JSON-worker seam in the pinned
engine and a canonical vault path for creating a note from its initial source.
The import operation itself should not depend on a process or a network.

## Goals

- Fetch only after a user submits a URL in the desktop palette.
- Bound the request to an 8 KiB URL, a 512 KiB HTML body and a 30-second
  worker deadline; reject non-success status, invalid final URLs, non-HTML
  content types and oversized bodies with a visible reason.
- Convert article content to Markdown in pure Rust without downloading
  referenced images.
- Commit one new Markdown note with the final source URL and capture time.

## Non-goals

- Shipping a network client or automatically fetching links in the background.
- A browser extension; a future extension can pass its HTML and page URL to
  the same pure import function.
- Downloading, embedding or proxying images.

## Decisions

### 1. Fetcher configuration and protocol

The optional operator-owned `web-clipper.json` lives in Mneme's configuration
directory, never in the vault. It names an absolute executable and fixed
arguments. Missing configuration leaves the palette command inert and tells
the user where to configure it. A submitted request is JSON on worker stdin:
`version`, `url`, `maxBytes` and `timeoutMs`. The fetcher returns JSON with
HTTP `status`, `finalUrl`, `contentType` and UTF-8 `body`. Invocation and stdout
are bounded and supervised by the engine worker seam; the app validates the
response again before parsing.

For example, the file can contain
`{"executable":"/home/alice/.config/mneme/fetch-page","args":[]}` with the
script below installed at that absolute path.

Example operator-owned `fetch-page` script using `curl` and `jq` (not shipped
by Mneme):

```sh
#!/bin/sh
set -eu
request=$(cat)
url=$(printf '%s' "$request" | jq -er '.url')
max_bytes=$(printf '%s' "$request" | jq -er '.maxBytes')
timeout_ms=$(printf '%s' "$request" | jq -er '.timeoutMs')
[ "$max_bytes" -le 524288 ] && [ "$timeout_ms" -le 30000 ]
seconds=$(( (timeout_ms + 999) / 1000 ))
body=$(mktemp)
metadata=$(mktemp)
trap 'rm -f "$body" "$metadata"' EXIT HUP INT TERM
curl --silent --show-error --location --max-redirs 5 \
  --max-time "$seconds" --max-filesize "$max_bytes" \
  --output "$body" --write-out '%{http_code}\n%{url_effective}\n%{content_type}' \
  -- "$url" >"$metadata"
status=$(sed -n '1p' "$metadata")
final_url=$(sed -n '2p' "$metadata")
content_type=$(sed -n '3p' "$metadata")
jq -n --arg status "$status" --arg finalUrl "$final_url" \
  --arg contentType "$content_type" --rawfile body "$body" \
  '{status: ($status|tonumber), finalUrl: $finalUrl,
    contentType: $contentType, body: $body}'
```

The configuration points to the script's absolute path. A fetcher that cannot
complete within its bounds fails the one requested command; no retry or
background scheduling is performed.

### 2. Readable extraction

`mneme_notes::linking::web::extract(html, final_url)` tokenizes bounded HTML
without a DOM or network dependency. It prefers main/article content, scores
text-bearing blocks when those landmarks are absent, and omits navigation,
scripts, styles, asides and footers. It emits headings, paragraphs, lists,
emphasis, code, preformatted blocks, quotations and links in Markdown. Relative
anchors and image sources are resolved against the final URL; images become
Markdown links only. Entities are decoded by the tokenizer.

### 3. One committed note

After successful extraction, the existing `Vault::create_note_from_source`
path commits the generated Markdown as a new note. Its title is taken from the
page title, with a safe fallback when absent. YAML front matter stores the
fetcher's final URL as `source` and an RFC 3339 UTC capture time as `captured`.
No existing note is selected or modified.

### 4. Import boundary and limits

`notes::clip::import_html(html, final_url, captured)` is pure with respect to
fetching and filesystem effects. The shell gathers capture time after a
successful response and hands HTML, final URL and time to it. This API is the
reusable boundary for a future browser extension. The current worker protocol
requires a UTF-8 JSON body; binary pages and non-HTML content are refused.

### 5. Acceptance evidence

The `ui/clip` suite uses only synthetic HTML and a fake worker executable. It
checks article markup and absolute links, removed chrome, persisted front
matter on a newly committed note, over-limit and non-HTML refusal reasons,
the exact worker limits, and a missing fetcher that performs no work.
