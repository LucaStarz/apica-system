use crate::host::datetime::civil_from_days;
use crate::host::apps::app_paths;
use crate::host::settings::SETTINGS_FILE_NAME;
use crate::host::types::AppHostState;
use crate::host::{HeadlessHost, Host, LogLevel, is_valid_app_name};
use crate::vm::builtins::{DEFAULT_MENU_APP, VmRights, clamp_dimension};
use crate::vm::machine::VirtualMachine;
use crate::vm::reader::VmError;
use crate::vm::discovery::read_specs;
use apica_common::bytecodes::EntrypointBytecode;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};
use apica_common::constants::files::bytecode_file_name;

#[derive(Debug, Clone, PartialEq)]
pub enum RuntimeError {
    MissingAppsDirectory(PathBuf),
    LogsDirectoryCreationFailed(PathBuf),
    AppNotFound { app_name: String, searched: PathBuf },
}

pub struct ActiveApp {
    pub name: String,
    pub dir: PathBuf,
    pub vm: VirtualMachine,
    /// Host resources and window state, set aside while the application is paused.
    pub host_state: AppHostState,
}

pub struct SystemRuntime {
    pub apps_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub paused_stack: Vec<ActiveApp>,
    pub current_app: Option<ActiveApp>,
    pub host: HeadlessHost,
    pub abort_flag: Arc<AtomicBool>,
}

/// The `version` spec of a bytecode, empty when it cannot be read.
pub fn version_of(bytecode: &[u8]) -> String {
    read_specs(bytecode).map(|specs| specs.version).unwrap_or_default()
}

