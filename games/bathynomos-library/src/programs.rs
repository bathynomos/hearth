//! Native games and apps, installed from recipes
//! ([ADR 0041](../../../docs/adr/0041-recipes.md#installing)): what a drive has of one, and
//! putting it together in the library.
//!
//! The directory `content/` of such a program is what `bathynomos-native` runs
//! (`protocols/engine-manifest.md`). It is put together in `incoming/copy/`, beside
//! `work/`, which holds the downloads and is deleted before the program is moved.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{MutexGuard, TryLockError};
use std::time::{Duration, SystemTime};

use bathynomos_games::{GameId, SystemId};
use bathynomos_recipe::{Download, Kind, Layer, LayerPath, Offered, PlayerFile, Processor, Recipe};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::catalogues::CatalogueAddress;
use crate::cover::ArtFormat;
use crate::downloads;
use crate::fetch::FetchFailed;
use crate::files::{At, GameFile};
use crate::format;
use crate::import::{self, COPY_STAGING, CopyFailure, Failure, ImportEnd, Staging};
use crate::interrupt::{Interrupt, Interruption, REMOVAL_REPORTED_WITHIN};
use crate::library::{
    CONTENT_DIR, Error, Game, Installed, InstalledProgram, Library, Result, lock, remove_tree,
};
use crate::package;
use crate::parts::{self, Copying, Parts};
use crate::places::{Place, Root};
use crate::preparation;
use crate::recipe::{self, RecipeFile, RecipeFileError, TEXT_LIMIT};
use crate::scan::Reason;
use crate::tree::{self, Refusal, Unreadable};
use crate::whole::read_whole;
use crate::windows;

/// The directories of `content/`: what the recipe brings, what the player supplied, and of
/// that, what has no place in the program.
const BROUGHT_DIR: &str = "content";
const SUPPLIED_DIR: &str = "files";
const GIVEN_DIR: &str = "files/given";

/// How often an installation that waits for an import looks whether it ended.
const IMPORT_LOOKED_AT_EVERY: Duration = Duration::from_millis(100);

/// Where a recipe came from. A program is only updated without a question from there.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum RecipeOrigin {
    Drive,
    /// The list of BathynomOS's own apps, whatever carried the recipe: no other has their ids.
    BathynomosApps,
    Catalogue(CatalogueAddress),
}

impl RecipeOrigin {
    const DRIVE: &str = "drive";
    const BATHYNOMOS_APPS: &str = "bathynomos";
    /// No other origin has it in its name.
    const CATALOGUE: &str = "https://";

    /// That of a recipe that no catalogue offers.
    fn outside_catalogues(recipe: &Recipe) -> Self {
        match recipe.has_ids_of_bathynomos() {
            true => Self::BathynomosApps,
            false => Self::Drive,
        }
    }
}

impl From<RecipeOrigin> for String {
    fn from(origin: RecipeOrigin) -> Self {
        match origin {
            RecipeOrigin::Drive => RecipeOrigin::DRIVE.to_owned(),
            RecipeOrigin::BathynomosApps => RecipeOrigin::BATHYNOMOS_APPS.to_owned(),
            RecipeOrigin::Catalogue(address) => format!("{}{address}", RecipeOrigin::CATALOGUE),
        }
    }
}

/// A name that no origin has.
#[derive(Debug, thiserror::Error)]
#[error("{0:?} is not where a recipe comes from")]
pub struct UnknownOrigin(String);

impl TryFrom<String> for RecipeOrigin {
    type Error = UnknownOrigin;

    fn try_from(name: String) -> Result<Self, UnknownOrigin> {
        match name.as_str() {
            Self::DRIVE => Ok(Self::Drive),
            Self::BATHYNOMOS_APPS => Ok(Self::BathynomosApps),
            _ => name
                .strip_prefix(Self::CATALOGUE)
                .and_then(CatalogueAddress::parse)
                .map(Self::Catalogue)
                .ok_or(UnknownOrigin(name)),
        }
    }
}

/// A recipe that the console came across.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FoundRecipe {
    pub path: PathBuf,
    /// The SHA-256 of its file: another recipe can have the same id and revision.
    pub digest: [u8; 32],
    pub recipe: Recipe,
    pub origin: RecipeOrigin,
    pub parts: Parts,
    /// By the list of BathynomOS's own apps as it was when the recipe was read.
    pub offer: Offer,
}

/// Whether a recipe is still offered: only the list of BathynomOS's own apps takes one back, and
/// the console then installs it no more.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Offer {
    Current,
    /// The list has another recipe of the app.
    Outdated,
    /// The list has the app no more.
    Withdrawn,
}

