//! What takes time, in threads of its own: looking for games, and making their packages.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use bathynomos_prepare::plugin::{Asked, Chain, ChainError, Made, NoChain, Plugin, RunError};
use bathynomos_prepare::{
    FoundGame, Interrupt, Order, PackError, PackageError, Packer, PatchError, search,
};
use tracing::warn;

/// What the work uses beside the files of the player.
#[derive(Clone, Debug)]
pub struct Tools {
    /// The program that reads CHD files.
    pub disc_reader: PathBuf,
    /// The folder of the lists of titles.
    pub catalog: PathBuf,
    /// Those that are used: none outside developer mode.
    pub plugins: Vec<Plugin>,
    /// Where plugins work.
    pub work: PathBuf,
    /// That of the player, such as `fr`.
    pub language: String,
}

/// A game to prepare, and what the player changed of it.
#[derive(Clone, Debug)]
pub struct Game {
    pub source: Source,
    pub title: Option<String>,
    pub cover: Option<PathBuf>,
    pub patch: Option<PathBuf>,
}

/// What a game is made of.
#[derive(Clone, PartialEq, Debug)]
pub enum Source {
    Found(Box<FoundGame>),
    Raw(Raw),
}

/// Files that plugins turn into one game.
#[derive(Clone, PartialEq, Debug)]
pub struct Raw {
    pub files: Vec<PathBuf>,
    size: u64,
    /// The chains that can do it, one at least.
    pub ways: Vec<Way>,
    /// The one chosen.
    pub way: usize,
}

/// A chain of plugins.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Way {
    ids: Vec<String>,
    /// Their names, in order.
    pub name: String,
    /// Whether files can be added to those of the game.
    pub several: bool,
}

/// A file that a plugin needs and does not have.
#[derive(Clone, PartialEq, Debug)]
pub struct Missing {
    pub plugin: Plugin,
    pub asked: Asked,
    /// How many games need it.
    pub games: usize,
}

/// Why something was not prepared.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Trouble {
    /// Or a file that goes with it is missing.
    Damaged,
    Encrypted,
    Unknown,
    Unreadable,
    Changed,
    AlreadyThere,
    SameGame,
    /// More than a package holds.
    TooManyFiles,
    NoTitle,
    Picture,
    WrongPatch,
    OutputInGame,
    NoRoom,
    NotWritten,
    /// What a plugin says of the file.
    Said(String),
    /// The name of a plugin that did not do its part.
    PluginFailed(String),
    /// The name of a plugin for other computers.
    NotForThisComputer(String),
    /// The name of a plugin that needs another one after it.
    Unfinished(String),
    /// No plugin takes these files for one game.
    NotTogether,
}

/// What the window is told.
#[derive(Debug)]
pub enum Told {
    Found(Found),
    /// Something that is not a game, by its name.
    Refused(String, Trouble),
    /// All that was to be looked at was.
    Looked,
    /// The game at this place is being prepared.
    Started(usize),
    /// How much of this game is done, from 0 to 1.
    Done(f64),
    Packed,
    NotPacked(Trouble),
    /// All of them were dealt with, or the player stopped.
    Ended,
}

#[derive(Debug)]
pub struct Found {
    pub game: Game,
    /// The cover found with the game.
    pub cover: Option<Vec<u8>>,
    /// Not one within the folder of another game, which the player may still want by itself.
    pub chosen: bool,
}

impl Source {
    pub fn title(&self) -> String {
        match self {
            Self::Found(game) => game.title().to_owned(),
            Self::Raw(raw) => {
                let name = raw.files.first().and_then(|file| file.file_stem());
                name.unwrap_or_default().to_string_lossy().into_owned()
            }
        }
    }

    /// The id of its system, or nothing when only the plugins will tell.
    pub fn system(&self) -> String {
        match self {
            Self::Found(game) => game.system().as_str().to_owned(),
            Self::Raw(_) => String::new(),
        }
    }

    pub fn size(&self) -> u64 {
        match self {
            Self::Found(game) => game.size,
            Self::Raw(raw) => raw.size,
        }
    }
}

impl Game {
    fn new(source: Source) -> Self {
        Self {
            source,
            title: None,
            cover: None,
            patch: None,
        }
    }
}

impl Raw {
    pub fn new(files: Vec<PathBuf>, plugins: &[Plugin]) -> Result<Self, NoChain> {
        let chains = Chain::all(plugins, &files)?;
        let ways = chains.iter().map(|chain| {
            let names = chain.plugins().iter().map(|it| it.manifest.name.as_str());
            Way {
                ids: ids(chain),
                name: names.collect::<Vec<_>>().join(" + "),
                several: chain.takes_several(),
            }
        });
        let sizes = files.iter().filter_map(|file| fs::metadata(file).ok());
        Ok(Self {
            size: sizes.map(|file| file.len()).sum(),
            ways: ways.collect(),
            way: 0,
            files,
        })
    }

