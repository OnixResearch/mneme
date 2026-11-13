# Local images and evidence

Canonical source blobs already own exact bytes and retention. Reuse those
records and the existing workspace coordinator; do not create a second asset
database or treat filenames/content digests as authorization. Note references
pin stable source identity and revision. Mutable working files must never
replace a retained image during preview.

The first supported formats are PNG and JPEG. Decode under explicit compressed
byte, pixel, dimension and allocation limits. Reject SVG, remote targets, raw
HTML images and unsupported formats rather than introducing network fetches or
active content. Preserve original bytes; decoded pixels are disposable views.

The native desktop loads image data outside its view function and discards
cached pixels when the eligibility generation changes. HTML preview embeds
only validated authorized retained data under its output budget. Both surfaces
show an unavailable marker rather than reading a newer file or stale cache.
Same-scope checks precede pixel decode and data return. Historical requests
remain subject to current deletion barriers, with a final generation check.

Captions and surrounding prose remain authored note text, searchable through
the existing lexical index. They are not automatic visual observations. Image
pixels are not hashed into the text trigram vector index. Future OCR/caption
outputs must be separate derived records citing exact image revisions, not
unqualified source text.

Recall deliberately reports incomplete corpus coverage when a scope contains
image bodies it cannot search, rather than claiming complete visual recall.
Image MIME types are excluded before loading or interpreting their bodies as
UTF-8; authored note captions remain indexed. Standalone image macros are not
extracted as assertion proposals. An image pin written in prose is not a typed
ancestry edge: forgetting the image leaves the note/caption with an unavailable
image, and forgetting a note does not erase an independently retained image.

CLI and native insertion use the same import service. Agent reads return exact
identity, media type and bounded encoded bytes only after session scope checks.
Malformed imports do not commit. Retries bind the supplied bytes/options to the
idempotency key and cannot import a different image under a previous receipt.
