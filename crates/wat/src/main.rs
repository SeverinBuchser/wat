//! wat: one binary, two roles. With no arguments it is the menu bar app; with arguments it is
//! the agent's CLI, which sends a Round to the app and prints the Answers (ADR 0002).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![warn(clippy::unwrap_used)]

mod app;
mod cli;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(cli::run(&args));
    }
    app::run();
}

/// The page: the window's, which Remotes load too (ADR 0005), and which a Card in yap shows
/// (ADR 0006).
const PAGE: &str = include_str!("../../../ui/index.html");

/// The port the app listens on and the CLI connects to: `WAT_PORT` (for tests), else the usual one.
fn port() -> u16 {
    std::env::var("WAT_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(wat_core::server::PORT)
}