impl FoundRecipe {
    /// Reads the recipe file at `path`. Nothing that it needs was looked for.
    pub(crate) fn read(path: &Path) -> Result<Self, RecipeFileError> {
        let recipe = RecipeFile::open(path)?.program_here()?;
        let digest = recipe::digest(path)?;
        Ok(Self {
            path: path.to_owned(),
            digest,
            origin: RecipeOrigin::outside_catalogues(&recipe),
            parts: Parts::none_of(&recipe),
            recipe,
            offer: Offer::Current,
        })
    }

    /// The program's cover, PNG or JPEG. `None` when the recipe has none or it cannot be read.
    /// Reads the drive: call it off the UI thread.
    pub fn read_cover(&self) -> Option<Vec<u8>> {
        recipe::read_cover(&self.path)
            .inspect_err(|error| warn!(path = %self.path.display(), %error, "cannot read a cover"))
            .ok()
            .flatten()
    }

    /// How many of its downloads and of the player's files `supplied` its drive has.
    pub fn brings(&self, supplied: &BTreeMap<String, PathBuf>) -> usize {
        let downloads = self
            .parts
            .downloads
            .iter()
            .filter(|found| !found.is_empty());
        let files = self.recipe.files.iter().zip(&self.parts.offered);
        let files = files.filter(|(file, offered)| {
            let path = supplied.get(&file.id);
            path.is_some_and(|path| offered.contains(path))
        });
        downloads.count() + files.count()
    }

    /// The first of its downloads that its drive lacks.
    pub fn lacks_download(&self) -> Option<&Download> {
        self.parts.lacking(&self.recipe.downloads)
    }

    /// The files on the drive that are its downloads, by their size and their name.
    pub(crate) fn brought(&self) -> impl Iterator<Item = &Path> {
        self.parts.brought(&self.recipe.downloads)
    }
}

/// What the console has for a recipe, which the player is told before it is installed.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Prospect {
    /// The program whose place it takes.
    pub known: Option<KnownProgram>,
    /// For each file that the player supplies, what the drives searched have of it.
    pub on_drives: Vec<Vec<PathBuf>>,
    /// The same of the games of the library.
    pub offered: Vec<Vec<FromGame>>,
    /// Where it goes.
    pub place: Place,
    pub sizes: InstallSizes,
}

/// A file, or a folder, of a game of the library.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FromGame {
    pub title: String,
    pub path: PathBuf,
}

/// The bytes of an installation.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct InstallSizes {
    /// Those copied: what is already on the storage is linked.
    pub copied: u64,
    /// Those written to the storage in all, what is unpacked and prepared included.
    pub room: u64,
}

/// How far an installation is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InstallProgress {
    /// `copied` of `total` bytes are on the console.
    Copying { copied: u64, total: u64 },
    /// Everything was copied, and is put together.
    Assembling,
    /// The program prepares the player's files, and says that it is so far, in thousandths.
    Preparing(u32),
}

/// Why a program was not installed.
#[derive(Debug)]
pub enum NotInstalled {
    Interrupted(Interruption),
    /// The console could not download what the recipe needs.
    NotDownloaded(FetchFailed),
    /// It is of one of BathynomOS's own apps, and their list has another in its place.
    Outdated,
    /// It is of one of BathynomOS's own apps, and their list has it no more.
    Withdrawn,
    /// The installer that the player answered ended without installing: what held it back
    /// still does.
    Closed,
    /// The engine of this name, which the console has, takes the same games.
    TakesGamesOf(String),
    /// No drive has this download, by its place in the recipe.
    LacksDownload(usize),
    /// The player did not supply this file, which the recipe requires.
    LacksFile(String),
    /// The drive does not have this file, which the player chose from one.
    DriveLacksFile(String),
    /// The program refused the player's files, and this is the end of what it said.
    Refused(String),
    Failed(Reason),
    Library(Error),
}

impl NotInstalled {
    /// Whether it may come from a drive that went, that of the files or that of `place`,
    /// which is told a little later.
    fn may_be_a_removal(&self, place: Place) -> bool {
        match self {
            Self::Failed(Reason::Unreadable) => true,
            // The programs that write there fail in their own way.
            Self::Failed(Reason::NotInstalled)
            | Self::NotDownloaded(FetchFailed::Failed)
            | Self::Refused(_)
            | Self::Library(_) => place != Place::Console,
            _ => false,
        }
    }

