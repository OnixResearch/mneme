//! Retained editable ink originals. A pin always names immutable JSON, not
//! the newest drawing. Recognition, previews and draft files are derivatives.

mod editing;
pub mod raster;
pub mod recognition;
#[cfg(test)]
mod tests;

pub use editing::{Recovery, Saved, Session};

pub const MEDIA_TYPE: &str = "application/vnd.mneme.ink+json";
const HISTORY_BOUND: usize = 256;

#[derive(Clone, Debug)]
pub struct Note {
    pub document: mneme_core::RecordId,
    pub title: String,
    pub capture: mneme_core::SourcePin,
}

#[derive(Clone, Debug)]
pub struct History {
    /// Newest first, including the current revision; every pin opens exactly.
    pub pins: Vec<mneme_core::SourcePin>,
    pub has_more: bool,
}

pub fn target(pin: mneme_core::SourcePin) -> String {
    mneme_notes::linking::media::target(mneme_notes::linking::media::Medium::Ink, pin)
}

pub fn parse_target(text: &str) -> Result<mneme_core::SourcePin, String> {
    let reference = mneme_notes::linking::media::parse_target(text)
        .filter(|reference| reference.medium == mneme_notes::linking::media::Medium::Ink)
        .ok_or_else(|| "expected mneme-ink:SOURCE/REVISION".to_owned())?;
    Ok(mneme_core::SourcePin::new(
        reference.source,
        reference.revision,
    ))
}

pub fn decode(bytes: &[u8]) -> Result<mneme_notes::ink::Document, String> {
    if bytes.len() > mneme_notes::ink::MAX_DOCUMENT_BYTES {
        return Err("ink JSON exceeds 8 MiB".to_owned());
    }
    let document: mneme_notes::ink::Document =
        serde_json::from_slice(bytes).map_err(|error| format!("invalid ink: {error}"))?;
    document.validate()?;
    Ok(document)
}

pub fn encode(document: &mneme_notes::ink::Document) -> Result<Vec<u8>, String> {
    document.validate()?;
    let bytes = serde_json::to_vec(document).map_err(|error| error.to_string())?;
    if bytes.len() > mneme_notes::ink::MAX_DOCUMENT_BYTES {
        return Err("ink JSON exceeds 8 MiB".to_owned());
    }
    Ok(bytes)
}

/// Update ink embeds only. A bare target, ordinary hyperlink, quoted citation,
/// or target inside code remains pinned to its exact original revision. Code
/// is what [`mneme_notes::linking::map_prose`] says it is in `format`:
/// Markdown fenced code, AsciiDoc listing, literal and comment blocks and
/// comment lines, and inline code spans across the lines of a paragraph, so
/// this only ever sees text outside code, one line's piece at a time.
pub fn replace_embeds(
    source: &str,
    format: mneme_notes::Format,
    old: &str,
    new: &str,
) -> Option<String> {
    let output = mneme_notes::linking::map_prose(source, format, |text, output| {
        replace_in(text, old, new, output);
    });
    (output != source).then_some(output)
}

