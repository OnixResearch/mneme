//! Desktop clipboard adapter layered over `mneme_app::notes::intake::transfer`.

pub use mneme_app::notes::intake::transfer::*;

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
