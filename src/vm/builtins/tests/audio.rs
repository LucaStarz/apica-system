//! Sounds and music.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::results::Element;
use apica_common::values::Value;
use crate::host::{AudioHost, HeadlessHost};
use crate::host::types::AudioCommand;
use crate::vm::builtins::rights::VmRights;
use super::{app_dir_with, call, error_name, f, float, int, run, s, u, wav_bytes};
use super::super::eval_builtin_function;
use super::super::audio::spectrum;

#[test]
fn sound_pan_music_fade_and_length() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    host.current_app_dir = app_dir_with(&[]);
    std::fs::write(host.current_app_dir.join("a.wav"), wav_bytes(12_000)).unwrap();
    let Value::UnsignedInteger(Some(id)) = run(&mut host, B::LoadSound, &[s("a.wav")]) else {
        panic!("expected a sound");
    };
    host.audio_commands.clear();
    run(&mut host, B::SetSoundPan, &[u(id), f(-0.5)]);
    run(&mut host, B::FadeMusic, &[f(0.25), f(2.0)]);
    assert_eq!(
        host.audio_commands,
        [AudioCommand::SetSoundPan { id, pan: -0.5 }, AudioCommand::FadeMusic { volume: 0.25, seconds: 2.0 }]
    );
    for (bytecode, args) in [
        (B::SetSoundPan, [u(id), f(1.5)]),
        (B::SetSoundPan, [u(id), f(f64::NAN)]),
        (B::SetSoundPan, [u(id + 1), f(0.0)]),
        (B::FadeMusic, [f(1.5), f(1.0)]),
        (B::FadeMusic, [f(1.0), f(-1.0)]),
        (B::FadeMusic, [f(1.0), f(f64::INFINITY)]),
    ] {
        assert_eq!(error_name(call(&mut host, bytecode, &args)), errors::ARGUMENT_ERROR, "{args:?}");
    }

    // The length is known with audio support only, and while there is a music.
    let expected = if cfg!(feature = "gui") { Some(1.5) } else { None };
    let length = |host: &mut HeadlessHost| match run(host, B::GetMusicLength, &[]) {
        Value::Float(length) => length,
        other => panic!("{other:?}"),
    };
    assert_eq!(length(&mut host), None);
    run(&mut host, B::PlayMusic, &[u(id), Element::init(Value::Boolean(Some(false))), f(1.0)]);
    assert_eq!(length(&mut host), expected);
    let status = host.audio_status.clone();
    let state = host.take_app_state();
    assert_eq!(length(&mut host), None);
    host.restore_app_state(state);
    host.audio_status = status;
    assert_eq!(length(&mut host), expected, "a resumed application gets its music back");
    run(&mut host, B::StopMusic, &[]);
    assert_eq!(length(&mut host), None);
}

