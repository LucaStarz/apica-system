//! The camera and the clipping rectangle.

/// View of the world set by `APICA::SetCamera`: a point of the world is drawn at
/// `world * zoom + offset` (logical pixels), `world` being turned by `-angle` first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub zoom: f64,
    pub offset: (f64, f64),
    /// Radians the camera is turned by, clockwise: the world turns the other way.
    pub angle: f64,
}

/// What the application asked of its camera, which the [`Camera`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CameraSetup {
    /// Point at the centre of the screen and zoom (`APICA::SetCamera`), `None` to draw
    /// on the screen (`APICA::ResetCamera`).
    pub view: Option<(f64, f64, f64)>,
    /// `APICA::SetCameraRotation`.
    pub angle: f64,
    /// Part of the world the camera stays in (x, y, width, height:
    /// `APICA::SetCameraBounds`); a zero width or height is no limit on its axis.
    pub bounds: [f64; 4],
}

impl CameraSetup {
    /// The camera on a `screen` of logical size.
    pub fn camera(self, screen: (u32, u32)) -> Camera {
        let Some((x, y, zoom)) = self.view else {
            return Camera::IDENTITY;
        };
        let (width, height) = (f64::from(screen.0) / zoom, f64::from(screen.1) / zoom);
        let (sin, cos) = (self.angle.sin().abs(), self.angle.cos().abs());
        // Half of the world the screen shows, its corners included when it is turned.
        let half = ((width * cos + height * sin) / 2.0, (width * sin + height * cos) / 2.0);
        let keep = |centre: f64, half: f64, start: f64, length: f64| {
            if length <= 0.0 {
                centre
            } else if length <= 2.0 * half {
                // Too small to fill the screen: centred.
                start + length / 2.0
            } else {
                centre.clamp(start + half, start + length - half)
            }
        };
        let [bounds_x, bounds_y, bounds_width, bounds_height] = self.bounds;
        let x = keep(x, half.0, bounds_x, bounds_width);
        let y = keep(y, half.1, bounds_y, bounds_height);
        Camera::centred_on(x, y, zoom, screen).turned(self.angle, (x, y))
    }
}

impl Camera {
    /// No camera: the world is the screen.
    pub const IDENTITY: Self = Self { zoom: 1.0, offset: (0.0, 0.0), angle: 0.0 };

    /// Camera showing the world point `(x, y)` at the centre of a `screen` of logical
    /// size, magnified `zoom` times.
    pub fn centred_on(x: f64, y: f64, zoom: f64, screen: (u32, u32)) -> Self {
        let centre = (f64::from(screen.0) / 2.0, f64::from(screen.1) / 2.0);
        Self { zoom, offset: (centre.0 - x * zoom, centre.1 - y * zoom), angle: 0.0 }
    }

    /// The camera turned by `angle` radians around the world point `pivot`, which stays
    /// where it is on the screen.
    fn turned(self, angle: f64, pivot: (f64, f64)) -> Self {
        let before = self.to_screen(pivot.0, pivot.1);
        let turned = Self { angle, ..self };
        let after = turned.to_screen(pivot.0, pivot.1);
        if angle == 0.0 { turned } else { turned.shifted((before.0 - after.0, before.1 - after.1)) }
    }

    pub fn to_screen(self, x: f64, y: f64) -> (f64, f64) {
        let (x, y) = if self.angle == 0.0 { (x, y) } else { rotated(x, y, -self.angle) };
        (x * self.zoom + self.offset.0, y * self.zoom + self.offset.1)
    }

    /// Where the box `[x, y, width, height]` of the world is drawn: its top-left corner
    /// and size once turned upright around its centre. It is drawn turned by `-angle`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn box_to_screen(self, [x, y, width, height]: [f64; 4]) -> [f32; 4] {
        let (drawn_width, drawn_height) = (width * self.zoom, height * self.zoom);
        let (left, top) = if self.angle == 0.0 {
            self.to_screen(x, y)
        } else {
            let (cx, cy) = self.to_screen(x + width / 2.0, y + height / 2.0);
            (cx - drawn_width / 2.0, cy - drawn_height / 2.0)
        };
        [left as f32, top as f32, drawn_width as f32, drawn_height as f32]
    }

    /// Smallest upright rectangle `(x, y, width, height)` around the corners of
    /// `[x, y, width, height]` moved by `to`: `to_screen` or `to_world`.
    pub fn bounding_box([x, y, width, height]: [f64; 4], to: impl Fn(f64, f64) -> (f64, f64)) -> [f64; 4] {
        let corners = [to(x, y), to(x + width, y), to(x, y + height), to(x + width, y + height)];
        let low = corners.iter().fold((f64::INFINITY, f64::INFINITY), |low, c| (low.0.min(c.0), low.1.min(c.1)));
        let high = corners.iter().fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |high, c| (high.0.max(c.0), high.1.max(c.1)));
        [low.0, low.1, high.0 - low.0, high.1 - low.1]
    }

    pub fn to_world(self, x: f64, y: f64) -> (f64, f64) {
        let (x, y) = ((x - self.offset.0) / self.zoom, (y - self.offset.1) / self.zoom);
        if self.angle == 0.0 { (x, y) } else { rotated(x, y, self.angle) }
    }

    /// The camera moved by `shift` logical pixels on the screen (`APICA::ShakeCamera`).
    pub fn shifted(self, shift: (f64, f64)) -> Self {
        Self { offset: (self.offset.0 + shift.0, self.offset.1 + shift.1), ..self }
    }
}

/// The point turned by `angle` radians around the origin, clockwise on the screen.
fn rotated(x: f64, y: f64, angle: f64) -> (f64, f64) {
    let (sin, cos) = angle.sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

/// Rectangle the draws are kept in (`APICA::BeginClip`), in logical pixels on the
/// screen or canvas (the camera already applied).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Clip {
    /// The part of `self` inside `other`, empty (no width or height) when there is none.
    pub fn intersect(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        Self {
            x,
            y,
            width: ((self.x + self.width).min(other.x + other.width) - x).max(0.0),
            height: ((self.y + self.height).min(other.y + other.height) - y).max(0.0),
        }
    }
}
