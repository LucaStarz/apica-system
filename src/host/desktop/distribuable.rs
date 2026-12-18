//! Installation of Apica Distribuables (`.apd`): ZIP archives made by `apic pack`, holding
//! `<NAME>.apb` and the asset directories of the application `NAME` (the name of the
//! `.apd` file). The archive is extracted into `apps/<NAME>/`, replacing a previous
//! installation of the application.

use std::{fs, io};
use std::fs::File;
use std::path::{Path, PathBuf};
use apica_common::constants::system::files::{DISTRIBUABLE_EXTENSION, bytecode_file_name};
use zip::ZipArchive;
use crate::host::desktop::apps::app_with_id;
use crate::host::storage::paths::is_valid_app_name;
use crate::vm::builtins::rights::DEFAULT_MENU_APP;
use crate::vm::program::discovery::read_specs;

/// Opens the system file manager to pick an `.apd` file; `None` when the user cancels.
#[cfg(feature = "gui")]
pub fn pick_distribuable_file() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Apica Distribuable")
        .add_filter("Apica Distribuable", &[DISTRIBUABLE_EXTENSION])
        .pick_file()
}

/// Without the `gui` feature there is no file manager: nothing is ever picked.
#[cfg(not(feature = "gui"))]
pub fn pick_distribuable_file() -> Option<PathBuf> {
    None
}

/// Installs the distribuable `apd` into `apps_dir/<NAME>/` and returns `NAME`. `Err`
/// holds the reason the file was refused; nothing is changed in that case.
pub fn install_distribuable(apps_dir: &Path, apd: &Path) -> Result<String, String> {
    let is_apd = apd
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(DISTRIBUABLE_EXTENSION));
    if !is_apd {
        return Err(format!("`{}` is not an `.{DISTRIBUABLE_EXTENSION}` file", apd.display()));
    }
    let app_name = apd
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    if !is_valid_app_name(&app_name) {
        return Err(format!("Invalid application name `{app_name}`"));
    }
    if app_name == DEFAULT_MENU_APP {
        return Err(format!("`{DEFAULT_MENU_APP}` cannot be replaced"));
    }

    let file = File::open(apd).map_err(|err| format!("Failed to open `{}`: {err}", apd.display()))?;
    let mut archive =
        ZipArchive::new(file).map_err(|err| format!("`{}` is not a valid archive: {err}", apd.display()))?;
    let apb = bytecode_file_name(&app_name);
    let bytecode = match archive.by_name(&apb) {
        Ok(mut entry) if entry.is_file() => {
            let mut bytes = Vec::new();
            io::Read::read_to_end(&mut entry, &mut bytes)
                .map_err(|err| format!("Failed to read `{apb}`: {err}"))?;
            bytes
        }
        _ => return Err(format!("`{}` does not contain `{apb}`", apd.display())),
    };

    // The `id` spec identifies the application: two installed applications never share it.
    let specs = read_specs(&bytecode).map_err(|err| format!("`{apb}` is not a valid bytecode file: {err:?}"))?;
    if specs.id.is_empty() {
        return Err(format!("`{apb}` has no `id` spec"));
    }
    if let Some(other) = app_with_id(apps_dir, &specs.id, &app_name) {
        return Err(format!("The id `{}` is already used by the application `{other}`", specs.id));
    }

    // Extracted next to the final directory, then swapped in: a failed extraction
    // leaves the installed version untouched.
    let staging = apps_dir.join(format!(".{app_name}.installing"));
    let _ = fs::remove_dir_all(&staging);
    if let Err(err) = extract(&mut archive, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("Failed to extract `{}`: {err}", apd.display()));
    }

    let target = apps_dir.join(&app_name);
    let previous = apps_dir.join(format!(".{app_name}.previous"));
    let _ = fs::remove_dir_all(&previous);
    if target.exists()
        && let Err(err) = fs::rename(&target, &previous) {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Failed to replace `{}`: {err}", target.display()));
        }
    if let Err(err) = fs::rename(&staging, &target) {
        let _ = fs::rename(&previous, &target);
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("Failed to install `{}`: {err}", target.display()));
    }
    let _ = fs::remove_dir_all(&previous);
    Ok(app_name)
}

