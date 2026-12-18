//! Effects on the whole screen, drawn once the application has drawn its frame: the flashes
//! and fades (`APICA::FlashScreen`, `APICA::FadeScreen`) and the lights (`APICA::SetAmbientLight`,
//! `APICA::DrawLight`). The tint of every draw (`APICA::SetGlobalTint`) is kept here too.

use crate::host::types::{NO_TINT, Rgba};

/// Most lights drawn in a frame; the others are left out.
pub const MAX_LIGHTS: usize = 1024;

/// A colour over the screen, going from `from` to `to` in `duration` seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Overlay {
    from: Rgba,
    to: Rgba,
    elapsed: f64,
    duration: f64,
}

impl Overlay {
    fn color(&self) -> Rgba {
        if self.duration <= 0.0 || self.elapsed >= self.duration {
            return self.to;
        }
        mix(self.from, self.to, self.elapsed / self.duration)
    }
}

/// A light of the frame, on the screen (the camera applied): centre, radius, colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub color: Rgba,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScreenEffects {
    /// Multiplies the colour of every draw.
    pub global_tint: Rgba,
    overlay: Option<Overlay>,
    /// Light of the places no light reaches, `None` without lighting.
    pub ambient: Option<Rgba>,
    /// Lights drawn during the frame.
    pub lights: Vec<Light>,
}

impl Default for ScreenEffects {
    fn default() -> Self {
        Self { global_tint: NO_TINT, overlay: None, ambient: None, lights: Vec::new() }
    }
}

impl ScreenEffects {
    /// Covers the screen with `color`, which fades out over `duration` seconds.
    pub fn flash(&mut self, color: Rgba, duration: f64) {
        let to = (color.0, color.1, color.2, 0);
        self.overlay = Some(Overlay { from: color, to, elapsed: 0.0, duration });
    }

    /// Brings the colour over the screen to `color` in `duration` seconds, where it stays: a
    /// transparent colour fades back to the screen.
    pub fn fade(&mut self, color: Rgba, duration: f64) {
        let from = match &self.overlay {
            Some(overlay) => overlay.color(),
            // From nothing: the same colour, transparent.
            None => (color.0, color.1, color.2, 0),
        };
        self.overlay = Some(Overlay { from, to: color, elapsed: 0.0, duration });
    }

    pub fn advance(&mut self, delta_time: f64) {
        if let Some(overlay) = &mut self.overlay {
            overlay.elapsed += delta_time;
            if overlay.elapsed >= overlay.duration && overlay.to.3 == 0 {
                self.overlay = None;
            }
        }
    }

    /// The colour over the screen in this frame, `None` when nothing covers it.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn overlay_color(&self) -> Option<Rgba> {
        self.overlay.map(|overlay| overlay.color()).filter(|color| color.3 > 0)
    }

    pub fn add_light(&mut self, light: Light) {
        if self.lights.len() < MAX_LIGHTS {
            self.lights.push(light);
        }
    }
}

/// From `from` (`t = 0`) to `to` (`t = 1`).
pub fn mix(from: Rgba, to: Rgba, t: f64) -> Rgba {
    let channel = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round().clamp(0.0, 255.0) as u8;
    (channel(from.0, to.0), channel(from.1, to.1), channel(from.2, to.2), channel(from.3, to.3))
}

/// `color` multiplied by `tint`, channel by channel.
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub fn multiply(color: Rgba, tint: Rgba) -> Rgba {
    let channel = |a: u8, b: u8| ((u16::from(a) * u16::from(b) + 127) / 255) as u8;
    (channel(color.0, tint.0), channel(color.1, tint.1), channel(color.2, tint.2), channel(color.3, tint.3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flashes_fade_out() {
        let mut effects = ScreenEffects::default();
        effects.flash((255, 255, 255, 200), 1.0);
        assert_eq!(effects.overlay_color(), Some((255, 255, 255, 200)));
        effects.advance(0.5);
        assert_eq!(effects.overlay_color(), Some((255, 255, 255, 100)));
        effects.advance(0.5);
        assert_eq!(effects.overlay_color(), None);
    }

    #[test]
    fn fades_stay_then_come_back() {
        let mut effects = ScreenEffects::default();
        effects.fade((0, 0, 0, 255), 2.0);
        assert_eq!(effects.overlay_color(), None);
        effects.advance(1.0);
        assert_eq!(effects.overlay_color(), Some((0, 0, 0, 128)));
        effects.advance(5.0);
        assert_eq!(effects.overlay_color(), Some((0, 0, 0, 255)));
        effects.fade((0, 0, 0, 0), 1.0);
        effects.advance(0.5);
        assert_eq!(effects.overlay_color(), Some((0, 0, 0, 128)));
        effects.advance(0.5);
        assert_eq!(effects.overlay_color(), None);
    }

    #[test]
    fn tints() {
        assert_eq!(multiply((200, 100, 50, 255), NO_TINT), (200, 100, 50, 255));
        assert_eq!(multiply((200, 100, 50, 255), (128, 255, 0, 255)), (100, 100, 0, 255));
    }
}
