//! The files of the application and the data it saves.

use std::fs;
use std::path::PathBuf;
use apica_common::constants::system::file_mode::ApicaFileMode;
use crate::host::FileHost;
use crate::host::storage::files;
use super::HeadlessHost;

impl HeadlessHost {
    /// Where `path` leads in the directory of the current application.
    pub(super) fn app_file(&self, path: &str, allow_root: bool) -> Result<PathBuf, String> {
        files::resolve(&self.current_app_dir, path, allow_root)
    }

    /// Like `app_file`, for a file the application changes: never its bytecode, a
    /// distribuable or its icon.
    pub(super) fn writable_app_file(&self, path: &str) -> Result<PathBuf, String> {
        let full = self.app_file(path, false)?;
        if files::is_protected(&self.current_app_dir, &full, self.app_icon.as_deref()) {
            return Err(format!("`{path}` is a protected file of the application: it cannot be changed"));
        }
        Ok(full)
    }

    fn open_file_mut(&mut self, id: u64) -> Result<&mut files::OpenFile, String> {
        self.files
            .open
            .get_mut(&id)
            .ok_or_else(|| format!("Unknown file `{id}`: open it with `APICA::OpenFile`"))
    }
}

impl FileHost for HeadlessHost {
    fn open_file(&mut self, path: &str, mode: u64) -> Result<u64, String> {
        let mode = ApicaFileMode::from_u64(mode)
            .ok_or_else(|| format!("Invalid file mode `{mode}`: expected a member of `APICA::FileMode`"))?;
        let full = if mode.can_write() { self.writable_app_file(path)? } else { self.app_file(path, false)? };
        if self.files.open.len() >= files::MAX_OPEN_FILES {
            return Err(format!("Too many open files (at most {}): close some with `APICA::CloseFile`", files::MAX_OPEN_FILES));
        }
        let file = files::open(&full, path, mode)?;
        let id = self.alloc_id();
        self.files.open.insert(id, file);
        Ok(id)
    }

    fn close_file(&mut self, id: u64) -> bool {
        self.files.open.remove(&id).is_some()
    }

    fn read_file(&mut self, id: u64) -> Result<String, String> {
        self.open_file_mut(id)?.read_to_end()
    }

    fn read_line(&mut self, id: u64) -> Result<Option<String>, String> {
        self.open_file_mut(id)?.read_line()
    }

    fn write_file(&mut self, id: u64, text: &str) -> Result<(), String> {
        self.open_file_mut(id)?.write(text)
    }

    fn file_exists(&self, path: &str) -> Result<bool, String> {
        Ok(self.app_file(path, false)?.exists())
    }

    fn directory_exists(&self, path: &str) -> Result<bool, String> {
        Ok(self.app_file(path, true)?.is_dir())
    }

    fn file_size(&self, path: &str) -> Result<u64, String> {
        files::size(&self.app_file(path, false)?, path)
    }

    fn rename_file(&mut self, from: &str, to: &str) -> Result<(), String> {
        let source = self.writable_app_file(from)?;
        let destination = self.writable_app_file(to)?;
        files::rename(&self.current_app_dir, self.app_icon.as_deref(), (&source, from), (&destination, to))
    }

    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), String> {
        let source = self.app_file(from, false)?;
        let destination = self.writable_app_file(to)?;
        files::copy((&source, from), (&destination, to))
    }

    fn delete_file(&mut self, path: &str) -> Result<(), String> {
        let full = self.writable_app_file(path)?;
        files::delete(&full, path)
    }

    fn list_files(&self, directory: &str) -> Result<Vec<String>, String> {
        let full = self.app_file(directory, true)?;
        files::list(&full, directory)
    }

    fn create_directory(&mut self, path: &str) -> Result<(), String> {
        let full = self.app_file(path, false)?;
        fs::create_dir_all(&full).map_err(|e| format!("Failed to create the directory `{path}`: {e}"))
    }

    fn read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        files::read_bytes(&self.app_file(path, false)?, path)
    }

    fn write_bytes(&mut self, path: &str, bytes: &[u8], append: bool) -> Result<(), String> {
        let full = self.writable_app_file(path)?;
        files::write_bytes(&full, path, bytes, append)
    }

    fn delete_directory(&mut self, path: &str, recursive: bool) -> Result<(), String> {
        let full = self.app_file(path, false)?;
        files::delete_directory(&self.current_app_dir, self.app_icon.as_deref(), (&full, path), recursive)
    }

    fn modified_time(&self, path: &str) -> Result<u64, String> {
        files::modified_time(&self.app_file(path, true)?, path)
    }

    fn store(&mut self) -> Result<(&mut crate::host::storage::store::Store, PathBuf), String> {
        let path = self.current_app_dir.join(crate::host::storage::store::STORE_FILE_NAME);
        if self.extras.store.is_none() {
            self.extras.store = Some(crate::host::storage::store::Store::load(&path)?);
        }
        Ok((self.extras.store.get_or_insert_with(Default::default), path))
    }
}
