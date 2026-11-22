//! Exact source pins and a final eligibility fence also cover long PDF renders.

pub(super) fn page_original(
    vault: &crate::notes::Vault,
    capture: mneme_core::SourcePin,
) -> Result<Vec<u8>, crate::model::UiError> {
    let mut workspace = vault.open_workspace_handle()?;
    let revision = workspace.current_revision()?;
    let snapshot = workspace.snapshot_at(revision, None)?;
    let view = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
    let source = view.source_at(capture.source(), capture.revision())?;
    if source.record.scope != *vault.scope() {
        return Err(crate::model::UiError::Denied);
    }
    let is_pages = matches!(
        source.media_extent,
        Some(mneme_core::MediaExtent::Pages { .. })
    );
    let is_supported = source.media_type.as_ref().is_some_and(|media_type| {
        matches!(
            media_type.as_str(),
            "application/pdf" | "image/png" | "image/jpeg"
        )
    });
    if !is_pages || !is_supported {
        return Err(crate::model::UiError::State(
            "this source is not an admitted page original".to_owned(),
        ));
    }
    let bound = if source
        .media_type
        .as_ref()
        .is_some_and(|kind| kind.as_str() == "application/pdf")
    {
        super::MAX_PAGES_ORIGINAL_BYTES
    } else {
        mneme_doc::images::MAX_ENCODED_BYTES
    };
    if source
        .byte_length()
        .is_none_or(|length| length > bound as u64)
    {
        return Err(crate::model::UiError::State(
            "the page original exceeds its read bound".to_owned(),
        ));
    }
    let bytes = match view.source_status_for(&source)? {
        mneme_memory::SourceStatus::Retained(bytes) if bytes.len() <= bound => bytes,
        _ => {
            return Err(crate::model::UiError::State(
                "the page original is unavailable, forgotten, damaged or oversized".to_owned(),
            ));
        }
    };
    workspace.recheck(&snapshot)?;
    Ok(bytes)
}

pub(super) fn page_bytes(
    vault: &crate::notes::Vault,
    capture: mneme_core::SourcePin,
    page: u32,
    renderer: Option<&super::Renderer>,
) -> Result<super::PageImage, crate::model::UiError> {
    let mut workspace = vault.open_workspace_handle()?;
    let revision = workspace.current_revision()?;
    let snapshot = workspace.snapshot_at(revision, None)?;
    let view = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
    let source = view.source_at(capture.source(), capture.revision())?;
    if source.record.scope != *vault.scope() {
        return Err(crate::model::UiError::Denied);
    }
    let Some(mneme_core::MediaExtent::Pages { page_count }) = source.media_extent else {
        return Err(crate::model::UiError::State(
            "this source has no pages".to_owned(),
        ));
    };
    if page >= page_count {
        return Err(crate::model::UiError::State(format!(
            "page {page} is outside the {page_count}-page original"
        )));
    }
    let bytes = page_original(vault, capture)?;
    let image = if bytes.starts_with(b"%PDF-") {
        renderer.ok_or_else(|| crate::model::UiError::State("PDF display needs page-renderer.json; the exact original can still be exported".to_owned()))?
            .render(&bytes, page).map_err(crate::model::UiError::State)?
    } else {
        if page != 0 {
            return Err(crate::model::UiError::State(
                "an image has only page zero".to_owned(),
            ));
        }
        let decoded = mneme_doc::images::decode(&bytes)?;
        super::PageImage {
            bytes,
            width: decoded.width,
            height: decoded.height,
            is_rendered: false,
        }
    };
    workspace.recheck(&snapshot)?;
    Ok(image)
}
