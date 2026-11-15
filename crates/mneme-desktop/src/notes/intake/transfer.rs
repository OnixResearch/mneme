//! What reaches a note from outside the window: files dropped on it and what
//! the system clipboard holds.
//!
//! [`classify`] sorts a dropped or copied file by its name. [`read_clipboard`]
//! asks the system clipboard for files copied in a file manager or an image,
//! encoded as PNG for the image import. Text is read through the window's own
//! clipboard instead, so pasting text works wherever the window does.

/// Pixels a clipboard image may hold before it is encoded: the image import's
/// own bound, checked first so an oversized screenshot is never encoded.
pub const CLIPBOARD_PIXEL_LIMIT: u64 = 16_777_216;

/// What a dropped or copied file is to a note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dropped {
    /// A PNG or JPEG image, attached to the open note.
    Image,
    /// A Markdown or AsciiDoc note, opened or imported.
    Note,
    /// Anything else, which is refused.
    Other,
}

/// What the system clipboard holds that a note can take in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// An image, encoded as PNG.
    Image(Vec<u8>),
    /// Files copied in a file manager.
    Files(Vec<std::path::PathBuf>),
}

/// What a file is, by its extension, compared without letter case.
pub fn classify(path: &std::path::Path) -> Dropped {
    let name = path.to_string_lossy();
    if mneme_notes::vault::scan::is_note_file(&name) {
        return Dropped::Note;
    }
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    if extension
        .as_deref()
        .is_some_and(|extension| ["png", "jpg", "jpeg"].contains(&extension))
    {
        Dropped::Image
    } else {
        Dropped::Other
    }
}

/// The files or the image the system clipboard holds, or `None` when it
/// holds neither, such as when it holds only text.
#[cfg(not(target_os = "android"))]
pub fn read_clipboard() -> Result<Option<Held>, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|error| error.to_string())?;
    if let Ok(files) = clipboard.get().file_list()
        && !files.is_empty()
    {
        return Ok(Some(Held::Files(files)));
    }
    match clipboard.get().image() {
        Ok(image) => png(image.width, image.height, &image.bytes).map(|png| Some(Held::Image(png))),
        Err(arboard::Error::ContentNotAvailable) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Android's text clipboard is provided by its window; no file/image bridge is
/// available to this desktop-only adapter.
#[cfg(target_os = "android")]
pub fn read_clipboard() -> Result<Option<Held>, String> {
    Ok(None)
}

/// Encode `width` × `height` RGBA pixels as PNG, refusing more pixels than
/// [`CLIPBOARD_PIXEL_LIMIT`].
#[allow(unknown_lints, usize_in_public_api)] // dimensions as the clipboard reports them
pub fn png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let pixels = u64::try_from(width)
        .ok()
        .zip(u64::try_from(height).ok())
        .and_then(|(width, height)| width.checked_mul(height))
        .filter(|pixels| *pixels <= CLIPBOARD_PIXEL_LIMIT)
        .ok_or_else(|| {
            format!("the clipboard image is larger than {CLIPBOARD_PIXEL_LIMIT} pixels")
        })?;
    let (Ok(width), Ok(height)) = (u32::try_from(width), u32::try_from(height)) else {
        return Err("the clipboard image is too wide or too tall".to_owned());
    };
    let expected = pixels.saturating_mul(4);
    if u64::try_from(rgba.len()).ok() != Some(expected) {
        return Err("the clipboard image holds the wrong number of bytes".to_owned());
    }
    let image = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| "the clipboard image could not be read".to_owned())?;
    let mut encoded = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut encoded, image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(encoded.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_sorted_by_extension_without_case() {
        let kind = |name: &str| classify(std::path::Path::new(name));
        assert_eq!(kind("/tmp/Beds.PNG"), Dropped::Image);
        assert_eq!(kind("photo.jpeg"), Dropped::Image);
        assert_eq!(kind("notes/Plan.md"), Dropped::Note);
        assert_eq!(kind("Plan.adoc"), Dropped::Note);
        assert_eq!(kind("report.pdf"), Dropped::Other);
        assert_eq!(kind("png"), Dropped::Other);
    }

    #[test]
    fn rgba_pixels_encode_as_png_within_the_bound() {
        let encoded = png(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).expect("png");
        assert!(encoded.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = image::load_from_memory(&encoded)
            .expect("decode")
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (2, 1));
        assert_eq!(decoded.get_pixel(1, 0).0, [0, 0, 255, 255]);
        assert!(png(2, 1, &[0; 4]).is_err(), "wrong byte count");
        assert!(png(5_000, 5_000, &[]).is_err(), "too many pixels");
    }
}
