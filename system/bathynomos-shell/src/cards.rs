//! The card or the drive that installs BathynomOS on another console: the release that it is
//! made from, and its writing, which a unit of the system does
//! ([ADR 0115](../../../docs/adr/0115-a-console-prepares-another.md)).

use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::time::Duration;

use async_channel::{Receiver, Sender};
use async_io::Timer;
use bathynomos_card::release::{self, Release, Source};
use bathynomos_card::write::{Asked, Exchange, Request};
use bathynomos_card::{DIRECTORY, disk_of, unit};
use bathynomos_system::{bus, system_units};
use blocking::unblock;
use futures_util::future::{self, Either};
use tracing::{error, info, warn};
use zbus::Connection;

use crate::drives::{self, Hold, Now};
use crate::installation::Disk;
use crate::long_unit;

const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// One look for a release, among those of this session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct LookId(u32);

impl LookId {
    #[must_use]
    pub(crate) fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

/// Where a release may be.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Places {
    /// Where the files of the drives are, which need no download.
    pub mounts: Vec<PathBuf>,
    pub online: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Command {
    /// [`Report::Looked`] answers it.
    Look(LookId, Places),
    /// Erases the disk and writes what is asked.
    Write(Disk, Request),
}

/// A release, and where it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Found {
    pub source: Source,
    pub release: Release,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    Looked(LookId, Option<Found>),
    /// An earlier shell had this written, and it still is.
    UnderWay(Request),
    /// This much is written, in percent.
    Progress(u8),
    Written,
    /// Whether the card was left as it was.
    NotWritten {
        untouched: bool,
    },
}

/// Goes on with what an earlier shell had written, then follows `commands` until their
/// channel closes.
pub async fn serve(commands: Receiver<Command>, holds: Sender<Hold>, report: impl Fn(Report)) {
    let exchange = Exchange::new(Path::new(DIRECTORY));
    let connect = || bus::system_waiting(None);
    match under_way(connect, &exchange).await {
        Ok(None) => {}
        Ok(Some((disk, request))) => {
            report(Report::UnderWay(request));
            let written = go_on(&disk, &exchange, &holds, |percent| {
                report(Report::Progress(percent));
            });
            report(ended(written.await, &exchange));
        }
        Err(error) => error!(%error, "cannot tell whether a card is being written"),
    }
    while let Ok(command) = commands.recv().await {
        match command {
            Command::Look(look, places) => {
                report(Report::Looked(look, unblock(|| find(places)).await));
            }
            Command::Write(disk, request) => {
                let written = prepare(&disk, &request, &exchange, &holds, |percent| {
                    report(Report::Progress(percent));
                });
                report(ended(written.await, &exchange));
            }
        }
    }
}