    /// The same with more files.
    pub fn with(&self, more: Vec<PathBuf>, plugins: &[Plugin]) -> Result<Self, NoChain> {
        let mut files = self.files.clone();
        for file in more {
            if !files.contains(&file) {
                files.push(file);
            }
        }
        Self::new(files, plugins)
    }

    /// The chain chosen, if its plugins are still there.
    fn chain<'a>(&self, plugins: &'a [Plugin]) -> Option<Chain<'a>> {
        let way = self.ways.get(self.way)?;
        let chains = Chain::all(plugins, &self.files).ok()?;
        chains.into_iter().find(|chain| ids(chain) == way.ids)
    }
}

fn ids(chain: &Chain<'_>) -> Vec<String> {
    let plugins = chain.plugins().iter();
    plugins.map(|it| it.manifest.id.clone()).collect()
}

/// The files that plugins need for these games and do not have.
pub fn missing<'a>(games: impl Iterator<Item = &'a Game>, plugins: &[Plugin]) -> Vec<Missing> {
    let mut all: Vec<Missing> = Vec::new();
    for game in games {
        for (plugin, asked) in lacks(game, plugins) {
            let known = all
                .iter_mut()
                .find(|it| it.plugin.manifest.id == plugin.manifest.id && it.asked == *asked);
            match known {
                Some(known) => known.games += 1,
                None => all.push(Missing {
                    plugin: plugin.clone(),
                    asked: asked.clone(),
                    games: 1,
                }),
            }
        }
    }
    all
}

/// The files that plugins need for this game and do not have.
pub fn lacks<'a>(game: &Game, plugins: &'a [Plugin]) -> Vec<(&'a Plugin, &'a Asked)> {
    let Source::Raw(raw) = &game.source else {
        return Vec::new();
    };
    let chain = raw.chain(plugins);
    let plugins = chain.iter().flat_map(|chain| chain.plugins());
    plugins
        .flat_map(|plugin| {
            let asked = plugin.manifest.files.iter();
            let lacking = asked.filter(|asked| asked.required && plugin.file(asked).is_none());
            lacking.map(|asked| (*plugin, asked))
        })
        .collect()
}

/// Looks for the games in `paths`.
pub fn look(
    paths: Vec<PathBuf>,
    tools: Tools,
    interrupt: Arc<Interrupt>,
    tell: impl Fn(Told) + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new().name("look".into()).spawn(move || {
        for path in &paths {
            look_in(path, &tools, &interrupt, &tell);
        }
        tell(Told::Looked);
    })?;
    Ok(())
}

