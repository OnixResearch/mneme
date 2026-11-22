//! Page geometry, without screen- or device-owned state.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Bounds {
    fn is_valid(self) -> bool {
        [
            self.x,
            self.y,
            self.width,
            self.height,
            self.x + self.width,
            self.y + self.height,
        ]
        .into_iter()
        .all(f64::is_finite)
            && self.width >= 0.0
            && self.height >= 0.0
    }

    pub fn contains(self, point: super::Point) -> bool {
        self.is_valid()
            && point.x.is_finite()
            && point.y.is_finite()
            && point.x >= self.x
            && point.y >= self.y
            && point.x <= self.x + self.width
            && point.y <= self.y + self.height
    }

    pub fn intersects(self, other: Bounds) -> bool {
        self.is_valid()
            && other.is_valid()
            && self.x <= other.x + other.width
            && other.x <= self.x + self.width
            && self.y <= other.y + other.height
            && other.y <= self.y + self.height
    }
}

impl super::Frame {
    pub fn contains(self, point: super::Point) -> bool {
        Bounds {
            x: 0.0,
            y: 0.0,
            width: self.width,
            height: self.height,
        }
        .contains(point)
    }
}

impl super::Stroke {
    /// Bounds of the original sampled path after its retained translation.
    /// Single-point strokes have zero-sized path bounds and remain hittable.
    pub fn bounds(&self) -> Option<Bounds> {
        let first = self.samples.first()?.point;
        let (mut low_x, mut high_x, mut low_y, mut high_y) = (first.x, first.x, first.y, first.y);
        for sample in &self.samples {
            if !sample.point.x.is_finite() || !sample.point.y.is_finite() {
                return None;
            }
            low_x = low_x.min(sample.point.x);
            high_x = high_x.max(sample.point.x);
            low_y = low_y.min(sample.point.y);
            high_y = high_y.max(sample.point.y);
        }
        let bounds = Bounds {
            x: low_x + self.offset.x,
            y: low_y + self.offset.y,
            width: high_x - low_x,
            height: high_y - low_y,
        };
        bounds.is_valid().then_some(bounds)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub scale: f64,
    pub origin: super::Point,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            scale: 1.0,
            origin: super::Point { x: 0.0, y: 0.0 },
        }
    }
}

impl Viewport {
    fn is_valid(self) -> bool {
        self.scale.is_finite()
            && (0.1..=8.0).contains(&self.scale)
            && self.origin.x.is_finite()
            && self.origin.y.is_finite()
    }

    /// Inverse of the drawing transform, after the canvas removes its own
    /// screen origin. An invalid viewport never invents a page coordinate.
    pub fn to_page(self, screen: super::Point) -> Option<super::Point> {
        if !self.is_valid() {
            return None;
        }
        let point = super::Point {
            x: (screen.x - self.origin.x) / self.scale,
            y: (screen.y - self.origin.y) / self.scale,
        };
        (point.x.is_finite() && point.y.is_finite()).then_some(point)
    }

    pub fn to_screen(self, page: super::Point) -> Option<super::Point> {
        if !self.is_valid() {
            return None;
        }
        let point = super::Point {
            x: page.x * self.scale + self.origin.x,
            y: page.y * self.scale + self.origin.y,
        };
        (point.x.is_finite() && point.y.is_finite()).then_some(point)
    }
}
