//! The sounds and the music.

use std::fs;
use std::sync::Arc;
use crate::host::AudioHost;
use crate::host::storage::paths::is_safe_asset_path;
use crate::host::types::{AudioCommand, AudioStatus};
use super::HeadlessHost;

impl HeadlessHost {
    #[cfg(feature = "gui")]
    pub fn take_audio_commands(&mut self) -> Vec<AudioCommand> {
        std::mem::take(&mut self.audio_commands)
    }
}

impl AudioHost for HeadlessHost {
    fn load_sound(&mut self, path: &str) -> Result<u64, String> {
        if !is_safe_asset_path(path) {
            return Err(format!("Invalid or unsafe sound path `{path}`"));
        }
        let data: Arc<[u8]> = fs::read(self.current_app_dir.join(path))
            .map_err(|e| format!("Failed to read sound `{path}`: {e}"))?
            .into();
        #[cfg(feature = "gui")]
        let length = crate::graphics::audio::sound_length(&data)
            .map_err(|e| format!("Unsupported sound `{path}`: {e}"))?;
        // Without audio output, any file is accepted.
        #[cfg(not(feature = "gui"))]
        let length = None;
        let id = self.alloc_id();
        self.sounds.insert(id, length);
        self.audio_commands.push(AudioCommand::LoadSound { id, data });
        Ok(id)
    }

    fn unload_sound(&mut self, id: u64) {
        // Only the owner of a sound may unload it.
        if self.sounds.remove(&id).is_some() {
            self.extras.audio.forget(id);
            self.audio_status.playing_sounds.remove(&id);
            self.audio_commands.push(AudioCommand::UnloadSound { id });
        }
    }

    fn play_sound(&mut self, id: u64, volume: f64) -> bool {
        self.play_sound_with(id, volume, None, None)
    }

    fn play_music(&mut self, id: u64, looping: bool, volume: f64) -> bool {
        let Some(&length) = self.sounds.get(&id) else {
            return false;
        };
        self.music_length = length;
        self.extras.audio.music_volume = volume;
        self.audio_commands.push(AudioCommand::PlayMusic { id, looping, volume: volume as f32 });
        self.audio_status.has_music = true;
        self.audio_status.music_playing = true;
        self.audio_status.music_position = 0.0;
        true
    }

    fn stop_music(&mut self) {
        self.audio_status.has_music = false;
        self.audio_status.music_playing = false;
        self.audio_status.music_position = 0.0;
        self.audio_commands.push(AudioCommand::StopMusic);
    }

    fn pause_music(&mut self) {
        self.audio_status.music_playing = false;
        self.audio_commands.push(AudioCommand::PauseMusic);
    }

    fn resume_music(&mut self) {
        self.audio_status.music_playing = self.audio_status.has_music;
        self.audio_commands.push(AudioCommand::ResumeMusic);
    }

    fn set_music_volume(&mut self, volume: f64) {
        self.extras.audio.music_volume = volume;
        self.audio_commands.push(AudioCommand::SetMusicVolume(volume as f32));
    }

    fn set_master_volume(&mut self, volume: f64) {
        self.master_volume = volume;
        self.audio_commands.push(AudioCommand::SetMasterVolume(volume as f32));
    }

    fn get_master_volume(&self) -> f64 {
        self.master_volume
    }

    fn stop_sound(&mut self, id: u64) -> bool {
        if !self.sounds.contains_key(&id) {
            return false;
        }
        self.audio_status.playing_sounds.remove(&id);
        self.audio_commands.push(AudioCommand::StopSound { id });
        true
    }

    fn set_sound_pitch(&mut self, id: u64, pitch: f64) -> bool {
        if !self.sounds.contains_key(&id) {
            return false;
        }
        self.audio_commands.push(AudioCommand::SetSoundPitch { id, pitch: pitch as f32 });
        true
    }

    fn set_sound_pan(&mut self, id: u64, pan: f64) -> bool {
        if !self.sounds.contains_key(&id) {
            return false;
        }
        self.audio_commands.push(AudioCommand::SetSoundPan { id, pan: pan as f32 });
        true
    }

    fn fade_music(&mut self, volume: f64, seconds: f64) {
        self.extras.audio.music_volume = volume;
        self.audio_commands.push(AudioCommand::FadeMusic { volume: volume as f32, seconds: seconds as f32 });
    }

    fn music_length(&self) -> Option<f64> {
        self.music_length.filter(|_| self.audio_status.has_music)
    }

    fn seek_music(&mut self, seconds: f64) {
        if self.audio_status.has_music {
            self.audio_status.music_position = seconds;
        }
        self.audio_commands.push(AudioCommand::SeekMusic(seconds as f32));
    }

    fn audio_status(&self) -> &AudioStatus {
        &self.audio_status
    }

    fn push_audio_command(&mut self, command: AudioCommand) {
        self.audio_commands.push(command);
    }

    fn owns_sound(&self, id: u64) -> bool {
        self.sounds.contains_key(&id)
    }

    fn play_sound_with(&mut self, id: u64, volume: f64, pitch: Option<f64>, pan: Option<f64>) -> bool {
        if !self.sounds.contains_key(&id) {
            return false;
        }
        let (pitch, pan) = (pitch.map(|p| p as f32), pan.map(|p| p as f32));
        self.audio_commands.push(AudioCommand::PlaySound { id, volume: volume as f32, pitch, pan });
        self.audio_status.playing_sounds.insert(id);
        true
    }

    fn crossfade_music(&mut self, id: u64, seconds: f64, looping: bool) -> bool {
        let Some(&length) = self.sounds.get(&id) else {
            return false;
        };
        self.music_length = length;
        let volume = self.extras.audio.music_volume as f32;
        self.audio_commands.push(AudioCommand::CrossfadeMusic { id, seconds: seconds as f32, looping, volume });
        self.audio_status.has_music = true;
        self.audio_status.music_playing = true;
        self.audio_status.music_position = 0.0;
        true
    }
}
