//! Bounded page originals, on-demand PDF renders, and source admission.

mod import;
pub(crate) mod poppler;
pub(crate) mod process;
mod read;

pub use poppler::Renderer;

#[cfg(test)]
mod tests;

/// Most encoded bytes admitted as a retained PNG/JPEG or PDF original.
pub const MAX_PAGES_ORIGINAL_BYTES: usize = 256 * 1024 * 1024;
/// Most pages admitted from one PDF.
pub const MAX_PAGE_COUNT: u32 = 32;
/// Most encoded bytes in one on-demand Poppler PNG preview.
pub const MAX_PAGE_RENDER_BYTES: usize = 64 * 1024 * 1024;
/// Most decoded pixels in one page render.
pub const MAX_PAGE_RENDER_PIXELS: u64 = 16_777_216;

/// An admitted pages original and its note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub document: mneme_core::RecordId,
    pub title: String,
    pub capture: mneme_core::SourcePin,
    pub page_count: u32,
}

/// One owned phone capture to admit under its stable key.
#[derive(Clone, Copy, Debug)]
pub struct Owned<'a> {
    pub bytes: &'a [u8],
    pub title: &'a str,
    /// The original's file-name hint.
    pub name: &'a str,
    /// Pages the device's own renderer counted in these exact PDF bytes.
    pub native_page_count: Option<u32>,
    /// The capture's stable 32-hex-digit admission key.
    pub key: &'a str,
    /// The device camera made it, rather than a picked file.
    pub is_captured: bool,
}

/// A page image. PDF bytes are a noncanonical render; image bytes are the
/// exact retained PNG/JPEG original.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageImage {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub is_rendered: bool,
}

impl crate::notes::Vault {
    /// Admit the exact image or PDF bytes, commit the original, then create
    /// the note that references it. No recognition is required for intake.
    pub fn import_pages(
        &self,
        bytes: &[u8],
        title: &str,
        name: &str,
        renderer: Option<&Renderer>,
    ) -> Result<Imported, crate::model::UiError> {
        import::original(self, bytes, title, name, renderer)
    }

    /// Admit an owned capture through the same path, under its stable key: a
    /// retry after a crash reuses the saved original and its note.
    pub fn import_pages_owned(&self, owned: &Owned<'_>) -> Result<Imported, crate::model::UiError> {
        import::owned(self, owned)
    }

    /// Read one authorized page as an exact image or bounded PDF render.
    pub fn page_bytes(
        &self,
        capture: mneme_core::SourcePin,
        page: u32,
        renderer: Option<&Renderer>,
    ) -> Result<PageImage, crate::model::UiError> {
        read::page_bytes(self, capture, page, renderer)
    }

    /// Read the exact admitted original bytes, never a page-render derivative.
    pub fn page_original(
        &self,
        capture: mneme_core::SourcePin,
    ) -> Result<Vec<u8>, crate::model::UiError> {
        read::page_original(self, capture)
    }
}
