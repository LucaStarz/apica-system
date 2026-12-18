use std::sync::{Arc, Mutex};
use std::time::Duration;
use apica_common::constants::enums::{ApicaAudioEffect, ApicaSoundGroup, ApicaWave};
use rodio::{ChannelCount, Player, Source};
use crate::host::types::{AudioCommand, AudioStatus};
use super::{AudioPlayer, sound_length};
use super::capture::{Captured, TAP_BATCH, Tapped};
use super::effects::{Effected, Panned, SharedEffect};
use super::music::{Mix, Music};
use super::tones::Tone;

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
