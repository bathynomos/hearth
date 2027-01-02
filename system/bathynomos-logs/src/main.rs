//! The service manager starts this program when the shell connects to its socket, which it
//! gives as standard input. The program serves that connection and ends with it, so that
//! nothing listens on the network before the page of the shell is open, or after.

use std::io;
use std::os::fd::AsFd as _;
use std::os::unix::net::UnixListener;
use std::process::ExitCode;

use anyhow::Context as _;
use bathynomos_logs::program;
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
    let socket = io::stdin()
        .as_fd()
        .try_clone_to_owned()
        .context("no socket as standard input")?;
    let (link, _) = UnixListener::from(socket)
        .accept()
        .context("the shell cannot connect")?;
    program::serve(link)
}