    /// The removal of a drive if it is what made an installation at `place` fail, which is
    /// waited for.
    pub(crate) fn or_removal(self, place: Place, interrupt: &Interrupt) -> Self {
        if !self.may_be_a_removal(place) {
            return self;
        }
        let interruption = interrupt.wait(REMOVAL_REPORTED_WITHIN);
        interruption.map_or(self, Self::Interrupted)
    }
}

impl From<Failure> for NotInstalled {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Skip(reason) => Self::Failed(reason),
            Failure::Hold(_) => Self::Closed,
            Failure::End(ImportEnd::Interrupted(interruption), _) => {
                Self::Interrupted(interruption)
            }
            Failure::End(ImportEnd::StorageFull | ImportEnd::Completed, _) => {
                Self::Failed(Reason::NotEnoughSpace)
            }
            Failure::Library(error) => Self::Library(error),
        }
    }
}

impl From<Error> for NotInstalled {
    fn from(error: Error) -> Self {
        match error {
            Error::DriveAway => Self::Interrupted(Interruption::DriveRemoved),
            error => Self::Library(error),
        }
    }
}

impl From<io::Error> for NotInstalled {
    fn from(error: io::Error) -> Self {
        Self::Library(error.into())
    }
}

/// A tree of the library that could not be written; what an archive held is refused where it
/// is unpacked.
impl From<Refusal> for NotInstalled {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Io { error, .. } => CopyFailure::Write(error).at(Path::new("")).into(),
            refusal => {
                warn!(%refusal, "the parts of a program do not go together");
                Self::Failed(Reason::NotInstalled)
            }
        }
    }
}

/// Where the file `name` of the player's goes for `place`, below `content/`; `place` itself
/// without a name.
fn below(place: &LayerPath, name: &str) -> String {
    let directory = format!("{SUPPLIED_DIR}/{}", place.layer.as_str());
    [directory.as_str(), &place.path, name]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

/// A program that the console has or had, as another version of it finds it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct KnownProgram {
    pub kind: Kind,
    pub origin: RecipeOrigin,
    pub revision: u64,
    /// Whether it is installed and its files are there: its drive can be away. The saves of
    /// one that was removed can still be there.
    pub installed: bool,
    /// The player's files that it has and that the other version can use, by their ids.
    pub files: BTreeMap<String, PathBuf>,
}

/// Where the file that the player supplied for `file` is in the directory `content`, under
/// `root`, of an installed program. On a drive, a link there could lead to what the console
/// keeps from programs, so none is followed.
fn supplied_in(content: &Path, file: &PlayerFile, root: &Root) -> Option<PathBuf> {
    let is_there = |path: &PathBuf| downloads::plain(path, root).is_ok_and(|it| it.is_some());
    match (&file.place, &file.offered) {
        (Some(bathynomos_recipe::Place::At(place)), _) => Some(content.join(below(place, ""))),
        (Some(bathynomos_recipe::Place::In(place)), Offered::Names(names)) => names
            .iter()
            .map(|name| content.join(below(place, name)))
            .find(is_there),
        (Some(bathynomos_recipe::Place::In(_)), _) => None,
        (None, _) => fs::read_dir(content.join(GIVEN_DIR))
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            // An id has no dot.
            .find(|path| path.file_prefix().is_some_and(|id| id == file.id.as_str())),
    }
    .filter(is_there)
}

/// Whether what the player supplied for `old` serves for `new`: it is offered there too, and
/// its place has kept as much of its name as the new one needs.
fn serves(old: &PlayerFile, new: &PlayerFile) -> bool {
    let all_in = |old: &[String], new: &[String]| old.iter().all(|one| new.contains(one));
    let is_offered = match (&old.offered, &new.offered) {
        (Offered::Names(old), Offered::Names(new)) => all_in(old, new),
        (Offered::Extensions(old), Offered::Extensions(new)) => all_in(old, new),
        (Offered::FolderWith(old), Offered::FolderWith(new)) => return old == new,
        _ => false,
    };
    let has_name = match (&new.place, &old.place) {
        (Some(bathynomos_recipe::Place::At(_)), _)
        | (_, Some(bathynomos_recipe::Place::In(_)))
        | (None, None) => true,
        // Only the extension is left of a file without a place, and nothing of the others.
        (Some(bathynomos_recipe::Place::In(_)), _)
        | (None, Some(bathynomos_recipe::Place::At(_))) => false,
    };
    is_offered && has_name
}

/// A file, or a folder, that the player supplies.
struct Supplied<'a> {
    file: &'a PlayerFile,
    path: &'a Path,
    /// Where it goes below `content/`.
    to: String,
    /// The files to take, by their paths below `to`; that of a file is empty.
    files: Vec<GameFile>,
    /// Whether they are on the storage already, where they are linked.
    linked: bool,
}