/// Append `text`, a piece of one line outside code, with each ink embed of
/// `old` in it pointed at `new`: an AsciiDoc `image::old[` or `image:old[`,
/// or a Markdown `![label](old)` whose `!` no backslash escapes.
///
/// The label is what lies between the last `![` before the target and the
/// `](` that ends right before it, and holds no other `](`. One forward pass
/// remembers the last `![` and the last two `](` it has read, so each
/// candidate is judged without searching the text before it again.
fn replace_in(text: &str, old: &str, new: &str, output: &mut String) {
    let bytes = text.as_bytes();
    let mut copied = 0;
    // Every two-byte pair starting before `scanned` has been read.
    let mut scanned = 0_usize;
    let mut image: Option<usize> = None;
    // The latest `](` read, and the one before it.
    let mut closes: (Option<usize>, Option<usize>) = (None, None);
    for (at, _) in text.match_indices(old) {
        // Read every pair that ends by `at`.
        while scanned.saturating_add(2) <= at {
            match bytes.get(scanned..scanned.saturating_add(2)) {
                Some(b"![") => image = Some(scanned),
                Some(b"](") => closes = (Some(scanned), closes.0),
                _ => {}
            }
            scanned = scanned.saturating_add(1);
        }
        let before = text.get(..at).unwrap_or_default();
        let end = at.saturating_add(old.len());
        let after = text.get(end..).unwrap_or_default();
        let is_asciidoc =
            (before.ends_with("image::") || before.ends_with("image:")) && after.starts_with('[');
        // Before ends with `](`, so the latest `](` is that one and any other
        // inside the label is the one before it.
        let is_markdown = before.ends_with("](")
            && after.starts_with(')')
            && image.is_some_and(|start| {
                let has_plain_label = closes.1.is_none_or(|close| close < start.saturating_add(2));
                let is_escaped = start
                    .checked_sub(1)
                    .and_then(|previous| bytes.get(previous))
                    == Some(&b'\\');
                has_plain_label && !is_escaped
            });
        if is_asciidoc || is_markdown {
            output.push_str(text.get(copied..at).unwrap_or_default());
            output.push_str(new);
            copied = end;
        }
    }
    output.push_str(text.get(copied..).unwrap_or_default());
}

/// The revision a drafted ink original takes, and the one it replaces.
struct Revision {
    pin: mneme_core::SourcePin,
    predecessor: Option<mneme_core::RevisionId>,
}

fn drafts(
    revision: Revision,
    scope: &mneme_core::ScopeId,
    document: &mneme_notes::ink::Document,
    bytes: &[u8],
    origin: (mneme_core::Acquisition, Option<mneme_core::SourcePin>),
) -> Result<(mneme_store::RecordDraft, mneme_store::SourceBlobDraft), crate::model::UiError> {
    let Revision { pin, predecessor } = revision;
    let inventory = layer_inventory(document)?;
    let page_count = u32::try_from(document.pages.len())
        .map_err(|error| crate::model::UiError::State(error.to_string()))?;
    let (mut record, blob) = source_draft((pin, scope, bytes), (page_count, &inventory), origin)?;
    record.predecessor = predecessor;
    Ok((record, blob))
}

/// The stroke ids of one ink layer, in authored order.
fn layer_strokes(layer: &mneme_notes::ink::Layer) -> Vec<String> {
    layer
        .strokes
        .iter()
        .map(|stroke| stroke.id.clone())
        .collect()
}

/// Every layer that declares strokes, by zero-based page and layer.
fn inventory_entries(
    document: &mneme_notes::ink::Document,
) -> Result<Vec<(u32, String, Vec<String>)>, crate::model::UiError> {
    // A layer with no strokes declares no stroke ids and is left out, so a
    // blank or fully erased drawing is still saved, with an empty inventory.
    let layer_count = document.pages.iter().map(|page| page.layers.len()).sum();
    let mut entries = Vec::with_capacity(layer_count);
    for (page, original) in document.pages.iter().enumerate() {
        let page =
            u32::try_from(page).map_err(|error| crate::model::UiError::State(error.to_string()))?;
        for layer in original
            .layers
            .iter()
            .filter(|layer| !layer.strokes.is_empty())
        {
            entries.push((page, layer.id.clone(), layer_strokes(layer)));
        }
    }
    Ok(entries)
}

/// The declared stroke inventory of one ink document.
fn layer_inventory(
    document: &mneme_notes::ink::Document,
) -> Result<mneme_core::InkInventory, crate::model::UiError> {
    mneme_core::InkInventory::new(inventory_entries(document)?)
        .map_err(|error| crate::model::UiError::State(error.to_owned()))
}

