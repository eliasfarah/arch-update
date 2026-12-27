use arch_update_center::{check, session};
mod ui;
use std::{env, path::Path, process::ExitCode};

fn main() -> ExitCode {
    if env::args_os()
        .next()
        .is_some_and(|s| Path::new(&s).ends_with(session::ASKPASS))
    {
        return if session::askpass().is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    if env::args().nth(1).as_deref() == Some("--check") {
        return match check::check(env::args().any(|s| s == "--force")) {
            Ok(updates) => {
                println!("{}", serde_json::json!({"updates":updates}));
                ExitCode::SUCCESS
            }
            Err(e) => {
                println!(
                    "{}",
                    serde_json::json!({"updates":[],"error":format!("{e:#}")})
                );
                ExitCode::FAILURE
            }
        };
    }
    // Before GTK starts any threads. Respect explicit renderer overrides.
    if env::var_os("GSK_RENDERER").is_none() {
        unsafe {
            env::set_var("GSK_RENDERER", "cairo");
        }
    }
    ui::run();
    ExitCode::SUCCESS
}
