use crate::vm::snapshot::inputs::InputsSnapshot;
use crate::vm::snapshot::spritesheets::SpritesheetsSnapshot;

pub struct SnapshotSystem {
    inputs: InputsSnapshot,
    spritesheets: SpritesheetsSnapshot,
}

impl SnapshotSystem {
    pub fn new() -> SnapshotSystem {
        SnapshotSystem {
            inputs: InputsSnapshot::new(),
            spritesheets: SpritesheetsSnapshot::new(),
        }
    }
    
    pub fn clear(&mut self) {
        self.inputs = InputsSnapshot::new();
        self.spritesheets = SpritesheetsSnapshot::new();
    }
    
    pub fn inputs(&self) -> &InputsSnapshot {
        &self.inputs
    }
    
    pub fn mut_inputs(&mut self) -> &mut InputsSnapshot {
        &mut self.inputs
    }
    
    pub fn spritesheets(&self) -> &SpritesheetsSnapshot {
        &self.spritesheets
    }
    
    pub fn mut_spritesheets(&mut self) -> &mut SpritesheetsSnapshot {
        &mut self.spritesheets
    }
}