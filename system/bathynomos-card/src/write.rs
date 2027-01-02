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
use crate::sequence;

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

/// What the unit is asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub request: Request,
    /// What the kernel counts the disk as, which tells it from one that took its name.
    pub sequence: u64,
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

    /// Leaves `asked` to the unit, and forgets how far the last one went.
    pub fn ask(&self, asked: &Asked) -> Result<()> {
        self.tell(0)?;
        let text = serde_json::to_vec(asked)?;
        fs::write(self.directory.join(REQUEST), text).context("cannot leave the request")
    }

    pub fn asked(&self) -> Result<Asked> {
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
    write_with(&Pull::default(), exchange, disk, &sequence::of)
}

/// Erases the start of `disk`, whose writing was cut short, so that no console starts from
/// a part of the system.
pub fn undo(exchange: &Exchange, disk: &File) -> Result<()> {
    undo_with(exchange, disk, &sequence::of)
}

fn undo_with(
    exchange: &Exchange,
    disk: &File,
    sequence: &impl Fn(&File) -> io::Result<u64>,
) -> Result<()> {
    ensure_same(&exchange.asked()?, disk, sequence)?;
    disk.write_all_at(&vec![0; START], 0)
        .and_then(|()| disk.sync_all())
        .context("the disk may start a console with a part of the system")
}

/// Fails unless `disk` is the one that the player agreed to erase.
fn ensure_same(
    asked: &Asked,
    disk: &File,
    sequence: &impl Fn(&File) -> io::Result<u64>,
) -> Result<()> {
    let found = sequence(disk).context("the disk cannot be told from another")?;
    ensure!(
        found == asked.sequence,
        "another disk took the place of the one to erase"
    );
    Ok(())
}

fn write_with(
    pull: &Pull,
    exchange: &Exchange,
    disk: &File,
    sequence: &impl Fn(&File) -> io::Result<u64>,
) -> Result<()> {
    let asked = exchange.asked()?;
    let request = &asked.request;
    let is_same = || ensure_same(&asked, disk, sequence);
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
            is_same,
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
    use std::cell::Cell;
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;
    use std::time::{Duration, Instant};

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

    const SEQUENCE: u64 = 7;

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
            exchange.ask(&Asked {
                request: Request {
                    source: Source::Directory(at.into()),
                    version: "0.3.0".into(),
                    machine: "rg35xx-h".into(),
                },
                sequence: SEQUENCE,
            })?;
            Ok(Self {
                directory,
                exchange,
                pull,
            })
        }

        fn disk(&self) -> io::Result<File> {
            let path = self.directory.path().join("disk");
            File::options().write(true).open(path)
        }

        /// Writes a disk that the kernel counts as `sequence`.
        fn write(&self, sequence: u64) -> Result<()> {
            write_with(&self.pull, &self.exchange, &self.disk()?, &|_| Ok(sequence))
        }

        fn content(&self) -> io::Result<Vec<u8>> {
            fs::read(self.directory.path().join("disk"))
        }
    }

    #[test]
    fn a_card_holds_the_image_and_the_loader_of_its_machine() -> TestResult {
        let bench = Bench::new()?;
        let loader = "bathynomos-loader-h700_0.3.0.rg35xx-h.bin";
        fs::write(bench.directory.path().join(loader), [2; 3])?;
        bench.write(SEQUENCE)?;
        let disk = bench.content()?;
        let at = START / 4;
        assert_eq!(disk[at - 1..at + 4], [1, 2, 2, 2, 1]);
        assert_eq!((disk[0], disk[START / 2]), (1, 7));
        Ok(())
    }

    #[test]
    fn a_card_that_is_not_whole_starts_nothing() -> TestResult {
        let bench = Bench::new()?;
        assert!(bench.write(SEQUENCE).is_err(), "the loader is missing");
        undo_with(&bench.exchange, &bench.disk()?, &|_| Ok(SEQUENCE))?;
        let disk = bench.content()?;
        assert!(disk[..START].iter().all(|&byte| byte == 0));
        assert_eq!(disk[START], 7);
        Ok(())
    }

    #[test]
    fn only_a_disk_is_written() -> TestResult {
        let bench = Bench::new()?;
        assert!(write(&bench.exchange, &bench.disk()?).is_err());
        assert_eq!(bench.content()?, vec![7; 2 * START]);
        Ok(())
    }

    #[test]
    fn a_disk_that_took_the_name_of_the_chosen_one_is_left_as_it_is() -> TestResult {
        let bench = Bench::new()?;
        let another = |_: &File| Ok(SEQUENCE + 1);
        assert!(bench.write(SEQUENCE + 1).is_err());
        assert!(undo_with(&bench.exchange, &bench.disk()?, &another).is_err());
        assert_eq!(bench.content()?, vec![7; 2 * START]);
        Ok(())
    }

    #[test]
    fn a_card_changed_during_the_writing_ends_it() -> TestResult {
        let bench = Bench::new()?;
        fs::write(
            bench.directory.path().join("pull"),
            "#!/bin/sh\nexec sleep 60\n",
        )?;
        let asked = Cell::new(0);
        let sequence = |_: &File| {
            asked.set(asked.get() + 1);
            Ok(if asked.get() > 1 {
                SEQUENCE + 1
            } else {
                SEQUENCE
            })
        };
        let start = Instant::now();
        let written = write_with(&bench.pull, &bench.exchange, &bench.disk()?, &sequence);
        assert!(written.is_err());
        assert!(start.elapsed() < Duration::from_secs(30));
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
