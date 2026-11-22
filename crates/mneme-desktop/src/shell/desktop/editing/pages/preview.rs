//! One bounded page raster at a time, never a replacement for original bytes.

use super::*;

#[derive(Debug)]
pub(in crate::shell::desktop) struct Shown {
    pub(in crate::shell::desktop) capture: mneme_core::SourcePin,
    pub(in crate::shell::desktop) page: u32,
    pub(in crate::shell::desktop) pixels: Result<Option<Ready>, String>,
}

#[derive(Debug)]
pub(in crate::shell::desktop) struct Ready {
    pub(in crate::shell::desktop) handle: iced::widget::image::Handle,
    pub(in crate::shell::desktop) width: u32,
    pub(in crate::shell::desktop) height: u32,
    pub(in crate::shell::desktop) is_rendered: bool,
}

#[derive(Debug)]
pub(in crate::shell::desktop) struct Pixels {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    is_rendered: bool,
}

pub(in crate::shell::desktop) fn invalidate(state: &mut State) {
    state.pages.preview_generation = state.pages.preview_generation.saturating_add(1);
    state.pages.status_generation = state.pages.status_generation.saturating_add(1);
    state.pages.preview = None;
    state.pages.statuses.clear();
    state.pages.jobs.clear();
    state.pages.message.clear();
}

pub(in crate::shell::desktop) fn follow_focus(state: &mut State) -> iced::Task<Message> {
    let focused = state.media.focus.as_ref().map(|focus| {
        let page = match focus.location.as_ref() {
            Some(mneme_core::MediaLocation::PageRegion { page, .. }) => *page,
            _ => state
                .pages
                .preview
                .as_ref()
                .filter(|shown| shown.capture == focus.capture)
                .map_or(0, |shown| shown.page),
        };
        (focus.capture, page)
    });
    let target = focused.or_else(|| {
        state
            .media
            .review
            .as_ref()?
            .media
            .iter()
            .find(|medium| {
                matches!(
                    medium.kind,
                    mneme_notes::linking::media::Medium::Image
                        | mneme_notes::linking::media::Medium::Pages
                )
            })
            .map(|medium| (medium.pin, 0))
    });
    let Some((capture, page)) = target else {
        return iced::Task::none();
    };
    if state
        .pages
        .preview
        .as_ref()
        .is_some_and(|shown| shown.capture == capture && shown.page == page)
    {
        return iced::Task::none();
    }
    show(state, capture, page)
}

/// Manual page navigation changes the navigation target too. A later review
/// must not drag it back to a search passage on a different page.
pub(super) fn navigate(
    state: &mut State,
    capture: mneme_core::SourcePin,
    page: u32,
) -> iced::Task<Message> {
    let before = state.pages.preview_generation;
    let task = show(state, capture, page);
    if before != state.pages.preview_generation {
        let is_focused_page = state.media.focus.as_ref().is_some_and(|focus| {
            focus.capture == capture && matches!(focus.location.as_ref(), Some(mneme_core::MediaLocation::PageRegion { page: focused, .. }) if *focused == page)
        });
        if !is_focused_page {
            state.media.focus = Some(super::super::media::Focus {
                capture,
                location: None,
                segment: None,
            });
        }
    }
    task
}

fn show(state: &mut State, capture: mneme_core::SourcePin, page: u32) -> iced::Task<Message> {
    let medium = state
        .media
        .review
        .as_ref()
        .and_then(|review| review.medium(capture));
    let is_admitted = medium.is_some_and(|medium| {
        matches!(
            medium.kind,
            mneme_notes::linking::media::Medium::Image | mneme_notes::linking::media::Medium::Pages
        ) && matches!(
            medium.original,
            mneme_desktop::model::media::Original::Retained
        ) && match medium.extent {
            Some(mneme_core::MediaExtent::Pages { page_count }) => page < page_count,
            None if medium.kind == mneme_notes::linking::media::Medium::Image => page == 0,
            _ => false,
        }
    });
    if !is_admitted {
        return iced::Task::none();
    }
    let (Some(vault), Some(fence)) = (state.vault.clone(), Fence::of(state)) else {
        return iced::Task::none();
    };
    state.pages.preview_generation = state.pages.preview_generation.saturating_add(1);
    let generation = state.pages.preview_generation;
    state.pages.preview = Some(Shown {
        capture,
        page,
        pixels: Ok(None),
    });
    let renderer = state.pages.renderer.clone();
    iced::Task::perform(
        async move {
            let outcome = read(&vault, &fence, capture, page, renderer.as_ref());
            (fence, Delivery::new(outcome))
        },
        move |(fence, outcome)| {
            Message::Pages(Event::Preview {
                generation,
                fence,
                capture,
                page,
                outcome,
            })
        },
    )
}

