//! What `bathynomos-write-card@.service` runs: systemd gives it the disk as standard output.
//! It runs again with `undo` once the writing has ended, however it did.

use std::env;
use std::fs::File;
use std::io;
use std::os::fd::AsFd as _;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context as _, bail};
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
    let (exchange, disk) = (Exchange::new(Path::new(DIRECTORY)), File::from(disk));
    match env::args().nth(1).as_deref() {
        None => write::write(&exchange, &disk),
        // As systemd.exec(5) tells the commands of ExecStopPost=.
        Some("undo") if env::var("SERVICE_RESULT").is_ok_and(|result| result == "success") => {
            Ok(())
        }
        Some("undo") => write::undo(&exchange, &disk),
        Some(other) => bail!("unknown argument {other}"),
    }
}
