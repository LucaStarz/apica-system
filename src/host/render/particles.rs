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
    /// Spritesheet and frame drawn in place of a disc, `None` for a disc.
    pub sprite: Option<(u64, u64)>,
    /// Radians per second the sprite turns by.
    pub spin: (f64, f64),
}

/// A particle as it is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnParticle {
    pub position: (f64, f64),
    /// Diameter.
    pub size: f64,
    pub color: Rgba,
    pub sprite: Option<(u64, u64)>,
    /// Radians.
    pub angle: f64,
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
    sprite: Option<(u64, u64)>,
    angle: f64,
    spin: f64,
}

/// Most emitters an application keeps.
pub const MAX_EMITTERS: usize = 256;

/// Emits particles each second, until it is stopped (`APICA::CreateEmitter`).
#[derive(Debug, Clone, Copy)]
pub struct Emitter {
    pub settings: ParticleSettings,
    pub position: (f64, f64),
    /// Particles per second.
    pub rate: f64,
    /// Part of a particle owed by the frames so far.
    owed: f64,
}

impl Emitter {
    pub fn new(settings: ParticleSettings, position: (f64, f64), rate: f64) -> Self {
        Self { settings, position, rate, owed: 0.0 }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Particles {
    alive: Vec<Particle>,
    /// Emitters by identifier.
    pub emitters: std::collections::BTreeMap<u64, Emitter>,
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
            let spin = between(settings.spin);
            self.alive.push(Particle {
                position: (x, y),
                velocity: (direction.cos() * speed, direction.sin() * speed),
                gravity: settings.gravity,
                age: 0.0,
                life: between(settings.life),
                size: settings.size,
                color: settings.color,
                sprite: settings.sprite,
                angle: 0.0,
                spin,
            });
        }
    }

    /// Moves the particles `seconds` later, the emitters emitting theirs first.
    pub fn advance(&mut self, seconds: f64) {
        let mut emitted = Vec::new();
        for emitter in self.emitters.values_mut() {
            emitter.owed += emitter.rate * seconds;
            let count = emitter.owed.floor();
            if count >= 1.0 {
                emitter.owed -= count;
                emitted.push((emitter.position, ParticleSettings { count: count as u64, ..emitter.settings }));
            }
        }
        for (position, settings) in emitted {
            self.emit(position, &settings);
        }
        self.alive.retain_mut(|particle| {
            particle.age += seconds;
            particle.angle += particle.spin * seconds;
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

    /// Each visible particle, the oldest emission first.
    pub fn drawn(&self) -> impl Iterator<Item = DrawnParticle> {
        self.alive.iter().filter_map(|particle| {
            let t = particle.age / particle.life;
            let mix = |(start, end): (f64, f64)| start + (end - start) * t;
            let channel = |start: u8, end: u8| mix((start.into(), end.into())).round() as u8;
            let (from, to) = particle.color;
            let color =
                (channel(from.0, to.0), channel(from.1, to.1), channel(from.2, to.2), channel(from.3, to.3));
            let size = mix(particle.size);
            (size > 0.0 && color.3 > 0).then_some(DrawnParticle {
                position: particle.position,
                size,
                color,
                sprite: particle.sprite,
                angle: particle.angle,
            })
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
        sprite: None,
        spin: (1.0, 1.0),
    };

    #[test]
    fn particles_move_fade_and_disappear() {
        let mut particles = Particles::default();
        particles.emit((5.0, 5.0), &SETTINGS);
        assert_eq!(particles.len(), 10);
        particles.advance(0.5);
        for DrawnParticle { position: (x, y), size, color, angle, .. } in particles.drawn() {
            assert!((x - 10.0).abs() < 1e-9 && (y - 30.0).abs() < 1e-9);
            assert!((2.0..=3.0).contains(&size) && color.3 < 255 && color.0 > color.2);
            assert!((angle - 0.5).abs() < 1e-9);
        }
        particles.advance(1.5);
        assert_eq!(particles.len(), 0);
    }

    #[test]
    fn emitters_emit_each_second() {
        let mut particles = Particles::default();
        let settings = ParticleSettings { life: (10.0, 10.0), ..SETTINGS };
        particles.emitters.insert(1, Emitter::new(settings, (0.0, 0.0), 30.0));
        for _ in 0..6 {
            particles.advance(0.05);
        }
        // 1.5 particles per frame.
        assert_eq!(particles.len(), 9);
        particles.emitters.clear();
        particles.advance(0.05);
        assert_eq!(particles.len(), 9);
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
