//! What `bathynomos-write-card@.service` runs: systemd gives it the disk as standard output.

use std::fs::File;
use std::io;
use std::os::fd::AsFd as _;
use std::path::Path;
use std::process::ExitCode;

use anyhow::Context as _;
use bathynomos_card::DIRECTORY;
use bathynomos_card::write::{self, Exchange};
use bathynomos_system::journal;

fn main() -> ExitCode {
    journal::init();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let disk = io::stdout()
        .as_fd()
        .try_clone_to_owned()
        .context("no disk as standard output")?;
    write::write(&Exchange::new(Path::new(DIRECTORY)), &File::from(disk))
}
