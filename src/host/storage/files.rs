//! Files of an application (`APICA::OpenFile`…), confined to its directory: the one
//! holding its `.apb`.

use apica_common::constants::system::file_mode::ApicaFileMode;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

/// Most files an application can keep open at once.
pub const MAX_OPEN_FILES: usize = 64;

/// A file opened by `APICA::OpenFile`.
#[derive(Debug)]
pub struct OpenFile {
    /// Reads go through the buffer; writes go straight to the file, after the
    /// buffer is dropped (see [`OpenFile::write`]).
    reader: BufReader<File>,
    mode: ApicaFileMode,
    /// The path the application gave, for messages.
    path: String,
}

impl OpenFile {
    /// The rest of the file, from the current position.
    pub fn read_to_end(&mut self) -> Result<String, String> {
        self.check_readable()?;
        let mut text = String::new();
        self.reader
            .read_to_string(&mut text)
            .map_err(|e| format!("Failed to read `{}`: {}", self.path, io_reason(&e)))?;
        Ok(text)
    }

    /// The next line without its line break; `None` at the end of the file.
    pub fn read_line(&mut self) -> Result<Option<String>, String> {
        self.check_readable()?;
        let mut line = String::new();
        let read = self
            .reader
            .read_line(&mut line)
            .map_err(|e| format!("Failed to read `{}`: {}", self.path, io_reason(&e)))?;
        if read == 0 {
            return Ok(None);
        }
        if line.ends_with('\n') {
            line.pop();
            if line.ends_with('\r') {
                line.pop();
            }
        }
        Ok(Some(line))
    }

    pub fn write(&mut self, text: &str) -> Result<(), String> {
        if !self.mode.can_write() {
            return Err(format!("`{}` was opened with `APICA::FileMode.Read`: it cannot be written", self.path));
        }
        let error = |e: std::io::Error| format!("Failed to write `{}`: {}", self.path, io_reason(&e));
        // Seeking to the current position drops what the buffer read ahead, so the
        // text goes where the application stands.
        let position = self.reader.stream_position().map_err(error)?;
        self.reader.seek(SeekFrom::Start(position)).map_err(error)?;
        self.reader.get_mut().write_all(text.as_bytes()).map_err(error)
    }

    fn check_readable(&self) -> Result<(), String> {
        if self.mode.can_read() {
            Ok(())
        } else {
            Err(format!("`{}` was opened with `APICA::FileMode.{:?}`: it cannot be read", self.path, self.mode))
        }
    }
}

/// The message of `error`, without the OS error code.
fn io_reason(error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => "no such file or directory".to_string(),
        std::io::ErrorKind::AlreadyExists => "it already exists".to_string(),
        std::io::ErrorKind::PermissionDenied => "permission denied".to_string(),
        std::io::ErrorKind::InvalidData => "it is not UTF-8 text".to_string(),
        std::io::ErrorKind::DirectoryNotEmpty => "the directory is not empty".to_string(),
        _ => error.to_string(),
    }
}

/// The files of the current application.
#[derive(Debug, Default)]
pub struct AppFiles {
    pub open: HashMap<u64, OpenFile>,
}

/// Where `path`, relative to the application directory `root`, leads; `Err` when it
/// could leave `root`. An empty path is `root` itself when `allow_root` is set.
pub fn resolve(root: &Path, path: &str, allow_root: bool) -> Result<PathBuf, String> {
    let root = if root.as_os_str().is_empty() { Path::new(".") } else { root };
    if path.is_empty() && allow_root {
        return Ok(root.to_path_buf());
    }
    let well_formed = !path.is_empty()
        && !path.contains(['\\', ':', '\0'])
        && Path::new(path).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if !well_formed {
        return Err(format!(
            "Invalid path `{path}`: expected a path relative to the application directory, \
             with `/` between its parts and no `..`"
        ));
    }
    let full = root.join(path);
    // Links may lead out of the directory: the deepest part that exists must stay in it.
    let root_real = root
        .canonicalize()
        .map_err(|e| format!("The application directory cannot be used: {}", io_reason(&e)))?;
    let mut existing = full.as_path();
    while fs::symlink_metadata(existing).is_err() {
        existing = existing.parent().unwrap_or(root);
    }
    let inside = existing.canonicalize().is_ok_and(|real| real.starts_with(&root_real));
    if !inside {
        return Err(format!("Invalid path `{path}`: it leads out of the application directory"));
    }
    Ok(full)
}