#[test]
fn sound_status_and_colour_channels() {
    use BuiltinFunctionBytecode as B;
    let dir = app_dir_with(&[]);
    std::fs::write(dir.join("jump.wav"), wav_bytes(800)).unwrap();
    let mut host = HeadlessHost::new();
    host.current_app_dir = dir.clone();
    let sound = call(&mut host, B::LoadSound, &[s("jump.wav")]).unwrap();
    call(&mut host, B::PlaySound, &[sound.clone(), f(1.0)]).unwrap();
    assert_eq!(call(&mut host, B::IsSoundPlaying, std::slice::from_ref(&sound)).unwrap().value, Value::Boolean(Some(true)));
    call(&mut host, B::SetSoundPitch, &[sound.clone(), f(1.5)]).unwrap();
    call(&mut host, B::StopSound, std::slice::from_ref(&sound)).unwrap();
    assert_eq!(call(&mut host, B::IsSoundPlaying, std::slice::from_ref(&sound)).unwrap().value, Value::Boolean(Some(false)));
    assert_eq!(error_name(call(&mut host, B::SetSoundPitch, &[sound.clone(), f(0.0)])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(&mut host, B::StopSound, &[u(999)])), errors::ARGUMENT_ERROR);

    assert_eq!(call(&mut host, B::IsMusicPlaying, &[]).unwrap().value, Value::Boolean(Some(false)));
    call(&mut host, B::PlayMusic, &[sound.clone(), Element::init(Value::Boolean(Some(true))), f(1.0)]).unwrap();
    call(&mut host, B::SeekMusic, &[f(2.5)]).unwrap();
    assert_eq!(call(&mut host, B::IsMusicPlaying, &[]).unwrap().value, Value::Boolean(Some(true)));
    assert_eq!(call(&mut host, B::GetMusicPosition, &[]).unwrap().value, Value::Float(Some(2.5)));
    call(&mut host, B::PauseMusic, &[]).unwrap();
    assert_eq!(call(&mut host, B::IsMusicPlaying, &[]).unwrap().value, Value::Boolean(Some(false)));
    call(&mut host, B::ResumeMusic, &[]).unwrap();
    assert_eq!(call(&mut host, B::IsMusicPlaying, &[]).unwrap().value, Value::Boolean(Some(true)));
    assert_eq!(error_name(call(&mut host, B::SeekMusic, &[f(-1.0)])), errors::ARGUMENT_ERROR);
    assert!(host.audio_commands.contains(&crate::host::types::AudioCommand::SeekMusic(2.5)));
    std::fs::remove_dir_all(dir).unwrap();

    let color = u(0x80FF_8000);
    let channel = |host: &mut HeadlessHost, b| call(host, b, std::slice::from_ref(&color)).unwrap().value;
    assert_eq!(channel(&mut host, B::GetColorRed), Value::UnsignedInteger(Some(0xFF)));
    assert_eq!(channel(&mut host, B::GetColorGreen), Value::UnsignedInteger(Some(0x80)));
    assert_eq!(channel(&mut host, B::GetColorBlue), Value::UnsignedInteger(Some(0)));
    assert_eq!(channel(&mut host, B::GetColorAlpha), Value::UnsignedInteger(Some(0x80)));
    assert_eq!(call(&mut host, B::InvertColor, std::slice::from_ref(&color)).unwrap().value, Value::UnsignedInteger(Some(0x8000_7FFF)));
    assert_eq!(call(&mut host, B::LightenColor, &[u(0xFF00_0000), f(0.5)]).unwrap().value, Value::UnsignedInteger(Some(0xFF80_8080)));
    assert_eq!(call(&mut host, B::DarkenColor, &[u(0xFFFF_FFFF), f(1.0)]).unwrap().value, Value::UnsignedInteger(Some(0xFF00_0000)));
    assert_eq!(error_name(call(&mut host, B::DarkenColor, &[color, f(2.0)])), errors::ARGUMENT_ERROR);
}

