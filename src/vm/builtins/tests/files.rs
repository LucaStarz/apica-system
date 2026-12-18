//! Files.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::results::{Element, OperationResult};
use apica_common::values::Value;
use crate::host::HeadlessHost;
use crate::vm::builtins::rights::VmRights;
use super::{app_dir_with, error_name, s, text_of, u};
use super::super::eval_builtin_function;

#[test]
fn renaming_and_copying_files() {
    use BuiltinFunctionBytecode as B;
    let root = app_dir_with(&[("secret.txt", "outside")]);
    let app = root.join("GAME");
    std::fs::create_dir_all(app.join("assets/ui")).unwrap();
    std::fs::create_dir_all(app.join("old")).unwrap();
    for (name, content) in [("GAME.apb", "code"), ("assets/ui/icon.png", "icon"), ("old/a.apb", "x"), ("save.txt", "héros")] {
        std::fs::write(app.join(name), content).unwrap();
    }
    let mut host = HeadlessHost::new();
    host.current_app_dir = app.clone();
    host.app_icon = Some("assets/ui/icon.png".to_string());
    let host = &mut host;
    let call = |host: &mut HeadlessHost, f, args: &[&str]| {
        let args: Vec<Element> = args.iter().map(|a| s(a)).collect();
        eval_builtin_function(f, &args, VmRights::App, host)
    };
    let read = |name: &str| std::fs::read_to_string(app.join(name)).ok();

    // Bytes, not characters.
    assert_eq!(call(host, B::GetFileSize, &["save.txt"]).unwrap().value, Value::UnsignedInteger(Some(6)));
    call(host, B::CopyFile, &["save.txt", "backups/1.txt"]).unwrap();
    assert_eq!((read("save.txt").as_deref(), read("backups/1.txt").as_deref()), (Some("héros"), Some("héros")));
    // Both replace an existing file.
    std::fs::write(app.join("new.txt"), "new").unwrap();
    call(host, B::CopyFile, &["new.txt", "backups/1.txt"]).unwrap();
    call(host, B::RenameFile, &["new.txt", "save.txt"]).unwrap();
    assert_eq!((read("save.txt").as_deref(), read("backups/1.txt").as_deref(), read("new.txt")), (Some("new"), Some("new"), None));
    // The protected files can be read, so copied.
    call(host, B::CopyFile, &["GAME.apb", "code.txt"]).unwrap();
    // Directories move too.
    call(host, B::RenameFile, &["backups", "deep/archive"]).unwrap();
    assert_eq!(read("deep/archive/1.txt").as_deref(), Some("new"));
    for (path, expected) in [("deep", true), ("", true), ("save.txt", false), ("backups", false)] {
        assert_eq!(call(host, B::DirectoryExists, &[path]).unwrap().value, Value::Boolean(Some(expected)), "{path}");
    }

    let mut refused: Vec<(B, Vec<&str>)> = vec![
        (B::GetFileSize, vec!["deep"]),
        (B::GetFileSize, vec!["missing"]),
        (B::GetFileSize, vec!["../secret.txt"]),
        (B::DirectoryExists, vec![".."]),
        // Out of the application, from or to.
        (B::CopyFile, vec!["../secret.txt", "in.txt"]),
        (B::CopyFile, vec!["save.txt", "../out.txt"]),
        (B::CopyFile, vec!["/etc/hostname", "in.txt"]),
        (B::RenameFile, vec!["../secret.txt", "in.txt"]),
        (B::RenameFile, vec!["save.txt", "../out.txt"]),
        (B::RenameFile, vec!["save.txt", "deep/../../out.txt"]),
        // Protected files, or directories holding some.
        (B::RenameFile, vec!["GAME.apb", "x.txt"]),
        (B::RenameFile, vec!["save.txt", "GAME.apb"]),
        (B::RenameFile, vec!["save.txt", "GAME.APB."]),
        (B::CopyFile, vec!["save.txt", "other.apd"]),
        (B::CopyFile, vec!["save.txt", "assets/ui/icon.png"]),
        (B::RenameFile, vec!["assets/ui/icon.png", "x.png"]),
        (B::RenameFile, vec!["assets", "x"]),
        (B::RenameFile, vec!["old", "x"]),
        (B::RenameFile, vec![".", "x"]),
        // What cannot be done.
        (B::CopyFile, vec!["save.txt", "save.txt"]),
        (B::CopyFile, vec!["save.txt", "./save.txt"]),
        (B::CopyFile, vec!["deep", "x"]),
        (B::CopyFile, vec!["save.txt", "deep"]),
        (B::RenameFile, vec!["save.txt", "deep"]),
        (B::RenameFile, vec!["deep", "save.txt"]),
        (B::RenameFile, vec!["deep", "deep/inside"]),
        (B::RenameFile, vec!["missing", "x"]),
    ];
    // A link to the outside does not help.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&root, app.join("link")).unwrap();
        refused.push((B::CopyFile, vec!["link/secret.txt", "in.txt"]));
        refused.push((B::RenameFile, vec!["save.txt", "link/out.txt"]));
        refused.push((B::DirectoryExists, vec!["link"]));
    }
    for (f, args) in refused {
        assert_eq!(error_name(call(host, f, &args)), errors::FILE_ERROR, "{f:?} {args:?}");
    }
    assert_eq!((read("save.txt").as_deref(), read("GAME.apb").as_deref()), (Some("new"), Some("code")));
    assert!(app.join("assets/ui/icon.png").is_file() && app.join("old/a.apb").is_file() && app.join("deep").is_dir());
    assert_eq!(std::fs::read_to_string(root.join("secret.txt")).unwrap(), "outside");
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2, "nothing was written outside");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn application_files() {
    use apica_common::constants::system::file_mode::ApicaFileMode as Mode;
    use BuiltinFunctionBytecode as B;
    let dir = app_dir_with(&[("GAME.apb", "bytecode"), ("icon.png", "icon")]);
    let mut host = HeadlessHost::new();
    host.current_app_dir = dir.clone();
    host.app_icon = Some("icon.png".to_string());
    let call = |host: &mut HeadlessHost, bytecode, args: &[Element]| {
        eval_builtin_function(bytecode, args, VmRights::App, host)
    };
    let open = |host: &mut HeadlessHost, path: &str, mode: Mode| {
        call(host, B::OpenFile, &[s(path), u(mode as u64)])
    };
    let id = |result: OperationResult| match result.unwrap().value {
        Value::UnsignedInteger(Some(id)) => u(id),
        other => panic!("a file id, got {other:?}"),
    };
    let text = |result: OperationResult| match result.unwrap().value {
        Value::String(text) => text.map(|t| t.to_string()),
        other => panic!("a string, got {other:?}"),
    };

    // Writing creates the missing directories.
    let f = id(open(&mut host, "saves/slot1.txt", Mode::Overwrite));
    call(&mut host, B::WriteLine, &[f.clone(), s("score=12")]).unwrap();
    call(&mut host, B::WriteFile, &[f.clone(), s("name=Ada")]).unwrap();
    assert_eq!(error_name(call(&mut host, B::ReadLine, std::slice::from_ref(&f))), errors::FILE_ERROR);
    call(&mut host, B::CloseFile, std::slice::from_ref(&f)).unwrap();
    assert_eq!(error_name(call(&mut host, B::CloseFile, std::slice::from_ref(&f))), errors::FILE_ERROR, "already closed");
    assert_eq!(error_name(call(&mut host, B::WriteFile, &[f, s("x")])), errors::FILE_ERROR);
    assert_eq!(std::fs::read_to_string(dir.join("saves/slot1.txt")).unwrap(), "score=12\nname=Ada");

    let f = id(open(&mut host, "saves/slot1.txt", Mode::Read));
    assert_eq!(text(call(&mut host, B::ReadLine, std::slice::from_ref(&f))).as_deref(), Some("score=12"));
    assert_eq!(text(call(&mut host, B::ReadFile, std::slice::from_ref(&f))).as_deref(), Some("name=Ada"));
    assert_eq!(text(call(&mut host, B::ReadLine, std::slice::from_ref(&f))), None, "end of the file");
    assert_eq!(error_name(call(&mut host, B::WriteFile, &[f, s("x")])), errors::FILE_ERROR);

    let f = id(open(&mut host, "saves/slot1.txt", Mode::Append));
    call(&mut host, B::WriteLine, &[f, s("")]).unwrap();
    assert!(std::fs::read_to_string(dir.join("saves/slot1.txt")).unwrap().ends_with("Ada\n"));
    assert_eq!(error_name(open(&mut host, "saves/slot1.txt", Mode::CreateNew)), errors::FILE_ERROR);
    assert_eq!(error_name(open(&mut host, "missing.txt", Mode::Read)), errors::FILE_ERROR);
    assert_eq!(error_name(call(&mut host, B::OpenFile, &[s("a.txt"), u(9)])), errors::FILE_ERROR);

    assert!(matches!(call(&mut host, B::FileExists, &[s("saves/slot1.txt")]).unwrap().value, Value::Boolean(Some(true))));
    assert!(matches!(call(&mut host, B::FileExists, &[s("saves/slot2.txt")]).unwrap().value, Value::Boolean(Some(false))));
    call(&mut host, B::CreateDirectory, &[s("saves/old/deep")]).unwrap();
    assert_eq!(text_of(call(&mut host, B::ListFiles, &[s("saves")])), "[old/, slot1.txt]");
    assert_eq!(text_of(call(&mut host, B::ListFiles, &[s("")])), "[GAME.apb, icon.png, saves/]");
    call(&mut host, B::DeleteFile, &[s("saves/old/deep")]).unwrap();
    assert_eq!(error_name(call(&mut host, B::DeleteFile, &[s("saves")])), errors::FILE_ERROR, "not empty");
    call(&mut host, B::DeleteFile, &[s("saves/slot1.txt")]).unwrap();

    // Nothing leaves the application directory, and its own files are protected.
    for path in ["../x.txt", "/tmp/x.txt", "a/../../x.txt", "C:/x.txt"] {
        assert_eq!(error_name(open(&mut host, path, Mode::Overwrite)), errors::FILE_ERROR, "{path}");
        assert_eq!(error_name(call(&mut host, B::FileExists, &[s(path)])), errors::FILE_ERROR, "{path}");
    }
    for path in ["GAME.apb", "copy.APD", "./icon.png"] {
        assert_eq!(error_name(open(&mut host, path, Mode::ReadWrite)), errors::FILE_ERROR, "{path}");
        assert_eq!(error_name(call(&mut host, B::DeleteFile, &[s(path)])), errors::FILE_ERROR, "{path}");
    }
    let f = id(open(&mut host, "GAME.apb", Mode::Read));
    assert_eq!(text(call(&mut host, B::ReadFile, &[f])).as_deref(), Some("bytecode"), "protected files can be read");

    // A paused application keeps its files; a closed one loses them.
    let f = id(open(&mut host, "notes.txt", Mode::Overwrite));
    let state = host.take_app_state();
    assert!(host.app_icon.is_none());
    assert_eq!(error_name(call(&mut host, B::WriteFile, &[f.clone(), s("x")])), errors::FILE_ERROR, "not the child's");
    host.restore_app_state(state);
    call(&mut host, B::WriteFile, &[f.clone(), s("back")]).unwrap();
    assert_eq!(host.app_icon.as_deref(), Some("icon.png"));
    host.release_app_resources();
    assert!(host.files.open.is_empty() && host.app_icon.is_none());
    assert_eq!(std::fs::read_to_string(dir.join("notes.txt")).unwrap(), "back");

    let _ = std::fs::remove_dir_all(dir);
}
