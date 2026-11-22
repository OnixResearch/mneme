//! Editable, versioned ink. Coordinates, capabilities and time are supplied
//! explicitly; storage, device input and recognition belong to the shell.

mod edit;
mod geometry;
#[cfg(test)]
mod tests;
mod validate;

pub use edit::{Change, Editor};
pub use geometry::{Bounds, Viewport};

pub const MAX_DOCUMENT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_PAGES: usize = 32;
pub const MAX_LAYERS: usize = 16;
pub const MAX_STROKES: usize = 4096;
pub const MAX_SAMPLES: usize = 4096;
pub const MAX_TOTAL_SAMPLES: usize = 32768;
pub const HISTORY_LIMIT: usize = 32;
const ID_BYTES: usize = 128;
const MAX_PAGE_UNITS: f64 = 8192.0;
const MAX_PEN_UNITS: f64 = 64.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    pub has_stylus: bool,
    pub has_pressure: bool,
    pub has_tilt: bool,
}

impl Capabilities {
    /// No device capability observed yet: finger or mouse input only.
    pub const UNOBSERVED: Self = Self {
        has_stylus: false,
        has_pressure: false,
        has_tilt: false,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Pen {
    Pen,
    Pencil,
    Highlighter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Input {
    Mouse,
    Finger,
    Stylus,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub point: Point,
    pub time_ms: u64,
    pub pressure: Option<f64>,
    pub tilt_x: Option<f64>,
    pub tilt_y: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    pub id: String,
    pub pen: Pen,
    pub input: Input,
    pub color: [u8; 4],
    pub width: f64,
    /// Translation of immutable sampled coordinates; moving does not re-time
    /// or resample a stroke and exact undo only saves its previous offset.
    pub offset: Point,
    pub samples: Vec<Sample>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub id: String,
    pub strokes: Vec<Stroke>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub id: String,
    pub frame: Frame,
    pub layers: Vec<Layer>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub version: u32,
    pub id: String,
    pub capabilities: Capabilities,
    pub pages: Vec<Page>,
}

impl Document {
    /// An empty draft with one page/layer. Admission still calls `validate`.
    pub fn new(id: String, capabilities: Capabilities) -> Self {
        Self {
            version: 1,
            id,
            capabilities,
            pages: vec![Page {
                id: "page-1".to_owned(),
                frame: Frame {
                    width: 1000.0,
                    height: 1400.0,
                },
                layers: vec![Layer {
                    id: "layer-1".to_owned(),
                    strokes: Vec::new(),
                }],
            }],
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        validate::document(self)
    }

    fn sample_count(&self) -> usize {
        self.pages
            .iter()
            .flat_map(|page| &page.layers)
            .flat_map(|layer| &layer.strokes)
            .map(|stroke| stroke.samples.len())
            .sum()
    }

    fn has_identity(&self, id: &str) -> bool {
        self.id == id
            || self.pages.iter().any(|page| {
                page.id == id
                    || page.layers.iter().any(|layer| {
                        layer.id == id || layer.strokes.iter().any(|stroke| stroke.id == id)
                    })
            })
    }
}
