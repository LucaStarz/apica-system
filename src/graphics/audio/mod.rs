//! Plays the `AudioCommand`s of the applications on the default output device.

mod capture;
mod effects;
mod music;
mod tones;

use crate::host::types::{AudioCommand, AudioStatus};
use apica_common::constants::enums::ApicaAudioEffect;
use rodio::{Decoder, MixerDeviceSink, Player, Source};
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use capture::{Captured, Tapped};
use effects::{Effect, Effected, Panned, SharedEffect};
use music::{Fade, Mix, Music, Suspended};
use tones::Tone;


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
mod tests;
