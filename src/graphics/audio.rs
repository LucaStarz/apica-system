//! Plays the `AudioCommand`s of the applications on the default output device.

use crate::host::types::{AudioCommand, AudioStatus};
use rodio::{Decoder, MixerDeviceSink, Player};
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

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
    /// Sounds being played by the current application.
    effects: Vec<Effect>,
    music: Option<Music>,
    master_volume: f32,
    suspended: Vec<Suspended>,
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
            effects: Vec::new(),
            music: None,
            master_volume: 1.0,
            suspended: Vec::new(),
        };
        (player, status)
    }

    /// Applies `commands`; returns the errors to report to the current application.
    pub fn apply(&mut self, commands: Vec<AudioCommand>) -> Vec<String> {
        let mut errors = Vec::new();
        // Finished sounds are dropped.
        self.effects.retain(|effect| !effect.player.empty());
        for command in commands {
            if let Err(err) = self.apply_one(command) {
                errors.push(err);
            }
        }
        errors
    }

    fn apply_one(&mut self, command: AudioCommand) -> Result<(), String> {
        match command {
            AudioCommand::LoadSound { id, data } => {
                self.sounds.insert(id, data);
            }
            AudioCommand::UnloadSound { id } => {
                self.sounds.remove(&id);
                self.pitches.remove(&id);
            }
            AudioCommand::PlaySound { id, volume } => {
                if let Some(player) = self.start(id, false, volume)? {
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
                self.music = self.start(id, looping, volume)?.map(|player| Music { player, volume });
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
    fn start(&self, id: u64, looping: bool, volume: f32) -> Result<Option<Player>, String> {
        let (Some(device), Some(data)) = (&self.device, self.sounds.get(&id)) else {
            return Ok(None);
        };
        let player = Player::connect_new(device.mixer());
        player.set_volume(volume * self.master_volume);
        let cursor = Cursor::new(data.clone());
        let error = |e: rodio::decoder::DecoderError| format!("Failed to play sound `{id}`: {e}");
        if looping {
            player.append(Decoder::new_looped(cursor).map_err(error)?);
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
            effects: Vec::new(),
            music: None,
            master_volume: 1.0,
            suspended: Vec::new(),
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
        assert!(audio.sounds.is_empty());
    }
}