/// Whether `full` is a file of the application the application may not change: a
/// bytecode (`.apb`), a distribuable (`.apd`) or its icon.
pub fn is_protected(root: &Path, full: &Path, icon: Option<&str>) -> bool {
    // Windows ignores the dots and spaces that end a name: `GAME.apb.` is `GAME.apb`.
    let plain = |name: &std::ffi::OsStr| name.to_string_lossy().trim_end_matches(['.', ' ']).to_lowercase();
    if full.file_name().is_some_and(|name| plain(name).ends_with(".apb") || plain(name).ends_with(".apd")) {
        return true;
    }
    // Compared part by part and without case, like the file systems that ignore it.
    let parts = |p: &Path| -> Vec<String> {
        p.components()
            .filter(|c| !matches!(c, Component::CurDir))
            .map(|c| plain(c.as_os_str()))
            .collect()
    };
    icon.is_some_and(|icon| parts(&root.join(icon)) == parts(full))
}

/// Whether the directory `full` holds, at any depth, a file the application may not
/// change (`is_protected`).
fn holds_protected(root: &Path, full: &Path, icon: Option<&str>) -> Result<bool, std::io::Error> {
    for entry in fs::read_dir(full)? {
        let entry = entry?;
        let path = entry.path();
        if is_protected(root, &path, icon) || (entry.file_type()?.is_dir() && holds_protected(root, &path, icon)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Creates the missing parents of `full`.
fn create_parents(full: &Path, path: &str) -> Result<(), String> {
    match full.parent() {
        Some(parent) => fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create the directory of `{path}`: {}", io_reason(&e))),
        None => Ok(()),
    }
}

/// Makes `full` ready to be written as a file: it is not a directory and its parents
/// exist.
pub fn prepare_destination(full: &Path, path: &str) -> Result<(), String> {
    if full.is_dir() {
        return Err(format!("`{path}` is a directory"));
    }
    create_parents(full, path)
}

/// Size in bytes of the file `full`.
pub fn size(full: &Path, path: &str) -> Result<u64, String> {
    let metadata = fs::metadata(full).map_err(|e| format!("Failed to read the size of `{path}`: {}", io_reason(&e)))?;
    if metadata.is_dir() {
        return Err(format!("`{path}` is a directory"));
    }
    Ok(metadata.len())
}

/// Moves `from` to `to` (each with the path the application gave, both already checked
/// with `is_protected`). A file replaces the file `to`; a directory holding a protected
/// file does not move.
pub fn rename(
    root: &Path,
    icon: Option<&str>,
    (source, from): (&Path, &str),
    (destination, to): (&Path, &str),
) -> Result<(), String> {
    let error = |e: std::io::Error| format!("Failed to rename `{from}` to `{to}`: {}", io_reason(&e));
    let is_dir = fs::symlink_metadata(source).map_err(error)?.is_dir();
    if is_dir {
        if source.canonicalize().map_err(error)? == root.canonicalize().map_err(error)? {
            return Err("The directory of the application cannot be renamed".to_string());
        }
        if holds_protected(root, source, icon).map_err(error)? {
            return Err(format!("`{from}` holds a protected file of the application: it cannot be renamed"));
        }
    }
    if destination.is_dir() || (is_dir && destination.exists()) {
        return Err(format!("Failed to rename `{from}` to `{to}`: `{to}` already exists"));
    }
    create_parents(destination, to)?;
    fs::rename(source, destination).map_err(error)
}

/// Copies the file `from` to `to` (each with the path the application gave), replacing
/// the file `to`.
pub fn copy((source, from): (&Path, &str), (destination, to): (&Path, &str)) -> Result<(), String> {
    let error = |e: std::io::Error| format!("Failed to copy `{from}` to `{to}`: {}", io_reason(&e));
    let real = source.canonicalize().map_err(error)?;
    for (full, path) in [(source, from), (destination, to)] {
        if full.is_dir() {
            return Err(format!("`{path}` is a directory"));
        }
    }
    // Copying a file on itself would empty it.
    if destination.canonicalize().is_ok_and(|d| d == real) {
        return Err(format!("`{from}` and `{to}` are the same file"));
    }
    create_parents(destination, to)?;
    fs::copy(source, destination).map(|_| ()).map_err(error)
}

/// Opens `full` (the path `path` of the application) in `mode`.
pub fn open(full: &Path, path: &str, mode: ApicaFileMode) -> Result<OpenFile, String> {
    if full.is_dir() {
        return Err(format!("`{path}` is a directory"));
    }
    if mode.can_write() {
        create_parents(full, path)?;
    }
    let mut options = OpenOptions::new();
    match mode {
        ApicaFileMode::Read => options.read(true),
        ApicaFileMode::Overwrite => options.write(true).create(true).truncate(true),
        ApicaFileMode::Append => options.append(true).create(true),
        ApicaFileMode::CreateNew => options.write(true).create_new(true),
        ApicaFileMode::ReadWrite => options.read(true).write(true).create(true).truncate(false),
    };
    let file = options.open(full).map_err(|e| format!("Failed to open `{path}`: {}", io_reason(&e)))?;
    Ok(OpenFile { reader: BufReader::new(file), mode, path: path.to_string() })
}

/// Deletes the file or the empty directory `full`.
pub fn delete(full: &Path, path: &str) -> Result<(), String> {
    let metadata = fs::symlink_metadata(full).map_err(|e| format!("Failed to delete `{path}`: {}", io_reason(&e)))?;
    let result = if metadata.is_dir() { fs::remove_dir(full) } else { fs::remove_file(full) };
    result.map_err(|e| format!("Failed to delete `{path}`: {}", io_reason(&e)))
}

/// Largest file `read_bytes` reads, in bytes.
pub const MAX_READ_SIZE: u64 = 64 << 20;

/// The bytes of the file `full`.
pub fn read_bytes(full: &Path, path: &str) -> Result<Vec<u8>, String> {
    if size(full, path)? > MAX_READ_SIZE {
        return Err(format!("`{path}` is larger than {} MiB: read it with `APICA::OpenFile`", MAX_READ_SIZE >> 20));
    }
    fs::read(full).map_err(|e| format!("Failed to read `{path}`: {}", io_reason(&e)))
}

/// Writes `bytes` in the file `full`, in place of what it held or after it (`append`).
pub fn write_bytes(full: &Path, path: &str, bytes: &[u8], append: bool) -> Result<(), String> {
    prepare_destination(full, path)?;
    let mut options = OpenOptions::new();
    if append {
        options.append(true).create(true);
    } else {
        options.write(true).create(true).truncate(true);
    }
    let error = |e: std::io::Error| format!("Failed to write `{path}`: {}", io_reason(&e));
    options.open(full).map_err(error)?.write_all(bytes).map_err(error)
}

/// Deletes the directory `full`, with what it holds when `recursive`; a directory holding a
/// protected file of the application (`is_protected`) stays.
pub fn delete_directory(root: &Path, icon: Option<&str>, (full, path): (&Path, &str), recursive: bool) -> Result<(), String> {
    let error = |e: std::io::Error| format!("Failed to delete `{path}`: {}", io_reason(&e));
    if !fs::symlink_metadata(full).map_err(error)?.is_dir() {
        return Err(format!("`{path}` is not a directory: delete it with `APICA::DeleteFile`"));
    }
    if full.canonicalize().map_err(error)? == root.canonicalize().map_err(error)? {
        return Err("The directory of the application cannot be deleted".to_string());
    }
    if !recursive {
        return fs::remove_dir(full).map_err(error);
    }
    if holds_protected(root, full, icon).map_err(error)? {
        return Err(format!("`{path}` holds a protected file of the application: it cannot be deleted"));
    }
    fs::remove_dir_all(full).map_err(error)
}

/// When the file or directory `full` was last changed, in milliseconds since 1970 (UTC).
pub fn modified_time(full: &Path, path: &str) -> Result<u64, String> {
    let error = |e: std::io::Error| format!("Failed to read the date of `{path}`: {}", io_reason(&e));
    let modified = fs::metadata(full).and_then(|metadata| metadata.modified()).map_err(error)?;
    Ok(modified.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64))
}

/// Names of the entries of the directory `full`, sorted; directories end with `/`.
pub fn list(full: &Path, path: &str) -> Result<Vec<String>, String> {
    let entries = fs::read_dir(full).map_err(|e| format!("Failed to list `{path}`: {}", io_reason(&e)))?;
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let mut name = entry.file_name().into_string().ok()?;
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                name.push('/');
            }
            Some(name)
        })
        .collect();
    names.sort();
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("apica-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn paths_stay_in_the_application_directory() {
        let root = temp_root("paths");
        assert_eq!(resolve(&root, "save/a.txt", false).unwrap(), root.join("save/a.txt"));
        assert!(resolve(&root, "./a.txt", false).is_ok());
        assert_eq!(resolve(&root, "", true).unwrap(), root);
        for bad in ["", "/etc/passwd", "../x", "a/../../x", "C:/x", "a\\b", "a/..", "a\0b"] {
            assert!(resolve(&root, bad, false).is_err(), "{bad:?}");
        }
        #[cfg(unix)]
        {
            let outside = temp_root("paths-outside");
            std::os::unix::fs::symlink(&outside, root.join("escape")).unwrap();
            assert!(resolve(&root, "escape/a.txt", false).is_err());
            std::os::unix::fs::symlink(outside.join("missing"), root.join("dangling")).unwrap();
            assert!(resolve(&root, "dangling", false).is_err());
            fs::remove_dir_all(outside).unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn protected_files() {
        let root = Path::new("/apps/GAME");
        assert!(is_protected(root, &root.join("GAME.apb"), None));
        assert!(is_protected(root, &root.join("old/OTHER.APD"), None));
        assert!(is_protected(root, &root.join("assets/Icon.png"), Some("assets/icon.png")));
        assert!(is_protected(root, &root.join("./assets/icon.png"), Some("assets//icon.png")));
        assert!(!is_protected(root, &root.join("assets/hero.png"), Some("assets/icon.png")));
        assert!(!is_protected(root, &root.join("save.txt"), None));
    }

    #[test]
    fn reading_and_writing() {
        let root = temp_root("rw");
        let path = root.join("dir/notes.txt");
        let mut file = open(&path, "dir/notes.txt", ApicaFileMode::Overwrite).unwrap();
        file.write("one\r\ntwo\n").unwrap();
        assert!(file.read_line().is_err(), "an overwritten file is not read");
        drop(file);

        let mut file = open(&path, "dir/notes.txt", ApicaFileMode::Append).unwrap();
        file.write("three").unwrap();
        drop(file);

        let mut file = open(&path, "dir/notes.txt", ApicaFileMode::Read).unwrap();
        assert_eq!(file.read_line().unwrap().as_deref(), Some("one"));
        assert_eq!(file.read_to_end().unwrap(), "two\nthree");
        assert_eq!(file.read_line().unwrap(), None);
        assert!(file.write("x").is_err());

        // Reading and writing the same file: writes go where the reading stopped.
        let mut file = open(&path, "dir/notes.txt", ApicaFileMode::ReadWrite).unwrap();
        assert_eq!(file.read_line().unwrap().as_deref(), Some("one"));
        file.write("TWO\n").unwrap();
        assert_eq!(file.read_to_end().unwrap(), "three");
        assert_eq!(fs::read_to_string(&path).unwrap(), "one\r\nTWO\nthree");

        assert!(open(&path, "dir/notes.txt", ApicaFileMode::CreateNew).unwrap_err().contains("already exists"));
        assert!(open(&root.join("missing.txt"), "missing.txt", ApicaFileMode::Read).unwrap_err().contains("no such file"));
        assert!(open(&root.join("dir"), "dir", ApicaFileMode::Read).unwrap_err().contains("is a directory"));

        assert_eq!(list(&root, "").unwrap(), vec!["dir/"]);
        assert_eq!(list(&root.join("dir"), "dir").unwrap(), vec!["notes.txt"]);
        assert!(delete(&root.join("dir"), "dir").unwrap_err().contains("not empty"));
        delete(&path, "dir/notes.txt").unwrap();
        delete(&root.join("dir"), "dir").unwrap();
        assert!(list(&root, "").unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }
}
