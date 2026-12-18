//! Tones made without a file.

use std::time::Duration;
use apica_common::constants::enums::ApicaWave;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use rodio::source::SeekError;

/// Samples per second of the tones (`APICA::PlayTone`).
const TONE_RATE: u32 = 44_100;

/// A wave played for some seconds (`APICA::PlayTone`), mono.
pub(super) struct Tone {
    pub(super) wave: ApicaWave,
    pub(super) frequency: f32,
    /// Samples played, and samples to play.
    played: usize,
    pub(super) length: usize,
    /// Generator of the noise.
    pub(super) noise: u32,
}

impl Tone {
    pub(super) fn new(frequency: f32, seconds: f32, wave: ApicaWave) -> Self {
        let length = (seconds.max(0.0) * TONE_RATE as f32) as usize;
        Self { wave, frequency, played: 0, length, noise: 0x9E37_79B9 }
    }
}

/// Samples a tone takes to start and to stop, so that it does not click.
const TONE_EDGE: usize = 441;

impl Iterator for Tone {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.played >= self.length {
            return None;
        }
        let phase = (self.played as f32 * self.frequency / TONE_RATE as f32).fract();
        let value = match self.wave {
            ApicaWave::Sine => (phase * std::f32::consts::TAU).sin(),
            ApicaWave::Square => {
                if phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            ApicaWave::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            ApicaWave::Sawtooth => 2.0 * phase - 1.0,
            ApicaWave::Noise => {
                self.noise ^= self.noise << 13;
                self.noise ^= self.noise >> 17;
                self.noise ^= self.noise << 5;
                self.noise as f32 / u32::MAX as f32 * 2.0 - 1.0
            }
        };
        let edge = self.played.min(self.length - self.played).min(TONE_EDGE) as f32 / TONE_EDGE as f32;
        self.played += 1;
        Some(value * edge)
    }
}

impl Source for Tone {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.length - self.played)
    }

    fn channels(&self) -> ChannelCount {
        rodio::nz!(1)
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(TONE_RATE).expect("not zero")
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f32(self.length as f32 / TONE_RATE as f32))
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.played = ((position.as_secs_f32() * TONE_RATE as f32) as usize).min(self.length);
        Ok(())
    }
}