impl<'a> Supplied<'a> {
    fn new(
        file: &'a PlayerFile,
        path: &'a Path,
        storage: u64,
        interrupt: &Interrupt,
    ) -> Result<Self, NotInstalled> {
        let fail = |error| NotInstalled::from(CopyFailure::Package(error).at(path));
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let metadata = fs::metadata(path).map_err(|error| fail(package::from_io(error)))?;
        let files =
            if metadata.is_dir() {
                windows::files_in(path, interrupt).map_err(fail)?.ok_or(
                    NotInstalled::Interrupted(interrupt.get().unwrap_or(Interruption::Stopped)),
                )?
            } else {
                vec![GameFile {
                    path: String::new(),
                    found: crate::files::Found::on_drive(path.to_owned(), &metadata),
                    data: true,
                }]
            };
        let to = match (&file.place, &file.offered) {
            (Some(bathynomos_recipe::Place::At(place)), _) => below(place, ""),
            (Some(bathynomos_recipe::Place::In(place)), Offered::Names(names)) => {
                let spelled = names
                    .iter()
                    .find(|one| one.to_lowercase() == name.to_lowercase());
                below(place, spelled.unwrap_or(&name))
            }
            (Some(bathynomos_recipe::Place::In(place)), _) => below(place, &name),
            (None, _) if metadata.is_dir() => format!("{GIVEN_DIR}/{}", file.id),
            (None, _) => match format::extension_of(&name) {
                Some(extension) => format!("{GIVEN_DIR}/{}.{extension}", file.id),
                None => format!("{GIVEN_DIR}/{}", file.id),
            },
        };
        Ok(Self {
            file,
            path,
            to,
            files,
            linked: metadata.dev() == storage,
        })
    }

    /// The sizes of those to copy.
    fn copied(&self) -> impl Iterator<Item = u64> {
        let copied = self.files.iter().filter(|_| !self.linked);
        copied.map(|file| file.found.size)
    }
}

impl Library {
    /// Installs the program of `found` at `place`, which [`Library::install_sizes`] tells. It
    /// replaces the version that the console has, wherever that is. `supplied` has what the
    /// player supplies, a file or a folder for each id. The program must not run: the files
    /// under it would go. Blocks for as long as the copies take: call it off the UI thread.
    pub fn install_program(
        &self,
        found: &FoundRecipe,
        supplied: &BTreeMap<String, PathBuf>,
        place: Place,
        interrupt: &Interrupt,
        mut progress: impl FnMut(InstallProgress),
    ) -> Result<Game, NotInstalled> {
        let _import = self
            .wait_for_import(interrupt)
            .map_err(NotInstalled::Interrupted)?;
        self.importing.store(true, Ordering::Relaxed);
        let installed = self
            .root_of(place)
            .ok_or(NotInstalled::from(Error::DriveAway))
            .and_then(|root| {
                self.assemble(found, supplied, &root, interrupt, &mut progress)
                    .map_err(|failure| failure.or_removal(root.place, interrupt))
            });
        self.importing.store(false, Ordering::Relaxed);
        installed
    }

