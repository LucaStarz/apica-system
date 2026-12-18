//! What an application keeps of the features added in 0.14.0, put aside while it is paused and
//! given back when it resumes.

use crate::host::render::effects::ScreenEffects;
use crate::host::geometry::grid::SpatialGrid;
use crate::host::render::images::Picture;
use crate::host::storage::store::Store;
use crate::host::ui::Ui;
use crate::host::window::WindowPrefs;
use apica_common::constants::enums::{ApicaAudioEffect, ApicaSoundGroup};
use std::collections::HashMap;

/// Volumes and effects of the sounds of an application, from 0 to 1.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioPrefs {
    pub music_volume: f64,
    /// Volume of the sounds whose volume was set.
    pub sound_volumes: HashMap<u64, f64>,
    /// Group of the sounds put in another group than `Effects`.
    pub sound_groups: HashMap<u64, ApicaSoundGroup>,
    /// Volume of each group, by member of `APICA::SoundGroup`.
    pub group_volumes: [f64; 3],
    pub effect: (ApicaAudioEffect, f64),
}

impl Default for AudioPrefs {
    fn default() -> Self {
        Self {
            music_volume: 1.0,
            sound_volumes: HashMap::new(),
            sound_groups: HashMap::new(),
            group_volumes: [1.0; 3],
            effect: (ApicaAudioEffect::NoEffect, 0.0),
        }
    }
}

impl AudioPrefs {
    pub fn sound_volume(&self, sound: u64) -> f64 {
        self.sound_volumes.get(&sound).copied().unwrap_or(1.0)
    }

    pub fn group_volume(&self, group: ApicaSoundGroup) -> f64 {
        self.group_volumes[group as usize]
    }

    /// Forgets an unloaded sound.
    pub fn forget(&mut self, sound: u64) {
        self.sound_volumes.remove(&sound);
        self.sound_groups.remove(&sound);
    }
}

#[derive(Debug, Clone)]
pub struct AppExtras {
    pub window: WindowPrefs,
    pub effects: ScreenEffects,
    /// Spatial grids, by identifier.
    pub grids: HashMap<u64, SpatialGrid>,
    /// Images created by the application, by identifier (also a spritesheet of one frame).
    pub images: HashMap<u64, Picture>,
    pub ui: Ui,
    pub audio: AudioPrefs,
    /// Speed of the time of the application (`APICA::SetTimeScale`): 1 is unchanged.
    pub time_scale: f64,
    /// Smallest move of a gamepad axis taken into account, from 0 to 1.
    pub gamepad_deadzone: f64,
    /// Values saved by the application, read on first use.
    pub store: Option<Store>,
}

impl Default for AppExtras {
    fn default() -> Self {
        Self {
            window: WindowPrefs::default(),
            effects: ScreenEffects::default(),
            grids: HashMap::new(),
            images: HashMap::new(),
            ui: Ui::default(),
            audio: AudioPrefs::default(),
            time_scale: 1.0,
            gamepad_deadzone: 0.0,
            store: None,
        }
    }
}
