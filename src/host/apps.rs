//! Installed applications: `apps/<NAME>/<NAME>.apb`, or `apps/<NAME>.apb` directly.

use crate::host::paths::is_valid_app_name;
use crate::vm::discovery::read_specs;
use crate::vm::rights::DEFAULT_MENU_APP;
use crate::vm::specs::AppSpecs;
use apica_common::constants::files::{BYTECODE_EXTENSION, bytecode_file_name};
use std::fs;
use std::path::{Path, PathBuf};

/// Directory and bytecode file of the application `app_name`, `None` if it is not
/// installed.
pub fn app_paths(apps_dir: &Path, app_name: &str) -> Option<(PathBuf, PathBuf)> {
    if !is_valid_app_name(app_name) {
        return None;
    }
    let sub_dir = apps_dir.join(app_name);
    let nested = sub_dir.join(bytecode_file_name(app_name));
    if nested.is_file() {
        return Some((sub_dir, nested));
    }
    let flat = apps_dir.join(bytecode_file_name(app_name));
    flat.is_file().then(|| (apps_dir.to_path_buf(), flat))
}

/// Names of the installed applications, sorted, the menu (`APICA_MENU`) included.
pub fn installed_apps(apps_dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(apps_dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = if path.is_dir() {
                path.file_name()?.to_str()?.to_string()
            } else if path.extension().and_then(|e| e.to_str()) == Some(BYTECODE_EXTENSION) {
                path.file_stem()?.to_str()?.to_string()
            } else {
                return None;
            };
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

/// The installed application, other than `except`, whose `id` spec is `id`.
pub fn app_with_id(apps_dir: &Path, id: &str, except: &str) -> Option<String> {
    installed_apps(apps_dir)
        .into_iter()
        .filter(|name| name != except)
        .find(|name| app_specs(apps_dir, name).is_some_and(|specs| specs.id == id))
}
