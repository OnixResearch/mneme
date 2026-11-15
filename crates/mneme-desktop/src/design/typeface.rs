//! Embedded font support used by Mneme shell views.
//!
//! The text renderer shapes plain Latin text with exactly one face. It draws
//! nothing when that face lacks the glyphs, and it stops the process when no
//! registered face has the requested slant. Only a regular Fira Sans face
//! ships with the application, so a view asks for a styled face only when the
//! font database has one and otherwise draws the text with the body face.
//! Text stays readable without system fonts; it loses its weight or slant.

/// Family of the regular face embedded in the application.
pub const EMBEDDED_FAMILY: &str = "Fira Sans";

/// OpenType weight class of a regular face.
const REGULAR_WEIGHT: u16 = 400;
/// OpenType weight class of a bold face.
const BOLD_WEIGHT: u16 = 700;

/// Slant of a registered face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slant {
    /// Neither italic nor oblique.
    Upright,
    /// A true italic.
    Italic,
    /// A sloped regular face, which the renderer does not serve as italic.
    Oblique,
}

/// The traits of one registered face that decide what the database can serve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Face {
    /// OpenType weight class.
    pub weight: u16,
    /// Slant of the face.
    pub slant: Slant,
    /// Whether the face has normal width; the renderer serves no other width.
    pub is_normal_width: bool,
    /// Whether every glyph has the same advance.
    pub is_monospaced: bool,
    /// Whether the face belongs to the family the generic sans-serif name
    /// resolves to.
    pub is_generic_sans: bool,
}

/// What the registered faces can serve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Support {
    /// A regular face of the generic sans-serif family.
    pub has_body: bool,
    /// An upright bold face.
    pub has_bold: bool,
    /// An italic face.
    pub has_italic: bool,
    /// An upright monospaced face.
    pub has_monospace: bool,
}

impl Support {
    /// Only the embedded regular face is usable.
    pub const EMBEDDED_ONLY: Self = Self {
        has_body: false,
        has_bold: false,
        has_italic: false,
        has_monospace: false,
    };

    /// Decide what the given registered faces can serve.
    ///
    /// The renderer requires the slant and width to match exactly. It takes a
    /// bold face only at the exact weight, and a monospaced face at any weight.
    pub fn from_faces(faces: impl IntoIterator<Item = Face>) -> Self {
        faces.into_iter().fold(Self::EMBEDDED_ONLY, Self::with_face)
    }

    /// Add what one registered face serves.
    fn with_face(self, face: Face) -> Self {
        if !face.is_normal_width {
            return self;
        }
        let is_upright = face.slant == Slant::Upright;
        let is_regular_sans = face.is_generic_sans && face.weight == REGULAR_WEIGHT;
        Self {
            has_body: self.has_body || (is_upright && is_regular_sans),
            has_bold: self.has_bold || (is_upright && face.weight == BOLD_WEIGHT),
            has_italic: self.has_italic || face.slant == Slant::Italic,
            has_monospace: self.has_monospace || (is_upright && face.is_monospaced),
        }
    }

    /// Read the faces registered with the renderer's font system.
    ///
    /// An unreadable font system counts as having no styled face.
    pub fn detect() -> Self {
        let Ok(mut fonts) = iced::advanced::graphics::text::font_system().write() else {
            return Self::EMBEDDED_ONLY;
        };
        let database = fonts.raw().db();
        let generic_sans = database
            .family_name(&iced::advanced::graphics::text::cosmic_text::fontdb::Family::SansSerif);
        Self::from_faces(
            database
                .faces()
                .map(|registered| traits(registered, generic_sans)),
        )
    }

    /// The face for body text.
    pub fn body(self) -> iced::Font {
        if self.has_body {
            iced::Font::DEFAULT
        } else {
            iced::Font::with_name(EMBEDDED_FAMILY)
        }
    }

    /// Bold text, or body text when no bold face is registered.
    pub fn bold(self) -> iced::Font {
        if self.has_bold {
            iced::Font {
                weight: iced::font::Weight::Bold,
                ..iced::Font::DEFAULT
            }
        } else {
            self.body()
        }
    }

    /// Italic text, or body text when no italic face is registered.
    pub fn italic(self) -> iced::Font {
        if self.has_italic {
            iced::Font {
                style: iced::font::Style::Italic,
                ..iced::Font::DEFAULT
            }
        } else {
            self.body()
        }
    }

    /// Monospaced text, or body text when no monospaced face is registered.
    pub fn monospace(self) -> iced::Font {
        if self.has_monospace {
            iced::Font::MONOSPACE
        } else {
            self.body()
        }
    }
}

/// The slant the renderer matches a registered face by.
fn slant_of(style: iced::advanced::graphics::text::cosmic_text::fontdb::Style) -> Slant {
    if style == iced::advanced::graphics::text::cosmic_text::fontdb::Style::Italic {
        Slant::Italic
    } else if style == iced::advanced::graphics::text::cosmic_text::fontdb::Style::Normal {
        Slant::Upright
    } else {
        Slant::Oblique
    }
}

/// The deciding traits of one face registered with the font database.
fn traits(
    registered: &iced::advanced::graphics::text::cosmic_text::fontdb::FaceInfo,
    generic_sans: &str,
) -> Face {
    Face {
        weight: registered.weight.0,
        slant: slant_of(registered.style),
        is_normal_width: registered.stretch
            == iced::advanced::graphics::text::cosmic_text::fontdb::Stretch::Normal,
        is_monospaced: registered.monospaced,
        is_generic_sans: registered
            .families
            .iter()
            .any(|(family, _)| family == generic_sans),
    }
}

/// What the renderer's font system can serve, read once per process.
pub fn support() -> Support {
    static DETECTED: std::sync::LazyLock<Support> = std::sync::LazyLock::new(Support::detect);
    *DETECTED
}