/// Current UTC date as `YYYY-MM-DD`.
pub fn current_date_ymd() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let (year, month, day) = civil_from_days((millis / 86_400_000) as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

impl SystemRuntime {
    pub fn init(
        root_dir: impl Into<PathBuf>,
        create_missing_dirs: bool,
    ) -> Result<Self, RuntimeError> {
        let root_dir = root_dir.into();
        let apps_dir = root_dir.join("apps");
        let session_date = current_date_ymd();
        let logs_dir = root_dir.join("logs").join(&session_date);

        if !apps_dir.is_dir() {
            if create_missing_dirs {
                fs::create_dir_all(&apps_dir)
                    .map_err(|_| RuntimeError::MissingAppsDirectory(apps_dir.clone()))?;
            } else {
                return Err(RuntimeError::MissingAppsDirectory(apps_dir));
            }
        }

        if !logs_dir.is_dir() {
            fs::create_dir_all(&logs_dir)
                .map_err(|_| RuntimeError::LogsDirectoryCreationFailed(logs_dir.clone()))?;
        }

        let mut host = HeadlessHost::new();
        host.apps_dir = apps_dir.clone();
        host.use_settings_file(root_dir.join(SETTINGS_FILE_NAME));

        Ok(Self {
            apps_dir,
            logs_dir,
            paused_stack: Vec::new(),
            current_app: None,
            host,
            abort_flag: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn exe_root_dir() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn boot(&mut self) {
        self.paused_stack.clear();
        self.current_app = None;
        self.launch_app(DEFAULT_MENU_APP);
    }

    #[inline]
    pub fn is_running(&self) -> bool {
        self.current_app.is_some()
    }

    fn format_vm_error(err: &VmError) -> String {
        match err {
            VmError::UnhandledException { name, details } => {
                if details.is_empty() {
                    format!("Unhandled exception `{name}`")
                } else {
                    format!("Unhandled exception `{name}`: {details}")
                }
            }
            other => format!("VM fatal error: {other:?}"),
        }
    }

    fn write_crash_to_log_file(&mut self, app_name: &str, message: &str) {
        let log_file = self.logs_dir.join(format!("{app_name}.log"));
        if self.host.has_log_writer() {
            self.host.log(LogLevel::Error, message, true);
            self.host.flush_logs();
        } else {
            let app_dir = self.apps_dir.join(app_name);
            self.host.reset_for_app_switch(app_dir, Some(&log_file));
            self.host.log(LogLevel::Error, message, true);
            self.host.flush_logs();
        }
    }

    /// Closes the current application (already taken out of `current_app`) and
    /// resumes the paused parent, if any.
    fn restore_parent_or_close(&mut self) {
        self.host.quit_requested = false;
        self.host.requested_next_app = None;
        self.host.flush_logs();
        self.host.release_app_resources();

        if let Some(mut parent) = self.paused_stack.pop() {
            self.sync_paused_apps();
            let log_file = if parent.vm.specs.logger_enabled {
                Some(self.logs_dir.join(format!("{}.log", parent.name)))
            } else {
                None
            };
            self.host
                .reset_for_app_switch(parent.dir.clone(), log_file.as_deref());
            self.host.set_window_title(&parent.vm.specs.title);
            self.host.set_window_size(
                clamp_dimension(parent.vm.specs.window_width),
                clamp_dimension(parent.vm.specs.window_height),
            );
            self.host.set_logical_size(
                clamp_dimension(parent.vm.specs.renderer_width),
                clamp_dimension(parent.vm.specs.renderer_height),
            );
            self.host
                .restore_app_state(std::mem::take(&mut parent.host_state));
            self.current_app = Some(parent);
        } else {
            self.current_app = None;
        }
    }

    /// Tells the host which applications wait under the current one.
    fn sync_paused_apps(&mut self) {
        self.host.paused_apps = self.paused_stack.iter().map(|app| app.name.clone()).collect();
    }

    pub fn step_frame(&mut self) -> Result<bool, RuntimeError> {
        if !self.is_running() {
            return Ok(false);
        }

        // Logs are only kept in memory for the current frame (they are written to
        // the log file as they come): without this they would grow forever.
        self.host.logs.clear();

        if self.process_pending_transitions()? {
            return Ok(self.is_running());
        }

        let update_err = if let Some(active) = &mut self.current_app {
            active
                .vm
                .run_entrypoint(EntrypointBytecode::Update, &mut self.host)
                .err()
                .map(|e| (active.name.clone(), e))
        } else {
            None
        };

        if let Some((crashed_app, err)) = update_err {
            let msg = Self::format_vm_error(&err);
            self.write_crash_to_log_file(&crashed_app, &msg);
            let _ = self.current_app.take();
            self.restore_parent_or_close();
            return Ok(self.is_running());
        }

        self.process_pending_transitions()?;
        Ok(self.is_running())
    }

    pub fn process_pending_transitions(&mut self) -> Result<bool, RuntimeError> {
        if let Some(next_app) = self.host.requested_next_app.take() {
            self.host.flush_logs();
            if let Some(mut current) = self.current_app.take() {
                current.host_state = self.host.take_app_state();
                self.paused_stack.push(current);
                self.sync_paused_apps();
            }
            self.launch_app(&next_app);
            return Ok(true);
        }

        if self.host.quit_requested {
            self.host.quit_requested = false;
            if let Some(mut active) = self.current_app.take()
                && let Err(err) = active
                    .vm
                    .run_entrypoint(EntrypointBytecode::Quit, &mut self.host)
                {
                    let msg = Self::format_vm_error(&err);
                    self.write_crash_to_log_file(&active.name, &msg);
                }
            self.restore_parent_or_close();
            return Ok(true);
        }

        Ok(false)
    }

    fn resolve_app_paths(&self, app_name: &str) -> Result<(PathBuf, PathBuf), RuntimeError> {
        if !is_valid_app_name(app_name) {
            return Err(RuntimeError::AppNotFound {
                app_name: app_name.to_string(),
                searched: self.apps_dir.clone(),
            });
        }

        app_paths(&self.apps_dir, app_name).ok_or_else(|| RuntimeError::AppNotFound {
            app_name: app_name.to_string(),
            searched: self.apps_dir.join(app_name).join(bytecode_file_name(app_name)),
        })
    }

    fn launch_app(&mut self, app_name: &str) {
        let (app_dir, apb_path) = match self.resolve_app_paths(app_name) {
            Ok(paths) => paths,
            Err(err) => {
                let msg = format!("Failed to locate application `{app_name}`: {err:?}");
                self.write_crash_to_log_file(app_name, &msg);
                self.restore_parent_or_close();
                return;
            }
        };

        let bytecode = match fs::read(&apb_path) {
            Ok(b) => b,
            Err(e) => {
                let msg = format!("Failed to read `{}`: {e}", apb_path.display());
                self.write_crash_to_log_file(app_name, &msg);
                self.restore_parent_or_close();
                return;
            }
        };

        let rights = VmRights::for_app_name(app_name);
        self.host.reset_for_app_switch(app_dir.clone(), None);
        // Known before the globals are initialized, which may read them.
        self.host.app_name = app_name.to_string();
        self.host.app_version = version_of(&bytecode);

        let mut vm =
            match VirtualMachine::load(bytecode, rights, &mut self.host, self.abort_flag.clone()) {
                Ok(vm) => vm,
                Err(err) => {
                    let msg = Self::format_vm_error(&err);
                    self.write_crash_to_log_file(app_name, &msg);
                    self.restore_parent_or_close();
                    return;
                }
            };

        // The application cannot change its own icon.
        self.host.app_icon = vm.specs.icon.clone();

        if vm.specs.logger_enabled {
            let log_file = self.logs_dir.join(format!("{app_name}.log"));
            self.host
                .reset_for_app_switch(app_dir.clone(), Some(&log_file));
        }

        if let Err(err) = vm.run_entrypoint(EntrypointBytecode::Init, &mut self.host) {
            let msg = Self::format_vm_error(&err);
            self.write_crash_to_log_file(app_name, &msg);
            self.restore_parent_or_close();
            return;
        }

        self.current_app = Some(ActiveApp {
            name: app_name.to_string(),
            dir: app_dir,
            vm,
            host_state: AppHostState::default(),
        });

        let _ = self.process_pending_transitions();
    }
}