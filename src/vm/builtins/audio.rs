//! The sounds and the music.

use apica_common::bytecodes::{BuiltinFunctionBytecode, TypeBytecode};
use apica_common::constants::errors;
use apica_common::constants::enums::{ApicaAudioEffect, ApicaSoundGroup, ApicaWave};
use apica_common::operations::builtins::functions::{
    arg, extract_f64, extract_str, extract_u64, float_value, uint_value, unit_arg,
};
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::Value;
use crate::host::{AudioCommand, Host};
use super::arguments::{
    bool_value, boolean, extract_bool, extract_volume, finite, invalid, length, list_of, member,
    null, positive, shape_lengths, uint,
};

/// The sounds and the music.
pub(super) fn sound_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

        B::LoadSound => {
            let path = extract_str(arg(args, 0, "LoadSound")?, "LoadSound")?;
            let id = host
                .load_sound(path)
                .map_err(|reason| Signal::error(errors::ARGUMENT_ERROR, format!("{reason} in `APICA::LoadSound`")))?;
            uint_value(id)
        }
        B::UnloadSound => {
            let id = extract_u64(arg(args, 0, "UnloadSound")?, "UnloadSound")?;
            host.unload_sound(id);
            Ok(Element::init(Value::Null))
        }
        B::PlaySound | B::PlayMusic => {
            let name = if bytecode == B::PlaySound { "PlaySound" } else { "PlayMusic" };
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let played = if bytecode == B::PlaySound {
                let volume = extract_volume(args, 1, name)?;
                host.play_sound(id, volume)
            } else {
                let looping = extract_bool(arg(args, 1, name)?, name)?;
                let volume = extract_volume(args, 2, name)?;
                host.play_music(id, looping, volume)
            };
            if !played {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Unknown sound `{id}` in `APICA::{name}`: load it with `APICA::LoadSound`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::StopMusic => {
            host.stop_music();
            Ok(Element::init(Value::Null))
        }
        B::PauseMusic => {
            host.pause_music();
            Ok(Element::init(Value::Null))
        }
        B::ResumeMusic => {
            host.resume_music();
            Ok(Element::init(Value::Null))
        }
        B::SetMusicVolume => {
            let volume = extract_volume(args, 0, "SetMusicVolume")?;
            host.set_music_volume(volume);
            Ok(Element::init(Value::Null))
        }
        B::SetMasterVolume => {
            let volume = extract_volume(args, 0, "SetMasterVolume")?;
            host.set_master_volume(volume);
            Ok(Element::init(Value::Null))
        }
        B::GetMasterVolume => float_value(host.get_master_volume()),

        B::StopSound | B::SetSoundPitch => {
            let name = if bytecode == B::StopSound { "StopSound" } else { "SetSoundPitch" };
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let known = if bytecode == B::StopSound {
                host.stop_sound(id)
            } else {
                let pitch = extract_f64(arg(args, 1, name)?, name)?;
                if !(pitch > 0.0 && pitch <= MAX_PITCH) {
                    return Err(Signal::error(
                        errors::ARGUMENT_ERROR,
                        format!("Invalid pitch `{pitch}` in `APICA::SetSoundPitch`: expected above 0, at most {MAX_PITCH}"),
                    ));
                }
                host.set_sound_pitch(id, pitch)
            };
            if !known {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Unknown sound `{id}` in `APICA::{name}`: load it with `APICA::LoadSound`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::IsSoundPlaying => {
            let id = extract_u64(arg(args, 0, "IsSoundPlaying")?, "IsSoundPlaying")?;
            bool_value(host.audio_status().playing_sounds.contains(&id))
        }
        B::IsMusicPlaying => bool_value(host.audio_status().music_playing),
        B::GetMusicPosition => float_value(host.audio_status().music_position),
        B::SeekMusic => {
            let [seconds] = shape_lengths(args, 0, 0, ["seconds"], "SeekMusic")?;
            if !seconds.is_finite() {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid seconds `{seconds}` in `APICA::SeekMusic`: expected a finite number"),
                ));
            }
            host.seek_music(seconds);
            Ok(Element::init(Value::Null))
        }

        B::SetSoundPan => {
            let name = "SetSoundPan";
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let pan = extract_f64(arg(args, 1, name)?, name)?;
            if !(-1.0..=1.0).contains(&pan) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid pan `{pan}` in `APICA::{name}`: expected -1 (left) to 1 (right)"),
                ));
            }
            if !host.set_sound_pan(id, pan) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Unknown sound `{id}` in `APICA::{name}`: load it with `APICA::LoadSound`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::FadeMusic => {
            let volume = extract_volume(args, 0, "FadeMusic")?;
            let seconds = extract_f64(arg(args, 1, "FadeMusic")?, "FadeMusic")?;
            if !(0.0..=MAX_FADE_SECONDS).contains(&seconds) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid seconds `{seconds}` in `APICA::FadeMusic`: expected 0 to {MAX_FADE_SECONDS}"),
                ));
            }
            host.fade_music(volume, seconds);
            Ok(Element::init(Value::Null))
        }
        B::GetMusicLength => Ok(Element::init(Value::Float(host.music_length()))),
        _ => unreachable!("routed by the caller"),
    }
}

