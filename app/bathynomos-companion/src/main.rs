//! bathynomos-companion: the app for the player's computer, with the look of the system that it
//! runs on. It prepares games for the console, those
//! of the files and folders on its command line first.

// Windows opens a terminal for a program that does not say that it has windows of its own.
#![windows_subsystem = "windows"]

use std::env;
use std::process::ExitCode;

use tracing::error;
use tracing_subscriber::EnvFilter;

mod bridge;
mod drives;
mod home;
mod language;
mod options;
mod preparation;
mod window;
mod work;

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
    match window::run(env::args_os().skip(1)) {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => {
            error!(code, "the event loop failed");
            ExitCode::FAILURE
        }
        Err(error) => {
            error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}
