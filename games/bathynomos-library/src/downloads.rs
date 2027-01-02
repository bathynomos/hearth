//! What a transfer from a network keeps between two runs
//! ([ADR 0051](../../../docs/adr/0051-one-place-to-add-games-and-apps.md)):
//!
//! ```text
//! <root>/transfers/<id>/recipe             the recipe that was asked for
//! <root>/transfers/<id>/files/<id>/<name>  what the player supplies from a drive, by the
//!                                          ids of the recipe
//! <root>/transfers/<id>/<place>/download   a download, by its place in the recipe
//! ```
//!
//! It is where the program goes, the console or a drive, so that all of it is linked there.
//! Whatever downloads a file can write in the whole of its directory, so each has its own,
//! and a download counts only once its SHA-256 was checked, when it is installed. A drive may
//! have been written elsewhere since: nothing there is reached through a link.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use bathynomos_recipe::{Download, Recipe};
use tracing::{error, info};

use crate::fetch::FetchFailed;
use crate::import::{self, CopyFailure, Failure};
use crate::interrupt::{Interrupt, Interruption};
use crate::library::{Error, Library, Result, lock, remove_tree, sync_dir};
use crate::parts;
use crate::places::Root;
use crate::player_engines::FoundEngine;
use crate::programs::{FoundRecipe, NotInstalled};
use crate::scan::Reason;
use crate::transfers::{Transfer, TransferId, TransferRequest};
use crate::tree::{self, Unreadable};
use crate::whole;

const RECIPE_FILE: &str = "recipe";
const DOWNLOAD_FILE: &str = "download";
const FILES_DIR: &str = "files";

/// What is written of a transfer before the list has it, and of the files of one that has not
/// all of them.
const UNFINISHED: &str = "unfinished";

/// The recipe of a program or of an engine, to keep for the transfer that downloads what it
/// needs.
struct Kept<'a> {
    path: &'a Path,
    digest: &'a [u8; 32],
    downloads: &'a [Download],
}

impl Library {
    /// [`Library::add_transfer`], for one that downloads what `found` needs. The recipe is kept
    /// with it: where it comes from may have another in its place by the time the transfer runs.
    /// What one of `replaced` downloaded of the same recipe is taken over.
    pub fn add_download(
        &self,
        request: &TransferRequest,
        replaced: &[TransferId],
        found: &FoundRecipe,
    ) -> Result<Option<Transfer>, NotInstalled> {
        let kept = Kept {
            path: &found.path,
            digest: &found.digest,
            downloads: &found.recipe.downloads,
        };
        self.add_download_of(request, replaced, &kept)
    }

    /// [`Library::add_download`], for an engine that has a recipe.
    pub fn add_engine_download(
        &self,
        request: &TransferRequest,
        replaced: &[TransferId],
        found: &FoundEngine,
    ) -> Result<Option<Transfer>, NotInstalled> {
        let recipe = found.recipe.as_ref();
        let recipe = recipe.ok_or(NotInstalled::Failed(Reason::NotRecognised))?;
        let kept = Kept {
            path: &found.path,
            digest: &recipe.digest,
            downloads: &recipe.recipe.downloads,
        };
        self.add_download_of(request, replaced, &kept)
    }

    fn add_download_of(
        &self,
        request: &TransferRequest,
        replaced: &[TransferId],
        found: &Kept<'_>,
    ) -> Result<Option<Transfer>, NotInstalled> {
        let root = self.root_of(request.place).ok_or(Error::DriveAway)?;
        // What no transfer of the list has is cleared only under this lock.
        let _commit = lock(&self.commit_lock);
        make_dir(&root.transfers_dir())?;
        let same = replaced.iter().map(|id| transfer_dir(&root, *id));
        let same = same
            .filter(|directory| is_kept(directory, found.digest))
            .max_by_key(|directory| downloaded_in(directory, found.downloads));
        let is_new = same.is_none();
        let directory = match same {
            Some(directory) => {
                // The player may have chosen others.
                delete(&directory.join(FILES_DIR));
                directory
            }
            None => write_recipe(found, &root)?,
        };
        let there = downloaded_in(&directory, found.downloads);
        let mut moved_to = None;
        let added = self.add_transfer_with(request, replaced, there, |id| {
            // A power cut may have left that of a transfer that was never in the list.
            self.delete_downloads(id);
            let place = transfer_dir(&root, id);
            fs::rename(&directory, &place)?;
            moved_to = Some(place);
            Ok(sync_dir(&root.transfers_dir())?)
        });
        if !matches!(added, Ok(Some(_))) {
            if let Some(place) = moved_to {
                fs::rename(place, &directory)?;
            }
            if is_new {
                delete(&directory);
            }
        }
        added
    }