/// The immutable source record and blob for one ink document revision.
fn source_draft(
    (pin, scope, bytes): (mneme_core::SourcePin, &mneme_core::ScopeId, &[u8]),
    (page_count, inventory): (u32, &mneme_core::InkInventory),
    (acquisition, derived_from): (mneme_core::Acquisition, Option<mneme_core::SourcePin>),
) -> mneme_memory::Result<(mneme_store::RecordDraft, mneme_store::SourceBlobDraft)> {
    mneme_memory::build_source_with_provenance(
        pin.source(),
        pin.revision(),
        scope,
        mneme_memory::SourceOptions {
            bytes,
            media_type: MEDIA_TYPE,
            entity: None,
            path_hint: None,
        },
        mneme_memory::SourceProvenance {
            derivation: None,
            acquisition,
            derived_from,
            media_extent: Some(mneme_core::MediaExtent::InkPages { page_count }),
            media_transform: None,
            // Each page's exact page-unit frame lives in the versioned JSON.
            // Region coordinates shared across unequal pages are normalized.
            media_frame: Some(mneme_core::CoordinateFrame::Normalized),
            ink_inventory: Some(inventory),
            correction: None,
        },
    )
}

/// Commit one admitted ink original while other commits may move the vault on.
fn commit_capture_source(
    vault: &crate::notes::Vault,
    seed: &str,
    record: mneme_store::RecordDraft,
    blob: mneme_store::SourceBlobDraft,
) -> Result<(), crate::model::UiError> {
    super::intake::patiently(
        || {
            let mut workspace = vault.open_workspace_handle()?;
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).commit(
                mneme_memory::Batch {
                    actor: vault.actor().to_owned(),
                    scope: vault.scope().clone(),
                    idempotency_key: seed.to_owned(),
                    records: vec![record.clone()],
                    source_blobs: vec![blob.clone()],
                    publications: Vec::new(),
                },
            )?;
            Ok(())
        },
        "the workspace kept changing; no ink was committed",
    )
}

/// The refusal that names a retained ink original whose note was not created.
fn note_save_error(
    capture: mneme_core::SourcePin,
    error: crate::model::UiError,
) -> crate::model::UiError {
    crate::model::UiError::State(format!(
        "ink retained at {}; create a note embedding this exact target: {error}",
        target(capture),
    ))
}

impl crate::notes::Vault {
    pub fn create_ink(
        &self,
        title: &str,
        capabilities: mneme_notes::ink::Capabilities,
    ) -> Result<Note, crate::model::UiError> {
        let identity = mneme_store::payload::random_hex(16)?;
        self.import_ink_from(
            &mneme_notes::ink::Document::new(identity, capabilities),
            title,
            mneme_core::Acquisition::Captured,
            None,
        )
    }

    /// Import editable JSON, not a flattened image. Recognition is never run.
    pub fn import_ink(
        &self,
        drawing: &mneme_notes::ink::Document,
        title: &str,
    ) -> Result<Note, crate::model::UiError> {
        self.import_ink_from(drawing, title, mneme_core::Acquisition::Imported, None)
    }

    fn import_ink_from(
        &self,
        drawing: &mneme_notes::ink::Document,
        title: &str,
        acquisition: mneme_core::Acquisition,
        parent: Option<mneme_core::SourcePin>,
    ) -> Result<Note, crate::model::UiError> {
        let title = self.free_title(&crate::notes::validate_title(title)?)?;
        let capture = self.commit_ink(drawing, acquisition, parent)?;
        let document = self.attach_ink_note(capture, &title)?;
        Ok(Note {
            document,
            title,
            capture,
        })
    }

    /// Admit the exact ink document, returning its seed, pin and drafts.
    fn ink_source(
        &self,
        drawing: &mneme_notes::ink::Document,
        acquisition: mneme_core::Acquisition,
        parent: Option<mneme_core::SourcePin>,
    ) -> Result<
        (
            String,
            mneme_core::SourcePin,
            mneme_store::RecordDraft,
            mneme_store::SourceBlobDraft,
        ),
        crate::model::UiError,
    > {
        let bytes = encode(drawing).map_err(crate::model::UiError::State)?;
        let seed = format!("ink-import:{}", mneme_store::payload::random_hex(16)?);
        let capture = mneme_core::SourcePin::new(
            crate::model::derived_record_id(&seed)?,
            crate::model::derived_revision_id(&seed)?,
        );
        let (record, blob) = drafts(
            Revision {
                pin: capture,
                predecessor: None,
            },
            self.scope(),
            drawing,
            &bytes,
            (acquisition, parent),
        )?;
        Ok((seed, capture, record, blob))
    }

