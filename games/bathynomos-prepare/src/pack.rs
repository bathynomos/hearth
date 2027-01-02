//! Writing the package of a game, and reading it back as the console does.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write as _};
use std::ops::Range;
use std::path::{Path, PathBuf};

use bathynomos_game_files::catalog::Catalog;
use bathynomos_game_files::files::{At, Found, GameFile};
use bathynomos_game_files::format::{GameFormat, PACKAGE_EXTENSION};
use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_game_files::package::{
    CENTRAL_DIRECTORY_LIMIT, ENTRY_LIMIT, FORMAT, MANIFEST, PackageError,
};
use bathynomos_game_files::scan::{FoundGame, Source};
use bathynomos_game_files::title;
use bathynomos_game_files::titles::Holds;
use bathynomos_id::{GameId, SystemId};
use flate2::Compression;
use flate2::write::DeflateEncoder;
use serde::Serialize;
use tempfile::{NamedTempFile, TempDir, TempPath};
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, System, ZipWriter};

use crate::copy::{Digests, copy, read};
use crate::cover::{self, CoverError};
use crate::names::is_device;
use crate::patch::{Patch, PatchError, Verified};
use crate::search::{reason, search};

/// The folder of the game's files in a package.
const FOLDER: &str = "game";

/// How much of a file is compressed to know whether the rest is worth it.
const SAMPLE: usize = 1 << 20;

/// Above this size, a file has room for 64-bit sizes in the archive: below the 4 GiB that 32
/// bits count, since compression can make a file a little larger.
const LARGE: u64 = 4_000_000_000;

/// Longest name of a package, in bytes, without its extension: file systems keep 255.
const NAME_LIMIT: usize = 200;

/// Why a package was not made. The sentences are for the player.
#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("stopped")]
    Stopped,
    #[error("the game cannot be read")]
    Game(#[source] io::Error),
    /// Its archive is damaged, for example.
    #[error("{}", reason(*.0))]
    Source(#[from] PackageError),
    #[error("the files of the game changed meanwhile")]
    Changed,
    #[error("an installer needs no preparation: copy it to the drive as it is")]
    Installer,
    /// What its console installs beside a game.
    #[error("an update or an add-on needs no preparation: copy it to the drive as it is")]
    GoesWithAGame,
    #[error("the game has too many files for a package: copy its folder to the drive as it is")]
    TooManyFiles,
    #[error("the title is empty")]
    NoTitle,
    #[error(transparent)]
    Cover(#[from] CoverError),
    #[error(transparent)]
    Patch(#[from] PatchError),
    #[error("a patch goes on a cartridge or on one disc, an .iso or a .cue with its tracks")]
    NotPatchable,
    #[error(
        "a patch does not go on a compressed disc: turn it into a .cue with its tracks, or an \
         .iso, first"
    )]
    CompressedDisc,
    /// A Nintendo 3DS installs it, and a patch counts the bytes of the game in it.
    #[error("a patch does not go on a .cia: give the game as a .3ds or a .cxi")]
    InstallableTitle,
    #[error("the package cannot go in the folder of the game: choose another one")]
    OutputInGame,
    #[error("the package cannot be written")]
    Output(#[source] io::Error),
    #[error("{} is already there", .0.display())]
    AlreadyThere(PathBuf),
    /// Its files are those of a game that was just prepared.
    #[error("this is the same game as {}", .0.display())]
    SameGame(PathBuf),
    /// A fault of this program, or of the disk it wrote to.
    #[error("the package was not read back as it was written")]
    NotReadBack,
}

/// What a package is made of.
#[derive(Clone, Copy, Debug)]
pub struct Order<'a> {
    pub game: &'a FoundGame,
    /// In place of the title found for the game.
    pub title: Option<&'a str>,
    /// An image in place of the one found with the game.
    pub cover: Option<&'a Path>,
    /// A patch to apply to the game.
    pub patch: Option<&'a Path>,
}

/// A package that was made.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Packed {
    pub path: PathBuf,
    pub title: String,
    /// The id that the game has on the console.
    pub id: GameId,
    /// What is known of the result of the patch, if there was one.
    pub patched: Option<Verified>,
}

/// Makes packages in one folder.
pub struct Packer {
    output: PathBuf,
    disc_reader: PathBuf,
    catalog: Catalog,
    /// Whether a package takes the place of a file with its name.
    replaces: bool,
    /// Where the games to pack are, which only their own package may replace.
    sources: HashSet<PathBuf>,
    /// The files it made, lowercase, since many drives do not tell case apart.
    names: HashSet<String>,
    /// The packages it made, by the game and its title.
    made: HashMap<(GameId, String), PathBuf>,
}

