//! Particles of `APICA::EmitParticles`: they move on their own from one frame to the next,
//! until the end of their life.

use crate::host::random::Rng;
use crate::host::types::Rgba;

/// Most particles alive at once in an application; those emitted beyond are left out.
pub const MAX_PARTICLES: usize = 10_000;

/// What `APICA::ParticleConfig` describes. The pairs are the least and the most, or the start
/// and the end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleSettings {
    pub count: u64,
    /// Seconds.
    pub life: (f64, f64),
    /// Pixels per second.
    pub speed: (f64, f64),
    /// Middle direction in radians, and width of the cone around it.
    pub angle: f64,
    pub spread: f64,
    /// Pixels per second, each second.
    pub gravity: f64,
    /// Diameter, at the start and at the end of the life.
    pub size: (f64, f64),
    pub color: (Rgba, Rgba),
}

#[derive(Debug, Clone, Copy)]
struct Particle {
    position: (f64, f64),
    velocity: (f64, f64),
    gravity: f64,
    age: f64,
    life: f64,
    size: (f64, f64),
    color: (Rgba, Rgba),
}

#[derive(Debug, Clone, Default)]
pub struct Particles {
    alive: Vec<Particle>,
    /// Their own generator: effects do not change what `APICA::RandomInt` gives. Seeded by the
    /// first emission.
    rng: Option<Rng>,
}

impl Particles {
    pub fn emit(&mut self, (x, y): (f64, f64), settings: &ParticleSettings) {
        let rng = self.rng.get_or_insert_with(Rng::from_entropy);
        let mut between = |(min, max): (f64, f64)| min + (max - min) * rng.unit_f64();
        let room = MAX_PARTICLES - self.alive.len();
        let count = usize::try_from(settings.count).unwrap_or(usize::MAX).min(room);
        for _ in 0..count {
            let direction = settings.angle + between((-0.5, 0.5)) * settings.spread;
            let speed = between(settings.speed);
            self.alive.push(Particle {
                position: (x, y),
                velocity: (direction.cos() * speed, direction.sin() * speed),
                gravity: settings.gravity,
                age: 0.0,
                life: between(settings.life),
                size: settings.size,
                color: settings.color,
            });
        }
    }

    pub fn advance(&mut self, seconds: f64) {
        self.alive.retain_mut(|particle| {
            particle.age += seconds;
            particle.velocity.1 += particle.gravity * seconds;
            particle.position.0 += particle.velocity.0 * seconds;
            particle.position.1 += particle.velocity.1 * seconds;
            particle.age < particle.life
        });
    }

    pub fn clear(&mut self) {
        self.alive.clear();
    }

    pub fn len(&self) -> usize {
        self.alive.len()
    }

    /// Centre, diameter and colour of each visible particle, the oldest emission first.
    pub fn drawn(&self) -> impl Iterator<Item = ((f64, f64), f64, Rgba)> {
        self.alive.iter().filter_map(|particle| {
            let t = particle.age / particle.life;
            let mix = |(start, end): (f64, f64)| start + (end - start) * t;
            let channel = |start: u8, end: u8| mix((start.into(), end.into())).round() as u8;
            let (from, to) = particle.color;
            let color =
                (channel(from.0, to.0), channel(from.1, to.1), channel(from.2, to.2), channel(from.3, to.3));
            let size = mix(particle.size);
            (size > 0.0 && color.3 > 0).then_some((particle.position, size, color))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: ParticleSettings = ParticleSettings {
        count: 10,
        life: (1.0, 2.0),
        speed: (10.0, 10.0),
        angle: 0.0,
        spread: 0.0,
        gravity: 100.0,
        size: (4.0, 0.0),
        color: ((255, 0, 0, 255), (0, 0, 255, 0)),
    };

    #[test]
    fn particles_move_fade_and_disappear() {
        let mut particles = Particles::default();
        particles.emit((5.0, 5.0), &SETTINGS);
        assert_eq!(particles.len(), 10);
        particles.advance(0.5);
        for ((x, y), size, color) in particles.drawn() {
            assert!((x - 10.0).abs() < 1e-9 && (y - 30.0).abs() < 1e-9);
            assert!((2.0..=3.0).contains(&size) && color.3 < 255 && color.0 > color.2);
        }
        particles.advance(1.5);
        assert_eq!(particles.len(), 0);
    }

    #[test]
    fn the_number_of_particles_is_bounded() {
        let mut particles = Particles::default();
        particles.emit((0.0, 0.0), &ParticleSettings { count: u64::MAX, ..SETTINGS });
        particles.emit((0.0, 0.0), &SETTINGS);
        assert_eq!(particles.len(), MAX_PARTICLES);
        particles.clear();
        assert_eq!(particles.len(), 0);
    }
}
