//! Native `egui` desktop application for `LocalForge`.
//!
//! Embeds the `LocalForge` MCP Streamable HTTP server, OAuth 2.1 provider,
//! optional local Web Dashboard, and pluggable HTTPS tunnel directly inside a
//! polished native desktop window with live human-in-the-loop approvals,
//! repository policy management, and real-time agent activity monitoring.

#![forbid(unsafe_code)]

mod app;
mod views;

use std::process::ExitCode;

use localforge_core::Config;
use tracing_subscriber::EnvFilter;

fn main() -> ExitCode {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("localforge=info,warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    let config_path = Config::default_path();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LocalForge — Cloud-to-Local MCP Bridge")
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([720.0, 520.0]),
        ..eframe::NativeOptions::default()
    };

    match eframe::run_native(
        "LocalForge",
        native_options,
        Box::new(move |cc| match app::LocalForgeApp::new(cc, config_path) {
            Ok(app) => Ok(Box::new(app)),
            Err(err) => Err(err.into()),
        }),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error launching LocalForge Desktop: {err}");
            ExitCode::FAILURE
        }
    }
}
