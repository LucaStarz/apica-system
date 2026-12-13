//! Plays the `AudioCommand`s of the applications on the default output device.

use crate::host::types::{AudioCommand, AudioStatus};
use rodio::source::SeekError;
use rodio::{ChannelCount, Decoder, MixerDeviceSink, Player, Sample, SampleRate, Source};
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A sound being played by the current application.
struct Effect {
    id: u64,
    player: Player,
    /// Volume asked by the application (before the master volume).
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
}

pub struct AudioPlayer {
    /// `None` when no output device could be opened: the commands are then ignored.
    device: Option<MixerDeviceSink>,
    sounds: HashMap<u64, Arc<[u8]>>,
    /// Speed of the plays of each sound (`APICA::SetSoundPitch`), 1 when absent.
    pitches: HashMap<u64, f32>,
    /// Side the plays of each sound are heard on (`APICA::SetSoundPan`), 0 when absent.
    pans: HashMap<u64, f32>,
    /// Sounds being played by the current application.
    effects: Vec<Effect>,
    music: Option<Music>,
    master_volume: f32,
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
        let player = Self {
            device: device.ok(),
            sounds: HashMap::new(),
            pitches: HashMap::new(),
            pans: HashMap::new(),
            effects: Vec::new(),
            music: None,
            master_volume: 1.0,
            suspended: Vec::new(),
            last_apply: Instant::now(),
        };
        (player, status)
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

    /// Moves the fade of the current music on by `seconds`.
    fn advance(&mut self, seconds: f32) {
        if let Some(music) = &mut self.music
            && music.advance(seconds)
        {
            music.player.set_volume(music.volume * self.master_volume);
        }
    }

    fn apply_one(&mut self, command: AudioCommand) -> Result<(), String> {
        match command {
            AudioCommand::LoadSound { id, data } => {
                self.sounds.insert(id, data);
            }
            AudioCommand::UnloadSound { id } => {
                self.sounds.remove(&id);
                self.pitches.remove(&id);
                self.pans.remove(&id);
            }
            AudioCommand::PlaySound { id, volume } => {
                let pan = self.pans.get(&id).copied().unwrap_or(0.0);
                if let Some(player) = self.start(id, false, volume, pan)? {
                    player.set_speed(self.pitches.get(&id).copied().unwrap_or(1.0));
                    self.effects.push(Effect { id, player, volume });
                }
            }
            AudioCommand::StopSound { id } => {
                self.effects.retain(|effect| {
                    if effect.id == id {
                        effect.player.stop();
                    }
                    effect.id != id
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
                self.music = self.start(id, looping, volume, 0.0)?.map(|player| Music { player, volume, fade: None });
            }
            AudioCommand::StopMusic => {
                if let Some(music) = self.music.take() {
                    music.player.stop();
                }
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
                    music.player.set_volume(volume * self.master_volume);
                }
            }
            AudioCommand::SetMasterVolume(volume) => {
                self.master_volume = volume;
                self.apply_volumes();
            }
            AudioCommand::SuspendApp => {
                self.stop_effects();
                let music = self.music.take();
                let music_playing = music.as_ref().is_some_and(|m| !m.player.is_paused());
                if let Some(music) = &music {
                    music.player.pause();
                }
                self.suspended.push(Suspended { music, music_playing, master_volume: self.master_volume });
                self.master_volume = 1.0;
            }
            AudioCommand::ResumeApp => {
                self.stop_effects();
                if let Some(music) = self.music.take() {
                    music.player.stop();
                }
                if let Some(state) = self.suspended.pop() {
                    self.master_volume = state.master_volume;
                    self.music = state.music;
                    self.apply_volumes();
                    if let Some(music) = &self.music
                        && state.music_playing
                    {
                        music.player.play();
                    }
                }
            }
        }
        Ok(())
    }

    /// A player playing the sound `id`; `None` without an output device or for a
    /// sound that is not loaded.
    fn start(&self, id: u64, looping: bool, volume: f32, pan: f32) -> Result<Option<Player>, String> {
        let (Some(device), Some(data)) = (&self.device, self.sounds.get(&id)) else {
            return Ok(None);
        };
        let player = Player::connect_new(device.mixer());
        player.set_volume(volume * self.master_volume);
        let cursor = Cursor::new(data.clone());
        let error = |e: rodio::decoder::DecoderError| format!("Failed to play sound `{id}`: {e}");
        if looping {
            player.append(Decoder::new_looped(cursor).map_err(error)?);
        } else if pan != 0.0 {
            player.append(Panned::new(Decoder::new(cursor).map_err(error)?, pan));
        } else {
            player.append(Decoder::new(cursor).map_err(error)?);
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
        AudioStatus {
            has_music: music.is_some(),
            music_playing: music.is_some_and(|m| !m.player.is_paused()),
            music_position: music.map_or(0.0, |m| m.player.get_pos().as_secs_f64()),
            playing_sounds: self.effects.iter().filter(|e| !e.player.empty()).map(|e| e.id).collect(),
        }
    }

    fn apply_volumes(&self) {
        for effect in &self.effects {
            effect.player.set_volume(effect.volume * self.master_volume);
        }
        if let Some(music) = &self.music {
            music.player.set_volume(music.volume * self.master_volume);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player without output device: commands are accepted and ignored.
    fn silent() -> AudioPlayer {
        AudioPlayer {
            device: None,
            sounds: HashMap::new(),
            pitches: HashMap::new(),
            pans: HashMap::new(),
            effects: Vec::new(),
            music: None,
            master_volume: 1.0,
            suspended: Vec::new(),
            last_apply: Instant::now(),
        }
    }

    #[test]
    fn commands_without_device() {
        let mut audio = silent();
        let data: Arc<[u8]> = crate::vm::builtins::tests::wav_bytes(80).into();
        let errors = audio.apply(vec![
            AudioCommand::LoadSound { id: 1, data },
            AudioCommand::PlaySound { id: 1, volume: 0.5 },
            AudioCommand::PlayMusic { id: 1, looping: true, volume: 1.0 },
            AudioCommand::SetSoundPitch { id: 1, pitch: 2.0 },
            AudioCommand::SetSoundPan { id: 1, pan: -1.0 },
            AudioCommand::FadeMusic { volume: 0.0, seconds: 2.0 },
            AudioCommand::StopSound { id: 1 },
            AudioCommand::SeekMusic(3.0),
            AudioCommand::SetMasterVolume(0.25),
            AudioCommand::SuspendApp,
        ]);
        assert!(errors.is_empty());
        assert_eq!(audio.pitches.get(&1), Some(&2.0));
        assert_eq!(audio.status(), AudioStatus::default(), "nothing plays without a device");
        assert!(audio.sounds.contains_key(&1));
        assert_eq!(audio.master_volume, 1.0, "the next application starts at full volume");
        audio.apply(vec![AudioCommand::SetMasterVolume(0.5), AudioCommand::ResumeApp]);
        assert_eq!(audio.master_volume, 0.25, "the resumed application gets its volume back");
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
}
