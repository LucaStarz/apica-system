//! Installed applications: `apps/<NAME>/<NAME>.apb`, each in its own directory. An
//! `.apb` put directly in `apps/` is not an application.

use crate::host::storage::paths::is_valid_app_name;
use crate::vm::program::discovery::read_specs;
use crate::vm::builtins::rights::DEFAULT_MENU_APP;
use crate::vm::program::specs::AppSpecs;
use apica_common::constants::system::files::bytecode_file_name;
use std::fs;
use std::path::{Path, PathBuf};

/// Directory and bytecode file of the application `app_name`, `None` if it is not
/// installed.
pub fn app_paths(apps_dir: &Path, app_name: &str) -> Option<(PathBuf, PathBuf)> {
    if !is_valid_app_name(app_name) {
        return None;
    }
    let dir = apps_dir.join(app_name);
    let apb = dir.join(bytecode_file_name(app_name));
    apb.is_file().then_some((dir, apb))
}

/// Names of the installed applications, sorted, the menu (`APICA_MENU`) included.
pub fn installed_apps(apps_dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(apps_dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let name = entry.file_name().into_string().ok()?;
            app_paths(apps_dir, &name).is_some().then_some(name)
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Names of the installed applications the user can launch: every one but the menu.
pub fn launchable_apps(apps_dir: &Path) -> Vec<String> {
    installed_apps(apps_dir).into_iter().filter(|n| n != DEFAULT_MENU_APP).collect()
}

/// Specs of the installed application `app_name`, `None` if it is not installed or
/// its bytecode cannot be read.
pub fn app_specs(apps_dir: &Path, app_name: &str) -> Option<AppSpecs> {
    let (_, apb) = app_paths(apps_dir, app_name)?;
    read_specs(&fs::read(apb).ok()?).ok()
}

/// Deletes the directory of the installed application `app_name`, with the files it
/// saved; `Err` holds the reason it cannot be.
pub fn uninstall_app(apps_dir: &Path, app_name: &str) -> Result<(), String> {
    if app_name == DEFAULT_MENU_APP {
        return Err(format!("`{DEFAULT_MENU_APP}` cannot be uninstalled"));
    }
    // Only the exact name of an application directory, never a path or a link.
    if !launchable_apps(apps_dir).iter().any(|name| name == app_name) {
        return Err(format!("No installed application is named `{app_name}`"));
    }
    fs::remove_dir_all(apps_dir.join(app_name)).map_err(|e| format!("Failed to uninstall `{app_name}`: {e}"))
}

/// The installed application, other than `except`, whose `id` spec is `id`.
pub fn app_with_id(apps_dir: &Path, id: &str, except: &str) -> Option<String> {
    installed_apps(apps_dir)
        .into_iter()
        .filter(|name| name != except)
        .find(|name| app_specs(apps_dir, name).is_some_and(|specs| specs.id == id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applications_live_in_their_own_directory() {
        let apps = std::env::temp_dir().join(format!("apica-apps-layout-{}", std::process::id()));
        let _ = fs::remove_dir_all(&apps);
        for (dir, file) in [("GAME", "GAME.apb"), ("OTHER", "NOT_OTHER.apb"), ("EMPTY", "readme.txt")] {
            fs::create_dir_all(apps.join(dir)).unwrap();
            fs::write(apps.join(dir).join(file), "").unwrap();
        }
        fs::write(apps.join("FLAT.apb"), "").unwrap();

        assert_eq!(app_paths(&apps, "GAME"), Some((apps.join("GAME"), apps.join("GAME/GAME.apb"))));
        // Directly in `apps/`, or in a directory of another name: not an application.
        assert_eq!(app_paths(&apps, "FLAT"), None);
        assert_eq!(app_paths(&apps, "OTHER"), None);
        assert_eq!(app_paths(&apps, "NOT_OTHER"), None);
        assert_eq!(app_paths(&apps, "../GAME"), None);
        assert_eq!(installed_apps(&apps), vec!["GAME".to_string()]);

        fs::create_dir_all(apps.join(DEFAULT_MENU_APP)).unwrap();
        fs::write(apps.join(DEFAULT_MENU_APP).join("APICA_MENU.apb"), "").unwrap();
        fs::write(apps.join("GAME/save.txt"), "1").unwrap();
        for refused in [DEFAULT_MENU_APP, "OTHER", "EMPTY", "FLAT", "", ".", "..", "../apps/GAME", "GAME/", "/"] {
            assert!(uninstall_app(&apps, refused).is_err(), "{refused}");
        }
        uninstall_app(&apps, "GAME").unwrap();
        assert!(!apps.join("GAME").exists() && apps.join("EMPTY").is_dir());
        assert_eq!(installed_apps(&apps), vec![DEFAULT_MENU_APP.to_string()]);
        fs::remove_dir_all(apps).unwrap();
    }
}