    /// Commit the admitted ink, keeping the pin only once it is retained.
    fn commit_ink(
        &self,
        drawing: &mneme_notes::ink::Document,
        acquisition: mneme_core::Acquisition,
        parent: Option<mneme_core::SourcePin>,
    ) -> Result<mneme_core::SourcePin, crate::model::UiError> {
        let (seed, capture, record, blob) = self.ink_source(drawing, acquisition, parent)?;
        commit_capture_source(self, &seed, record, blob)?;
        Ok(capture)
    }

    /// Create the note that embeds the retained ink.
    fn attach_ink_note(
        &self,
        capture: mneme_core::SourcePin,
        title: &str,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let source = format!("# {title}\n\n![Ink]({})\n", target(capture));
        super::intake::patiently(
            || {
                self.create_note_from_source(crate::notes::creation::AuthoredNote {
                    title,
                    format: mneme_notes::Format::Markdown,
                    source: &source,
                })
            },
            &format!(
                "ink retained at {}; its note was not created",
                target(capture)
            ),
        )
        .map_err(|error| note_save_error(capture, error))
    }

    /// Recheck current scope and barriers, then open the exact old or new pin.
    pub fn ink_document(
        &self,
        capture: mneme_core::SourcePin,
    ) -> Result<mneme_notes::ink::Document, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let source = view.source_at(capture.source(), capture.revision())?;
        if source.record.scope != *self.scope() {
            return Err(crate::model::UiError::Denied);
        }
        if source.media_type.as_ref().map(mneme_core::Symbol::as_str) != Some(MEDIA_TYPE) {
            return Err(crate::model::UiError::State(
                "the source is not native ink".to_owned(),
            ));
        }
        let bytes = self.original_bytes(capture, mneme_notes::ink::MAX_DOCUMENT_BYTES)?;
        decode(&bytes).map_err(crate::model::UiError::State)
    }

    pub fn ink_original(
        &self,
        capture: mneme_core::SourcePin,
    ) -> Result<Vec<u8>, crate::model::UiError> {
        // Validate type, inventory and current access before returning exact bytes.
        self.ink_document(capture)?;
        self.original_bytes(capture, mneme_notes::ink::MAX_DOCUMENT_BYTES)
    }

    pub fn latest_ink(
        &self,
        source: mneme_core::RecordId,
    ) -> Result<mneme_core::SourcePin, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let revision = view.current_source_revision(source)?;
        let pin = mneme_core::SourcePin::new(source, revision);
        self.ink_document(pin)?;
        Ok(pin)
    }

    pub fn ink_history(
        &self,
        source: mneme_core::RecordId,
    ) -> Result<History, crate::model::UiError> {
        let current = self.latest_ink(source)?;
        let mut workspace = self.open_workspace_handle()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let mut next = Some(current.revision());
        let mut pins = Vec::with_capacity(HISTORY_BOUND);
        while let Some(revision) = next {
            if pins.len() == HISTORY_BOUND {
                return Ok(History {
                    pins,
                    has_more: true,
                });
            }
            let retained = view.source_at(source, revision)?;
            if retained.record.scope != *self.scope() {
                return Err(crate::model::UiError::Denied);
            }
            if !matches!(
                view.source_status_for(&retained)?,
                mneme_memory::SourceStatus::Retained(_)
            ) {
                break;
            }
            pins.push(mneme_core::SourcePin::new(source, revision));
            next = retained.record.predecessor;
        }
        Ok(History {
            pins,
            has_more: false,
        })
    }
}