#[test]
fn sounds_and_music() {
    use crate::host::types::AudioCommand as A;
    use BuiltinFunctionBytecode as B;
    let dir = app_dir_with(&[("broken.wav", "not a sound")]);
    std::fs::write(dir.join("jump.wav"), wav_bytes(800)).unwrap();
    let mut host = HeadlessHost::new();
    host.current_app_dir = dir.clone();
    let call = |host: &mut HeadlessHost, bytecode, args: &[Element]| {
        eval_builtin_function(bytecode, args, VmRights::App, host)
    };

    let Value::UnsignedInteger(Some(jump)) = call(&mut host, B::LoadSound, &[s("jump.wav")]).unwrap().value else {
        panic!("a sound id");
    };
    assert!(matches!(host.audio_commands.last(), Some(A::LoadSound { id, data }) if *id == jump && data.len() == 44 + 1600));
    // Without audio output (no `gui` feature), the content of the file is not checked.
    let refused: &[&str] = if cfg!(feature = "gui") {
        &["missing.wav", "../jump.wav", "broken.wav"]
    } else {
        &["missing.wav", "../jump.wav"]
    };
    for path in refused {
        assert_eq!(error_name(call(&mut host, B::LoadSound, &[s(path)])), errors::ARGUMENT_ERROR, "{path}");
    }

    host.audio_commands.clear();
    call(&mut host, B::PlaySound, &[u(jump), float(0.5)]).unwrap();
    call(&mut host, B::PlayMusic, &[u(jump), Element::init(Value::Boolean(Some(true))), u(1)]).unwrap();
    call(&mut host, B::PauseMusic, &[]).unwrap();
    call(&mut host, B::ResumeMusic, &[]).unwrap();
    call(&mut host, B::SetMusicVolume, &[float(0.25)]).unwrap();
    call(&mut host, B::SetMasterVolume, &[float(0.5)]).unwrap();
    call(&mut host, B::StopMusic, &[]).unwrap();
    assert_eq!(
        host.audio_commands,
        [
            A::PlaySound { id: jump, volume: 0.5, pitch: None, pan: None },
            A::PlayMusic { id: jump, looping: true, volume: 1.0 },
            A::PauseMusic,
            A::ResumeMusic,
            A::SetMusicVolume(0.25),
            A::SetMasterVolume(0.5),
            A::StopMusic,
        ]
    );
    assert_eq!(call(&mut host, B::GetMasterVolume, &[]).unwrap().value, Value::Float(Some(0.5)));

    // Volumes go from 0 to 1, and only loaded sounds play.
    for (bytecode, args) in [
        (B::PlaySound, vec![u(jump), float(1.5)]),
        (B::PlaySound, vec![u(jump), int(-1)]),
        (B::SetMasterVolume, vec![float(f64::NAN)]),
        (B::SetMusicVolume, vec![u(2)]),
        (B::PlaySound, vec![u(jump + 100), u(1)]),
        (B::PlayMusic, vec![u(jump + 100), Element::init(Value::Boolean(Some(false))), u(1)]),
    ] {
        assert_eq!(error_name(call(&mut host, bytecode, &args)), errors::ARGUMENT_ERROR, "{bytecode:?} {args:?}");
    }

    // A paused application keeps its sounds and its volume; its music waits.
    host.audio_commands.clear();
    let state = host.take_app_state();
    assert_eq!(host.audio_commands, [A::SuspendApp]);
    assert_eq!(host.get_master_volume(), 1.0, "the next application starts at full volume");
    assert_eq!(error_name(call(&mut host, B::PlaySound, &[u(jump), u(1)])), errors::ARGUMENT_ERROR, "not its sound");
    host.audio_commands.clear();
    host.release_app_resources();
    host.restore_app_state(state);
    assert_eq!(host.audio_commands, [A::StopMusic, A::ResumeApp]);
    assert_eq!(host.get_master_volume(), 0.5);
    assert!(call(&mut host, B::PlaySound, &[u(jump), u(1)]).is_ok());

    // Closing unloads every sound.
    host.audio_commands.clear();
    host.release_app_resources();
    assert_eq!(host.audio_commands, [A::StopMusic, A::UnloadSound { id: jump }]);
    assert_eq!(host.get_master_volume(), 1.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn spectra_find_the_frequency() {
    // 8 cycles in 256 samples: the bin 8.
    let samples: Vec<f32> = (0..256).map(|i| (std::f32::consts::TAU * 8.0 * i as f32 / 256.0).sin()).collect();
    let levels = spectrum(&samples, 7);
    let loudest = levels.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
    // Bands of 128 bins: 1, 2, 4, 8, 16…: the bin 8 is in the fourth one.
    assert_eq!(loudest, 3, "{levels:?}");
    assert!(levels[loudest] > 0.5);
    assert_eq!(spectrum(&[], 4), vec![0.0; 4]);
}