/// Fastest speed of `APICA::SetSoundPitch`.
pub(crate) const MAX_PITCH: f64 = 16.0;

/// Longest fade of `APICA::FadeMusic`.
const MAX_FADE_SECONDS: f64 = 3600.0;

/// Most bands of `APICA::GetMusicSpectrum`.
const MAX_SPECTRUM_BANDS: u64 = 256;

/// Highest frequency of `APICA::PlayTone`, and its longest duration.
const MAX_TONE_FREQUENCY: f64 = 20_000.0;

const MAX_TONE_SECONDS: f64 = 60.0;

fn unknown_sound(id: u64, name: &str) -> Signal {
    Signal::error(errors::ARGUMENT_ERROR, format!("Unknown sound `{id}` in `APICA::{name}`: load it with `APICA::LoadSound`"))
}

/// Volumes, groups, effects, tones and the spectrum.
pub(super) fn mixing_functions(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {

        // Sound.
        B::GetMusicVolume => float_value(host.app_extras().audio.music_volume),
        B::GetSoundVolume => {
            let id = uint(args, 0, name)?;
            if !host.owns_sound(id) {
                return Err(unknown_sound(id, name));
            }
            float_value(host.app_extras().audio.sound_volume(id))
        }
        B::SetSoundVolume => {
            let id = uint(args, 0, name)?;
            let volume = unit_arg(args, 1, "volume", name)?;
            if !host.owns_sound(id) {
                return Err(unknown_sound(id, name));
            }
            host.app_extras_mut().audio.sound_volumes.insert(id, volume);
            host.push_audio_command(AudioCommand::SetSoundVolume { id, volume: volume as f32 });
            null()
        }
        B::SetSoundGroup => {
            let id = uint(args, 0, name)?;
            let group = member(args, 1, ApicaSoundGroup::from_u64, "SoundGroup", name)?;
            if !host.owns_sound(id) {
                return Err(unknown_sound(id, name));
            }
            host.app_extras_mut().audio.sound_groups.insert(id, group);
            host.push_audio_command(AudioCommand::SetSoundGroup { id, group });
            null()
        }
        B::SetGroupVolume => {
            let group = member(args, 0, ApicaSoundGroup::from_u64, "SoundGroup", name)?;
            let volume = unit_arg(args, 1, "volume", name)?;
            host.app_extras_mut().audio.group_volumes[group as usize] = volume;
            host.push_audio_command(AudioCommand::SetGroupVolume { group, volume: volume as f32 });
            null()
        }
        B::GetGroupVolume => {
            let group = member(args, 0, ApicaSoundGroup::from_u64, "SoundGroup", name)?;
            float_value(host.app_extras().audio.group_volume(group))
        }
        B::CrossfadeMusic => {
            let id = uint(args, 0, name)?;
            let seconds = length(args, 1, "duration", name)?;
            let looping = boolean(args, 2, name)?;
            if !host.crossfade_music(id, seconds, looping) {
                return Err(unknown_sound(id, name));
            }
            null()
        }
        B::PlaySoundAt => {
            let id = uint(args, 0, name)?;
            let (x, y) = (finite(args, 1, "x", name)?, finite(args, 2, "y", name)?);
            let range = positive(args, 3, "range", name)?;
            if !host.owns_sound(id) {
                return Err(unknown_sound(id, name));
            }
            // Heard from the centre of the screen.
            let (width, height) = host.get_renderer_size();
            let listener = host.get_camera().to_world(f64::from(width) / 2.0, f64::from(height) / 2.0);
            let distance = (x - listener.0).hypot(y - listener.1);
            if distance < range {
                let pan = ((x - listener.0) / range).clamp(-1.0, 1.0);
                host.play_sound_with(id, 1.0 - distance / range, None, Some(pan));
            }
            null()
        }
        B::PlaySoundRandomPitch => {
            let id = uint(args, 0, name)?;
            let (low, high) = (finite(args, 1, "lowest pitch", name)?, finite(args, 2, "highest pitch", name)?);
            if !(low > 0.0 && high <= MAX_PITCH) {
                return Err(invalid("pitch", format!("expected above 0, at most {MAX_PITCH}"), name));
            }
            if low > high {
                return Err(apica_common::operations::builtins::functions::min_greater_than_max(low, high, name));
            }
            let pitch = low + (high - low) * host.rng().unit_f64();
            if !host.play_sound_with(id, 1.0, Some(pitch), None) {
                return Err(unknown_sound(id, name));
            }
            null()
        }
        B::SetMusicLoop => {
            let (start, end) = (length(args, 0, "start", name)?, length(args, 1, "end", name)?);
            if end != 0.0 && end <= start {
                return Err(invalid("loop", format!("the end ({end}) must come after the start ({start}), or be 0 for the end of the music"), name));
            }
            host.push_audio_command(AudioCommand::SetMusicLoop { start: start as f32, end: end as f32 });
            null()
        }
        B::PlayTone => {
            let frequency = positive(args, 0, "frequency", name)?;
            let seconds = positive(args, 1, "duration", name)?;
            let wave = member(args, 2, ApicaWave::from_u64, "Wave", name)?;
            let volume = unit_arg(args, 3, "volume", name)?;
            if frequency > MAX_TONE_FREQUENCY || seconds > MAX_TONE_SECONDS {
                return Err(invalid("tone", format!("expected at most {MAX_TONE_FREQUENCY} Hz and {MAX_TONE_SECONDS} seconds"), name));
            }
            host.push_audio_command(AudioCommand::PlayTone { frequency: frequency as f32, seconds: seconds as f32, wave, volume: volume as f32 });
            null()
        }
        B::SetAudioEffect => {
            let effect = member(args, 0, ApicaAudioEffect::from_u64, "AudioEffect", name)?;
            let amount = unit_arg(args, 1, "amount", name)?;
            host.app_extras_mut().audio.effect = (effect, amount);
            host.push_audio_command(AudioCommand::SetAudioEffect { effect, amount: amount as f32 });
            null()
        }
        B::GetMusicSpectrum => {
            let bands = uint(args, 0, name)?;
            if !(1..=MAX_SPECTRUM_BANDS).contains(&bands) {
                return Err(invalid("bands", format!("expected 1 to {MAX_SPECTRUM_BANDS}"), name));
            }
            let levels = spectrum(&host.audio_status().music_samples, bands as usize);
            list_of(TypeBytecode::Float, levels.into_iter().map(|level| Value::Float(Some(level))).collect())
        }
        _ => unreachable!("routed by the caller"),
    }
}

