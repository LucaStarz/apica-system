#[cfg(feature = "gui")]
mod graphics;
mod host;
mod runtime;
mod test_runner;
mod vm;

use crate::runtime::SystemRuntime;
use std::env;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();

    if let Some(pos) = args.iter().position(|a| a == "--test") {
        return match args.get(pos + 1) {
            Some(path) => test_runner::run_test_file(Path::new(path)),
            None => {
                eprintln!("\x1b[31merror: `--test` expects a path to an .apb file\x1b[0m");
                ExitCode::from(2)
            }
        };
    }

    let headless = args.iter().any(|a| a == "--headless");
    let root_dir = SystemRuntime::exe_root_dir();

    let mut runtime = match SystemRuntime::init(&root_dir, true) {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("\x1b[31merror: Failed to initialize Apica runtime: {err:?}\x1b[0m");
            return ExitCode::from(1);
        }
    };

    runtime.boot();
    if headless {
        while runtime.is_running() {
            if let Err(err) = runtime.step_frame() {
                eprintln!("\x1b[31mruntime error: {err:?}\x1b[0m");
                return ExitCode::from(1);
            }
            runtime.host.end_frame_inputs();
            // Nothing renders in headless mode: drop the frame's commands.
            runtime.host.render_commands.clear();
        }
        return ExitCode::from(0);
    }

    #[cfg(feature = "gui")]
    {
        if let Err(err) = graphics::run_windowed(runtime) {
            eprintln!("\x1b[31mwindow error: {err}\x1b[0m");
            return ExitCode::from(1);
        }
        ExitCode::from(0)
    }

    #[cfg(not(feature = "gui"))]
    {
        eprintln!(
            "Built without `gui` feature; pass `--headless` or recompile with `--features gui`."
        );
        ExitCode::from(1)
    }
}
