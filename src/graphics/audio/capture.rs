//! The last samples of the music, for its spectrum.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use rodio::source::SeekError;

/// Samples of the music kept for `APICA::GetMusicSpectrum`.
pub const SPECTRUM_SAMPLES: usize = 1024;

/// The last samples of the music, mono, and their rate.
#[derive(Debug, Default)]
pub(super) struct Captured {
    pub(super) samples: VecDeque<f32>,
    pub(super) rate: u32,
}

/// A source whose samples are copied, mono, for `APICA::GetMusicSpectrum`.
pub(super) struct Tapped<S> {
    pub(super) input: S,
    pub(super) captured: Arc<Mutex<Captured>>,
    /// Frames not handed over yet, and the samples of the frame being read.
    pub(super) pending: Vec<f32>,
    frame: (f32, usize),
}

/// Frames handed over at once, so that the lock is rarely taken.
pub(super) const TAP_BATCH: usize = 256;

impl<S: Source> Tapped<S> {
    pub(super) fn new(input: S, captured: Arc<Mutex<Captured>>) -> Self {
        Self { input, captured, pending: Vec::with_capacity(TAP_BATCH), frame: (0.0, 0) }
    }
}

impl<S: Source> Iterator for Tapped<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        let sample = self.input.next()?;
        let channels = usize::from(self.input.channels().get());
        self.frame.0 += sample;
        self.frame.1 += 1;
        if self.frame.1 >= channels {
            self.pending.push(self.frame.0 / channels as f32);
            self.frame = (0.0, 0);
        }
        if self.pending.len() >= TAP_BATCH
            && let Ok(mut captured) = self.captured.lock()
        {
            captured.rate = self.input.sample_rate().get();
            captured.samples.extend(self.pending.drain(..));
            let extra = captured.samples.len().saturating_sub(SPECTRUM_SAMPLES);
            captured.samples.drain(..extra);
        }
        Some(sample)
    }
}

impl<S: Source> Source for Tapped<S> {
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
