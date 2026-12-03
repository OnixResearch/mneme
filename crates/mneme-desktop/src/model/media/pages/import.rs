//! Admission uses the same retained source and note transaction paths as audio.

/// Hexadecimal digits in an owned capture's stable admission key.
const OWNED_KEY_DIGITS: usize = 32;

/// How a PDF's pages are counted. Images are always decoded here.
enum Counter<'a> {
    /// A configured Poppler renderer counts the pages.
    Renderer(Option<&'a super::Renderer>),
    /// The device's own renderer counted these exact bytes.
    Native(Option<u32>),
}

/// What admission learned about one original before anything is committed.
struct Admitted {
    media_type: &'static str,
    page_count: u32,
    frame: Option<mneme_core::CoordinateFrame>,
}

pub(super) fn original(
    vault: &crate::notes::Vault,
    bytes: &[u8],
    title: &str,
    name: &str,
    renderer: Option<&super::Renderer>,
) -> Result<super::Imported, crate::model::UiError> {
    let admitted = admit(bytes, Counter::Renderer(renderer))?;
    let title = vault.free_title(&crate::notes::validate_title(title)?)?;
    let seed = format!(
        "pages-import:{}:{}",
        mneme_store::payload::random_hex(16)?,
        mneme_core::ContentDigest::of_source_bytes(bytes).to_hex(),
    );
    let capture = commit_original(
        vault,
        (bytes, name),
        &admitted,
        (&seed, mneme_core::Acquisition::Imported),
    )?;
    let document = create_note(vault, &title, capture, admitted.media_type)?;
    Ok(super::Imported {
        document,
        title,
        capture,
        page_count: admitted.page_count,
    })
}

/// Admit an owned capture under its stable key. A retry after a crash finds
/// the same original and its note, even renamed or archived, instead of
/// saving either twice; a forgotten original is refused, not revived.
pub(super) fn owned(
    vault: &crate::notes::Vault,
    owned: &super::Owned<'_>,
) -> Result<super::Imported, crate::model::UiError> {
    if owned.key.len() != OWNED_KEY_DIGITS
        || !owned.key.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(crate::model::UiError::State(
            "invalid owned capture key".to_owned(),
        ));
    }
    let admitted = admit(owned.bytes, Counter::Native(owned.native_page_count))?;
    let title = crate::notes::validate_title(owned.title)?;
    let seed = format!(
        "pages-capture:{}:{}:{title}",
        owned.key,
        mneme_core::ContentDigest::of_source_bytes(owned.bytes).to_hex(),
    );
    let acquisition = if owned.is_captured {
        mneme_core::Acquisition::Captured
    } else {
        mneme_core::Acquisition::Imported
    };
    let capture = commit_original(
        vault,
        (owned.bytes, owned.name),
        &admitted,
        (&seed, acquisition),
    )?;
    // Replay of a previously admitted but now forgotten original is denied.
    vault.page_original(capture)?;
    if let Some((document, title)) = vault.note_for_capture(capture)? {
        return Ok(super::Imported {
            document,
            title,
            capture,
            page_count: admitted.page_count,
        });
    }
    let title = vault.free_title(&title)?;
    let document = create_note(vault, &title, capture, admitted.media_type)?;
    Ok(super::Imported {
        document,
        title,
        capture,
        page_count: admitted.page_count,
    })
}

/// Check the original's size and learn its type, pages and pixel frame. A PDF
/// is counted by a configured renderer or by the device's own renderer of
/// these exact bytes; nothing is committed when neither is available.
fn admit(bytes: &[u8], counter: Counter<'_>) -> Result<Admitted, crate::model::UiError> {
    let state = crate::model::UiError::State;
    if bytes.len() > super::MAX_PAGES_ORIGINAL_BYTES {
        return Err(state("the page original exceeds 256 MiB".to_owned()));
    }
    if !bytes.starts_with(b"%PDF-") {
        let decoded = mneme_doc::images::decode(bytes)?;
        return Ok(Admitted {
            media_type: decoded.media_type,
            page_count: 1,
            frame: Some(mneme_core::CoordinateFrame::Pixels {
                width: decoded.width,
                height: decoded.height,
            }),
        });
    }
    let page_count = match counter {
        Counter::Renderer(Some(renderer)) => renderer.page_count(bytes).map_err(state)?,
        Counter::Renderer(None) => {
            return Err(state(
                "PDF import needs a configured page-renderer.json; no original was saved"
                    .to_owned(),
            ));
        }
        Counter::Native(Some(count)) if (1..=super::MAX_PAGE_COUNT).contains(&count) => count,
        Counter::Native(_) => {
            return Err(state(format!(
                "a PDF capture needs its device renderer's count of 1 to {} pages; no original was saved",
                super::MAX_PAGE_COUNT
            )));
        }
    };
    Ok(Admitted {
        media_type: "application/pdf",
        page_count,
        frame: None,
    })
}