    /// Holds the import lock once no import has it.
    pub(crate) fn wait_for_import(
        &self,
        interrupt: &Interrupt,
    ) -> Result<MutexGuard<'_, ()>, Interruption> {
        loop {
            match self.import_lock.try_lock() {
                Ok(import) => return Ok(import),
                Err(TryLockError::Poisoned(import)) => return Ok(import.into_inner()),
                Err(TryLockError::WouldBlock) => {}
            }
            if let Some(interruption) = interrupt.wait(IMPORT_LOOKED_AT_EVERY) {
                return Err(interruption);
            }
        }
    }

    /// The recipe of an installed program; `None` for another game, or one that is damaged.
    pub fn recipe(&self, game: &Game) -> Option<Recipe> {
        game.program.as_ref()?;
        let (recipe, _) = self.program_in(game.id, &self.root_of(game.place)?)?;
        Some(recipe)
    }

    /// The recipe and the cover of the program `id` under `root`; `None` when it is not
    /// there or is damaged.
    pub(crate) fn program_in(
        &self,
        id: GameId,
        root: &Root,
    ) -> Option<(Recipe, Option<ArtFormat>)> {
        let dir = root.game_dir(&id);
        let recipe = recipe_in(id, &dir)?;
        let cover = recipe.cover.as_deref().and_then(ArtFormat::of_name);
        let cover = cover.filter(|art| {
            match root.place {
                Place::Console => dir.join(art.file_name()),
                Place::Drive(_) => self.cover_path(&id, *art),
            }
            .is_file()
        });
        Some((recipe, cover))
    }

    /// The directories where the program of `recipe` goes: those of the version that is
    /// there, or those of `place`, whose drive must be connected.
    fn root_for(&self, recipe: &Recipe, place: Place) -> Result<Root, Error> {
        let known = self.game(&GameId::of_recipe(&recipe.id))?;
        known
            .and_then(|known| self.root_of(known.place))
            .or_else(|| self.root_of(place))
            .ok_or(Error::DriveAway)
    }

    /// What the console has of the program that `recipe` installs. A recipe from a drive
    /// takes the place of a program, and its saves, only once the player agreed. `None` for
    /// one the console never had.
    pub fn known_program(&self, recipe: &Recipe) -> Result<Option<KnownProgram>, Error> {
        let id = GameId::of_recipe(&recipe.id);
        let Some(record) = self.program_record(&id)? else {
            return Ok(None);
        };
        let place = self.place_of(&id)?.unwrap_or_default();
        let root = self.root_of(place);
        let present = root.and_then(|root| Some((recipe_in(id, &root.game_dir(&id))?, root)));
        let old_files = present.iter().flat_map(|(present, root)| {
            let files = present.files.iter();
            files.map(move |file| (file, root))
        });
        let files = old_files.filter_map(|(old, root)| {
            recipe
                .files
                .iter()
                .find(|new| new.id == old.id && serves(old, new))?;
            let content = root.game_dir(&id).join(CONTENT_DIR);
            Some((old.id.clone(), supplied_in(&content, old, root)?))
        });
        Ok(Some(KnownProgram {
            kind: record.kind,
            origin: record.origin,
            revision: record.revision,
            installed: present.is_some(),
            files: files.collect(),
        }))
    }

    /// The program of the recipe `id` and its revision, while it is installed.
    pub fn installed_program(&self, id: &str) -> Result<Option<(Game, u64)>, Error> {
        let id = GameId::of_recipe(id);
        let record = self.program_record(&id)?;
        Ok(self.game(&id)?.zip(record.map(|record| record.revision)))
    }

    /// What the console has for `recipe`, whose program is asked for at `place`, and what the
    /// drives mounted at `mounts` have of the player's. `None` once `interrupt` is set. Blocks
    /// on the storage: call it off the UI thread.
    pub fn prospect(
        &self,
        recipe: &Recipe,
        place: Place,
        mounts: &[PathBuf],
        interrupt: &Interrupt,
    ) -> Result<Option<Prospect>, Error> {
        let root = self.root_for(recipe, place)?;
        let mut on_drives = vec![Vec::new(); recipe.files.len()];
        if !recipe.files.is_empty() {
            let Some(parts) = parts::find_parts(&[recipe.into()], mounts, interrupt) else {
                return Ok(None);
            };
            on_drives = parts.into_iter().flat_map(|parts| parts.offered).collect();
        }
        let mut offered = vec![Vec::new(); recipe.files.len()];
        for game in self.games()? {
            if game.program.is_some() || recipe.files.is_empty() {
                continue;
            }
            // The directory is that of the game, which a drive has below its root.
            let Some(root) = self.root_of(game.place) else {
                continue;
            };
            let content = vec![(root.game_dir(&game.id), 1)];
            let found = parts::find_parts_below(&[recipe.into()], content, &Interrupt::new());
            let of_game = found.into_iter().flatten().flat_map(|parts| parts.offered);
            for (offered, paths) in offered.iter_mut().zip(of_game) {
                let own = paths
                    .into_iter()
                    .filter(|path| Some(path) != game.cover.as_ref());
                offered.extend(own.map(|path| FromGame {
                    title: game.title.clone(),
                    path,
                }));
            }
        }
        Ok(Some(Prospect {
            known: self.known_program(recipe)?,
            on_drives,
            offered,
            place: root.place,
            sizes: self.sizes(recipe, &[], &root)?,
        }))
    }

    /// Where to install a program asked for at `place`, which is where a version of it is if
    /// that is within reach, and the bytes that it takes. Blocks on the drives.
    pub fn install_sizes(
        &self,
        recipe: &Recipe,
        supplied: &BTreeMap<String, PathBuf>,
        place: Place,
    ) -> Result<(Place, InstallSizes), NotInstalled> {
        let root = self.root_for(recipe, place)?;
        let supplied = self.supplied(recipe, supplied, &root, &Interrupt::new())?;
        Ok((root.place, self.sizes(recipe, &supplied, &root)?))
    }

    fn sizes(
        &self,
        recipe: &Recipe,
        supplied: &[Supplied<'_>],
        root: &Root,
    ) -> Result<InstallSizes, Error> {
        let copied: Vec<_> = supplied.iter().flat_map(Supplied::copied).collect();
        let space = import::space(&root.path)?;
        Ok(InstallSizes {
            copied: copied
                .iter()
                .copied()
                .fold(parts::size(&recipe.downloads), u64::saturating_add),
            room: copied
                .into_iter()
                .map(|size| space.taken_by(size))
                .fold(parts::room(&recipe.downloads), u64::saturating_add)
                .saturating_add(recipe.preparation_space.unwrap_or_default()),
        })
    }

    /// What the player supplies for `recipe`, which must have every file that it requires.
    fn supplied<'a>(
        &self,
        recipe: &'a Recipe,
        supplied: &'a BTreeMap<String, PathBuf>,
        root: &Root,
        interrupt: &Interrupt,
    ) -> Result<Vec<Supplied<'a>>, NotInstalled> {
        let storage = fs::metadata(&root.path)?.dev();
        recipe
            .files
            .iter()
            .filter_map(|file| match supplied.get(&file.id) {
                Some(path) if self.has_lost(path) => {
                    Some(Err(NotInstalled::LacksFile(file.id.clone())))
                }
                Some(path) => Some(Supplied::new(file, path, storage, interrupt)),
                None if file.optional => None,
                None => Some(Err(NotInstalled::LacksFile(file.id.clone()))),
            })
            .collect()
    }

    fn assemble(
        &self,
        found: &FoundRecipe,
        supplied: &BTreeMap<String, PathBuf>,
        root: &Root,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(InstallProgress),
    ) -> Result<Game, NotInstalled> {
        let recipe = &found.recipe;
        self.check_installable(recipe)?;
        self.check_offer(found)?;
        self.check_supplied(found, supplied)?;
        let supplied = self.supplied(recipe, supplied, root, interrupt)?;
        let sizes = self.sizes(recipe, &supplied, root)?;
        let downloaded = found.parts.downloaded(&recipe.downloads, root);
        self.make_room(root, sizes.room.saturating_sub(downloaded))?;
        let staging = Staging::create(&root.incoming_dir(), COPY_STAGING)?;
        let content = staging.path().join(CONTENT_DIR);
        let work = staging.path().join("work");
        fs::create_dir(&work)?;
        fs::create_dir(&content)?;
        tree::create(&content, &brought(Layer::Home))?;
        let program = tree::create(&content, &brought(Layer::Program))?;

        let mut file = parts::take_recipe(&found.path, found.digest, &work)?;
        // A drive may answer one read otherwise than the next.
        let checked = file.program_here();
        if checked.map_err(|error| NotInstalled::Failed(error.into()))? != *recipe {
            return Err(NotInstalled::Failed(Reason::Damaged));
        }

        let mut copying = Copying {
            interrupt,
            progress,
            copied: 0,
            total: sizes.copied.saturating_sub(downloaded),
        };
        copying.tell();
        let downloads = parts::fetch(&recipe.downloads, &found.parts, root, &work, &mut copying)?;
        for supplied in &supplied {
            self.supply(supplied, &content, &mut copying)?;
        }

        (copying.progress)(InstallProgress::Assembling);
        self.bring(
            &recipe.downloads,
            &downloads,
            root.place,
            &program,
            interrupt,
        )?;
        parts::lay_own_files(&mut file, |layer| content.join(brought(layer)), &work)?;
        fs::write(content.join(bathynomos_recipe::RECIPE), &file.text)?;
        let cover = write_cover(&mut file, recipe, staging.path())?;
        remove_tree(&work)?;
        if let Some(space) = recipe.preparation_space {
            let Some(preparer) = &self.preparer else {
                return Err(NotInstalled::Failed(Reason::NotInstalled));
            };
            let progress = &mut |thousandths| {
                (copying.progress)(InstallProgress::Preparing(thousandths));
            };
            progress(0);
            preparation::prepare(
                preparer.as_ref(),
                &content.join(bathynomos_recipe::RECIPE),
                root.place,
                &content,
                space,
                interrupt,
                progress,
            )?;
        }

        self.move_in(found, cover, root, staging, interrupt)
    }

    /// Copies those of `files`, what the player supplies for `recipe`, that are on a drive
    /// into the directory `into`, each under its name in a directory of its id.
    pub(crate) fn copy_supplied(
        &self,
        recipe: &Recipe,
        files: &BTreeMap<String, PathBuf>,
        into: &Path,
        root: &Root,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), NotInstalled> {
        let storage = fs::metadata(&root.path)?.dev();
        let mut supplied = Vec::new();
        for file in &recipe.files {
            if let Some(path) = files.get(&file.id)
                && !self.is_ours(path)
            {
                supplied.push(Supplied::new(file, path, storage, interrupt)?);
            }
        }
        let sizes = supplied.iter().flat_map(|supplied| &supplied.files);
        let total = sizes.fold(0u64, |total, file| total.saturating_add(file.found.size));
        self.make_room_beside_import(root, total)?;
        let mut copying = Copying {
            interrupt,
            progress: &mut |told| {
                if let InstallProgress::Copying { copied, .. } = told {
                    progress(copied);
                }
            },
            copied: 0,
            total,
        };
        for supplied in &supplied {
            let name = supplied.path.file_name().unwrap_or_default();
            let place = into.join(&supplied.file.id).join(name);
            for file in &supplied.files {
                let At::File(from) = &file.found.at else {
                    continue;
                };
                let to = match file.path.as_str() {
                    "" => place.clone(),
                    path => place.join(path),
                };
                fs::create_dir_all(to.parent().unwrap_or(into))?;
                copying.copy(from, &to, file.found.size)?;
            }
        }
        Ok(rustix::fs::syncfs(File::open(into)?).map_err(io::Error::from)?)
    }

    /// Puts what the player supplies in its place, without a copy where it can be linked.
    fn supply(
        &self,
        supplied: &Supplied<'_>,
        content: &Path,
        copying: &mut Copying<'_>,
    ) -> Result<(), NotInstalled> {
        info!(id = supplied.file.id, path = %supplied.path.display(), "a file of the player's");
        for file in &supplied.files {
            let At::File(from) = &file.found.at else {
                continue;
            };
            let to = match file.path.as_str() {
                "" => supplied.to.clone(),
                path => format!("{}/{path}", supplied.to),
            };
            let (directory, name) = tree::split(&to);
            let to = tree::create(content, directory)?.join(name);
            // Where it cannot be linked, the copy tells what is wrong.
            if !supplied.linked || fs::hard_link(from, &to).is_err() {
                if supplied.linked {
                    copying.total += file.found.size;
                }
                copying
                    .copy(from, &to, file.found.size)
                    .map_err(|failure| {
                        if self.has_lost(from) {
                            NotInstalled::LacksFile(supplied.file.id.clone())
                        } else {
                            failure.into()
                        }
                    })?;
                tree::set_file_mode(&to, false)?;
            }
        }
        Ok(())
    }

    /// Whether `path` was a file of a game that has just been removed from the library.
    fn has_lost(&self, path: &Path) -> bool {
        self.is_ours(path) && !path.exists()
    }

    /// Whether `path` is that of a file of the library, on the console or on a drive for games.
    pub fn is_ours(&self, path: &Path) -> bool {
        self.roots().iter().any(|root| path.starts_with(&root.path))
    }

    /// Refuses a recipe of one of BathynomOS's own apps that their list took back.
    pub(crate) fn check_offer(&self, found: &FoundRecipe) -> Result<(), NotInstalled> {
        match self.offer_of(found) {
            Offer::Current => Ok(()),
            Offer::Outdated => Err(NotInstalled::Outdated),
            Offer::Withdrawn => Err(NotInstalled::Withdrawn),
        }
    }

    /// Refuses a recipe that this console cannot install, whatever the files.
    pub(crate) fn check_installable(&self, recipe: &Recipe) -> Result<(), NotInstalled> {
        self.check_kind(recipe)?;
        self.check_means(recipe)
    }

    /// Refuses a recipe that would make an app of a game, or a game of an app, even one that
    /// is no longer installed: its saves and its history stay.
    fn check_kind(&self, recipe: &Recipe) -> Result<(), NotInstalled> {
        let known = self.program_record(&GameId::of_recipe(&recipe.id))?;
        if known.is_some_and(|known| known.kind != recipe.kind) {
            warn!(id = recipe.id, "a recipe changes the type of its program");
            return Err(NotInstalled::Failed(Reason::NotInstalled));
        }
        Ok(())
    }

    /// Refuses what no longer is what its recipe describes, as when another drive took the
    /// place of the one the player chose from.
    fn check_supplied(
        &self,
        found: &FoundRecipe,
        supplied: &BTreeMap<String, PathBuf>,
    ) -> Result<(), NotInstalled> {
        for (file, offered) in found.recipe.files.iter().zip(&found.parts.offered) {
            if let Some(path) = supplied.get(&file.id)
                && !self.is_ours(path)
                && !offered.contains(path)
            {
                return Err(NotInstalled::DriveLacksFile(file.id.clone()));
            }
        }
        Ok(())
    }

    /// Refuses a recipe that needs what this console has no program for.
    fn check_means(&self, recipe: &Recipe) -> Result<(), NotInstalled> {
        if !self.unpacks(&recipe.downloads)
            || recipe.preparation_space.is_some() && self.preparer.is_none()
        {
            warn!(
                id = recipe.id,
                "nothing unpacks or prepares what a recipe brings"
            );
            return Err(NotInstalled::Failed(Reason::NotInstalled));
        }
        Ok(())
    }

    /// Records the program and moves it into the library, in place of the version there.
    fn move_in(
        &self,
        found: &FoundRecipe,
        cover: Option<ArtFormat>,
        root: &Root,
        staging: Staging,
        interrupt: &Interrupt,
    ) -> Result<Game, NotInstalled> {
        let recipe = &found.recipe;
        let id = GameId::of_recipe(&recipe.id);
        let game = Installed {
            size: tree::measure(&staging.path().join(CONTENT_DIR), Unreadable::Fail)?.bytes,
            program: Some(InstalledProgram {
                kind: recipe.kind,
                origin: found.origin.clone(),
                revision: recipe.revision,
                touch: recipe.touch,
            }),
            ..of_recipe(id, recipe, cover, SystemTime::now())
        };
        staging.sync_all()?;
        let _commit = lock(&self.commit_lock);
        if interrupt.is_stopped() {
            return Err(NotInstalled::Interrupted(Interruption::Stopped));
        }
        let known = self.game(&id)?;
        if known.is_some() {
            info!(game = %id, revision = recipe.revision, "a program takes the place of another version");
        }
        self.place_cover(&id, cover, root, &staging)?;
        let installed = self.put_in_place(&game, None, root, staging, known.as_ref())?;
        if let Place::Drive(_) = root.place {
            self.delete_other_covers(&id, cover);
        }
        Ok(installed)
    }
}

