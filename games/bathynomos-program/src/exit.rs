//! How an engine ends; the statuses of `protocols/engine-manifest.md`.

use std::process::ExitCode;

use bathynomos_engine::SaveError;

/// The end of a program that was started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// The player closed the program, or it ended by itself.
    Ended,
    /// The compositor is gone.
    WaylandLost,
    /// The program ended and its files may not be on the storage, or it did not
    /// start because the storage is full.
    SaveFailed,
    /// The program did not start because its save cannot be read or kept safe.
    SaveUnreadable,
    /// A crash ended the program.
    Crashed,
}

impl Exit {
    pub const FAILURE: u8 = 1;
    pub const CONTENT: u8 = 2;

    /// The end of a program whose save could not be opened.
    pub fn of_unopened_save(error: &anyhow::Error) -> Exit {
        match SaveError::of(error) {
            SaveError::NoSpace => Exit::SaveFailed,
            SaveError::Failed => Exit::SaveUnreadable,
        }
    }

    pub fn status(self) -> u8 {
        match self {
            Exit::Ended => 0,
            Exit::Crashed => 3,
            Exit::WaylandLost => 6,
            Exit::SaveFailed => 7,
            Exit::SaveUnreadable => 8,
        }
    }
}

/// A failure, with the exit status that tells the shell what happened.
#[derive(Debug)]
pub struct Failure {
    pub status: u8,
    pub error: anyhow::Error,
}

impl Failure {
    /// Why a program did not start, when its own files are not the cause.
    pub fn before_start(error: anyhow::Error) -> Failure {
        let status = match SaveError::of(&error) {
            SaveError::NoSpace => Exit::SaveFailed.status(),
            SaveError::Failed => Exit::FAILURE,
        };
        Failure { status, error }
    }
}

pub trait StatusContext<T> {
    fn status(self, status: u8) -> Result<T, Failure>;
}

impl<T, E: Into<anyhow::Error>> StatusContext<T> for Result<T, E> {
    fn status(self, status: u8) -> Result<T, Failure> {
        self.map_err(|error| Failure {
            status,
            error: error.into(),
        })
    }
}

/// Logs a failure, and gives the status the engine exits with.
pub fn exit_code(outcome: Result<u8, Failure>) -> ExitCode {
    match outcome {
        Ok(status) => ExitCode::from(status),
        Err(Failure { status, error }) => {
            tracing::error!("{error:#}");
            ExitCode::from(status)
        }
    }
}
