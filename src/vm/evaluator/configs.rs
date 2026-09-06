use std::io::Write;
use serde::Serialize;
use serde_json::Value;
use crate::utils::constants::CONFIGURATION_FILE;

#[derive(Serialize)]
pub struct ConfigsManager {
    language: String,
    logger: bool
}

impl ConfigsManager {
    pub fn new() -> ConfigsManager {
        let configs_string = std::fs::read_to_string(CONFIGURATION_FILE).unwrap_or_else(|_| String::new());
        let configs_content: Value = serde_json::from_str(&configs_string).unwrap_or_else(|_| Value::default());

        let language = configs_content["language"].as_str().filter(|s| s.len() == 2 && s.chars().all(|c| c.is_ascii_lowercase()))
            .unwrap_or("en").to_string();

        let logger = configs_content["logger"].as_bool().unwrap_or(false);

        let configs = ConfigsManager {
            language,
            logger
        };

        configs.store_configs();
        configs
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn set_language(&mut self, language: String) {
        self.language = language;
        self.store_configs();
    }

    pub fn logger(&self) -> bool {
        self.logger
    }

    fn store_configs(&self) {
        if let Ok(mut configs_file) = std::fs::File::create(CONFIGURATION_FILE) {
            if let Ok(content) = serde_json::to_string(self) {
                configs_file.write_all(content.as_bytes()).unwrap_or(());
            }
        }
    }
}