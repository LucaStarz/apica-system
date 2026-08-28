use std::fs::File;
use std::io::Write;
use crate::utils::constants;

pub struct LoggerSystem {
    log_file: Option<File>,
    actual_date: String,
}

impl LoggerSystem {
    pub fn new() -> LoggerSystem {
        LoggerSystem { log_file: None, actual_date: LoggerSystem::create_directory() }
    }

    pub fn create_log_for(&mut self, app_name: &str) {
        self.actual_date = LoggerSystem::create_directory();
        self.log_file = if let Ok(log_file) = File::create(format!("{}/{}/{}.log", constants::LOG_DIR, self.actual_date, app_name)) {
            Some(log_file)
        } else {
            None
        }
    }

    pub fn close_log_file(&mut self) {
        self.log_file = None;
    }

    pub fn system_logn_error(&mut self, message: String) {
        if let Some(log_file) = &mut self.log_file {
            log_file.write_all(format!("\x1b[31mSYS-ERROR: {}\x1b[0m\n", message).as_bytes()).unwrap_or(());
        }
    }

    pub fn system_logn_success(&mut self, message: String) {
        if let Some(log_file) = &mut self.log_file {
            log_file.write_all(format!("\x1b[32mSYS-SUCCESS: {}\x1b[0m\n", message).as_bytes()).unwrap_or(());
        }
    }

    pub fn log(&mut self, message: String, coloration: &str) {
        if let Some(log_file) = &mut self.log_file {
            log_file.write_all(format!("{}{}\x1b[0m", coloration, message).as_bytes()).unwrap_or(());
        }
    }

    fn create_directory() -> String {
        let date = chrono::Local::now().format("%Y-%m-%d").to_string();
        std::fs::create_dir_all(format!("{}/{}", constants::LOG_DIR, &date)).unwrap_or(());
        date
    }
}