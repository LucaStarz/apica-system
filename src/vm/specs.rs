use apica_common::bytecodes::SpecificationBytecode;

#[derive(Debug, Clone)]
pub struct AppSpecs {
    pub id: String,
    pub title: String,
    pub version: String,
    pub window_width: u64,
    pub window_height: u64,
    pub renderer_width: u64,
    pub renderer_height: u64,
    pub logger_enabled: bool,
    pub icon: Option<String>,
    /// Specifications the application declares (the others keep their default).
    pub declared: Vec<SpecificationBytecode>,
}

impl AppSpecs {
    pub fn declares(&self, spec: SpecificationBytecode) -> bool {
        self.declared.contains(&spec)
    }
}

impl Default for AppSpecs {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::from("Apica Application"),
            version: String::from("0.1.0"),
            window_width: 800,
            window_height: 600,
            renderer_width: 800,
            renderer_height: 600,
            logger_enabled: false,
            icon: None,
            declared: Vec::new(),
        }
    }
}