    /// The recipe that was kept for `transfer`.
    pub fn kept_recipe(&self, transfer: &Transfer) -> Result<FoundRecipe, NotInstalled> {
        let kept = self.kept_file(transfer)?;
        let mut found =
            FoundRecipe::read(&kept).map_err(|error| NotInstalled::Failed(error.into()))?;
        found.offer = self.offer_of(&found);
        Ok(found)
    }

    /// The engine whose recipe was kept for `transfer`.
    pub fn kept_engine(&self, transfer: &Transfer) -> Result<FoundEngine, NotInstalled> {
        let kept = self.kept_file(transfer)?;
        FoundEngine::read_recipe(kept, &self.engine_dirs())
            .map_err(|error| NotInstalled::Failed(error.into()))
    }

    fn kept_file(&self, transfer: &Transfer) -> Result<PathBuf, NotInstalled> {
        let root = self.root_of(transfer.place).ok_or(Error::DriveAway)?;
        let kept = transfer_dir(&root, transfer.id).join(RECIPE_FILE);
        let is_file = plain(&kept, &root)?.is_some_and(|kept| kept.is_file());
        is_file
            .then_some(kept)
            .ok_or(NotInstalled::Failed(Reason::Unreadable))
    }

    /// Bytes of what `transfer` brings that are there; `None` while where it goes is away.
    pub fn received(&self, transfer: &Transfer) -> Result<Option<u64>> {
        let root = self.root_of(transfer.place);
        Ok(root.map(|root| kept_by(transfer.id, &root)).transpose()?)
    }

    /// Copies those of `files`, what the player supplies for `recipe`, that are on a drive
    /// beside what `transfer` downloads, which then needs that drive no more. `progress` gets
    /// the bytes copied. Blocks for as long as it takes: call it off the UI thread.
    pub fn keep_supplied(
        &self,
        transfer: &Transfer,
        recipe: &Recipe,
        files: &BTreeMap<String, PathBuf>,
        interrupt: &Interrupt,
        mut progress: impl FnMut(u64),
    ) -> Result<(), NotInstalled> {
        let root = self.root_of(transfer.place).ok_or(Error::DriveAway)?;
        if self.kept_supplied(transfer, files)?.is_some() {
            return Ok(());
        }
        let directory = transfer_dir(&root, transfer.id);
        let (unfinished, kept) = (directory.join(UNFINISHED), directory.join(FILES_DIR));
        plain(&directory, &root)?;
        delete(&unfinished);
        delete(&kept);
        fs::create_dir(&unfinished)?;
        let copied =
            self.copy_supplied(recipe, files, &unfinished, &root, interrupt, &mut progress);
        copied.map_err(|failure| failure.or_removal(transfer.place, interrupt))?;
        fs::rename(unfinished, kept)?;
        Ok(sync_dir(&directory)?)
    }

    /// `files`, what the player supplies for the program of `transfer`, with the copies of
    /// those that were on a drive in their place. `None` when they were not all copied.
    pub fn kept_supplied(
        &self,
        transfer: &Transfer,
        files: &BTreeMap<String, PathBuf>,
    ) -> Result<Option<BTreeMap<String, PathBuf>>, NotInstalled> {
        let root = self.root_of(transfer.place).ok_or(Error::DriveAway)?;
        let kept = transfer_dir(&root, transfer.id).join(FILES_DIR);
        let mut found = BTreeMap::new();
        for (id, path) in files {
            let path = if self.is_ours(path) {
                path.clone()
            } else {
                let copy = kept.join(id).join(path.file_name().unwrap_or_default());
                if plain(&copy, &root)?.is_none() {
                    return Ok(None);
                }
                copy
            };
            found.insert(id.clone(), path);
        }
        Ok(Some(found))
    }

    /// Downloads what `found`, the recipe kept for `transfer`, needs, from where an
    /// earlier run stopped, for [`Library::install_program`] to take. `progress` gets the
    /// bytes that are there. Blocks for as long as it takes: call it off the UI thread.
    pub fn download(
        &self,
        transfer: &Transfer,
        found: &mut FoundRecipe,
        interrupt: &Interrupt,
        mut progress: impl FnMut(u64),
    ) -> Result<(), NotInstalled> {
        self.check_installable(&found.recipe)?;
        self.check_offer(found)?;
        let downloads = &found.recipe.downloads;
        let files = self.fetch_parts(transfer, downloads, interrupt, &mut progress);
        found.parts.downloads =
            files.map_err(|failure| failure.or_removal(transfer.place, interrupt))?;
        Ok(())
    }

