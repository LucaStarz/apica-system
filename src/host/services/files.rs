//! The files of the application and the data it saves.

/// The files of the application and the data it saves.
pub trait FileHost {
    // Files of the application, in its directory. `Err` holds the reason of a failure.

    /// Opens `path` in `mode` (a member of `APICA::FileMode`).
    fn open_file(&mut self, path: &str, mode: u64) -> Result<u64, String>;
    /// `false` if the application has no open file `id`.
    fn close_file(&mut self, id: u64) -> bool;
    /// The rest of the file `id`.
    fn read_file(&mut self, id: u64) -> Result<String, String>;
    /// The next line of the file `id`, `None` at its end.
    fn read_line(&mut self, id: u64) -> Result<Option<String>, String>;
    fn write_file(&mut self, id: u64, text: &str) -> Result<(), String>;
    fn file_exists(&self, path: &str) -> Result<bool, String>;
    fn directory_exists(&self, path: &str) -> Result<bool, String>;
    /// Size of a file, in bytes.
    fn file_size(&self, path: &str) -> Result<u64, String>;
    /// Moves a file (replacing the file `to`) or a directory (`to` must not exist).
    fn rename_file(&mut self, from: &str, to: &str) -> Result<(), String>;
    /// Copies a file, replacing the file `to`.
    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), String>;
    /// Deletes a file or an empty directory.
    fn delete_file(&mut self, path: &str) -> Result<(), String>;
    /// Entries of a directory (`""` for the application directory), sorted;
    /// directories end with `/`.
    fn list_files(&self, directory: &str) -> Result<Vec<String>, String>;
    /// Creates a directory and its missing parents.
    fn create_directory(&mut self, path: &str) -> Result<(), String>;
    fn read_bytes(&self, path: &str) -> Result<Vec<u8>, String>;
    /// Writes a file, in place of what it held or after it (`append`).
    fn write_bytes(&mut self, path: &str, bytes: &[u8], append: bool) -> Result<(), String>;
    /// Deletes a directory, with what it holds when `recursive`.
    fn delete_directory(&mut self, path: &str, recursive: bool) -> Result<(), String>;
    /// When a file was last changed, in milliseconds since 1970 (UTC).
    fn modified_time(&self, path: &str) -> Result<u64, String>;
    /// The values the application saved, and where they are saved.
    fn store(&mut self) -> Result<(&mut crate::host::storage::store::Store, std::path::PathBuf), String>;
}
