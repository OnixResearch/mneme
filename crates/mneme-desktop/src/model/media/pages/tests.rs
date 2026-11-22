//! Synthetic originals only. These tests do not invoke Poppler or a model.

fn vault(root: &std::path::Path, local: &str) -> crate::notes::Vault {
    crate::notes::Vault::ensure(
        root,
        "page-fixture",
        mneme_core::ScopeId::new(mneme_core::ScopeClass::User, local).expect("scope"),
    )
    .expect("vault")
}

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut bytes),
        &[17; 4 * 3 * 2],
        3,
        2,
        image::ExtendedColorType::Rgba8,
    )
    .expect("synthetic PNG");
    bytes
}

#[test]
fn original_is_exact_without_recognition_and_unread_by_other_scopes_or_page_indices() {
    let directory = tempfile::tempdir().expect("temporary vault");
    let vault = vault(directory.path(), "pages");
    let bytes = png();
    let imported = vault
        .import_pages(&bytes, "Notebook", "notebook.png", None)
        .expect("image import without renderer or model");
    assert_eq!(
        vault
            .page_original(imported.capture)
            .expect("exact original"),
        bytes
    );
    let page = vault
        .page_bytes(imported.capture, 0, None)
        .expect("original page");
    assert_eq!((page.width, page.height), (3, 2));
    assert_eq!(page.bytes, bytes);
    assert!(!page.is_rendered);
    assert!(vault.page_bytes(imported.capture, 1, None).is_err());
    let other = crate::notes::Vault::open(
        directory.path(),
        "other",
        mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "other").expect("other scope"),
    );
    assert!(other.page_original(imported.capture).is_err());
    assert!(other.page_bytes(imported.capture, 0, None).is_err());
}

#[test]
fn malformed_or_oversized_images_and_pdf_without_renderer_commit_nothing() {
    let directory = tempfile::tempdir().expect("temporary vault");
    let vault = vault(directory.path(), "pages");
    let workspace = vault.open_workspace_handle().expect("workspace");
    let before = workspace.current_revision().expect("revision");
    for bytes in [
        b"not an image".to_vec(),
        b"%PDF-1.7\nnot a document".to_vec(),
        vec![0; mneme_doc::images::MAX_ENCODED_BYTES + 1],
    ] {
        assert!(
            vault
                .import_pages(&bytes, "Invalid", "claimed.png", None)
                .is_err()
        );
        assert_eq!(
            workspace
                .current_revision()
                .expect("revision after refused admission"),
            before
        );
    }
}

#[test]
fn same_title_and_bytes_keep_distinct_captures_and_notes() {
    let directory = tempfile::tempdir().expect("temporary vault");
    let vault = vault(directory.path(), "pages");
    let bytes = png();
    let first = vault
        .import_pages(&bytes, "Notebook", "first.png", None)
        .expect("first note");
    let second = vault
        .import_pages(&bytes, "Notebook", "second.png", None)
        .expect("second note");
    assert_eq!(first.title, "Notebook");
    assert_eq!(second.title, "Notebook 2");
    assert_ne!(first.document, second.document);
    assert_ne!(first.capture.source(), second.capture.source());
    assert_eq!(
        vault.page_original(first.capture).expect("first original"),
        bytes
    );
    assert_eq!(
        vault
            .page_original(second.capture)
            .expect("second original"),
        bytes
    );
}
