//! Plays the `AudioCommand`s of the applications on the default output device.

use crate::host::types::{AudioCommand, AudioStatus};
use apica_common::constants::enums::{ApicaAudioEffect, ApicaSoundGroup, ApicaWave};
use rodio::source::SeekError;
use rodio::{ChannelCount, Decoder, MixerDeviceSink, Player, Sample, SampleRate, Source};
use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Samples of the music kept for `APICA::GetMusicSpectrum`.
pub const SPECTRUM_SAMPLES: usize = 1024;
/// Samples per second of the tones (`APICA::PlayTone`).
const TONE_RATE: u32 = 44_100;

/// A sound being played by the current application.
struct Effect {
    /// The sound, `None` for a tone.
    id: Option<u64>,
    player: Player,
    /// Volume asked by the application (before the volumes of the sound, its group and the
    /// master volume).
    volume: f32,
}

/// Music of an application, with the volume asked by the application (before the
/// master volume).
struct Music {
    player: Player,
    volume: f32,
    fade: Option<Fade>,
}

/// Change of the volume of a music asked by `APICA::FadeMusic`.
#[derive(Debug, Clone, Copy)]
struct Fade {
    volume: f32,
    /// Seconds left.
    remaining: f32,
}

impl Music {
    /// Moves the fade on by `seconds`; whether the volume changed.
    fn advance(&mut self, seconds: f32) -> bool {
        let Some(fade) = &mut self.fade else {
            return false;
        };
        if seconds >= fade.remaining {
            self.volume = fade.volume;
            self.fade = None;
        } else {
            self.volume += (fade.volume - self.volume) * seconds / fade.remaining;
            fade.remaining -= seconds;
        }
        true
    }
}

/// A sound heard more on one side (`APICA::SetSoundPan`): two channels, the opposite one
/// being turned down. A mono sound goes to both, channels beyond the second are left out.
struct Panned<S> {
    input: S,
    left: f32,
    right: f32,
    /// Sample of the right channel following the last one of the left channel.
    pending: Option<Sample>,
}