fn read(
    vault: &mneme_desktop::notes::Vault,
    fence: &Fence,
    capture: mneme_core::SourcePin,
    page: u32,
    renderer: Option<&mneme_desktop::model::media::pages::Renderer>,
) -> Result<Pixels, String> {
    let workspace = vault
        .open_workspace_handle()
        .map_err(|error| error.to_string())?;
    let is_current = || {
        workspace
            .eligibility_generation()
            .map_err(|error| error.to_string())
            .and_then(|generation| {
                if generation == fence.generation {
                    Ok(())
                } else {
                    Err("The original's access changed; read it again.".to_owned())
                }
            })
    };
    is_current()?;
    let page = vault
        .page_bytes(capture, page, renderer)
        .map_err(|error| error.to_string())?;
    let pixels = decode(page)?;
    is_current()?;
    Ok(pixels)
}

// image::Limits is #[non_exhaustive]: it can only be built from its default.
#[allow(unknown_lints, explicit_defaults)]
fn decode(page: mneme_desktop::model::media::pages::PageImage) -> Result<Pixels, String> {
    if !page.is_rendered {
        // Admission and recognition apply EXIF exactly once. Use that same
        // decoder here; decoding raw JPEG pixels would rotate the highlight
        // away from the writing, even for a 180-degree image of equal size.
        let decoded = mneme_doc::images::decode(&page.bytes).map_err(|error| error.to_string())?;
        if (decoded.width, decoded.height) != (page.width, page.height) {
            return Err(
                "The original image does not match its oriented coordinate frame.".to_owned(),
            );
        }
        return Ok(Pixels {
            rgba: decoded.rgba,
            width: decoded.width,
            height: decoded.height,
            is_rendered: false,
        });
    }
    // Never let the image handle do an unbounded decode on the renderer thread.
    let mut reader = image::ImageReader::new(std::io::Cursor::new(page.bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|error| error.to_string())?;
    let (width, height) = (decoded.width(), decoded.height());
    if (width, height) != (page.width, page.height)
        || u64::from(width) * u64::from(height)
            > mneme_desktop::model::media::pages::MAX_PAGE_RENDER_PIXELS
    {
        return Err("The page raster does not match its bounded coordinate frame.".to_owned());
    }
    let rgba = decoded.into_rgba8().into_raw();
    Ok(Pixels {
        rgba,
        width,
        height,
        is_rendered: page.is_rendered,
    })
}

/// Show a current preview delivery on the page it was read for.
pub(super) fn loaded(
    state: &mut State,
    capture: mneme_core::SourcePin,
    page: u32,
    outcome: &Delivery<Result<Pixels, String>>,
) {
    let Some(shown) = state
        .pages
        .preview
        .as_mut()
        .filter(|shown| shown.capture == capture && shown.page == page)
    else {
        return;
    };
    let Some(outcome) = outcome.take() else {
        return;
    };
    shown.pixels = outcome.map(|pixels| {
        Some(Ready {
            handle: iced::widget::image::Handle::from_rgba(
                pixels.width,
                pixels.height,
                pixels.rgba,
            ),
            width: pixels.width,
            height: pixels.height,
            is_rendered: pixels.is_rendered,
        })
    });
}

#[cfg(test)]
mod tests {
    fn oriented_jpeg(orientation: u16) -> Vec<u8> {
        let mut rgb = Vec::with_capacity(32 * 16 * 3);
        for _y in 0..16 {
            for x in 0..32 {
                rgb.extend_from_slice(if x < 16 {
                    &[240, 20, 10]
                } else {
                    &[10, 20, 240]
                });
            }
        }
        let mut encoded = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 100)
            .encode(&rgb, 32, 16, image::ExtendedColorType::Rgb8)
            .expect("synthetic JPEG");
        let mut exif = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
        exif.extend_from_slice(&orientation.to_be_bytes());
        exif.extend_from_slice(&[0; 6]);
        let mut original = Vec::new();
        original.extend_from_slice(&encoded[..2]);
        original.extend_from_slice(&[0xff, 0xe1]);
        original.extend_from_slice(
            &u16::try_from(exif.len() + 2)
                .expect("EXIF length")
                .to_be_bytes(),
        );
        original.extend_from_slice(&exif);
        original.extend_from_slice(&encoded[2..]);
        original
    }

    #[test]
    fn original_display_applies_exif_even_when_orientation_preserves_dimensions() {
        for (orientation, width, height, is_blue_first) in [(3, 32, 16, true), (6, 16, 32, false)] {
            let pixels = super::decode(mneme_desktop::model::media::pages::PageImage {
                bytes: oriented_jpeg(orientation),
                width,
                height,
                is_rendered: false,
            })
            .expect("oriented original preview");
            assert_eq!((pixels.width, pixels.height), (width, height));
            let red = pixels.rgba[0];
            let blue = pixels.rgba[2];
            assert_eq!(
                blue > red,
                is_blue_first,
                "original-space colors for EXIF {orientation}"
            );
            assert!(
                !pixels.is_rendered,
                "decoding never turns an exact original into a PDF render"
            );
        }
    }
}