/// The record of the program `recipe` installs.
pub(crate) fn of_recipe(
    id: GameId,
    recipe: &Recipe,
    cover: Option<ArtFormat>,
    added: SystemTime,
) -> Installed<'_> {
    Installed {
        id,
        system: SystemId::Native,
        title: recipe.title.in_language("en"),
        extension: "toml",
        entry: Some(bathynomos_recipe::RECIPE),
        is_setup: false,
        cover,
        size: 0,
        added,
        disc_files: &[],
        program: Some(InstalledProgram {
            kind: recipe.kind,
            origin: RecipeOrigin::outside_catalogues(recipe),
            revision: recipe.revision,
            touch: recipe.touch,
        }),
    }
}

fn write_cover(
    file: &mut RecipeFile,
    recipe: &Recipe,
    directory: &Path,
) -> Result<Option<ArtFormat>, NotInstalled> {
    let Some(name) = &recipe.cover else {
        return Ok(None);
    };
    let (Some(art), Some(index)) = (ArtFormat::of_name(name), file.archive.index_for_name(name))
    else {
        return Err(NotInstalled::Failed(Reason::Damaged));
    };
    parts::extract(&mut file.archive, index, &directory.join(art.file_name()))?;
    Ok(Some(art))
}

/// The directory, below `content/`, of what the recipe brings to a layer of its program.
fn brought(layer: Layer) -> String {
    format!("{BROUGHT_DIR}/{}", layer.as_str())
}

/// The recipe of the program `id`, whose directory in the library is `dir`. On a drive, it may
/// be anything.
fn recipe_in(id: GameId, dir: &Path) -> Option<Recipe> {
    let path = dir.join(CONTENT_DIR).join(bathynomos_recipe::RECIPE);
    let text = match read_whole(&path, TEXT_LIMIT) {
        Ok(bytes) => String::from_utf8(bytes)
            .inspect_err(|error| warn!(%id, %error, "the recipe of a program is not text"))
            .ok()?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => {
            warn!(%id, %error, "cannot read the recipe of a program");
            return None;
        }
    };
    let recipe = Recipe::parse(&text)
        .inspect_err(|error| warn!(%id, %error, "cannot read the recipe of a program"))
        .ok()?
        .on(Processor::HERE)?;
    (GameId::of_recipe(&recipe.id) == id).then_some(recipe)
}
