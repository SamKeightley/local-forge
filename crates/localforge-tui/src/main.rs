//! Standalone binary entry point for the `LocalForge` 60-FPS Rust TUI.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use localforge_core::Config;

#[tokio::main]
async fn main() -> ExitCode {
    let config_path = Config::default_path();
    match localforge_tui::run_tui(config_path).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
