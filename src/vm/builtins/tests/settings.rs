//! Rights, settings, applications.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::constants::system::app_info::{APP_INFO_FIELDS, APP_INFO_STRUCT_NAME};
use apica_common::results::Element;
use apica_common::values::{StructValue, TypeValue, Value};
use crate::host::{HeadlessHost, ImageHost};
use crate::host::types::RenderCommand;
use crate::vm::builtins::rights::{DEFAULT_MENU_APP, VmRights};
use crate::vm::program::discovery::apb_with_specs;
use super::{app_dir_with, error_name, s, u};
use super::super::eval_builtin_function;

#[test]
fn set_system_language_requires_menu_rights() {
    for rights in [VmRights::Mod, VmRights::App] {
        let mut host = HeadlessHost::new();
        let result =
            eval_builtin_function(BuiltinFunctionBytecode::SetSystemLanguage, &[s("en")], rights, &mut host);
        assert_eq!(error_name(result), errors::PERMISSION_DENIED_ERROR);
        assert_eq!(host.settings.language, "fr", "the language must not change");
    }

    let mut host = HeadlessHost::new();
    eval_builtin_function(BuiltinFunctionBytecode::SetSystemLanguage, &[s("en")], VmRights::Menu, &mut host)
        .unwrap();
    assert_eq!(host.settings.language, "en");
}

#[test]
fn system_settings_require_menu_rights() {
    let settings = [
        (BuiltinFunctionBytecode::SetSystemBirthday, s("12-25")),
        (BuiltinFunctionBytecode::SetSystemHourFormat, u(12)),
        (BuiltinFunctionBytecode::SetSystemFavoriteColor, u(0xFF8800)),
    ];
    for rights in [VmRights::Mod, VmRights::App] {
        let mut host = HeadlessHost::new();
        for (bytecode, value) in &settings {
            let result = eval_builtin_function(*bytecode, std::slice::from_ref(value), rights, &mut host);
            assert_eq!(error_name(result), errors::PERMISSION_DENIED_ERROR);
        }
        assert_eq!(host.settings.birthday, None);
        assert_eq!(host.settings.hour_format, 24);
    }
}

#[test]
fn system_settings() {
    let mut host = HeadlessHost::new();
    let call = |host: &mut HeadlessHost, bytecode, args: &[Element]| {
        eval_builtin_function(bytecode, args, VmRights::Menu, host)
    };
    use BuiltinFunctionBytecode as B;

    // Birthday: `null` until set, `"MM-DD"`.
    assert!(matches!(call(&mut host, B::GetSystemBirthday, &[]).unwrap().value, Value::String(None)));
    call(&mut host, B::SetSystemBirthday, &[s("02-29")]).unwrap();
    assert!(matches!(
        call(&mut host, B::GetSystemBirthday, &[]).unwrap().value,
        Value::String(Some(ref b)) if b.as_ref() == "02-29"
    ));
    for bad in ["2-29", "02-30", "13-01", "00-10", "04-31", "12-00", "12/25", "+1-01", ""] {
        assert_eq!(error_name(call(&mut host, B::SetSystemBirthday, &[s(bad)])), errors::ARGUMENT_ERROR, "{bad}");
    }
    assert_eq!(host.settings.birthday, Some((2, 29)), "a refused birthday changes nothing");

    // Hour format: a member of `APICA::HourFormat` (H12 = 12, H24 = 24).
    assert!(matches!(call(&mut host, B::GetSystemHourFormat, &[]).unwrap().value, Value::UnsignedInteger(Some(24))));
    call(&mut host, B::SetSystemHourFormat, &[u(12)]).unwrap();
    assert!(matches!(call(&mut host, B::GetSystemHourFormat, &[]).unwrap().value, Value::UnsignedInteger(Some(12))));
    assert_eq!(error_name(call(&mut host, B::SetSystemHourFormat, &[u(13)])), errors::ARGUMENT_ERROR);
    assert_eq!(host.settings.hour_format, 12);

    // Favorite color: given as 0xAARRGGBB, kept opaque.
    call(&mut host, B::SetSystemFavoriteColor, &[u(0x40FF_8800)]).unwrap();
    assert!(matches!(
        call(&mut host, B::GetSystemFavoriteColor, &[]).unwrap().value,
        Value::UnsignedInteger(Some(0xFFFF_8800))
    ));
    assert_eq!(error_name(call(&mut host, B::SetSystemFavoriteColor, &[u(0x1_0000_0000)])), errors::ARGUMENT_ERROR);
    assert_eq!(host.settings.favorite_color, 0xFF8800);
}

