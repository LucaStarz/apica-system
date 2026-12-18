//! The sounds and the music.

use crate::host::types::{AudioCommand, AudioStatus};

/// The sounds and the music.
pub trait AudioHost {
    /// Reads a sound file from the application directory; `Err` holds the reason it
    /// cannot be loaded.
    fn load_sound(&mut self, path: &str) -> Result<u64, String>;
    fn unload_sound(&mut self, id: u64);
    /// Plays a sound once at `volume` (0 to 1); `false` if the application does not
    /// own `id`.
    fn play_sound(&mut self, id: u64, volume: f64) -> bool;
    /// Plays a sound as the music (replacing the current one); `false` if the
    /// application does not own `id`.
    fn play_music(&mut self, id: u64, looping: bool, volume: f64) -> bool;
    fn stop_music(&mut self);
    fn pause_music(&mut self);
    fn resume_music(&mut self);
    fn set_music_volume(&mut self, volume: f64);
    fn set_master_volume(&mut self, volume: f64);
    fn get_master_volume(&self) -> f64;
    /// Stops every play of a sound; `false` if the application does not own `id`.
    fn stop_sound(&mut self, id: u64) -> bool;
    /// Speed of the next plays of a sound (1 unchanged); `false` if the application
    /// does not own `id`.
    fn set_sound_pitch(&mut self, id: u64, pitch: f64) -> bool;
    /// Where the next plays of a sound are heard (-1 on the left, 1 on the right);
    /// `false` if the application does not own `id`.
    fn set_sound_pan(&mut self, id: u64, pan: f64) -> bool;
    /// Brings the volume of the music to `volume` over `seconds`.
    fn fade_music(&mut self, volume: f64, seconds: f64);
    /// Length of the music in seconds, `None` without a music or when it is not known.
    fn music_length(&self) -> Option<f64>;
    /// Moves the music to `seconds` from its start.
    fn seek_music(&mut self, seconds: f64);
    fn audio_status(&self) -> &AudioStatus;
    fn push_audio_command(&mut self, command: AudioCommand);
    /// Whether the application owns the sound `id`.
    fn owns_sound(&self, id: u64) -> bool;
    /// Plays a sound once at `volume`, with this pitch and pan in place of its own when
    /// given; `false` if the application does not own `id`.
    fn play_sound_with(&mut self, id: u64, volume: f64, pitch: Option<f64>, pan: Option<f64>) -> bool;
    /// Plays a sound as the music, the current music fading out while it fades in over
    /// `seconds`; `false` if the application does not own `id`.
    fn crossfade_music(&mut self, id: u64, seconds: f64, looping: bool) -> bool;
}