fn extract(archive: &mut ZipArchive<File>, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map(|n| n.to_string()).unwrap_or_default();
        // Entries escaping the application directory (`../x`, `/x`) and links are refused.
        let relative = entry
            .enclosed_name()
            .ok_or_else(|| format!("unsafe entry `{name}`"))?;
        if entry.is_symlink() {
            return Err(format!("unsupported link `{name}`"));
        }
        let out = dest.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut file = File::create(&out).map_err(|e| format!("`{name}`: {e}"))?;
        io::copy(&mut entry, &mut file).map_err(|e| format!("`{name}`: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::program::discovery::apb_with_specs;
    use std::io::Write;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("apica-apd-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("apps")).unwrap();
        dir
    }

    fn apb(id: &str, version: &str) -> String {
        String::from_utf8(apb_with_specs(id, version)).unwrap()
    }

    fn archive(path: &Path, entries: &[(&str, &str)]) {
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        for (name, content) in entries {
            if name.ends_with('/') {
                zip.add_directory(*name, SimpleFileOptions::default()).unwrap();
            } else {
                zip.start_file(*name, SimpleFileOptions::default()).unwrap();
                zip.write_all(content.as_bytes()).unwrap();
            }
        }
        zip.finish().unwrap();
    }

    #[test]
    fn installs_and_replaces_an_application() {
        let root = scratch("ok");
        let apps = root.join("apps");
        let apd = root.join("Game.apd");
        let v1 = apb("com.example.game", "1.0.0");
        archive(&apd, &[("Game.apb", &v1), ("assets/", ""), ("assets/img/a.png", "png")]);
        assert_eq!(install_distribuable(&apps, &apd).unwrap(), "Game");
        assert_eq!(fs::read_to_string(apps.join("Game/Game.apb")).unwrap(), v1);
        assert_eq!(fs::read_to_string(apps.join("Game/assets/img/a.png")).unwrap(), "png");

        // A new version (same id) replaces the whole directory.
        let v2 = apb("com.example.game", "2.0.0");
        archive(&apd, &[("Game.apb", &v2)]);
        assert_eq!(install_distribuable(&apps, &apd).unwrap(), "Game");
        assert_eq!(fs::read_to_string(apps.join("Game/Game.apb")).unwrap(), v2);
        assert!(!apps.join("Game/assets").exists());
        let leftovers: Vec<_> = fs::read_dir(&apps).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(leftovers, ["Game"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn invalid_distribuables_are_refused() {
        let root = scratch("bad");
        let apps = root.join("apps");
        let err = |file: &str, entries: &[(&str, &str)]| {
            let path = root.join(file);
            archive(&path, entries);
            install_distribuable(&apps, &path).unwrap_err()
        };
        assert!(err("Game.zip", &[("Game.apb", "")]).contains("not an `.apd` file"));
        assert!(err("bad name.apd", &[("bad name.apb", "")]).contains("Invalid application name"));
        assert!(err("APICA_MENU.apd", &[("APICA_MENU.apb", "")]).contains("cannot be replaced"));
        assert!(err("Game.apd", &[("Other.apb", "")]).contains("does not contain `Game.apb`"));
        assert!(err("Game.apd", &[("Game.apb/", "")]).contains("does not contain `Game.apb`"));
        let valid = apb("com.example.game", "1.0.0");
        assert!(err("Game.apd", &[("Game.apb", &valid), ("../evil", "")]).contains("unsafe entry"));

        assert!(err("Game.apd", &[("Game.apb", "not bytecode")]).contains("not a valid bytecode file"));
        assert!(err("Game.apd", &[("Game.apb", &apb("", "1.0.0"))]).contains("has no `id` spec"));

        fs::write(root.join("Broken.apd"), "not a zip").unwrap();
        assert!(install_distribuable(&apps, &root.join("Broken.apd")).unwrap_err().contains("not a valid archive"));

        // Nothing was installed, no staging directory is left.
        assert_eq!(fs::read_dir(&apps).unwrap().count(), 0);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn an_id_belongs_to_a_single_application() {
        let root = scratch("id");
        let apps = root.join("apps");
        let first = root.join("Game.apd");
        archive(&first, &[("Game.apb", &apb("com.example.game", "1.0.0"))]);
        install_distribuable(&apps, &first).unwrap();

        let copy = root.join("Copy.apd");
        archive(&copy, &[("Copy.apb", &apb("com.example.game", "1.0.0"))]);
        let err = install_distribuable(&apps, &copy).unwrap_err();
        assert!(err.contains("already used by the application `Game`"), "{err}");
        assert!(!apps.join("Copy").exists());

        archive(&copy, &[("Copy.apb", &apb("com.example.copy", "1.0.0"))]);
        assert_eq!(install_distribuable(&apps, &copy).unwrap(), "Copy");
        let _ = fs::remove_dir_all(root);
    }
}
