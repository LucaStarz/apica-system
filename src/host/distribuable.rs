//! Installation of Apica Distribuables (`.apd`): ZIP archives made by `apic pack`, holding
//! `<NAME>.apb` and the asset directories of the application `NAME` (the name of the
//! `.apd` file). The archive is extracted into `apps/<NAME>/`, replacing a previous
//! installation of the application.

use crate::host::paths::is_valid_app_name;
use crate::vm::rights::DEFAULT_MENU_APP;
use apica_common::constants::files::{DISTRIBUABLE_EXTENSION, bytecode_file_name};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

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
    let has_bytecode = archive.by_name(&apb).map(|entry| entry.is_file()).unwrap_or(false);
    if !has_bytecode {
        return Err(format!("`{}` does not contain `{apb}`", apd.display()));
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
    if target.exists() {
        if let Err(err) = fs::rename(&target, &previous) {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Failed to replace `{}`: {err}", target.display()));
        }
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
    use std::io::Write;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("apica-apd-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("apps")).unwrap();
        dir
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
        archive(&apd, &[("Game.apb", "v1"), ("assets/", ""), ("assets/img/a.png", "png")]);
        assert_eq!(install_distribuable(&apps, &apd).unwrap(), "Game");
        assert_eq!(fs::read_to_string(apps.join("Game/Game.apb")).unwrap(), "v1");
        assert_eq!(fs::read_to_string(apps.join("Game/assets/img/a.png")).unwrap(), "png");

        // A new version replaces the whole directory.
        archive(&apd, &[("Game.apb", "v2")]);
        assert_eq!(install_distribuable(&apps, &apd).unwrap(), "Game");
        assert_eq!(fs::read_to_string(apps.join("Game/Game.apb")).unwrap(), "v2");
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
        assert!(err("Game.apd", &[("Game.apb", ""), ("../evil", "")]).contains("unsafe entry"));

        fs::write(root.join("Broken.apd"), "not a zip").unwrap();
        assert!(install_distribuable(&apps, &root.join("Broken.apd")).unwrap_err().contains("not a valid archive"));

        // Nothing was installed, no staging directory is left.
        assert_eq!(fs::read_dir(&apps).unwrap().count(), 0);
        let _ = fs::remove_dir_all(root);
    }
}