    /// The same for an engine, for [`Library::install_engine`] to take.
    pub fn download_engine(
        &self,
        transfer: &Transfer,
        found: &mut FoundEngine,
        interrupt: &Interrupt,
        mut progress: impl FnMut(u64),
    ) -> Result<(), NotInstalled> {
        let recipe = found.recipe.as_mut();
        let recipe = recipe.ok_or(NotInstalled::Failed(Reason::NotRecognised))?;
        let downloads = &recipe.recipe.downloads;
        self.check_unpacks(downloads)?;
        let files = self.fetch_parts(transfer, downloads, interrupt, &mut progress);
        recipe.parts.downloads =
            files.map_err(|failure| failure.or_removal(transfer.place, interrupt))?;
        Ok(())
    }

    /// Downloads `downloads` for `transfer`, and returns the file of each.
    fn fetch_parts(
        &self,
        transfer: &Transfer,
        downloads: &[Download],
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64),
    ) -> Result<Vec<Vec<PathBuf>>, NotInstalled> {
        let root = self.root_of(transfer.place).ok_or(Error::DriveAway)?;
        let Some(fetcher) = &self.fetcher else {
            return Err(NotInstalled::NotDownloaded(FetchFailed::Failed));
        };
        let files: Vec<_> = (0..downloads.len())
            .map(|place| {
                let directory = transfer_dir(&root, transfer.id).join(place.to_string());
                make_dir(&directory)?;
                Ok(directory.join(DOWNLOAD_FILE))
            })
            .collect::<io::Result<_>>()?;
        let mut left = 0u64;
        for (download, file) in downloads.iter().zip(&files) {
            left = left.saturating_add(download.size.saturating_sub(present(file, &root)?));
        }
        let mut received = self.received(transfer)?.unwrap_or_default();
        progress(received);
        self.make_room_beside_import(&root, left)?;

        for (download, file) in downloads.iter().zip(&files) {
            let others = received.saturating_sub(present(file, &root)?);
            fetcher
                .fetch(
                    &download.url,
                    file,
                    download.size,
                    &mut |present| progress(others + present),
                    &|| interrupt.is_stopped(),
                )
                .map_err(|failed| match failed {
                    FetchFailed::Stopped => NotInstalled::Interrupted(Interruption::Stopped),
                    FetchFailed::Failed if lacks_room(download, file, &root) => {
                        NotInstalled::Failed(Reason::NotEnoughSpace)
                    }
                    failed => NotInstalled::NotDownloaded(failed),
                })?;
            received = others + present(file, &root)?;
            progress(received);
        }
        Ok(files.into_iter().map(|file| vec![file]).collect())
    }

    /// Deletes what the transfer `id`, which no longer runs, keeps. A drive that is away is
    /// cleared once it is back.
    pub(crate) fn delete_downloads(&self, id: TransferId) {
        for root in self.roots() {
            delete(&transfer_dir(&root, id));
        }
    }

    /// Deletes what is under `root` of transfers that are no longer in the list.
    pub(crate) fn clear_downloads(&self, root: &Root) -> Result<()> {
        // Read first: a transfer added meanwhile is not in the list.
        let directory = root.transfers_dir();
        if plain(&directory, root)?.is_none() {
            return Ok(());
        }
        let entries = fs::read_dir(directory)?;
        let entries: Vec<_> = entries.collect::<io::Result<_>>()?;
        let transfers = self.transfers()?.into_iter();
        let kept: HashSet<_> = transfers.map(|one| transfer_dir(root, one.id)).collect();
        for entry in entries {
            if !kept.contains(&entry.path()) {
                info!(path = %entry.path().display(), "deleting what a transfer left");
                delete(&entry.path());
            }
        }
        Ok(())
    }
}

fn transfer_dir(root: &Root, id: TransferId) -> PathBuf {
    root.transfers_dir().join(id.to_string())
}

/// Bytes that the transfer `id` keeps under `root`, its recipe left out.
pub(crate) fn kept_by(id: TransferId, root: &Root) -> io::Result<u64> {
    let directory = transfer_dir(root, id);
    let Some(recipe) = plain(&directory.join(RECIPE_FILE), root)? else {
        return Ok(0);
    };
    let kept = tree::measure(&directory, Unreadable::LeaveOut)?.bytes;
    Ok(kept.saturating_sub(recipe.len()))
}

/// Whether the file at `path` was downloaded under `root` for a transfer.
pub(crate) fn is_downloaded(path: &Path, root: &Root) -> bool {
    path.starts_with(root.transfers_dir())
}

