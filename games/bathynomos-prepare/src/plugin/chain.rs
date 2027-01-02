//! The plugins that turn the files of the player into a game, one after the other.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_game_files::package::PackageError;
use bathynomos_game_files::scan::FoundGame;
use tempfile::TempDir;

use super::manifest::{Input, Kind, Misfit};
use super::run::{Call, RunError};
use super::store::Plugin;
use super::tree::{self, TreeError};
use crate::cover;
use crate::search::{reason, search};

/// Plugins that follow one another, from files of the player to a game.
#[derive(Clone, PartialEq, Debug)]
pub struct Chain<'a>(Vec<&'a Plugin>);

/// Why no chain leads from files of the player to a game.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum NoChain {
    #[error("no plugin takes this file")]
    NoPlugin,
    #[error("no plugin takes these files together")]
    NotTogether,
    /// The name of the plugin that is not.
    #[error("{0} is not made for this computer")]
    NotForThisComputer(String),
    /// The name of the plugin that gives something that no other takes.
    #[error("{0} needs another plugin after it")]
    Unfinished(String),
}

/// Why files were not turned into a game.
#[derive(Debug, thiserror::Error)]
pub enum ChainError {
    #[error("stopped")]
    Stopped,
    #[error("the files cannot be read")]
    Input(#[source] io::Error),
    #[error("the folder of the work cannot be written")]
    Work(#[from] io::Error),
    #[error("{plugin}: {error}")]
    Run { plugin: String, error: RunError },
    #[error("{0} changed the files that it was given")]
    Changed(String),
    #[error("{plugin} gave something that cannot be used: {error}")]
    Tree { plugin: String, error: TreeError },
    #[error("{plugin} did not give {missing}")]
    Lacks { plugin: String, missing: String },
    #[error("{plugin} gave {file}, which the next plugin does not know")]
    Unknown { plugin: String, file: String },
    #[error("{plugin} gave no game: {}", reason(*.error))]
    Refused { plugin: String, error: PackageError },
    #[error("{0} did not give one game")]
    NotOneGame(String),
}

/// What the plugins propose to call a game.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Proposal {
    pub title: Option<String>,
    /// An image.
    pub cover: Option<PathBuf>,
}

/// What a chain made of files of the player.
#[derive(Debug)]
pub struct Made {
    /// `None` when there are only updates and add-ons.
    pub game: Option<FoundGame>,
    /// Updates and add-ons of games, which a console takes as they are.
    pub additions: Vec<FoundGame>,
    pub proposal: Proposal,
    /// Holds their files.
    _folder: TempDir,
}

impl<'a> Chain<'a> {
    /// The chains that lead from `files`, those of one game, to a game: the player chooses
    /// when there are several.
    pub fn all(plugins: &'a [Plugin], files: &[PathBuf]) -> Result<Vec<Self>, NoChain> {
        // A file that cannot be read is nobody's.
        let takes = |plugin: &&Plugin| {
            let mut files = files.iter();
            files.all(|file| plugin.manifest.takes_file(file).unwrap_or(false))
        };
        let mut pending: Vec<_> = plugins.iter().filter(takes).map(|it| vec![it]).collect();
        pending.reverse();
        let mut chains = Vec::new();
        let mut why = NoChain::NoPlugin;
        while let Some(chain) = pending.pop() {
            let Some(&last) = chain.last() else {
                continue;
            };
            let name = || last.manifest.name.clone();
            if last.manifest.exec.is_none() {
                why = NoChain::NotForThisComputer(name());
                continue;
            }
            let kind = match &last.manifest.gives {
                Kind::Other(kind) => kind,
                Kind::Game if joins(&chain, files.len()) => {
                    chains.push(Self(chain));
                    continue;
                }
                Kind::Game => {
                    why = NoChain::NotTogether;
                    continue;
                }
            };
            let follows = |plugin: &&Plugin| {
                matches!(&plugin.manifest.takes.input, Input::Folder(shape) if shape.kind == *kind)
                    && !chain.contains(plugin)
            };
            let next = plugins.iter().filter(follows);
            let next: Vec<_> = next.map(|it| [&chain[..], &[it]].concat()).collect();
            if next.is_empty() {
                why = NoChain::Unfinished(name());
            }
            pending.extend(next.into_iter().rev());
        }
        if chains.is_empty() {
            Err(why)
        } else {
            Ok(chains)
        }
    }

    pub fn plugins(&self) -> &[&'a Plugin] {
        &self.0
    }

    /// Whether files can be added to those of a game.
    pub fn takes_several(&self) -> bool {
        joins(&self.0, 2)
    }

