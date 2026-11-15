//! Which font faces the views request for a given set of registered faces.

fn face(
    weight: u16,
    slant: mneme_desktop::design::typeface::Slant,
) -> mneme_desktop::design::typeface::Face {
    mneme_desktop::design::typeface::Face {
        weight,
        slant,
        is_normal_width: true,
        is_monospaced: false,
        is_generic_sans: false,
    }
}

fn embedded() -> iced::Font {
    iced::Font::with_name(mneme_desktop::design::typeface::EMBEDDED_FAMILY)
}

#[test]
fn without_styled_faces_every_style_uses_the_embedded_face() {
    // Only the embedded regular face and an icon face are registered when a
    // host has no fonts. Neither belongs to the generic sans-serif family.
    let support = mneme_desktop::design::typeface::Support::from_faces([
        face(400, mneme_desktop::design::typeface::Slant::Upright),
        face(400, mneme_desktop::design::typeface::Slant::Upright),
    ]);
    assert_eq!(
        support,
        mneme_desktop::design::typeface::Support::EMBEDDED_ONLY
    );
    assert_eq!(support.body(), embedded());
    assert_eq!(support.bold(), embedded());
    assert_eq!(support.italic(), embedded());
    assert_eq!(support.monospace(), embedded());
}

#[test]
fn a_registered_styled_face_is_requested() {
    let support = mneme_desktop::design::typeface::Support::from_faces([
        mneme_desktop::design::typeface::Face {
            is_generic_sans: true,
            ..face(400, mneme_desktop::design::typeface::Slant::Upright)
        },
        face(700, mneme_desktop::design::typeface::Slant::Upright),
        face(400, mneme_desktop::design::typeface::Slant::Italic),
        mneme_desktop::design::typeface::Face {
            is_monospaced: true,
            ..face(500, mneme_desktop::design::typeface::Slant::Upright)
        },
    ]);
    assert_eq!(support.body(), iced::Font::DEFAULT);
    assert_eq!(support.bold().weight, iced::font::Weight::Bold);
    assert_eq!(support.italic().style, iced::font::Style::Italic);
    assert_eq!(support.monospace(), iced::Font::MONOSPACE);
}

#[test]
fn near_misses_do_not_count_as_a_styled_face() {
    // The renderer serves none of these for the request the views would make:
    // a semibold or bold-italic face is not an upright bold one, an oblique
    // face is not italic, a slanted monospaced face is not upright, and a
    // condensed face is never served.
    let support = mneme_desktop::design::typeface::Support::from_faces([
        face(600, mneme_desktop::design::typeface::Slant::Upright),
        face(700, mneme_desktop::design::typeface::Slant::Oblique),
        mneme_desktop::design::typeface::Face {
            is_monospaced: true,
            ..face(400, mneme_desktop::design::typeface::Slant::Oblique)
        },
        mneme_desktop::design::typeface::Face {
            is_normal_width: false,
            is_monospaced: true,
            is_generic_sans: true,
            ..face(700, mneme_desktop::design::typeface::Slant::Upright)
        },
        mneme_desktop::design::typeface::Face {
            is_normal_width: false,
            ..face(400, mneme_desktop::design::typeface::Slant::Italic)
        },
        mneme_desktop::design::typeface::Face {
            is_generic_sans: true,
            ..face(700, mneme_desktop::design::typeface::Slant::Italic)
        },
    ]);
    assert!(!support.has_body);
    assert!(!support.has_bold);
    assert!(!support.has_monospace);
    // The bold italic face is a true italic, which the renderer does serve.
    assert!(support.has_italic);
    assert_eq!(support.bold(), embedded());
    assert_eq!(support.monospace(), embedded());
}

#[test]
fn a_bold_face_without_a_generic_family_keeps_the_embedded_body() {
    let support = mneme_desktop::design::typeface::Support::from_faces([face(
        700,
        mneme_desktop::design::typeface::Slant::Upright,
    )]);
    assert_eq!(support.body(), embedded());
    assert_eq!(support.bold().weight, iced::font::Weight::Bold);
    assert_eq!(support.italic(), embedded());
}
