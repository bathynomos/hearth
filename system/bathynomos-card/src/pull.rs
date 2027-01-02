//! systemd-pull, which the updates of the console go through too: it reads a file of a
//! release, checks it against the list that the key of the releases signed, and writes what
//! it holds. It also reads what others publish.

use std::fs;
use std::io;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};

const PROGRAM: &str = "/usr/lib/systemd/systemd-pull";
/// How often its end is looked for, since it only tells of its progress.
const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// The longest that a small file is waited for: a source that does not answer is none.
const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// What it says of its progress once all of a file is read, in percent.
const READ: u8 = 80;

/// What a file must match to be used.
#[derive(Debug, Clone, Copy)]
pub enum Check<'a> {
    /// The signed list of its release.
    Signature,
    /// This SHA-256 digest, in hexadecimal.
    Digest(&'a str),
    /// Nothing: the server it comes from is trusted for it.
    Server,
}

impl Check<'_> {
    fn argument(self) -> String {
        let verify = match self {
            Self::Signature => "signature",
            Self::Digest(digest) => digest,
            Self::Server => "no",
        };
        format!("--verify={verify}")
    }
}

/// How to start systemd-pull.
#[derive(Debug, Clone)]
pub struct Pull {
    program: PathBuf,
}

impl Default for Pull {
    fn default() -> Self {
        Self {
            program: PROGRAM.into(),
        }
    }
}

impl Pull {
    #[cfg(test)]
    pub(crate) fn with(program: &Path) -> Self {
        Self {
            program: program.to_owned(),
        }
    }

    fn command(&self, url: &str, check: Check, option: Option<String>, output: Stdio) -> Command {
        let mut command = Command::new(&self.program);
        command.args(["raw", "--direct"]).arg(check.argument());
        command
            .args(option)
            .args([url, "-"])
            .stdin(Stdio::null())
            .stdout(output);
        command
    }

    /// Writes the content of the small file at `url` to `output`, unless it takes more than
    /// `max_size` bytes.
    pub fn read(&self, url: &str, check: Check, max_size: u64, output: Stdio) -> Result<()> {
        let max_size = format!("--size-max={max_size}");
        let mut pull = Running::start(&mut self.command(url, check, Some(max_size), output))?;
        let end = Instant::now() + READ_TIMEOUT;
        while !pull.has_ended()? {
            if Instant::now() >= end {
                bail!("{url} does not answer");
            }
            std::thread::sleep(POLL_INTERVAL);
        }
        Ok(())
    }

    /// Writes the content of the file of a release at `url` to `output`, `offset` bytes after
    /// its start, and tells how much of it is read, in percent. Stops once `may_go_on`
    /// fails, which is asked before the start too. `socket` is a path of its own.
    pub fn write(
        &self,
        url: &str,
        offset: Option<u64>,
        output: Stdio,
        socket: &Path,
        may_go_on: impl Fn() -> Result<()>,
        progress: impl Fn(u8),
    ) -> Result<()> {
        if let Err(error) = fs::remove_file(socket)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error).context("cannot remove the socket of an earlier card");
        }
        let messages = UnixDatagram::bind(socket).context("cannot follow systemd-pull")?;
        messages.set_read_timeout(Some(POLL_INTERVAL))?;
        let offset = offset.map(|offset| format!("--offset={offset}"));
        let mut command = self.command(url, Check::Signature, offset, output);
        may_go_on()?;
        let mut pull = Running::start(command.env("NOTIFY_SOCKET", socket))?;
        let mut message = [0; 4096];
        let mut last = None;
        while !pull.has_ended()? {
            may_go_on()?;
            let size = match messages.recv(&mut message) {
                Ok(size) => size,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error).context("cannot follow systemd-pull"),
            };
            let read = percent_read(&message[..size]);
            if read > last {
                last = read;
                read.into_iter().for_each(&progress);
            }
        }
        Ok(())
    }
}

/// systemd-pull at work, which ends with this.
struct Running(Child);

impl Running {
    fn start(command: &mut Command) -> Result<Self> {
        let child = command.spawn().context("cannot start systemd-pull")?;
        Ok(Self(child))
    }

    /// Whether it has done all it was asked.
    fn has_ended(&mut self) -> Result<bool> {
        match self.0.try_wait().context("systemd-pull is lost")? {
            None => Ok(false),
            Some(status) if status.success() => Ok(true),
            // Its messages are in the journal.
            Some(status) => bail!("systemd-pull failed with {status}"),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Nothing is left to do about one that has ended.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// How much of the file is read, in percent, as a notification tells.
fn percent_read(message: &[u8]) -> Option<u8> {
    let told = str::from_utf8(message)
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("X_IMPORT_PROGRESS=")?.strip_suffix('%'))?
        .parse::<u8>()
        .ok()?;
    u8::try_from(u16::from(told.min(READ)) * 100 / u16::from(READ)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_progress_is_that_of_the_reading() {
        assert_eq!(percent_read(b"X_IMPORT_PROGRESS=0%"), Some(0));
        assert_eq!(percent_read(b"STATUS=x\nX_IMPORT_PROGRESS=40%\n"), Some(50));
        assert_eq!(percent_read(b"X_IMPORT_PROGRESS=95%"), Some(100));
        assert_eq!(percent_read(b"READY=1"), None);
        assert_eq!(percent_read(b"X_IMPORT_PROGRESS=%"), None);
    }
}