    /// Turns `files` into a game, with all its work in a folder of its own in `work`. The
    /// messages of the plugins are in `language`, such as `fr`. `progress` gets how much is
    /// done, from 0 to 1. `disc_reader` is the program that reads CHD files.
    pub fn run(
        &self,
        files: &[PathBuf],
        work: &Path,
        language: &str,
        disc_reader: &Path,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(f64),
    ) -> Result<Made, ChainError> {
        let work = TempDir::with_prefix_in(".bathynomos-prepare-", work)?;
        let files: Vec<_> = files
            .iter()
            .map(std::path::absolute)
            .collect::<Result<_, _>>()
            .map_err(ChainError::Input)?;
        let before = states(&files).map_err(ChainError::Input)?;
        let steps = self.0.len();
        let mut proposal = Proposal::default();
        let mut inputs = files.clone();
        let mut given: Option<PathBuf> = None;
        for (step, plugin) in self.0.iter().enumerate() {
            let name = || plugin.manifest.name.clone();
            let place = work.path().join(format!("step-{step}"));
            fs::create_dir(&place)?;
            let calls = self.calls(step, &inputs);
            let mut outputs = Vec::new();
            for (index, call) in calls.iter().enumerate() {
                // A folder for each, so that two files can have one name.
                let output = place.join(index.to_string()).join(&call.name);
                fs::create_dir_all(&output)?;
                let temporary = TempDir::new_in(&place)?;
                let share = |done: f64| {
                    let calls = (index as f64 + done) / calls.len() as f64;
                    (step as f64 + calls) / steps as f64
                };
                let said = Call {
                    plugin,
                    inputs: call.inputs,
                    output: &output,
                    work: temporary.path(),
                    language,
                }
                .run(interrupt, &mut |done| progress(share(done)))
                .map_err(|error| match error {
                    RunError::Stopped => ChainError::Stopped,
                    error => ChainError::Run {
                        plugin: name(),
                        error,
                    },
                })?;
                if states(&files).ok().as_ref() != Some(&before) {
                    return Err(ChainError::Changed(name()));
                }
                let given = self.check(step, &output)?;
                proposal.title = said.title.or(proposal.title);
                let cover = said.cover.filter(|cover| given.contains(cover));
                // An image that cannot be one never costs the player the game.
                if let Some(Ok((_, image))) = cover.map(|cover| cover::read(&output.join(cover))) {
                    // What holds it goes before the game is packed.
                    let kept = work.path().join("cover");
                    fs::write(&kept, image)?;
                    proposal.cover = Some(kept);
                }
                progress(share(1.0));
                outputs.push(output);
            }
            if let Some(given) = given.replace(place) {
                fs::remove_dir_all(given)?;
            }
            inputs = outputs;
        }
        self.made(&inputs, proposal, work, disc_reader, interrupt)
    }

    /// How the plugin of a step is called: once for all the inputs, or once for each.
    fn calls<'b>(&self, step: usize, inputs: &'b [PathBuf]) -> Vec<Inputs<'b>> {
        let at_once = if self.0[step].manifest.takes.several {
            inputs.len().max(1)
        } else {
            1
        };
        let named = |inputs: &'b [PathBuf]| {
            let name = inputs.first().and_then(|input| match step {
                0 => input.file_stem(),
                _ => input.file_name(),
            });
            Inputs {
                name: name.unwrap_or_default().to_owned(),
                inputs,
            }
        };
        inputs.chunks(at_once).map(named).collect()
    }

    /// Checks what the plugin of a step gave, before anything uses it: the paths of its files.
    fn check(&self, step: usize, output: &Path) -> Result<Vec<String>, ChainError> {
        let plugin = || self.0[step].manifest.name.clone();
        let files = tree::files(output).map_err(|error| ChainError::Tree {
            plugin: plugin(),
            error,
        })?;
        let Some(next) = self.0.get(step + 1) else {
            return Ok(files);
        };
        let Input::Folder(shape) = &next.manifest.takes.input else {
            return Ok(files);
        };
        let paths: Vec<_> = files.iter().map(String::as_str).collect();
        match shape.misfit(&paths) {
            None => Ok(files),
            Some(Misfit::Lacks(missing)) => Err(ChainError::Lacks {
                plugin: plugin(),
                missing: missing.to_owned(),
            }),
            Some(Misfit::Unknown(file)) => Err(ChainError::Unknown {
                plugin: plugin(),
                file: file.to_owned(),
            }),
        }
    }

    /// Finds the game in what the last plugin gave.
    fn made(
        &self,
        given: &[PathBuf],
        proposal: Proposal,
        folder: TempDir,
        disc_reader: &Path,
        interrupt: &Interrupt,
    ) -> Result<Made, ChainError> {
        let plugin = self.0.last().map(|it| it.manifest.name.clone());
        let plugin = plugin.unwrap_or_default();
        let [given] = given else {
            return Err(ChainError::NotOneGame(plugin));
        };
        let found = search(given, &[], disc_reader, interrupt)?.ok_or(ChainError::Stopped)?;
        if let Some(refused) = found.refused.first() {
            return Err(ChainError::Refused {
                plugin,
                error: refused.reason,
            });
        }
        let is_addition = |game: &FoundGame| game.title_kind().is_some();
        let (additions, mut games): (Vec<_>, Vec<_>) =
            found.games.into_iter().partition(is_addition);
        let game = games.pop();
        if !games.is_empty() || game.is_none() && additions.is_empty() {
            return Err(ChainError::NotOneGame(plugin));
        }
        Ok(Made {
            game,
            additions,
            proposal,
            _folder: folder,
        })
    }
}

/// What one call of a plugin is given.
struct Inputs<'a> {
    /// That of the folder where it gives something: the name of a file of the player can say
    /// what the file is.
    name: OsString,
    inputs: &'a [PathBuf],
}

/// Whether a chain makes one game of this many files.
fn joins(chain: &[&Plugin], files: usize) -> bool {
    files == 1 || chain.iter().any(|plugin| plugin.manifest.takes.several)
}

/// What shows that a file changed.
fn states(files: &[PathBuf]) -> io::Result<Vec<(u64, SystemTime)>> {
    files
        .iter()
        .map(|file| {
            let metadata = fs::metadata(file)?;
            Ok((metadata.len(), metadata.modified()?))
        })
        .collect()
}
