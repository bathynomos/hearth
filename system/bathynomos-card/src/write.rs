//! The writing of a card, as the unit does it: as the player's user, on the disk that
//! systemd opened as standard output.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::{FileExt as _, FileTypeExt as _};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::machines::Machine;
use crate::pull::Pull;
use crate::release::Source;

const REQUEST: &str = "request.json";
const PROGRESS: &str = "progress";
const SOCKET: &str = "notify";
/// What is erased of a disk that is not written whole, in bytes: its partition table and
/// any boot loader of a card, so that no console starts from it.
const START: usize = 1024 * 1024;

/// What to write.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Request {
    pub source: Source,
    pub version: String,
    /// The identifier of a [`Machine`].
    pub machine: String,
}

/// The files that the shell and the unit share.
#[derive(Debug, Clone)]
pub struct Exchange {
    directory: PathBuf,
}

impl Exchange {
    #[must_use]
    pub fn new(directory: &Path) -> Self {
        Self {
            directory: directory.to_owned(),
        }
    }

    /// Leaves `request` to the unit, and forgets how far the last one went.
    pub fn ask(&self, request: &Request) -> Result<()> {
        self.tell(0)?;
        let text = serde_json::to_vec(request)?;
        fs::write(self.directory.join(REQUEST), text).context("cannot leave the request")
    }

    pub fn asked(&self) -> Result<Request> {
        let text = fs::read(self.directory.join(REQUEST)).context("nothing is asked")?;
        serde_json::from_slice(&text).context("the request cannot be read")
    }

    /// How much is written, in percent.
    #[must_use]
    pub fn progress(&self) -> Option<u8> {
        let text = fs::read_to_string(self.directory.join(PROGRESS)).ok()?;
        text.parse().ok()
    }

    fn tell(&self, percent: u8) -> io::Result<()> {
        fs::write(self.directory.join(PROGRESS), percent.to_string())
    }
}

/// Writes what is asked to `disk`, which is all of a disk.
pub fn write(exchange: &Exchange, disk: &File) -> Result<()> {
    ensure!(
        disk.metadata()?.file_type().is_block_device(),
        "the standard output is not a disk"
    );
    write_with(&Pull::default(), exchange, disk)
}

fn write_with(pull: &Pull, exchange: &Exchange, disk: &File) -> Result<()> {
    let written = write_parts(pull, exchange, disk);
    if written.is_err() {
        disk.write_all_at(&vec![0; START], 0)
            .and_then(|()| disk.sync_all())
            .context("the disk may start a console with a part of the system")?;
    }
    written
}

fn write_parts(pull: &Pull, exchange: &Exchange, disk: &File) -> Result<()> {
    let request = exchange.asked()?;
    let machine = Machine::find(&request.machine)
        .with_context(|| format!("no machine is called {}", request.machine))?;
    info!(machine.id, request.version, "writing");
    let socket = exchange.directory.join(SOCKET);
    for part in machine.parts(&request.version) {
        let url = request.source.file(&request.version, &part.file);
        pull.write(
            &url,
            part.offset,
            disk.try_clone()?.into(),
            &socket,
            |read| {
                // The image is nearly all of it.
                if part.offset.is_none()
                    && let Err(error) = exchange.tell(read)
                {
                    tracing::warn!(%error, "cannot tell how much is written");
                }
            },
        )
        .with_context(|| format!("{} is not written", part.file))?;
    }
    disk.sync_all()
        .context("the disk does not keep what it is given")?;
    info!("written");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// Stands for systemd-pull, over the files of a directory.
    const PULL: &str = r#"#!/bin/sh
set -e
for argument; do
    case "$argument" in
    --offset=*) offset="${argument#--offset=}" ;;
    file://*) file="${argument#file://}" ;;
    esac
done
dd if="$file" of=/dev/stdout bs=1 seek="${offset:-0}" conv=notrunc status=none
"#;

    struct Bench {
        directory: tempfile::TempDir,
        exchange: Exchange,
        pull: Pull,
    }

    impl Bench {
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            let directory = tempfile::tempdir()?;
            let at = directory.path();
            fs::write(at.join("pull"), PULL)?;
            fs::set_permissions(at.join("pull"), Permissions::from_mode(0o755))?;
            fs::write(
                at.join("bathynomos-installer-h700_0.3.0.arm64.raw.xz"),
                vec![1; START / 2],
            )?;
            fs::write(at.join("disk"), vec![7; 2 * START])?;
            let exchange = Exchange::new(at);
            let pull = Pull::with(&at.join("pull"));
            exchange.ask(&Request {
                source: Source::Directory(at.into()),
                version: "0.3.0".into(),
                machine: "rg35xx-h".into(),
            })?;
            Ok(Self {
                directory,
                exchange,
                pull,
            })
        }

        fn write(&self) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
            let path = self.directory.path().join("disk");
            let disk = File::options().write(true).open(&path)?;
            let written = write_with(&self.pull, &self.exchange, &disk);
            let content = fs::read(path)?;
            written?;
            Ok(content)
        }
    }

    #[test]
    fn a_card_holds_the_image_and_the_loader_of_its_machine() -> TestResult {
        let bench = Bench::new()?;
        let loader = "bathynomos-loader-h700_0.3.0.rg35xx-h.bin";
        fs::write(bench.directory.path().join(loader), [2; 3])?;
        let disk = bench.write()?;
        let at = START / 4;
        assert_eq!(disk[at - 1..at + 4], [1, 2, 2, 2, 1]);
        assert_eq!((disk[0], disk[START / 2]), (1, 7));
        Ok(())
    }

    #[test]
    fn a_card_that_is_not_whole_starts_nothing() -> TestResult {
        let bench = Bench::new()?;
        assert!(bench.write().is_err(), "the loader is missing");
        let disk = fs::read(bench.directory.path().join("disk"))?;
        assert!(disk[..START].iter().all(|&byte| byte == 0));
        assert_eq!(disk[START], 7);
        Ok(())
    }

    #[test]
    fn only_a_disk_is_written() -> TestResult {
        let bench = Bench::new()?;
        let path = bench.directory.path().join("disk");
        let disk = File::options().write(true).open(&path)?;
        assert!(write(&bench.exchange, &disk).is_err());
        assert_eq!(fs::read(path)?, vec![7; 2 * START]);
        Ok(())
    }

    #[test]
    fn a_request_starts_the_progress_again() -> TestResult {
        let bench = Bench::new()?;
        assert_eq!(bench.exchange.progress(), Some(0));
        bench.exchange.tell(42)?;
        assert_eq!(bench.exchange.progress(), Some(42));
        let request = bench.exchange.asked()?;
        bench.exchange.ask(&request)?;
        assert_eq!(bench.exchange.progress(), Some(0));
        Ok(())
    }
}