/// Level of each of `bands` bands of frequencies of `samples` (mono), from the lowest, each band
/// twice as wide as the one before it. The levels go from 0 (silent) to about 1.
pub(super) fn spectrum(samples: &[f32], bands: usize) -> Vec<f64> {
    let count = samples.len();
    if count < 2 {
        return vec![0.0; bands];
    }
    // The magnitude of each frequency, a Hann window smoothing the ends.
    let bins = count / 2;
    let window = |i: usize| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (count - 1) as f64).cos();
    let windowed: Vec<f64> = samples.iter().enumerate().map(|(i, &s)| f64::from(s) * window(i)).collect();
    let magnitudes: Vec<f64> = (1..=bins)
        .map(|k| {
            let step = std::f64::consts::TAU * k as f64 / count as f64;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, &s) in windowed.iter().enumerate() {
                let (sin, cos) = (step * i as f64).sin_cos();
                re += s * cos;
                im -= s * sin;
            }
            re.hypot(im) * 4.0 / count as f64
        })
        .collect();
    // Bands from the first bin to the last, logarithmically.
    let edge = |band: usize| (bins as f64).powf(band as f64 / bands as f64);
    (0..bands)
        .map(|band| {
            let (from, to) = (edge(band) as usize, (edge(band + 1) as usize).max(edge(band) as usize + 1));
            let part = &magnitudes[from.min(bins - 1)..to.min(bins)];
            let peak = part.iter().copied().fold(0.0, f64::max);
            peak.min(1.0)
        })
        .collect()
}