/// `bathynomos.toml`, as it is written.
#[derive(Serialize)]
struct Manifest<'a> {
    format: u32,
    title: &'a str,
    system: &'a str,
    game: String,
    folder: Option<&'static str>,
    cover: Option<String>,
}

/// The files of a game, on their way into a package.
struct Files {
    files: Vec<GameFile>,
    /// Where the game is in its only file, when that holds more.
    within: Option<Range<u64>>,
    format: GameFormat,
    patched: Option<Verified>,
    /// The digest that names the game in the catalog, when the files are no longer those
    /// that it knows.
    original: Option<[u8; 20]>,
}

impl Packer {
    /// Packages go to the folder `output`. `disc_reader` is the program that reads CHD files,
    /// and `catalog` the folder of the lists of titles, which may lack some or all of them.
    /// When a package `replaces` a file with its name, that is never one of the other `games`,
    /// all those that this will pack.
    pub fn new(
        output: &Path,
        disc_reader: &Path,
        catalog: &Path,
        replaces: bool,
        games: &[FoundGame],
    ) -> Self {
        Self {
            output: output.to_owned(),
            disc_reader: disc_reader.to_owned(),
            catalog: Catalog::new(catalog),
            replaces,
            sources: games.iter().map(|game| game.path().to_owned()).collect(),
            names: HashSet::new(),
            made: HashMap::new(),
        }
    }

    /// Never replaces these files of the player either.
    pub fn spare(&mut self, files: &[PathBuf]) {
        let files = files.iter().filter_map(|file| fs::canonicalize(file).ok());
        self.sources.extend(files);
    }

    /// Makes one package, which appears in the folder once it was read back. `progress` gets
    /// how many bytes of how many are done.
    pub fn pack(
        &mut self,
        order: Order<'_>,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<Packed, PackError> {
        let cover = match order.cover {
            Some(path) => Some(cover::read(path)?),
            // As on the console, an image that is only beside the game never costs the game.
            None => cover::of_game(order.game),
        };
        if matches!(&order.game.source, Source::Folder { path } if holds(path, &self.output)) {
            return Err(PackError::OutputInGame);
        }
        fs::create_dir_all(&self.output).map_err(PackError::Output)?;
        let work = TempDir::with_prefix_in(".bathynomos-prepare-", &self.output)
            .map_err(PackError::Output)?;
        let files = files_of(order, work.path(), interrupt)?;

        // The package is written, then read.
        let total = 2 * files.files.iter().map(|file| file.found.size).sum::<u64>();
        let mut done = 0;
        let mut progress = |bytes| {
            done += bytes;
            progress(done, total);
        };

        let written = work
            .path()
            .join("package")
            .with_extension(PACKAGE_EXTENSION);
        let mut writer = PackageWriter::create(&written)?;
        let cover_name = match &cover {
            Some((art, image)) => {
                let name = art.file_name();
                writer.add(&name, image.len() as u64, false, |writer| {
                    writer.write_all(image).map_err(PackError::Output)
                })?;
                Some(name)
            }
            None => None,
        };
        let mut archive = order.game.open_archive()?;
        let mut digests = Vec::new();
        for file in &files.files {
            let within = files.within.clone();
            digests.push(read(file, within, archive.as_mut(), |source| {
                let mut sample = Vec::new();
                source
                    .take(SAMPLE as u64)
                    .read_to_end(&mut sample)
                    .map_err(PackError::Game)?;
                let name = format!("{FOLDER}/{}", file.path);
                writer.add(&name, file.found.size, shrinks(&sample)?, |writer| {
                    let mut source = sample.as_slice().chain(source);
                    copy(
                        &mut source,
                        writer,
                        file.found.size,
                        interrupt,
                        &mut progress,
                    )
                })
            })?);
        }
        // It may be the package that this one replaces.
        drop(archive);
        let title = self.title(order, &files, &digests)?;
        let data = files.files.iter().zip(&digests);
        let data = data.filter(|(file, _)| file.data);
        let id = GameId::of_files(data.map(|(_, digests)| digests.sha256).collect());
        let game = (id, title);
        if let Some(path) = self.made.get(&game) {
            return Err(PackError::SameGame(path.clone()));
        }
        let (id, title) = game;
        let entry = files.files.first().ok_or(PackError::Changed)?;
        writer.finish(&Manifest {
            format: FORMAT,
            title: &title,
            system: files.format.system.as_str(),
            game: format!("{FOLDER}/{}", entry.path),
            folder: (files.format.system == SystemId::Pc).then_some(FOLDER),
            cover: cover_name,
        })?;

        self.read_back(&written, &title, &files, &digests, interrupt, &mut progress)?;
        let path = self.put_in_place(written, &title, files.format.system, order.game)?;
        self.made.insert((id, title.clone()), path.clone());
        Ok(Packed {
            path,
            title,
            id,
            patched: files.patched,
        })
    }