#[test]
fn installed_apps_and_versions() {
    use crate::vm::program::discovery::apb_with_string_specs;
    use apica_common::bytecodes::SpecificationBytecode as S;
    let call = |host: &mut HeadlessHost, bytecode, args: &[Element], rights| {
        eval_builtin_function(bytecode, args, rights, host)
    };
    use BuiltinFunctionBytecode as B;
    let root = app_dir_with(&[]);
    let mut host = HeadlessHost::new();
    host.apps_dir = root.clone();
    let install = |name: &str, apb: Vec<u8>| {
        std::fs::create_dir_all(root.join(name)).unwrap();
        std::fs::write(root.join(name).join(format!("{name}.apb")), apb).unwrap();
    };
    install("Zeta", apb_with_specs("x", "1.2.3"));
    install(DEFAULT_MENU_APP, apb_with_specs("menu", "1.0.0"));
    install("Alpha", apb_with_string_specs(&[
        (S::Id, "alpha"),
        (S::Title, "Alpha Game"),
        (S::Version, "0.1.0"),
        (S::Icon, "assets/icon.png"),
    ]));
    install("Broken", b"not bytecode".to_vec());
    std::fs::create_dir_all(root.join("Empty")).unwrap();

    // The menu is not listed, nor a directory without bytecode.
    let apps = call(&mut host, B::GetInstalledApps, &[], VmRights::Menu).unwrap();
    let Value::List(list) = apps.value else { panic!("expected a list") };
    assert_eq!(list.r#type, TypeValue::structure(APP_INFO_STRUCT_NAME.to_string(), false));
    let infos: Vec<StructValue> = list.items.unwrap().into_iter().map(|v| match v {
        Value::Struct(s) => *s,
        other => panic!("expected an AppInfo, got {other:?}"),
    }).collect();
    let field = |info: &StructValue, name: &str| -> Value {
        info.fields.as_ref().unwrap().iter().find(|(n, _)| n.as_ref() == name).unwrap().1.clone()
    };
    let text = |info: &StructValue, name: &str| match field(info, name) {
        Value::String(s) => s.map(|s| s.to_string()),
        other => panic!("expected a string, got {other:?}"),
    };
    let names: Vec<_> = infos.iter().map(|i| text(i, "name").unwrap()).collect();
    assert_eq!(names, ["Alpha", "Broken", "Zeta"]);
    assert!(infos.iter().all(|i| i.name.as_ref() == APP_INFO_STRUCT_NAME));
    assert!(infos.iter().all(|i| i.fields.as_ref().unwrap().len() == APP_INFO_FIELDS.len()));

    let (alpha, broken, zeta) = (&infos[0], &infos[1], &infos[2]);
    assert_eq!(text(alpha, "title").as_deref(), Some("Alpha Game"));
    assert_eq!(text(alpha, "icon").as_deref(), Some("assets/icon.png"));
    assert_eq!(text(alpha, "id").as_deref(), Some("alpha"));
    // Undeclared specs are null, not their default value.
    assert_eq!(text(zeta, "title"), None);
    assert_eq!(text(zeta, "icon"), None);
    assert_eq!(text(zeta, "version").as_deref(), Some("1.2.3"));
    assert_eq!(field(zeta, "width"), Value::UnsignedInteger(None));
    assert_eq!(field(zeta, "logger"), Value::Boolean(None));
    // An unreadable bytecode gives only the name.
    assert!(broken.fields.as_ref().unwrap()[1..].iter().all(|(_, v)| v.is_null()), "{broken:?}");

    let version = call(&mut host, B::GetAppVersion, &[s("Zeta")], VmRights::Menu).unwrap();
    assert!(matches!(version.value, Value::String(Some(ref v)) if v.as_ref() == "1.2.3"));
    let missing = call(&mut host, B::GetAppVersion, &[s("Nope")], VmRights::Menu).unwrap();
    assert!(matches!(missing.value, Value::String(None)));

    // Icons: null until the image exists, then a one-frame spritesheet.
    let icon = |host: &mut HeadlessHost, name: &str| match call(host, B::LoadAppIcon, &[s(name)], VmRights::Menu).unwrap().value {
        Value::UnsignedInteger(id) => id,
        other => panic!("expected a uint, got {other:?}"),
    };
    assert_eq!(icon(&mut host, "Alpha"), None, "the image is missing");
    assert_eq!(icon(&mut host, "Zeta"), None, "no icon spec");
    assert_eq!(icon(&mut host, "Nope"), None);
    std::fs::create_dir_all(root.join("Alpha/assets")).unwrap();
    #[cfg(feature = "gui")]
    {
        std::fs::write(root.join("Alpha/assets/icon.png"), b"not an image").unwrap();
        assert_eq!(icon(&mut host, "Alpha"), None, "an unreadable image");
        image::RgbaImage::new(4, 4).save(root.join("Alpha/assets/icon.png")).unwrap();
    }
    #[cfg(not(feature = "gui"))]
    std::fs::write(root.join("Alpha/assets/icon.png"), b"").unwrap();
    let id = icon(&mut host, "Alpha").expect("an icon");
    assert_eq!(host.get_spritesheet_2d_frames(id), 1);
    assert_eq!(
        host.render_commands.last(),
        Some(&RenderCommand::LoadSpritesheet2D {
            id,
            full_path: root.join("Alpha").join("assets/icon.png"),
            columns: 1,
            rows: 1,
        })
    );

    for bytecode in [B::GetInstalledApps, B::GetAppVersion, B::LoadAppIcon] {
        let result = call(&mut host, bytecode, &[s("Alpha")], VmRights::App);
        assert_eq!(error_name(result), errors::PERMISSION_DENIED_ERROR);
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn settings_are_saved_and_loaded() {
    let root = app_dir_with(&[]);
    let path = root.join("settings.cfg");
    let mut host = HeadlessHost::new();
    host.use_settings_file(path.clone());
    use BuiltinFunctionBytecode as B;
    eval_builtin_function(B::SetSystemLanguage, &[s("en")], VmRights::Menu, &mut host).unwrap();
    eval_builtin_function(B::SetSystemHourFormat, &[u(12)], VmRights::Menu, &mut host).unwrap();
    // A refused value is not saved.
    assert!(eval_builtin_function(B::SetSystemBirthday, &[s("02-30")], VmRights::Menu, &mut host).is_err());

    let mut reloaded = HeadlessHost::new();
    reloaded.use_settings_file(path);
    assert_eq!(reloaded.settings, host.settings);
    assert_eq!(reloaded.settings.language, "en");
    assert_eq!(reloaded.settings.hour_format, 12);
    assert_eq!(reloaded.settings.birthday, None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn load_new_distribuable_requires_menu_rights() {
    for rights in [VmRights::Mod, VmRights::App] {
        let mut host = HeadlessHost::new();
        host.distribuable_picker = Box::new(|| panic!("the file manager must not open"));
        let result =
            eval_builtin_function(BuiltinFunctionBytecode::LoadNewApicaDistribuable, &[], rights, &mut host);
        assert_eq!(error_name(result), errors::PERMISSION_DENIED_ERROR);
    }
}

#[test]
fn load_new_distribuable_installs_the_picked_file() {
    let call = |host: &mut HeadlessHost| {
        eval_builtin_function(BuiltinFunctionBytecode::LoadNewApicaDistribuable, &[], VmRights::Menu, host)
    };
    let root = app_dir_with(&[]);
    let mut host = HeadlessHost::new();
    host.apps_dir = root.join("apps");
    std::fs::create_dir_all(&host.apps_dir).unwrap();

    // Cancelled: `null`.
    host.distribuable_picker = Box::new(|| None);
    assert!(matches!(call(&mut host).unwrap().value, Value::String(None)));

    // Refused: `DistribuableInstallError`.
    let not_a_zip = root.join("Game.apd");
    std::fs::write(&not_a_zip, "not a zip").unwrap();
    host.distribuable_picker = Box::new(move || Some(not_a_zip.clone()));
    assert_eq!(error_name(call(&mut host)), errors::DISTRIBUABLE_INSTALL_ERROR);

    // Installed: the name of the application.
    let apd = root.join("Game.apd");
    {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&apd).unwrap());
        zip.start_file("Game.apb", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&apb_with_specs("com.example.game", "1.0.0")).unwrap();
        zip.finish().unwrap();
    }
    host.distribuable_picker = Box::new(move || Some(apd.clone()));
    let result = call(&mut host).unwrap();
    assert!(matches!(result.value, Value::String(Some(ref n)) if n.as_ref() == "Game"));
    assert!(host.apps_dir.join("Game/Game.apb").is_file());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn rights_are_checked_before_arguments() {
    // A missing argument must not leak past the permission check.
    let mut host = HeadlessHost::new();
    let result =
        eval_builtin_function(BuiltinFunctionBytecode::SetSystemLanguage, &[], VmRights::App, &mut host);
    assert_eq!(error_name(result), errors::PERMISSION_DENIED_ERROR);
}

#[test]
fn formatted_datetime() {
    let mut host = HeadlessHost::new();
    let result = eval_builtin_function(
        BuiltinFunctionBytecode::GetFormattedDateTime,
        &[u(1_772_874_302_026), s("%F %T")],
        VmRights::Mod,
        &mut host,
    )
    .unwrap();
    assert!(matches!(result.value, Value::String(Some(ref t)) if t.as_ref() == "2026-03-07 09:05:02"));

    let result = eval_builtin_function(
        BuiltinFunctionBytecode::GetActualFormattedDateTime,
        &[s("%Q")],
        VmRights::Mod,
        &mut host,
    );
    assert_eq!(error_name(result), errors::ARGUMENT_ERROR);
}

#[test]
fn uninstalling_applications() {
    use BuiltinFunctionBytecode as B;
    let apps = app_dir_with(&[]);
    for name in ["GAME", "PAUSED", DEFAULT_MENU_APP] {
        std::fs::create_dir_all(apps.join(name)).unwrap();
        std::fs::write(apps.join(name).join(format!("{name}.apb")), "").unwrap();
    }
    let mut host = HeadlessHost::new();
    host.apps_dir = apps.clone();
    host.app_name = DEFAULT_MENU_APP.to_string();
    host.paused_apps = vec!["PAUSED".to_string()];
    let call = |host: &mut HeadlessHost, name: &str, rights| eval_builtin_function(B::UninstallApp, &[s(name)], rights, host);
    for rights in [VmRights::Mod, VmRights::App] {
        assert_eq!(error_name(call(&mut host, "GAME", rights)), errors::PERMISSION_DENIED_ERROR);
    }
    for refused in [DEFAULT_MENU_APP, "PAUSED", "NOWHERE", "../apps", ""] {
        assert_eq!(error_name(call(&mut host, refused, VmRights::Menu)), errors::APP_UNINSTALL_ERROR, "{refused}");
    }
    assert!(apps.join("GAME").is_dir() && apps.join("PAUSED").is_dir() && apps.join(DEFAULT_MENU_APP).is_dir());
    call(&mut host, "GAME", VmRights::Menu).unwrap();
    assert!(!apps.join("GAME").exists() && apps.join("PAUSED").is_dir());
    std::fs::remove_dir_all(apps).unwrap();
}

#[test]
fn application_name_and_version() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    host.app_name = "GAME".to_string();
    host.app_version = "1.2".to_string();
    let name = |host: &mut HeadlessHost| eval_builtin_function(B::GetAppName, &[], VmRights::Mod, host).unwrap().value;
    let version = |host: &mut HeadlessHost| eval_builtin_function(B::GetOwnVersion, &[], VmRights::Mod, host).unwrap().value;
    assert_eq!((name(&mut host), version(&mut host)), (Value::string("GAME"), Value::string("1.2")));
    // Each application has its own, back with it.
    let state = host.take_app_state();
    host.app_name = "OTHER".to_string();
    assert_eq!((name(&mut host), version(&mut host)), (Value::string("OTHER"), Value::string("")));
    host.release_app_resources();
    host.restore_app_state(state);
    assert_eq!((name(&mut host), version(&mut host)), (Value::string("GAME"), Value::string("1.2")));
}