fn ended(written: Result<(), Error>, exchange: &Exchange) -> Report {
    match written {
        Ok(()) => {
            info!("the card is written");
            Report::Written
        }
        Err(error) => {
            error!(%error, "the card is not written");
            Report::NotWritten {
                untouched: exchange.progress().is_none(),
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Bus(#[from] zbus::Error),
    #[error(transparent)]
    Unit(#[from] system_units::Error),
    #[error("the unit cannot be asked: {0:#}")]
    Exchange(anyhow::Error),
    #[error("nothing tells the disk from another that takes its name")]
    Unnumbered,
}

/// The first release that the drives hold, or the one online.
fn find(places: Places) -> Option<Found> {
    let drives = places.mounts.into_iter();
    let drives = drives
        .filter(|mount| Source::is_in(mount))
        .map(Source::Directory);
    let online = places.online.then_some(Source::Online);
    drives
        .chain(online)
        .find_map(|source| match release::find(&source) {
            Ok(release) => {
                let release = release?;
                info!(
                    release.version,
                    ?source,
                    "a release to prepare a console with"
                );
                Some(Found { source, release })
            }
            Err(error) => {
                warn!(?source, "cannot use a release: {error:#}");
                None
            }
        })
}

/// The name of the disk that is being written, and what was asked for it.
async fn under_way(
    connect: impl AsyncFn() -> zbus::Result<Connection>,
    exchange: &Exchange,
) -> Result<Option<(String, Request)>, Error> {
    let units = system_units::started(&connect().await?, &unit("*")).await?;
    let disk = units
        .iter()
        .filter(|(_, state)| state == "activating")
        .find_map(|(name, _)| disk_of(name));
    let Some(disk) = disk else {
        return Ok(None);
    };
    let asked = exchange.asked().map_err(Error::Exchange)?;
    Ok(Some((disk.to_owned(), asked.request)))
}

/// Waits for the writing of the disk named `disk`, which the drives of this shell hold from
/// now on as those of the one before did.
async fn go_on(
    disk: &str,
    exchange: &Exchange,
    holds: &Sender<Hold>,
    report: impl Fn(u8),
) -> Result<(), Error> {
    // At once: the unit would start again if it ended before it is waited for.
    let written = write(|| bus::system_waiting(None), disk, exchange, report);
    let (written, found) = future::join(written, leave_alone(disk, holds)).await;
    if let Some(disk) = found {
        release(disk.drive, now(exchange), holds).await;
    }
    written
}

/// Keeps the disk named `name` from being mounted until its release.
async fn leave_alone(name: &str, holds: &Sender<Hold>) -> Option<Disk> {
    let found = drives::named(name).await.unwrap_or_else(|error| {
        error!(%error, "the card being written is not known");
        None
    });
    let disk = found?;
    let unmounted = async {
        drives::hold(&disk, holds).await?;
        drives::unmount(&disk).await
    };
    if let Err(error) = unmounted.await {
        error!(%error, "the card being written may be mounted");
    }
    Some(disk)
}

/// What became of the disk that the unit was asked to write.
fn now(exchange: &Exchange) -> Now {
    match exchange.progress() {
        Some(_) => Now::ForAnotherConsole,
        None => Now::Unchanged,
    }
}

async fn release(drive: String, now: Now, holds: &Sender<Hold>) {
    if holds.send(Hold::Release { drive, now }).await.is_err() {
        error!("nothing follows the drives any more");
    }
}

/// Writes `disk`, which nothing mounts from now on until the player has taken it away.
async fn prepare(
    disk: &Disk,
    request: &Request,
    exchange: &Exchange,
    holds: &Sender<Hold>,
    report: impl Fn(u8),
) -> Result<(), Error> {
    let asked = Asked {
        request: request.clone(),
        sequence: disk.sequence.ok_or(Error::Unnumbered)?,
    };
    let written = async {
        // First, since it forgets how far the last card went.
        exchange.ask(&asked).map_err(Error::Exchange)?;
        drives::hold(disk, holds).await?;
        drives::unmount(disk).await?;
        write(|| bus::system_waiting(None), &disk.name, exchange, report).await
    }
    .await;
    release(disk.drive.clone(), now(exchange), holds).await;
    written
}

/// Has the unit write the disk named `disk`, or waits for it if it does already. Reports
/// how much is written, in percent, but not the end.
async fn write(
    connect: impl AsyncFn() -> zbus::Result<Connection>,
    disk: &str,
    exchange: &Exchange,
    report: impl Fn(u8),
) -> Result<(), Error> {
    let unit = unit(disk);
    let run = pin!(long_unit::run(connect, &unit));
    match future::select(run, pin!(follow(exchange, report))).await {
        Either::Left((result, _)) => Ok(result?),
        Either::Right((never, _)) => match never {},
    }
}

async fn follow(exchange: &Exchange, report: impl Fn(u8)) -> Infallible {
    let mut reported = None;
    loop {
        Timer::after(POLL_INTERVAL).await;
        let written = exchange.progress();
        if let Some(percent) = written
            && written > reported
        {
            reported = written;
            report(percent);
        }
    }
}
