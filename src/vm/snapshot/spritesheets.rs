use std::collections::HashMap;

struct Spritesheet {
    pub columns: u32,
    pub rows: u32
}

pub struct SpritesheetsSnapshot {
    spritesheets: HashMap<String, Spritesheet>
}

impl SpritesheetsSnapshot {
    pub fn new() -> SpritesheetsSnapshot {
        SpritesheetsSnapshot {
            spritesheets: HashMap::new()
        }
    }
    
    pub fn add_snapshot(&mut self, name: String, columns: u32, rows: u32) {
        self.spritesheets.insert(name, Spritesheet { columns, rows });
    }
    
    pub fn remove_snapshot(&mut self, name: &str) {
        self.spritesheets.remove(name);
    }
    
    pub fn snapshot_columns(&self, name: &str) -> Option<u32> {
        self.spritesheets.get(name).map(|sheet| sheet.columns)
    }
    
    pub fn snapshot_rows(&self, name: &str) -> Option<u32> {
        self.spritesheets.get(name).map(|sheet| sheet.rows)
    }
    
    pub fn snapshot_frames(&self, name: &str) -> Option<u32> {
        self.spritesheets.get(name).map(|sheet| sheet.rows * sheet.columns)
    }
    
    pub fn contains_snapshot(&self, name: &str) -> bool {
        self.spritesheets.contains_key(name)
    }
}