fn look_in(path: &Path, tools: &Tools, interrupt: &Interrupt, tell: &impl Fn(Told)) {
    let listed: Vec<_> = tools
        .plugins
        .iter()
        .flat_map(|plugin| plugin.manifest.extensions())
        .map(String::as_str)
        .collect();
    let found = match search(path, &listed, &tools.disc_reader, interrupt) {
        Ok(Some(found)) => found,
        // The player stopped.
        Ok(None) => return,
        Err(error) => {
            warn!(path = %path.display(), %error, "cannot be read");
            return tell(Told::Refused(name_of(path), Trouble::Unreadable));
        }
    };
    let nothing = found.games.is_empty() && found.refused.is_empty() && found.listed.is_empty();
    if nothing && path.is_file() {
        tell(Told::Refused(name_of(path), Trouble::Unknown));
    }
    let within = found.within.into_iter().map(|game| (game, false));
    let games = found.games.into_iter().map(|game| (game, true));
    for (game, chosen) in games.chain(within) {
        let cover = game.read_cover();
        tell(Told::Found(Found {
            game: Game::new(Source::Found(Box::new(game))),
            cover,
            chosen,
        }));
    }
    // What the tool refuses may be for a plugin, which then has the last word.
    let mut settled = HashSet::new();
    for file in found.listed {
        let name = name_of(&file);
        match Raw::new(vec![file], &tools.plugins) {
            Ok(raw) => tell(Told::Found(Found {
                game: Game::new(Source::Raw(raw)),
                cover: None,
                chosen: true,
            })),
            Err(NoChain::NoPlugin) if path.is_file() && found.refused.is_empty() => {
                tell(Told::Refused(name.clone(), Trouble::Unknown));
            }
            Err(NoChain::NoPlugin) => continue,
            Err(why) => tell(Told::Refused(name.clone(), no_chain(why))),
        }
        settled.insert(name);
    }
    for refused in found.refused {
        if refused.file.entry.is_none() && settled.contains(&refused.file.file) {
            continue;
        }
        let name = refused.file.entry.unwrap_or(refused.file.file);
        tell(Told::Refused(name, source(refused.reason)));
    }
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Makes the packages of `games` in the folder `output`.
pub fn prepare(
    games: Vec<Game>,
    output: PathBuf,
    tools: Tools,
    interrupt: Arc<Interrupt>,
    tell: impl Fn(Told) + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .name("prepare".into())
        .spawn(move || {
            let sources: Vec<_> = games
                .iter()
                .filter_map(|game| match &game.source {
                    Source::Found(found) => Some(FoundGame::clone(found)),
                    Source::Raw(_) => None,
                })
                .collect();
            let mut packer =
                Packer::new(&output, &tools.disc_reader, &tools.catalog, false, &sources);
            for game in &games {
                if let Source::Raw(raw) = &game.source {
                    packer.spare(&raw.files);
                }
            }
            for (place, game) in games.iter().enumerate() {
                if interrupt.get().is_some() {
                    break;
                }
                tell(Told::Started(place));
                let mut progress = Progress {
                    told: 0,
                    tell: &tell,
                };
                match make(&mut packer, game, &tools, &interrupt, &mut progress) {
                    Ok(()) => tell(Told::Packed),
                    Err(Failure::Stopped) => break,
                    Err(Failure::Trouble(trouble)) => tell(Told::NotPacked(trouble)),
                }
            }
            tell(Told::Ended);
        })?;
    Ok(())
}

/// Tells how much of a game is done.
struct Progress<'a> {
    told: u64,
    tell: &'a dyn Fn(Told),
}

impl Progress<'_> {
    fn show(&mut self, share: f64) {
        // The window has no use for more than a change that can be seen.
        let thousandths = (share * 1000.0) as u64;
        if thousandths != self.told {
            self.told = thousandths;
            (self.tell)(Told::Done(share));
        }
    }
}

/// Why a game was not prepared.
enum Failure {
    /// By the player.
    Stopped,
    Trouble(Trouble),
}

impl From<PackError> for Failure {
    fn from(error: PackError) -> Self {
        if matches!(error, PackError::Stopped) {
            return Self::Stopped;
        }
        warn!(%error, "not prepared");
        Self::Trouble(trouble(&error))
    }
}

impl From<ChainError> for Failure {
    fn from(error: ChainError) -> Self {
        if let ChainError::Stopped = error {
            return Self::Stopped;
        }
        warn!(%error, "not prepared");
        Self::Trouble(match error {
            ChainError::Work(error) => output(&error),
            ChainError::Input(_) => Trouble::Unreadable,
            ChainError::Run {
                error: RunError::Said(sentence),
                ..
            } => Trouble::Said(sentence),
            ChainError::Run { plugin, .. }
            | ChainError::Changed(plugin)
            | ChainError::Tree { plugin, .. }
            | ChainError::Lacks { plugin, .. }
            | ChainError::Unknown { plugin, .. }
            | ChainError::Refused { plugin, .. }
            | ChainError::NotOneGame(plugin) => Trouble::PluginFailed(plugin),
            ChainError::Stopped => return Self::Stopped,
        })
    }
}

fn make(
    packer: &mut Packer,
    game: &Game,
    tools: &Tools,
    interrupt: &Interrupt,
    progress: &mut Progress<'_>,
) -> Result<(), Failure> {
    let raw = match &game.source {
        Source::Found(found) => {
            return pack(packer, found, game, interrupt, &mut |share| {
                progress.show(share);
            });
        }
        Source::Raw(raw) => raw,
    };
    let chain = raw
        .chain(&tools.plugins)
        .ok_or(Failure::Trouble(Trouble::Unknown))?;
    // Half of the work is that of the plugins.
    let Made {
        game: found,
        additions,
        proposal,
        ..
    } = &chain.run(
        &raw.files,
        &tools.work,
        &tools.language,
        &tools.disc_reader,
        interrupt,
        &mut |share| progress.show(share / 2.0),
    )?;
    let parts = additions.len() + usize::from(found.is_some());
    let mut show = |part: usize, share: f64| {
        progress.show(0.5 + (part as f64 + share) / parts as f64 / 2.0);
    };
    if let Some(found) = found {
        let named = Game {
            title: game.title.clone().or_else(|| proposal.title.clone()),
            cover: game.cover.clone().or_else(|| proposal.cover.clone()),
            ..game.clone()
        };
        pack(packer, found, &named, interrupt, &mut |share| {
            show(0, share);
        })?;
    }
    let first = parts - additions.len();
    for (part, addition) in additions.iter().enumerate() {
        packer.copy(addition, interrupt, &mut |done, total| {
            show(first + part, done as f64 / total.max(1) as f64);
        })?;
    }
    Ok(())
}