/// Commit the exact original under the identity `seed` derives. The same seed
/// replays the same commit, so an interrupted owned capture never saves twice.
fn commit_original(
    vault: &crate::notes::Vault,
    (bytes, name): (&[u8], &str),
    admitted: &Admitted,
    (seed, acquisition): (&str, mneme_core::Acquisition),
) -> Result<mneme_core::SourcePin, crate::model::UiError> {
    let record = crate::model::derived_record_id(seed)?;
    let revision = crate::model::derived_revision_id(seed)?;
    let (draft, blob) = original_drafts(
        (record, revision),
        vault.scope(),
        (bytes, name),
        admitted,
        acquisition,
    )?;
    commit_page_original(vault, (seed, draft, blob))?;
    Ok(mneme_core::SourcePin::new(record, revision))
}

/// The retained record and blob for one admitted page original.
fn original_drafts(
    (record, revision): (mneme_core::RecordId, mneme_core::RevisionId),
    scope: &mneme_core::ScopeId,
    (bytes, name): (&[u8], &str),
    admitted: &Admitted,
    acquisition: mneme_core::Acquisition,
) -> mneme_memory::Result<(mneme_store::RecordDraft, mneme_store::SourceBlobDraft)> {
    mneme_memory::build_source_with_provenance(
        record,
        revision,
        scope,
        mneme_memory::SourceOptions {
            bytes,
            media_type: admitted.media_type,
            entity: None,
            path_hint: Some(name),
        },
        mneme_memory::SourceProvenance {
            acquisition,
            derivation: None,
            derived_from: None,
            media_extent: Some(mneme_core::MediaExtent::Pages {
                page_count: admitted.page_count,
            }),
            media_transform: None,
            media_frame: admitted.frame,
            ink_inventory: None,
            correction: None,
        },
    )
}

/// Commit one page original, replaying the derived seed until it settles.
fn commit_page_original(
    vault: &crate::notes::Vault,
    (seed, draft, blob): (&str, mneme_store::RecordDraft, mneme_store::SourceBlobDraft),
) -> Result<(), crate::model::UiError> {
    super::super::intake::patiently(
        || {
            let mut workspace = vault.open_workspace_handle()?;
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).commit(
                mneme_memory::Batch {
                    actor: vault.actor().to_owned(),
                    scope: vault.scope().clone(),
                    idempotency_key: seed.to_owned(),
                    records: vec![draft.clone()],
                    source_blobs: vec![blob.clone()],
                    publications: Vec::new(),
                },
            )?;
            Ok(())
        },
        "the vault kept changing while the page original was saved; no original was committed",
    )
}

/// Create the note that embeds the committed original.
fn create_note(
    vault: &crate::notes::Vault,
    title: &str,
    capture: mneme_core::SourcePin,
    media_type: &str,
) -> Result<mneme_core::RecordId, crate::model::UiError> {
    let caption = mneme_doc::images::encode_caption(title)?;
    // Images retain their existing target spelling. SurfacePages owns the pure
    // Pages target enum; a PDF target is the contract's canonical spelling.
    let prefix = if media_type == "application/pdf" {
        "mneme-pages"
    } else {
        "mneme-image"
    };
    let target = format!(
        "{prefix}:{}/{}",
        capture.source().to_hex(),
        capture.revision().to_hex()
    );
    let source = format!("# {title}\n\n![{caption}]({target})\n");
    super::super::intake::patiently(
        || vault.create_note_from_source(crate::notes::AuthoredNote { title, format: mneme_notes::Format::Markdown, source: &source }),
        "the vault kept changing while the note was saved",
    )
    .map_err(|error| {
        crate::model::UiError::State(format!(
            "the original was saved as {target}, but its note was not saved: {error}; retain this target to recover the original"
        ))
    })
}