/// Whether `directory` has the recipe of this SHA-256.
fn is_kept(directory: &Path, digest: &[u8; 32]) -> bool {
    let recipe = directory.join(RECIPE_FILE);
    let is_dir = fs::symlink_metadata(directory).is_ok_and(|found| found.is_dir());
    let is_file = || fs::symlink_metadata(&recipe).is_ok_and(|found| found.is_file());
    is_dir && is_file() && whole::is_recipe(&recipe, digest)
}

/// Bytes in `directory` of `downloads`.
fn downloaded_in(directory: &Path, downloads: &[Download]) -> u64 {
    (0..downloads.len())
        .map(|place| directory.join(place.to_string()).join(DOWNLOAD_FILE))
        .filter_map(|file| Some(fs::symlink_metadata(file).ok()?.len()))
        .fold(0, u64::saturating_add)
}

/// Copies the recipe file of `found` where a transfer under `root` takes it, and returns the
/// directory that has it.
fn write_recipe(found: &Kept<'_>, root: &Root) -> Result<PathBuf, NotInstalled> {
    let directory = root.transfers_dir().join(UNFINISHED);
    delete(&directory);
    fs::create_dir(&directory)?;
    let kept = directory.join(RECIPE_FILE);
    let written = parts::copy_recipe(found.path, &kept)
        .map_err(NotInstalled::from)
        .and_then(|digest| {
            if digest != *found.digest {
                return Err(NotInstalled::Failed(Reason::Damaged));
            }
            File::open(kept)?.sync_all()?;
            Ok(sync_dir(&directory)?)
        });
    match written {
        Ok(()) => Ok(directory),
        Err(error) => {
            delete(&directory);
            Err(error)
        }
    }
}

/// Whether there is no room for the rest of a download.
fn lacks_room(download: &Download, file: &Path, root: &Root) -> bool {
    let left = present(file, root).map(|present| download.size.saturating_sub(present));
    let free = import::space(&root.path).map(|space| space.free);
    left.ok()
        .zip(free.ok())
        .is_some_and(|(left, free)| free < left)
}

/// Creates a directory, unless it is there.
fn make_dir(directory: &Path) -> io::Result<()> {
    match fs::create_dir(directory) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            match fs::symlink_metadata(directory)?.is_dir() {
                true => Ok(()),
                false => Err(io::ErrorKind::NotADirectory.into()),
            }
        }
        created => created,
    }
}

/// What is at `path`, below the directory of `root`; `None` when nothing is.
/// Fails when it, or a directory that leads to it, is a link or neither a file nor a directory.
pub(crate) fn plain(path: &Path, root: &Root) -> io::Result<Option<Metadata>> {
    let below = path.ancestors().take_while(|path| *path != root.path);
    let mut found = None;
    for path in below.collect::<Vec<_>>().into_iter().rev() {
        let Some(metadata) = unless_missing(fs::symlink_metadata(path))? else {
            return Ok(None);
        };
        if !metadata.is_dir() && !metadata.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        found = Some(metadata);
    }
    Ok(found)
}

fn unless_missing<T>(found: io::Result<T>) -> io::Result<Option<T>> {
    match found {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        found => found.map(Some),
    }
}

/// Bytes of the download `file` that are there.
fn present(file: &Path, root: &Root) -> io::Result<u64> {
    Ok(plain(file, root)?.map_or(0, |found| found.len()))
}

/// What cannot be deleted only takes room, until the next start.
fn delete(directory: &Path) {
    if let Err(error) = remove_tree(directory)
        && error.kind() != io::ErrorKind::NotFound
    {
        error!(path = %directory.display(), %error, "cannot delete what a transfer left");
    }
}

/// Puts the file `from`, which was downloaded, at `to` too, and checks it there. One that is
/// not the right one is deleted: the next run downloads it again.
pub(crate) fn take(
    download: &Download,
    from: &Path,
    to: &Path,
    interrupt: &Interrupt,
) -> Result<(), Failure> {
    let check = || {
        fs::hard_link(from, to).map_err(CopyFailure::Write)?;
        let mut file = File::open(to).map_err(CopyFailure::Write)?;
        let checked = import::copy(
            &mut file,
            &mut io::sink(),
            download.size,
            interrupt,
            &mut |_| {},
        )?;
        if checked.sha256 != download.sha256 {
            return Err(CopyFailure::Damaged);
        }
        Ok(())
    };
    check().map_err(|failure| {
        match failure {
            CopyFailure::Damaged => {
                fs::remove_file(from).map_or_else(CopyFailure::Write, |()| CopyFailure::Damaged)
            }
            // No drive is read.
            CopyFailure::Read(error) => CopyFailure::Write(error),
            failure => failure,
        }
        .at(from)
    })
}