impl<S: Source> Panned<S> {
    /// `pan` goes from -1 (left only) to 1 (right only).
    fn new(input: S, pan: f32) -> Self {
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
struct SharedEffect {
    /// Member of `APICA::AudioEffect`.
    kind: AtomicU64,
    /// Bits of an `f32` from 0 to 1.
    amount: AtomicU32,
}

impl SharedEffect {
    fn set(&self, effect: ApicaAudioEffect, amount: f32) {
        self.kind.store(effect as u64, Ordering::Relaxed);
        self.amount.store(amount.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn get(&self) -> (ApicaAudioEffect, f32) {
        let kind = ApicaAudioEffect::from_u64(self.kind.load(Ordering::Relaxed)).unwrap_or(ApicaAudioEffect::NoEffect);
        (kind, f32::from_bits(self.amount.load(Ordering::Relaxed)))
    }
}

/// Delays of the comb filters of the reverb, in frames at 44.1 kHz.
const REVERB_DELAYS: [usize; 4] = [1116, 1188, 1277, 1356];
/// Seconds between a sound and its echo.
const ECHO_SECONDS: f32 = 0.3;
/// Most channels whose low-pass filter is followed; the others share the last one.
const MAX_FILTERED_CHANNELS: usize = 8;

/// A source changed by the effect of `SharedEffect`.
struct Effected<S> {
    input: S,
    shared: Arc<SharedEffect>,
    /// Channel of the next sample.
    channel: usize,
    /// Last output of the low-pass filter of each channel.
    low_pass: [f32; MAX_FILTERED_CHANNELS],
    /// Delay lines (interleaved samples) of the echo and of the reverb, made for `layout`.
    echo: DelayLine,
    combs: Vec<DelayLine>,
    layout: (usize, u32),
}

/// Samples heard again later.
#[derive(Default)]
struct DelayLine {
    buffer: Vec<f32>,
    position: usize,
}

impl DelayLine {
    fn new(length: usize) -> Self {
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
    fn new(input: S, shared: Arc<SharedEffect>) -> Self {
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

/// The last samples of the music, mono, and their rate.
#[derive(Debug, Default)]
struct Captured {
    samples: VecDeque<f32>,
    rate: u32,
}

/// A source whose samples are copied, mono, for `APICA::GetMusicSpectrum`.
struct Tapped<S> {
    input: S,
    captured: Arc<Mutex<Captured>>,
    /// Frames not handed over yet, and the samples of the frame being read.
    pending: Vec<f32>,
    frame: (f32, usize),
}

/// Frames handed over at once, so that the lock is rarely taken.
const TAP_BATCH: usize = 256;

impl<S: Source> Tapped<S> {
    fn new(input: S, captured: Arc<Mutex<Captured>>) -> Self {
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

/// A wave played for some seconds (`APICA::PlayTone`), mono.
struct Tone {
    wave: ApicaWave,
    frequency: f32,
    /// Samples played, and samples to play.
    played: usize,
    length: usize,
    /// Generator of the noise.
    noise: u32,
}

impl Tone {
    fn new(frequency: f32, seconds: f32, wave: ApicaWave) -> Self {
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

/// Length in seconds of the sound file `data`, `None` when the file does not tell it;
/// `Err` when it cannot be played.
pub fn sound_length(data: &Arc<[u8]>) -> Result<Option<f64>, rodio::decoder::DecoderError> {
    let decoder = Decoder::builder()
        .with_data(Cursor::new(data.clone()))
        .with_byte_len(data.len() as u64)
        .with_seekable(true)
        .build()?;
    Ok(decoder.total_duration().map(|length| length.as_secs_f64()))
}

/// Audio of an application paused by `AudioCommand::SuspendApp`.
struct Suspended {
    music: Option<Music>,
    /// Whether its music was playing (it is paused while the application waits).
    music_playing: bool,
    master_volume: f32,
    mix: Mix,
}

/// Volumes and effect an application chose for its sounds.
#[derive(Debug, Clone, PartialEq)]
struct Mix {
    /// Volume of the sounds whose volume was set (`APICA::SetSoundVolume`).
    sound_volumes: HashMap<u64, f32>,
    /// Group of the sounds put in another group than `Effects`.
    groups: HashMap<u64, ApicaSoundGroup>,
    group_volumes: [f32; 3],
    effect: (ApicaAudioEffect, f32),
    /// Where the music goes back to and from (seconds), the end being zero for its end.
    music_loop: Option<(f32, f32)>,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            sound_volumes: HashMap::new(),
            groups: HashMap::new(),
            group_volumes: [1.0; 3],
            effect: (ApicaAudioEffect::NoEffect, 0.0),
            music_loop: None,
        }
    }
}

impl Mix {
    /// Volume of a play of the sound `id` at `volume`, before the master volume.
    fn volume_of(&self, id: Option<u64>, volume: f32) -> f32 {
        let Some(id) = id else {
            return volume * self.group_volumes[ApicaSoundGroup::Effects as usize];
        };
        let group = self.groups.get(&id).copied().unwrap_or(ApicaSoundGroup::Effects);
        volume * self.sound_volumes.get(&id).copied().unwrap_or(1.0) * self.group_volumes[group as usize]
    }

    fn music_volume(&self, volume: f32) -> f32 {
        volume * self.group_volumes[ApicaSoundGroup::Music as usize]
    }
}

pub struct AudioPlayer {
    /// `None` when no output device could be opened: the commands are then ignored.
    device: Option<MixerDeviceSink>,
    sounds: HashMap<u64, Arc<[u8]>>,
    /// Length in seconds of each sound, when it is known.
    lengths: HashMap<u64, f32>,
    /// Speed of the plays of each sound (`APICA::SetSoundPitch`), 1 when absent.
    pitches: HashMap<u64, f32>,
    /// Side the plays of each sound are heard on (`APICA::SetSoundPan`), 0 when absent.
    pans: HashMap<u64, f32>,
    /// Sounds being played by the current application.
    effects: Vec<Effect>,
    music: Option<Music>,
    /// Sound played as the music, and its length in seconds when it is known.
    music_sound: Option<(u64, Option<f32>)>,
    /// Musics fading out after a crossfade, stopped once silent.
    fading_out: Vec<Music>,
    master_volume: f32,
    mix: Mix,
    shared_effect: Arc<SharedEffect>,
    captured: Arc<Mutex<Captured>>,
    suspended: Vec<Suspended>,
    /// When `apply` was last called, to move the fades on.
    last_apply: Instant,
}

impl AudioPlayer {
    /// Opens the default output device; `Err` holds the reason there is no sound.
    pub fn new() -> (Self, Result<(), String>) {
        let device = rodio::DeviceSinkBuilder::open_default_sink().map(|mut device| {
            device.log_on_drop(false);
            device
        });
        let status = device.as_ref().map(|_| ()).map_err(|e| format!("No audio output: {e}"));
        (Self::with_device(device.ok()), status)
    }

    fn with_device(device: Option<MixerDeviceSink>) -> Self {
        Self {
            device,
            sounds: HashMap::new(),
            lengths: HashMap::new(),
            pitches: HashMap::new(),
            pans: HashMap::new(),
            effects: Vec::new(),
            music: None,
            music_sound: None,
            fading_out: Vec::new(),
            master_volume: 1.0,
            mix: Mix::default(),
            shared_effect: Arc::new(SharedEffect::default()),
            captured: Arc::new(Mutex::new(Captured::default())),
            suspended: Vec::new(),
            last_apply: Instant::now(),
        }
    }

    /// Applies `commands`; returns the errors to report to the current application.
    pub fn apply(&mut self, commands: Vec<AudioCommand>) -> Vec<String> {
        let mut errors = Vec::new();
        let now = Instant::now();
        self.advance(now.duration_since(self.last_apply).as_secs_f32());
        self.last_apply = now;
        // Finished sounds are dropped.
        self.effects.retain(|effect| !effect.player.empty());
        for command in commands {
            if let Err(err) = self.apply_one(command) {
                errors.push(err);
            }
        }
        errors
    }

    /// Moves the fades of the musics on by `seconds`, and the music back to the start of its
    /// loop.
    fn advance(&mut self, seconds: f32) {
        let master = self.master_volume;
        if let Some(music) = &mut self.music
            && music.advance(seconds)
        {
            music.player.set_volume(self.mix.music_volume(music.volume) * master);
        }
        self.fading_out.retain_mut(|music| {
            if music.advance(seconds) {
                music.player.set_volume(self.mix.music_volume(music.volume) * master);
            }
            let silent = music.fade.is_none() && music.volume <= 0.0;
            if silent {
                music.player.stop();
            }
            !silent && !music.player.empty()
        });
        if let (Some(music), Some((start, end))) = (&self.music, self.mix.music_loop) {
            let length = self.music_sound.and_then(|(_, length)| length);
            // Before the end of the file: the music would stop.
            let end = if end > 0.0 { Some(end) } else { length.map(|length| length - 0.05) };
            if let Some(end) = end
                && music.player.get_pos().as_secs_f32() >= end
            {
                let _ = music.player.try_seek(Duration::from_secs_f32(start.max(0.0)));
            }
        }
    }

    fn apply_one(&mut self, command: AudioCommand) -> Result<(), String> {
        match command {
            AudioCommand::LoadSound { id, data } => {
                if let Ok(Some(length)) = sound_length(&data) {
                    self.lengths.insert(id, length as f32);
                }
                self.sounds.insert(id, data);
            }
            AudioCommand::UnloadSound { id } => {
                self.sounds.remove(&id);
                self.lengths.remove(&id);
                self.pitches.remove(&id);
                self.pans.remove(&id);
                self.mix.sound_volumes.remove(&id);
                self.mix.groups.remove(&id);
            }
            AudioCommand::PlaySound { id, volume, pitch, pan } => {
                let pan = pan.unwrap_or_else(|| self.pans.get(&id).copied().unwrap_or(0.0));
                let level = self.mix.volume_of(Some(id), volume);
                if let Some(player) = self.start(id, false, level, pan, false)? {
                    player.set_speed(pitch.unwrap_or_else(|| self.pitches.get(&id).copied().unwrap_or(1.0)));
                    self.effects.push(Effect { id: Some(id), player, volume });
                }
            }
            AudioCommand::StopSound { id } => {
                self.effects.retain(|effect| {
                    if effect.id == Some(id) {
                        effect.player.stop();
                    }
                    effect.id != Some(id)
                });
            }
            AudioCommand::SetSoundPitch { id, pitch } => {
                self.pitches.insert(id, pitch);
            }
            AudioCommand::SetSoundPan { id, pan } => {
                self.pans.insert(id, pan);
            }
            AudioCommand::FadeMusic { volume, seconds } => {
                if let Some(music) = &mut self.music {
                    music.fade = Some(Fade { volume, remaining: seconds });
                }
                // A fade of no duration is over at once.
                self.advance(0.0);
            }
            AudioCommand::SeekMusic(seconds) => {
                if let Some(music) = &self.music {
                    // A position past the end stops a music that does not loop.
                    let _ = music.player.try_seek(Duration::from_secs_f32(seconds.max(0.0)));
                }
            }
            AudioCommand::PlayMusic { id, looping, volume } => {
                if let Some(music) = self.music.take() {
                    music.player.stop();
                }
                self.play_music(id, looping, volume, None)?;
            }
            AudioCommand::CrossfadeMusic { id, seconds, looping, volume } => {
                if let Some(mut music) = self.music.take() {
                    music.fade = Some(Fade { volume: 0.0, remaining: seconds });
                    self.fading_out.push(music);
                }
                self.play_music(id, looping, volume, Some(seconds))?;
                self.advance(0.0);
            }
            AudioCommand::StopMusic => {
                if let Some(music) = self.music.take() {
                    music.player.stop();
                }
                self.music_sound = None;
            }
            AudioCommand::PauseMusic => {
                if let Some(music) = &self.music {
                    music.player.pause();
                }
            }
            AudioCommand::ResumeMusic => {
                if let Some(music) = &self.music {
                    music.player.play();
                }
            }
            AudioCommand::SetMusicVolume(volume) => {
                if let Some(music) = &mut self.music {
                    music.volume = volume;
                    music.fade = None;
                }
                self.apply_volumes();
            }
            AudioCommand::SetMasterVolume(volume) => {
                self.master_volume = volume;
                self.apply_volumes();
            }
            AudioCommand::SetSoundVolume { id, volume } => {
                self.mix.sound_volumes.insert(id, volume);
                self.apply_volumes();
            }
            AudioCommand::SetSoundGroup { id, group } => {
                self.mix.groups.insert(id, group);
                self.apply_volumes();
            }
            AudioCommand::SetGroupVolume { group, volume } => {
                self.mix.group_volumes[group as usize] = volume;
                self.apply_volumes();
            }
            AudioCommand::SetMusicLoop { start, end } => {
                self.mix.music_loop = Some((start, end));
            }
            AudioCommand::PlayTone { frequency, seconds, wave, volume } => {
                if let Some(device) = &self.device {
                    let player = Player::connect_new(device.mixer());
                    player.set_volume(self.mix.volume_of(None, volume) * self.master_volume);
                    player.append(Effected::new(Tone::new(frequency, seconds, wave), self.shared_effect.clone()));
                    self.effects.push(Effect { id: None, player, volume });
                }
            }
            AudioCommand::SetAudioEffect { effect, amount } => {
                self.mix.effect = (effect, amount);
                self.shared_effect.set(effect, amount);
            }
            AudioCommand::SuspendApp => {
                self.stop_effects();
                for music in self.fading_out.drain(..) {
                    music.player.stop();
                }
                let music = self.music.take();
                let music_playing = music.as_ref().is_some_and(|m| !m.player.is_paused());
                if let Some(music) = &music {
                    music.player.pause();
                }
                let mix = std::mem::take(&mut self.mix);
                self.suspended.push(Suspended { music, music_playing, master_volume: self.master_volume, mix });
                self.master_volume = 1.0;
                self.shared_effect.set(ApicaAudioEffect::NoEffect, 0.0);
            }
            AudioCommand::ResumeApp => {
                self.stop_effects();
                if let Some(music) = self.music.take() {
                    music.player.stop();
                }
                for music in self.fading_out.drain(..) {
                    music.player.stop();
                }
                if let Some(state) = self.suspended.pop() {
                    self.master_volume = state.master_volume;
                    self.music = state.music;
                    self.mix = state.mix;
                    self.shared_effect.set(self.mix.effect.0, self.mix.effect.1);
                    self.apply_volumes();
                    if let Some(music) = &self.music
                        && state.music_playing
                    {
                        music.player.play();
                    }
                } else {
                    self.mix = Mix::default();
                    self.shared_effect.set(ApicaAudioEffect::NoEffect, 0.0);
                }
            }
        }
        Ok(())
    }

    /// Plays the sound `id` as the music, fading in over `fade_in` seconds when given.
    fn play_music(&mut self, id: u64, looping: bool, volume: f32, fade_in: Option<f32>) -> Result<(), String> {
        let start_volume = if fade_in.is_some() { 0.0 } else { volume };
        let level = self.mix.music_volume(start_volume);
        self.music = self.start(id, looping, level, 0.0, true)?.map(|player| Music {
            player,
            volume: start_volume,
            fade: fade_in.map(|seconds| Fade { volume, remaining: seconds }),
        });
        self.music_sound = Some((id, self.lengths.get(&id).copied()));
        if let Ok(mut captured) = self.captured.lock() {
            captured.samples.clear();
        }
        Ok(())
    }

    /// A player playing the sound `id` at `volume` (before the master volume); `None`
    /// without an output device or for a sound that is not loaded. `tapped`: its samples
    /// are kept for the spectrum.
    fn start(&self, id: u64, looping: bool, volume: f32, pan: f32, tapped: bool) -> Result<Option<Player>, String> {
        let (Some(device), Some(data)) = (&self.device, self.sounds.get(&id)) else {
            return Ok(None);
        };
        let player = Player::connect_new(device.mixer());
        player.set_volume(volume * self.master_volume);
        let cursor = Cursor::new(data.clone());
        let error = |e: rodio::decoder::DecoderError| format!("Failed to play sound `{id}`: {e}");
        let mut source: Box<dyn Source + Send> =
            if looping { Box::new(Decoder::new_looped(cursor).map_err(error)?) } else { Box::new(Decoder::new(cursor).map_err(error)?) };
        if pan != 0.0 {
            source = Box::new(Panned::new(source, pan));
        }
        let source = Effected::new(source, self.shared_effect.clone());
        if tapped {
            player.append(Tapped::new(source, self.captured.clone()));
        } else {
            player.append(source);
        }
        Ok(Some(player))
    }

    fn stop_effects(&mut self) {
        for effect in self.effects.drain(..) {
            effect.player.stop();
        }
    }

    /// Whether sounds reach an output device.
    pub fn has_output(&self) -> bool {
        self.device.is_some()
    }

    /// What the current application hears, after the last commands.
    pub fn status(&self) -> AudioStatus {
        let music = self.music.as_ref().filter(|m| !m.player.empty());
        let (music_samples, sample_rate) = match (music, self.captured.lock()) {
            (Some(_), Ok(captured)) => (captured.samples.iter().copied().collect(), captured.rate),
            _ => (Vec::new(), 0),
        };
        AudioStatus {
            has_music: music.is_some(),
            music_playing: music.is_some_and(|m| !m.player.is_paused()),
            music_position: music.map_or(0.0, |m| m.player.get_pos().as_secs_f64()),
            playing_sounds: self.effects.iter().filter(|e| !e.player.empty()).filter_map(|e| e.id).collect(),
            music_samples,
            sample_rate,
        }
    }

    fn apply_volumes(&self) {
        for effect in &self.effects {
            effect.player.set_volume(self.mix.volume_of(effect.id, effect.volume) * self.master_volume);
        }
        for music in self.music.iter().chain(&self.fading_out) {
            music.player.set_volume(self.mix.music_volume(music.volume) * self.master_volume);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player without output device: commands are accepted and ignored.
    fn silent() -> AudioPlayer {
        AudioPlayer::with_device(None)
    }

    #[test]
    fn commands_without_device() {
        let mut audio = silent();
        let data: Arc<[u8]> = crate::vm::builtins::tests::wav_bytes(80).into();
        let errors = audio.apply(vec![
            AudioCommand::LoadSound { id: 1, data },
            AudioCommand::PlaySound { id: 1, volume: 0.5, pitch: None, pan: None },
            AudioCommand::PlayMusic { id: 1, looping: true, volume: 1.0 },
            AudioCommand::SetSoundPitch { id: 1, pitch: 2.0 },
            AudioCommand::SetSoundPan { id: 1, pan: -1.0 },
            AudioCommand::FadeMusic { volume: 0.0, seconds: 2.0 },
            AudioCommand::StopSound { id: 1 },
            AudioCommand::SeekMusic(3.0),
            AudioCommand::SetMasterVolume(0.25),
            AudioCommand::SetSoundVolume { id: 1, volume: 0.5 },
            AudioCommand::SetSoundGroup { id: 1, group: ApicaSoundGroup::Voice },
            AudioCommand::SetGroupVolume { group: ApicaSoundGroup::Voice, volume: 0.5 },
            AudioCommand::CrossfadeMusic { id: 1, seconds: 1.0, looping: false, volume: 1.0 },
            AudioCommand::SetMusicLoop { start: 1.0, end: 2.0 },
            AudioCommand::PlayTone { frequency: 440.0, seconds: 0.5, wave: ApicaWave::Square, volume: 1.0 },
            AudioCommand::SetAudioEffect { effect: ApicaAudioEffect::Echo, amount: 0.5 },
            AudioCommand::SuspendApp,
        ]);
        assert!(errors.is_empty());
        assert_eq!(audio.pitches.get(&1), Some(&2.0));
        assert_eq!(audio.status(), AudioStatus::default(), "nothing plays without a device");
        assert!(audio.sounds.contains_key(&1));
        assert_eq!(audio.master_volume, 1.0, "the next application starts at full volume");
        assert_eq!(audio.mix, Mix::default(), "and with its own volumes");
        assert_eq!(audio.shared_effect.get().0, ApicaAudioEffect::NoEffect);
        audio.apply(vec![AudioCommand::SetMasterVolume(0.5), AudioCommand::ResumeApp]);
        assert_eq!(audio.master_volume, 0.25, "the resumed application gets its volume back");
        assert_eq!(audio.mix.volume_of(Some(1), 1.0), 0.25);
        assert_eq!(audio.shared_effect.get(), (ApicaAudioEffect::Echo, 0.5));
        audio.apply(vec![AudioCommand::UnloadSound { id: 1 }, AudioCommand::ResumeApp]);
        assert!(audio.sounds.is_empty() && audio.pitches.is_empty() && audio.pans.is_empty());
    }

    #[test]
    fn fades_of_the_music() {
        let mut audio = silent();
        audio.master_volume = 0.5;
        let play = |audio: &mut AudioPlayer, volume| {
            audio.music = Some(Music { player: Player::new().0, volume, fade: None });
        };
        let volume = |audio: &AudioPlayer| {
            let music = audio.music.as_ref().unwrap();
            (music.volume, music.player.volume())
        };
        play(&mut audio, 1.0);
        audio.apply_one(AudioCommand::FadeMusic { volume: 0.0, seconds: 2.0 }).unwrap();
        assert_eq!(volume(&audio).0, 1.0);
        audio.advance(0.5);
        assert_eq!(volume(&audio), (0.75, 0.375), "a quarter of the way, under the master volume");
        audio.advance(0.5);
        assert_eq!(volume(&audio), (0.5, 0.25));
        // The music of a paused application waits.
        audio.apply_one(AudioCommand::SuspendApp).unwrap();
        audio.advance(10.0);
        audio.apply_one(AudioCommand::ResumeApp).unwrap();
        assert_eq!(volume(&audio), (0.5, 0.25));
        audio.advance(10.0);
        assert_eq!(volume(&audio), (0.0, 0.0), "stops at the volume asked");
        assert!(audio.music.is_some(), "silent, not stopped");

        // A volume replaces the fade; a fade of no duration is immediate.
        audio.apply_one(AudioCommand::FadeMusic { volume: 1.0, seconds: 1.0 }).unwrap();
        audio.apply_one(AudioCommand::SetMusicVolume(0.2)).unwrap();
        audio.advance(5.0);
        assert_eq!(volume(&audio).0, 0.2);
        audio.apply_one(AudioCommand::FadeMusic { volume: 0.8, seconds: 0.0 }).unwrap();
        assert_eq!(volume(&audio).0, 0.8);
    }

    #[test]
    fn panned_sounds() {
        use rodio::buffer::SamplesBuffer;
        let panned = |channels: u16, samples: Vec<f32>, pan: f32| {
            let source = Panned::new(SamplesBuffer::new(ChannelCount::new(channels).unwrap(), rodio::nz!(8000), samples), pan);
            assert_eq!(source.channels().get(), 2);
            source.collect::<Vec<f32>>()
        };
        // Mono: on both sides, then on one.
        assert_eq!(panned(1, vec![0.5, -0.25], 0.0), [0.5, 0.5, -0.25, -0.25]);
        assert_eq!(panned(1, vec![0.5, -0.25], -1.0), [0.5, 0.0, -0.25, 0.0]);
        assert_eq!(panned(1, vec![0.5, 1.0], 0.5), [0.25, 0.5, 0.5, 1.0]);
        // Stereo: the other side is turned down.
        assert_eq!(panned(2, vec![0.5, 1.0, 0.25, 0.75], 1.0), [0.0, 1.0, 0.0, 0.75]);
        // More channels: the first two.
        assert_eq!(panned(4, vec![0.1, 0.2, 0.3, 0.4], 0.0), [0.1, 0.2]);
    }

    #[test]
    fn length_of_sounds() {
        // 8000 samples per second.
        let data: Arc<[u8]> = crate::vm::builtins::tests::wav_bytes(4000).into();
        assert_eq!(sound_length(&data).unwrap(), Some(0.5));
        assert!(sound_length(&Arc::from(&b"not a sound"[..])).is_err());
    }

    #[test]
    fn tones() {
        let tone = Tone::new(1000.0, 0.01, ApicaWave::Square);
        assert_eq!(tone.total_duration(), Some(Duration::from_secs_f32(441.0 / 44_100.0)));
        let samples: Vec<f32> = tone.collect();
        assert_eq!(samples.len(), 441);
        assert!(samples.iter().all(|s| (-1.0..=1.0).contains(s)));
        // Starts and stops in silence.
        assert_eq!(samples[0], 0.0);
        let noise: Vec<f32> = Tone::new(0.0, 0.01, ApicaWave::Noise).collect();
        assert!(noise.iter().any(|s| *s != 0.0));
    }

    #[test]
    fn effects_change_the_samples() {
        use rodio::buffer::SamplesBuffer;
        let shared = Arc::new(SharedEffect::default());
        let run = |effect, amount: f32| {
            shared.set(effect, amount);
            let mut samples = vec![1.0; 8];
            samples.extend(vec![0.0; 8000]);
            let source = Effected::new(SamplesBuffer::new(rodio::nz!(1), rodio::nz!(8000), samples), shared.clone());
            source.collect::<Vec<f32>>()
        };
        let plain = run(ApicaAudioEffect::NoEffect, 1.0);
        assert_eq!(&plain[..9], &[1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0]);
        // Muffled: the first samples are smaller.
        assert!(run(ApicaAudioEffect::LowPass, 1.0)[0] < 0.5);
        // Heard again 0.3 s later.
        let echo = run(ApicaAudioEffect::Echo, 1.0);
        assert!(echo[2400] > 0.5 && echo[1000] == 0.0);
        let reverb = run(ApicaAudioEffect::Reverb, 1.0);
        assert!(reverb[1000..].iter().any(|s| *s != 0.0));
    }

    #[test]
    fn music_is_captured_mono() {
        use rodio::buffer::SamplesBuffer;
        let captured = Arc::new(Mutex::new(Captured::default()));
        let samples: Vec<f32> = (0..2 * TAP_BATCH).flat_map(|_| [1.0, 0.0]).collect();
        let tapped = Tapped::new(SamplesBuffer::new(rodio::nz!(2), rodio::nz!(8000), samples), captured.clone());
        assert_eq!(tapped.count(), 4 * TAP_BATCH);
        let captured = captured.lock().unwrap();
        assert_eq!(captured.samples.len(), 2 * TAP_BATCH);
        assert!(captured.samples.iter().all(|s| *s == 0.5));
        assert_eq!(captured.rate, 8000);
    }
}