    /// Copies an update or an add-on to the folder, which is all that it needs: under its own
    /// name, with a number if another has it. `progress` gets how many bytes of how many are done.
    pub fn copy(
        &mut self,
        addition: &FoundGame,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<PathBuf, PackError> {
        let source = addition.path();
        let name = source.file_name().ok_or(PackError::Changed)?;
        let own = Path::new(name);
        let (stem, extension) = (own.file_stem(), own.extension());
        let mut source = File::open(source).map_err(PackError::Game)?;
        let size = source.metadata().map_err(PackError::Game)?.len();
        fs::create_dir_all(&self.output).map_err(PackError::Output)?;
        let mut written = NamedTempFile::with_prefix_in(".bathynomos-prepare-", &self.output)
            .map_err(PackError::Output)?;
        let mut done = 0;
        copy(&mut source, &mut written, size, interrupt, &mut |bytes| {
            done += bytes;
            progress(done, size);
        })?;
        written.as_file().sync_all().map_err(PackError::Output)?;
        let mut path = self.output.join(name);
        let mut number = 2;
        while self.names.contains(&lowercase(&path))
            || self.replaces && self.is_another(&path, addition)
        {
            let mut name = stem.unwrap_or_default().to_owned();
            name.push(format!(" ({number})"));
            if let Some(extension) = extension {
                name.push(".");
                name.push(extension);
            }
            path.set_file_name(name);
            number += 1;
        }
        self.place(written.into_temp_path(), &path)?;
        self.names.insert(lowercase(&path));
        Ok(path)
    }

    /// Gives a file that was written its name, which another one keeps unless it is to be
    /// replaced.
    fn place(&self, written: TempPath, path: &Path) -> Result<(), PackError> {
        let placed = if self.replaces {
            written.persist(path)
        } else {
            written.persist_noclobber(path)
        };
        placed.map_err(|error| match error.error.kind() {
            io::ErrorKind::AlreadyExists => PackError::AlreadyThere(path.to_owned()),
            _ => PackError::Output(error.error),
        })
    }

    /// The title of the package: what the player wrote, what the package at the source says,
    /// that of the catalog, or that of the file.
    fn title(
        &mut self,
        order: Order<'_>,
        files: &Files,
        digests: &[Digests],
    ) -> Result<String, PackError> {
        let given = order.title.or(match &order.game.source {
            Source::Package { package, .. } => Some(package.title.as_str()),
            _ => None,
        });
        if let Some(given) = given {
            return Some(title::sanitize(given))
                .filter(|title| !title.is_empty())
                .ok_or(PackError::NoTitle);
        }
        let data = files.files.iter().zip(digests).find(|(file, _)| file.data);
        let known = files
            .original
            .or(data.map(|(_, digests)| digests.sha1))
            .and_then(|sha1| self.catalog.title(files.format.system, &sha1));
        Some(known.unwrap_or_else(|| order.game.title().to_owned()))
            .filter(|title| !title.is_empty())
            .ok_or(PackError::NoTitle)
    }

    /// Reads the package as the console does, and compares all it holds with what was
    /// written.
    fn read_back(
        &self,
        package: &Path,
        title: &str,
        files: &Files,
        digests: &[Digests],
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), PackError> {
        let Some(written) =
            search(package, &[], &self.disc_reader, interrupt).map_err(PackError::Output)?
        else {
            return Err(PackError::Stopped);
        };
        let [game] = &written.games[..] else {
            return Err(PackError::NotReadBack);
        };
        let found = parts(game)?;
        if game.title() != title
            || game.system() != files.format.system
            || found.len() != files.files.len()
        {
            return Err(PackError::NotReadBack);
        }
        let mut archive = game.open_archive()?;
        for file in &found {
            let digests = files
                .files
                .iter()
                .zip(digests)
                .find_map(|(written, digests)| (written.path == file.path).then_some(digests));
            let read = read(file, None, archive.as_mut(), |source| {
                copy(
                    source,
                    &mut io::sink(),
                    file.found.size,
                    interrupt,
                    progress,
                )
            });
            match read {
                Ok(read) if Some(&read) == digests => {}
                Err(PackError::Stopped) => return Err(PackError::Stopped),
                _ => return Err(PackError::NotReadBack),
            }
        }
        if game.has_cover() && game.read_cover().is_none() {
            return Err(PackError::NotReadBack);
        }
        Ok(())
    }

    /// Gives the package its name, and its place in the folder. Of several games with one
    /// title, the next ones have their system in their name, then a number.
    fn put_in_place(
        &mut self,
        written: PathBuf,
        title: &str,
        system: SystemId,
        game: &FoundGame,
    ) -> Result<PathBuf, PackError> {
        let title = file_name(title);
        let mut name = title.clone();
        let mut number = 1;
        while self.names.contains(&lowercase(&self.path_of(&name)))
            || self.replaces && self.is_another(&self.path_of(&name), game)
        {
            name = match number {
                1 => format!("{title} ({system})"),
                _ => format!("{title} ({system} {number})"),
            };
            number += 1;
        }
        let path = self.path_of(&name);
        let written = TempPath::try_from_path(written).map_err(PackError::Output)?;
        self.place(written, &path)?;
        self.names.insert(lowercase(&path));
        Ok(path)
    }

    fn path_of(&self, name: &str) -> PathBuf {
        self.output.join(format!("{name}.{PACKAGE_EXTENSION}"))
    }

    /// Whether there is another game to pack than `game` at `path`.
    fn is_another(&self, path: &Path, game: &FoundGame) -> bool {
        fs::canonicalize(path).is_ok_and(|path| path != game.path() && self.sources.contains(&path))
    }
}

fn lowercase(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// Whether the path `inner`, which may not exist yet, is in the folder `outer`.
fn holds(outer: &Path, inner: &Path) -> bool {
    let Ok(inner) = std::path::absolute(inner) else {
        return false;
    };
    let existing = inner
        .ancestors()
        .find_map(|path| fs::canonicalize(path).ok());
    existing.is_some_and(|path| path.starts_with(outer))
}

/// The files of a game, the one the engine opens first.
fn parts(game: &FoundGame) -> Result<Vec<GameFile>, PackError> {
    if !game.files.is_empty() {
        return Ok(game.files.clone());
    }
    let at = match &game.source {
        Source::File { path } => At::File(path.clone()),
        Source::ZipEntry { entry, .. } => At::Entry(entry.index),
        Source::Package { package, .. } => At::Entry(package.game.index),
        Source::Folder { .. } | Source::Installer { .. } => return Err(PackError::Changed),
    };
    Ok(vec![GameFile {
        path: game.file_on_console(),
        found: Found {
            at,
            size: game.size(),
            version: 0,
        },
        data: true,
    }])
}

/// The files that go in the package, after the patch if there is one. `work` is a folder for
/// what is made on the way.
fn files_of(order: Order<'_>, work: &Path, interrupt: &Interrupt) -> Result<Files, PackError> {
    if matches!(&order.game.source, Source::Installer { .. }) {
        return Err(PackError::Installer);
    }
    let within = match &order.game.holds {
        Holds::Game(_) => None,
        Holds::GameIn(_, part) => Some(part.clone()),
        Holds::Title(_) => return Err(PackError::GoesWithAGame),
    };
    let mut files = Files {
        files: parts(order.game)?,
        within,
        format: order.game.format.clone(),
        patched: None,
        original: None,
    };
    // Those of the manifest and of the cover come on top.
    let entries = files.files.len() as u64 + 2;
    let headers: usize = files.files.iter().map(|file| 128 + file.path.len()).sum();
    if entries > ENTRY_LIMIT || headers as u64 > CENTRAL_DIRECTORY_LIMIT {
        return Err(PackError::TooManyFiles);
    }
    if let Some(patch) = order.patch {
        apply(patch, order.game, &mut files, work, interrupt)?;
    }
    Ok(files)
}

/// Replaces the data of the game with what the patch makes of it: a cartridge, a disc in one
/// file, or the first track of a disc, which holds its program.
fn apply(
    patch: &Path,
    game: &FoundGame,
    files: &mut Files,
    work: &Path,
    interrupt: &Interrupt,
) -> Result<(), PackError> {
    if files.within.is_some() {
        return Err(PackError::InstallableTitle);
    }
    // What a patch changes is the disc, not the file that compresses it.
    match files.format.extension.as_ref() {
        "chd" | "cso" | "ciso" | "gcz" | "rvz" | "wbfs" | "wia" => {
            return Err(PackError::CompressedDisc);
        }
        // Their program is in no first track, or in the format of another tool.
        "cdi" | "gdi" => return Err(PackError::NotPatchable),
        _ if files.format.is_set() || files.format.system == SystemId::Pc => {
            return Err(PackError::NotPatchable);
        }
        _ => {}
    }
    let file = files
        .files
        .iter_mut()
        .find(|file| file.data)
        .ok_or(PackError::NotPatchable)?;
    let mut patch = Patch::open(patch)?;
    let mut archive = game.open_archive()?;
    let unpacked = work.join("original");
    let digests = read(file, None, archive.as_mut(), |source| {
        let mut destination: Box<dyn io::Write> = match &file.found.at {
            At::File(_) => Box::new(io::sink()),
            _ => Box::new(File::create_new(&unpacked).map_err(PackError::Output)?),
        };
        let size = file.found.size;
        copy(source, &mut destination, size, interrupt, &mut |_| {})
    })?;
    let original = match &file.found.at {
        At::File(path) => path,
        _ => &unpacked,
    };
    let patched = work.join("patched");
    let mut output = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&patched)
        .map_err(PackError::Output)?;
    let applied = patch.apply(original, &mut output, interrupt);
    files.patched = Some(match applied {
        Err(PatchError::Stopped) => return Err(PackError::Stopped),
        applied => applied?,
    });
    files.original = Some(digests.sha1);
    let metadata = output.metadata().map_err(PackError::Output)?;
    file.found = Found::on_drive(patched, &metadata);
    Ok(())
}

/// Whether compression is worth it for a file that starts with `sample`.
fn shrinks(sample: &[u8]) -> Result<bool, PackError> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(sample).map_err(PackError::Output)?;
    let compressed = encoder.finish().map_err(PackError::Output)?;
    Ok(compressed.len() < sample.len() / 20 * 19)
}