fn pack(
    packer: &mut Packer,
    found: &FoundGame,
    game: &Game,
    interrupt: &Interrupt,
    show: &mut dyn FnMut(f64),
) -> Result<(), Failure> {
    let mut progress = |done: u64, total: u64| show(done as f64 / total.max(1) as f64);
    let order = Order {
        game: found,
        title: game.title.as_deref(),
        cover: game.cover.as_deref(),
        patch: game.patch.as_deref(),
    };
    match packer.pack(order, interrupt, &mut progress) {
        // The drive takes these as they are.
        Err(PackError::Installer | PackError::GoesWithAGame) => {
            packer.copy(found, interrupt, &mut progress)?;
        }
        packed => {
            packed?;
        }
    }
    Ok(())
}

pub fn no_chain(why: NoChain) -> Trouble {
    match why {
        NoChain::NoPlugin => Trouble::Unknown,
        NoChain::NotTogether => Trouble::NotTogether,
        NoChain::NotForThisComputer(plugin) => Trouble::NotForThisComputer(plugin),
        NoChain::Unfinished(plugin) => Trouble::Unfinished(plugin),
    }
}

fn source(reason: PackageError) -> Trouble {
    match reason {
        PackageError::Damaged => Trouble::Damaged,
        PackageError::Encrypted => Trouble::Encrypted,
        PackageError::Unreadable => Trouble::Unreadable,
        PackageError::NotRecognised | PackageError::NeedsNewerBathynomos => Trouble::Unknown,
    }
}

fn trouble(error: &PackError) -> Trouble {
    match error {
        PackError::Source(reason) => source(*reason),
        PackError::Game(_) => Trouble::Unreadable,
        PackError::Changed => Trouble::Changed,
        PackError::TooManyFiles => Trouble::TooManyFiles,
        PackError::NoTitle => Trouble::NoTitle,
        PackError::Cover(_) => Trouble::Picture,
        PackError::Patch(PatchError::Game(_)) => Trouble::Unreadable,
        PackError::Patch(PatchError::Output(error)) => output(error),
        PackError::Patch(_)
        | PackError::NotPatchable
        | PackError::CompressedDisc
        | PackError::InstallableTitle
        | PackError::GoesWithAGame
        | PackError::Installer => Trouble::WrongPatch,
        PackError::OutputInGame => Trouble::OutputInGame,
        PackError::Output(error) => output(error),
        PackError::NotReadBack | PackError::Stopped => Trouble::NotWritten,
        PackError::AlreadyThere(_) => Trouble::AlreadyThere,
        PackError::SameGame(_) => Trouble::SameGame,
    }
}

