//! The music, its fades and what is kept of a paused application.

use std::collections::HashMap;
use apica_common::constants::enums::{ApicaAudioEffect, ApicaSoundGroup};
use rodio::Player;

/// Music of an application, with the volume asked by the application (before the
/// master volume).
pub(super) struct Music {
    pub(super) player: Player,
    pub(super) volume: f32,
    pub(super) fade: Option<Fade>,
}

/// Change of the volume of a music asked by `APICA::FadeMusic`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Fade {
    pub(super) volume: f32,
    /// Seconds left.
    pub(super) remaining: f32,
}

impl Music {
    /// Moves the fade on by `seconds`; whether the volume changed.
    pub(super) fn advance(&mut self, seconds: f32) -> bool {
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

/// Audio of an application paused by `AudioCommand::SuspendApp`.
pub(super) struct Suspended {
    pub(super) music: Option<Music>,
    /// Whether its music was playing (it is paused while the application waits).
    pub(super) music_playing: bool,
    pub(super) master_volume: f32,
    pub(super) mix: Mix,
}

/// Volumes and effect an application chose for its sounds.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Mix {
    /// Volume of the sounds whose volume was set (`APICA::SetSoundVolume`).
    pub(super) sound_volumes: HashMap<u64, f32>,
    /// Group of the sounds put in another group than `Effects`.
    pub(super) groups: HashMap<u64, ApicaSoundGroup>,
    pub(super) group_volumes: [f32; 3],
    pub(super) effect: (ApicaAudioEffect, f32),
    /// Where the music goes back to and from (seconds), the end being zero for its end.
    pub(super) music_loop: Option<(f32, f32)>,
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
    pub(super) fn volume_of(&self, id: Option<u64>, volume: f32) -> f32 {
        let Some(id) = id else {
            return volume * self.group_volumes[ApicaSoundGroup::Effects as usize];
        };
        let group = self.groups.get(&id).copied().unwrap_or(ApicaSoundGroup::Effects);
        volume * self.sound_volumes.get(&id).copied().unwrap_or(1.0) * self.group_volumes[group as usize]
    }

    pub(super) fn music_volume(&self, volume: f32) -> f32 {
        volume * self.group_volumes[ApicaSoundGroup::Music as usize]
    }
}