/// A file name that every file system of a drive keeps, for a game called `title`.
fn file_name(title: &str) -> String {
    let mut name = String::new();
    for c in title.chars() {
        if name.len() + c.len_utf8() > NAME_LIMIT {
            break;
        }
        name.push(match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c => c,
        });
    }
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    // The console passes over hidden files.
    let name = name
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' ']);
    if name.is_empty() || is_device(name) {
        return format!("Game {name}").trim_end().to_owned();
    }
    name.to_owned()
}

/// A package on its way. The same files make the same package, byte for byte.
struct PackageWriter(ZipWriter<File>);

impl PackageWriter {
    fn create(path: &Path) -> Result<Self, PackError> {
        let file = File::create_new(path).map_err(PackError::Output)?;
        Ok(Self(ZipWriter::new(file)))
    }

    fn add<T>(
        &mut self,
        name: &str,
        size: u64,
        is_compressed: bool,
        write: impl FnOnce(&mut ZipWriter<File>) -> Result<T, PackError>,
    ) -> Result<T, PackError> {
        let method = if is_compressed {
            CompressionMethod::Deflated
        } else {
            CompressionMethod::Stored
        };
        let options = SimpleFileOptions::default()
            .compression_method(method)
            .last_modified_time(DateTime::default())
            .system(System::Unix)
            .unix_permissions(0o644)
            .large_file(size >= LARGE);
        self.0.start_file(name, options).map_err(output)?;
        write(&mut self.0)
    }

    fn finish(mut self, manifest: &Manifest<'_>) -> Result<(), PackError> {
        let text = toml::to_string(manifest)
            .map_err(|error| PackError::Output(io::Error::other(error)))?;
        self.add(MANIFEST, text.len() as u64, false, |writer| {
            writer.write_all(text.as_bytes()).map_err(PackError::Output)
        })?;
        let file = self.0.finish().map_err(output)?;
        file.sync_all().map_err(PackError::Output)
    }
}

fn output(error: ZipError) -> PackError {
    PackError::Output(match error {
        ZipError::Io(error) => error,
        error => io::Error::other(error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_has_a_name_that_every_drive_keeps() {
        for (title, name) in [
            ("Star Quest", "Star Quest"),
            ("Star Quest: The Return?", "Star Quest The Return"),
            ("AC/DC", "AC DC"),
            ("...", "Game"),
            (".hidden.", "hidden"),
            ("Con", "Game Con"),
            ("com1.5", "Game com1.5"),
            ("Contra", "Contra"),
            ("Écho", "Écho"),
        ] {
            assert_eq!(file_name(title), name);
        }
        assert!(file_name(&"é".repeat(200)).len() <= NAME_LIMIT);
    }
}