fn output(error: &io::Error) -> Trouble {
    match error.kind() {
        io::ErrorKind::StorageFull => Trouble::NoRoom,
        _ => Trouble::NotWritten,
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::sync::mpsc;

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    fn tools() -> Tools {
        Tools {
            disc_reader: PathBuf::from("none"),
            catalog: PathBuf::from("none"),
            plugins: Vec::new(),
            work: PathBuf::from("none"),
            language: "en".to_owned(),
        }
    }

    /// What is told of the games in `folder`, until the end.
    fn looked_in(folder: &Path, tools: Tools) -> Result<Vec<Told>, Box<dyn Error>> {
        let (tell, told) = mpsc::channel();
        look(vec![folder.to_owned()], tools, Arc::default(), move |it| {
            // The test ended.
            let _ = tell.send(it);
        })?;
        Ok(told.iter().collect())
    }

    /// What is told while `games` are prepared in `output`, until the end.
    fn prepared(
        games: Vec<Game>,
        output: &Path,
        interrupt: Interrupt,
    ) -> Result<Vec<Told>, Box<dyn Error>> {
        let (tell, told) = mpsc::channel();
        prepare(
            games,
            output.to_owned(),
            tools(),
            Arc::new(interrupt),
            move |it| {
                // The test ended.
                let _ = tell.send(it);
            },
        )?;
        Ok(told.iter().collect())
    }

    fn games(told: Vec<Told>) -> Vec<Game> {
        let found = told.into_iter().filter_map(|told| match told {
            Told::Found(found) => Some(found.game),
            _ => None,
        });
        found.collect()
    }

    #[test]
    fn games_are_found_and_prepared() -> TestResult {
        let folder = tempfile::tempdir()?;
        let output = tempfile::tempdir()?;
        fs::write(folder.path().join("Quest.gba"), b"quest")?;
        fs::write(folder.path().join("Star.gba"), b"star")?;
        fs::write(folder.path().join("noise.iso"), b"no disc")?;

        let told = looked_in(folder.path(), tools())?;
        assert!(matches!(told.last(), Some(Told::Looked)));
        let refused = told.iter().filter_map(|told| match told {
            Told::Refused(name, trouble) => Some((name.as_str(), trouble.clone())),
            _ => None,
        });
        assert_eq!(
            refused.collect::<Vec<_>>(),
            [("noise.iso", Trouble::Unknown)]
        );

        let mut games = games(told);
        assert_eq!(games.len(), 2);
        games[0].title = Some("The Long Quest".to_owned());
        let told = prepared(games.clone(), output.path(), Interrupt::new())?;
        let packed = told.iter().filter(|told| matches!(told, Told::Packed));
        assert_eq!(packed.count(), 2);
        assert!(matches!(told.last(), Some(Told::Ended)));
        assert_eq!(fs::read_dir(output.path())?.count(), 2);
        assert!(output.path().join("The Long Quest.bathynomos").is_file());

        let told = prepared(games, output.path(), Interrupt::new())?;
        let there = |told: &&Told| matches!(told, Told::NotPacked(Trouble::AlreadyThere));
        assert_eq!(told.iter().filter(there).count(), 2);
        Ok(())
    }

    #[test]
    fn nothing_is_prepared_once_the_player_stopped() -> TestResult {
        let folder = tempfile::tempdir()?;
        let output = tempfile::tempdir()?;
        fs::write(folder.path().join("Quest.gba"), b"quest")?;
        let games = games(looked_in(folder.path(), tools())?);
        let interrupt = Interrupt::new();
        interrupt.stop();
        let told = prepared(games, output.path(), interrupt)?;
        assert!(matches!(told[..], [Told::Ended]));
        assert_eq!(fs::read_dir(output.path())?.count(), 0);
        Ok(())
    }

    /// A plugin that takes files named `.old`, and needs a list.
    fn plugin(folder: &Path, several: bool) -> Result<Plugin, Box<dyn Error>> {
        let system = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        fs::write(folder.join("plugin.exe"), b"")?;
        let manifest = format!(
            r#"
            format = 1
            id = "old-games"
            name = "Old games"
            version = "1"
            gives = "game"
            [takes]
            files = ["old"]
            several = {several}
            [exec]
            {system} = ["{{plugin_dir}}/plugin.exe"]
            [[files]]
            id = "names"
            label = "Names"
            required = true
            "#
        );
        fs::write(folder.join("plugin.toml"), manifest)?;
        Ok(Plugin::in_folder(folder)?)
    }

    #[test]
    fn files_for_a_plugin_are_games_that_wait_for_what_it_needs() -> TestResult {
        let folder = tempfile::tempdir()?;
        let here = tempfile::tempdir()?;
        for name in ["Quest (1).old", "Quest (2).old", "notes.txt"] {
            fs::write(folder.path().join(name), b"old")?;
        }
        let tools = Tools {
            plugins: vec![plugin(here.path(), true)?],
            ..tools()
        };
        let games = games(looked_in(folder.path(), tools.clone())?);
        let titles: Vec<_> = games.iter().map(|game| game.source.title()).collect();
        assert_eq!(titles, ["Quest (1)", "Quest (2)"]);

        let needed = missing(games.iter(), &tools.plugins);
        assert_eq!(needed.len(), 1);
        assert_eq!(needed[0].games, 2);
        let mut given = needed[0].plugin.clone();
        given.give(&needed[0].asked, Some(folder.path().join("notes.txt")));
        assert_eq!(missing(games.iter(), &[given]), []);

        let Source::Raw(raw) = &games[0].source else {
            return Err("found without the plugin".into());
        };
        assert!(raw.ways[0].several);
        let second = folder.path().join("Quest (2).old");
        assert_eq!(raw.with(vec![second], &tools.plugins)?.files.len(), 2);
        let notes = folder.path().join("notes.txt");
        assert_eq!(
            raw.with(vec![notes], &tools.plugins),
            Err(NoChain::NoPlugin)
        );
        Ok(())
    }
}
