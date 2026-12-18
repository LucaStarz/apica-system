//! Effects on the sounds: pan, low-pass, echo, reverb.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;
use apica_common::constants::enums::ApicaAudioEffect;
use rodio::{ChannelCount, Player, Sample, SampleRate, Source};
use rodio::source::SeekError;

/// A sound being played by the current application.
pub(super) struct Effect {
    /// The sound, `None` for a tone.
    pub(super) id: Option<u64>,
    pub(super) player: Player,
    /// Volume asked by the application (before the volumes of the sound, its group and the
    /// master volume).
    pub(super) volume: f32,
}

/// A sound heard more on one side (`APICA::SetSoundPan`): two channels, the opposite one
/// being turned down. A mono sound goes to both, channels beyond the second are left out.
pub(super) struct Panned<S> {
    pub(super) input: S,
    left: f32,
    right: f32,
    /// Sample of the right channel following the last one of the left channel.
    pub(super) pending: Option<Sample>,
}

impl<S: Source> Panned<S> {
    /// `pan` goes from -1 (left only) to 1 (right only).
    pub(super) fn new(input: S, pan: f32) -> Self {
        Self { input, left: (1.0 - pan).min(1.0), right: (1.0 + pan).min(1.0), pending: None }
    }
}

impl<S: Source> Iterator for Panned<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if let Some(right) = self.pending.take() {
            return Some(right);
        }
        let channels = self.input.channels().get();
        let left = self.input.next()?;
        let right = if channels > 1 { self.input.next().unwrap_or(0.0) } else { left };
        for _ in 2..channels {
            self.input.next();
        }
        self.pending = Some(right * self.right);
        Some(left * self.left)
    }
}

impl<S: Source> Source for Panned<S> {
    fn current_span_len(&self) -> Option<usize> {
        let channels = usize::from(self.input.channels().get());
        self.input.current_span_len().map(|samples| samples.div_ceil(channels) * 2)
    }

    fn channels(&self) -> ChannelCount {
        rodio::nz!(2)
    }

    fn sample_rate(&self) -> SampleRate {
        self.input.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.input.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.pending = None;
        self.input.try_seek(position)
    }
}

/// The effect on every sound (`APICA::SetAudioEffect`), shared with the sources being played
/// so that it changes them at once.
#[derive(Debug, Default)]
pub(super) struct SharedEffect {
    /// Member of `APICA::AudioEffect`.
    kind: AtomicU64,
    /// Bits of an `f32` from 0 to 1.
    pub(super) amount: AtomicU32,
}

impl SharedEffect {
    pub(super) fn set(&self, effect: ApicaAudioEffect, amount: f32) {
        self.kind.store(effect as u64, Ordering::Relaxed);
        self.amount.store(amount.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub(super) fn get(&self) -> (ApicaAudioEffect, f32) {
        let kind = ApicaAudioEffect::from_u64(self.kind.load(Ordering::Relaxed)).unwrap_or(ApicaAudioEffect::NoEffect);
        (kind, f32::from_bits(self.amount.load(Ordering::Relaxed)))
    }
}

/// Delays of the comb filters of the reverb, in frames at 44.1 kHz.
const REVERB_DELAYS: [usize; 4] = [1116, 1188, 1277, 1356];
/// Seconds between a sound and its echo.
const ECHO_SECONDS: f32 = 0.3;
/// Most channels whose low-pass filter is followed; the others share the last one.
pub(super) const MAX_FILTERED_CHANNELS: usize = 8;

/// A source changed by the effect of `SharedEffect`.
pub(super) struct Effected<S> {
    pub(super) input: S,
    pub(super) shared: Arc<SharedEffect>,
    /// Channel of the next sample.
    channel: usize,
    /// Last output of the low-pass filter of each channel.
    low_pass: [f32; MAX_FILTERED_CHANNELS],
    /// Delay lines (interleaved samples) of the echo and of the reverb, made for `layout`.
    pub(super) echo: DelayLine,
    combs: Vec<DelayLine>,
    layout: (usize, u32),
}

/// Samples heard again later.
#[derive(Default)]
pub(super) struct DelayLine {
    pub(super) buffer: Vec<f32>,
    pub(super) position: usize,
}

impl DelayLine {
    pub(super) fn new(length: usize) -> Self {
        Self { buffer: vec![0.0; length.max(1)], position: 0 }
    }

    /// The sample written `length` samples ago, replaced by `write(that sample)`.
    fn step(&mut self, write: impl FnOnce(f32) -> f32) -> f32 {
        let delayed = self.buffer[self.position];
        self.buffer[self.position] = write(delayed);
        self.position = (self.position + 1) % self.buffer.len();
        delayed
    }
}

impl<S: Source> Effected<S> {
    pub(super) fn new(input: S, shared: Arc<SharedEffect>) -> Self {
        Self {
            input,
            shared,
            channel: 0,
            low_pass: [0.0; MAX_FILTERED_CHANNELS],
            echo: DelayLine::default(),
            combs: Vec::new(),
            layout: (0, 0),
        }
    }

    /// Makes the delay lines fit the channels and the rate of the input.
    fn fit_layout(&mut self) {
        let layout = (usize::from(self.input.channels().get()), self.input.sample_rate().get());
        if layout == self.layout {
            return;
        }
        let (channels, rate) = layout;
        self.layout = layout;
        self.channel = 0;
        self.echo = DelayLine::new((ECHO_SECONDS * rate as f32) as usize * channels);
        self.combs = REVERB_DELAYS.iter().map(|&frames| DelayLine::new(frames * rate as usize / 44_100 * channels)).collect();
    }

    fn process(&mut self, sample: f32, effect: ApicaAudioEffect, amount: f32) -> f32 {
        let channel = self.channel.min(MAX_FILTERED_CHANNELS - 1);
        self.channel = (self.channel + 1) % self.layout.0.max(1);
        let output = match effect {
            ApicaAudioEffect::NoEffect => sample,
            ApicaAudioEffect::LowPass => {
                // From 20 kHz (nothing muffled) down to 300 Hz.
                let cutoff = 300.0 * (20_000.0f32 / 300.0).powf(1.0 - amount);
                let alpha = 1.0 - (-std::f32::consts::TAU * cutoff / self.layout.1.max(1) as f32).exp();
                let state = &mut self.low_pass[channel];
                *state += alpha * (sample - *state);
                *state
            }
            ApicaAudioEffect::Echo => {
                let gain = 0.6 * amount;
                let delayed = self.echo.step(|delayed| sample + gain * delayed);
                sample + gain * delayed
            }
            ApicaAudioEffect::Reverb => {
                let feedback = 0.7 + 0.15 * amount;
                let wet: f32 = self.combs.iter_mut().map(|comb| comb.step(|delayed| sample + feedback * delayed)).sum();
                sample * (1.0 - 0.5 * amount) + wet * 0.25 * amount * (1.0 - feedback)
            }
        };
        output.clamp(-1.0, 1.0)
    }
}

impl<S: Source> Iterator for Effected<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        self.fit_layout();
        let sample = self.input.next()?;
        let (effect, amount) = self.shared.get();
        Some(self.process(sample, effect, amount))
    }
}

impl<S: Source> Source for Effected<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.input.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.input.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.input.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.input.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.input.try_seek(position)
    }
}
