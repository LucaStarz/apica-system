//! Values an application keeps between its runs (`APICA::SaveData`, `APICA::LoadData`), in one
//! file of its directory. Each value is written as `value.serialize()` writes it, so it comes
//! back with its exact type.
//!
//! The file holds two lines per value: its key, then the value, each serialized (on one line).
//! It is written again whole on each change, through a temporary file, so that a crash never
//! leaves half of it.

use apica_common::operations::serialize::{deserialize, serialize};
use apica_common::values::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Name of the file, in the directory of the application.
pub const STORE_FILE_NAME: &str = ".apica-data";
/// Longest key, in bytes.
pub const MAX_KEY_LENGTH: usize = 256;
/// Largest file, in bytes.
pub const MAX_STORE_SIZE: usize = 16 << 20;

/// The values of an application, serialized, by key.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Store {
    values: BTreeMap<String, String>,
}

impl Store {
    /// The values saved in `path`: none when there is no file yet.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("Failed to read the saved data: {e}")),
        };
        let mut values = BTreeMap::new();
        let mut lines = text.lines();
        while let Some(key) = lines.next() {
            let invalid = || String::from("The saved data is damaged: delete the file to start again");
            let Ok(Value::String(Some(key))) = deserialize(key) else {
                return Err(invalid());
            };
            let value = lines.next().ok_or_else(invalid)?;
            values.insert(key.to_string(), value.to_string());
        }
        Ok(Self { values })
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        let mut text = String::new();
        for (key, value) in &self.values {
            // A string always serializes.
            text.push_str(&serialize(&Value::string(key.as_str())).unwrap_or_default());
            text.push('\n');
            text.push_str(value);
            text.push('\n');
        }
        if text.len() > MAX_STORE_SIZE {
            return Err(format!("The saved data would be larger than {} MiB", MAX_STORE_SIZE >> 20));
        }
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, text)
            .and_then(|()| fs::rename(&temporary, path))
            .map_err(|e| format!("Failed to save the data: {e}"))
    }

    /// Keeps the value serialized as `text` under `key`, saving the values in `path`.
    pub fn set(&mut self, key: &str, text: String, path: &Path) -> Result<(), String> {
        check_key(key)?;
        let previous = self.values.insert(key.to_string(), text);
        let saved = self.save(path);
        if saved.is_err() {
            match previous {
                Some(previous) => self.values.insert(key.to_string(), previous),
                None => self.values.remove(key),
            };
        }
        saved
    }

    /// The value of `key`, `None` without one.
    pub fn get(&self, key: &str) -> Option<Value> {
        deserialize(self.values.get(key)?).ok()
    }

    pub fn remove(&mut self, key: &str, path: &Path) -> Result<(), String> {
        let Some(previous) = self.values.remove(key) else {
            return Ok(());
        };
        let saved = self.save(path);
        if saved.is_err() {
            self.values.insert(key.to_string(), previous);
        }
        saved
    }

    pub fn contains(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }

    /// The keys, in increasing order.
    pub fn keys(&self) -> Vec<String> {
        self.values.keys().cloned().collect()
    }
}

fn check_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > MAX_KEY_LENGTH {
        return Err(format!("Invalid key `{key}`: expected 1 to {MAX_KEY_LENGTH} bytes"));
    }
    Ok(())
}

/// Whether `stored` can be given where `default` is expected: a value of the same kind (the
/// same type of list, of dictionary, the same structure). A null `default` takes anything.
pub fn fits(stored: &Value, default: &Value) -> bool {
    match (stored, default) {
        (_, Value::Null) => true,
        (Value::List(a), Value::List(b)) => a.r#type == b.r#type,
        (Value::Dict(a), Value::Dict(b)) => a.key_type == b.key_type && a.value_type == b.value_type,
        (Value::Struct(a), Value::Struct(b)) => a.name == b.name,
        (Value::Set(a), Value::Set(b)) => a.r#type == b.r#type,
        _ => std::mem::discriminant(stored) == std::mem::discriminant(default),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_back_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("apica-store-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(STORE_FILE_NAME);
        let _ = fs::remove_file(&path);

        let mut store = Store::load(&path).unwrap();
        assert!(!store.contains("score"));
        let text = |value: Value| serialize(&value).unwrap();
        store.set("score", text(Value::UnsignedInteger(Some(12))), &path).unwrap();
        store.set("name\nwith a line", text(Value::string("Ada \"A\"")), &path).unwrap();
        assert!(store.set("", text(Value::Null), &path).is_err());

        let store = Store::load(&path).unwrap();
        assert_eq!(store.get("score"), Some(Value::UnsignedInteger(Some(12))));
        assert_eq!(store.get("name\nwith a line"), Some(Value::string("Ada \"A\"")));
        assert_eq!(store.keys(), vec!["name\nwith a line".to_string(), "score".to_string()]);

        let mut store = store;
        store.remove("score", &path).unwrap();
        assert!(!Store::load(&path).unwrap().contains("score"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stored_values_fit_their_default() {
        let uint = Value::UnsignedInteger(Some(1));
        assert!(fits(&uint, &Value::UnsignedInteger(Some(0))));
        assert!(!fits(&uint, &Value::Integer(Some(0))));
        assert!(fits(&uint, &Value::Null));
    }
}
