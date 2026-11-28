//! APB execution tests.
//!
//! Every `tests/apb/**/*.apb` file (compiled from `apica-compiler/tests/apc`)
//! must run successfully with `Apica --test`: no unhandled exception, no
//! logged error, and `QuitApp()` eventually called from `update`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn collect_apb_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|e| panic!("Failed to read dir {}: {e}", dir.display()));
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_apb_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("apb") {
            out.push(path);
        }
    }
}

fn run(apb_path: &Path) -> Result<(), String> {
    let output = Command::new(env!("CARGO_BIN_EXE_Apica"))
        .arg("--test")
        .arg(apb_path)
        .output()
        .map_err(|e| format!("Failed to run Apica: {e}"))?;

    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Execution failed ({}):\nstdout: {}\nstderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        ))
    }
}

#[test]
fn run_all_apb_scripts() {
    let apb_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/apb");

    let mut apb_files = Vec::new();
    collect_apb_files(&apb_dir, &mut apb_files);
    apb_files.sort();
    assert!(!apb_files.is_empty(), "No .apb files found in {}", apb_dir.display());

    let failures: Vec<String> = apb_files
        .iter()
        .filter_map(|apb_path| {
            let rel_path = apb_path.strip_prefix(&apb_dir).unwrap();
            run(apb_path)
                .err()
                .map(|msg| format!("{}: {msg}", rel_path.display()))
        })
        .collect();

    assert!(
        failures.is_empty(),
        "{} / {} file(s) failed:\n\n{}",
        failures.len(),
        apb_files.len(),
        failures.join("\n\n")
    );
}
