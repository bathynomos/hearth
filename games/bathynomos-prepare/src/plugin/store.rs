//! The plugins that the player added, and what they gave to each.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_game_files::package::{self, Archive, ENTRY_LIMIT, MANIFEST_LIMIT, PackageError};
use serde::{Deserialize, Serialize};
use tempfile::{NamedTempFile, TempDir};
use tracing::warn;

use super::manifest::{Asked, MANIFEST, Manifest, ManifestError, PluginOption, Value};
use super::tree::{Names, TreeError};

/// Extension of the archive of a plugin.
pub const PLUGIN_EXTENSION: &str = "bathynomos-plugin";

/// The most that a plugin takes once unpacked, in bytes.
const SIZE_LIMIT: u64 = 4 << 30;

/// How much is unpacked at once.
const BLOCK: usize = 256 * 1024;

/// What the folders of a plugin that comes or goes start with, and the files that are being
/// written. An id cannot.
const PASSING: &str = ".passing-";

/// In such a folder, the plugin that another one takes the place of.
const REPLACED: &str = "replaced";

/// Why a plugin was not added, or what the player gave it not kept.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("stopped")]
    Stopped,
    #[error("it is not a plugin")]
    NotAPlugin,
    #[error("the plugin is damaged")]
    Damaged,
    #[error("the plugin is too large")]
    TooLarge,
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error("the plugin holds something that it may not: {0}")]
    Tree(#[from] TreeError),
    #[error("the plugins cannot be written")]
    Io(#[from] io::Error),
}

impl From<PackageError> for StoreError {
    fn from(error: PackageError) -> Self {
        match error {
            PackageError::NotRecognised | PackageError::Encrypted => Self::NotAPlugin,
            _ => Self::Damaged,
        }
    }
}

/// A plugin and what the player gave it.
#[derive(Clone, PartialEq, Debug)]
pub struct Plugin {
    pub manifest: Manifest,
    /// Where its files are.
    pub folder: PathBuf,
    given: Given,
}

/// What the player chose among the options, and where the files are that they gave.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
struct Given {
    #[serde(default)]
    options: BTreeMap<String, Value>,
    #[serde(default)]
    files: BTreeMap<String, PathBuf>,
}

impl Plugin {
    /// The plugin in `folder`, used where it is, with nothing given yet.
    pub fn in_folder(folder: &Path) -> Result<Self, StoreError> {
        let mut text = String::new();
        File::open(folder.join(MANIFEST))
            .map_err(|_| StoreError::NotAPlugin)?
            .take(MANIFEST_LIMIT)
            .read_to_string(&mut text)
            .map_err(|_| StoreError::Damaged)?;
        Ok(Self {
            manifest: Manifest::read(&text)?,
            folder: std::path::absolute(folder)?,
            given: Given::default(),
        })
    }

    /// The value of an option: that of the player, or its default.
    pub fn value<'a>(&'a self, option: &'a PluginOption) -> &'a Value {
        let chosen = self.given.options.get(&option.id);
        chosen
            .filter(|value| option.takes(value))
            .unwrap_or(&option.default)
    }

    /// Gives an option a value, which it has to take.
    pub fn choose(&mut self, option: &PluginOption, value: Value) {
        if option.takes(&value) {
            self.given.options.insert(option.id.clone(), value);
        }
    }

    /// Where the file is that the player gave, if it is still there.
    pub fn file(&self, asked: &Asked) -> Option<&Path> {
        let path = self.given.files.get(&asked.id)?;
        path.is_file().then_some(path)
    }

    /// Notes where a file is that the plugin asked for, or that there is none any more.
    pub fn give(&mut self, asked: &Asked, path: Option<PathBuf>) {
        match path {
            Some(path) => self.given.files.insert(asked.id.clone(), path),
            None => self.given.files.remove(&asked.id),
        };
    }

    /// The first file without which the plugin cannot run.
    pub fn missing(&self) -> Option<&Asked> {
        let mut files = self.manifest.files.iter();
        files.find(|asked| asked.required && self.file(asked).is_none())
    }
}

/// The folder of the plugins: one folder for each, and beside it what the player gave.
#[derive(Clone, Debug)]
pub struct Plugins {
    folder: PathBuf,
}

impl Plugins {
    /// Those in `folder`, which may not exist yet and which no other program uses. What an
    /// addition or a removal left there when the computer lost power is deleted, and a plugin
    /// whose place was not taken gets it back.
    pub fn open(folder: &Path) -> io::Result<Self> {
        let folder = std::path::absolute(folder)?;
        fs::create_dir_all(&folder)?;
        for entry in fs::read_dir(&folder)? {
            let path = entry?.path();
            let name = path.file_name().unwrap_or_default();
            if !name.to_string_lossy().starts_with(PASSING) {
                continue;
            }
            let replaced = path.join(REPLACED);
            if let Ok(plugin) = Plugin::in_folder(&replaced) {
                let place = folder.join(plugin.manifest.id);
                if !place.exists() {
                    fs::rename(replaced, place)?;
                }
            }
            let deleted = if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            if let Err(error) = deleted {
                warn!(path = %path.display(), %error, "what is left of a plugin stays");
            }
        }
        Ok(Self { folder })
    }

    /// The plugins, by name. One that this version cannot read is left out.
    pub fn list(&self) -> io::Result<Vec<Plugin>> {
        let mut plugins = Vec::new();
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            match Plugin::in_folder(&entry.path()) {
                Ok(mut plugin) => {
                    plugin.given = self.given(&plugin.manifest.id);
                    plugins.push(plugin);
                }
                Err(error) => {
                    warn!(folder = %entry.path().display(), %error, "a plugin is left out");
                }
            }
        }
        plugins.sort_by_cached_key(|plugin| plugin.manifest.name.to_lowercase());
        Ok(plugins)
    }

    /// Adds the plugin in the archive at `path`, in place of the one with its id. What the
    /// player gave to that one stays.
    pub fn add(&self, path: &Path, interrupt: &Interrupt) -> Result<Plugin, StoreError> {
        let mut archive = package::open(path)?;
        if archive.index_for_name(MANIFEST).is_none() {
            return Err(StoreError::NotAPlugin);
        }
        let manifest = Manifest::read(&package::read_manifest(&mut archive, MANIFEST)?)?;
        let passing = TempDir::with_prefix_in(PASSING, &self.folder)?;
        let new = passing.path().join("new");
        unpack(&mut archive, &new, interrupt)?;
        let folder = self.folder.join(&manifest.id);
        let replaced = passing.path().join(REPLACED);
        if folder.exists() {
            fs::rename(&folder, &replaced)?;
        }
        if let Err(error) = fs::rename(new, &folder) {
            if replaced.exists() && fs::rename(&replaced, &folder).is_err() {
                // The next start gives it its place back.
                let _ = passing.keep();
            }
            return Err(error.into());
        }
        Ok(Plugin {
            given: self.given(&manifest.id),
            manifest,
            folder,
        })
    }

    /// Removes a plugin, and forgets what the player gave it.
    pub fn remove(&self, plugin: &Plugin) -> io::Result<()> {
        let passing = TempDir::with_prefix_in(PASSING, &self.folder)?;
        fs::rename(&plugin.folder, passing.path().join("removed"))?;
        match fs::remove_file(self.given_path(&plugin.manifest.id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => passing.close(),
        }
    }

    /// Keeps what the player gave to a plugin.
    pub fn keep(&self, plugin: &Plugin) -> io::Result<()> {
        let mut file = NamedTempFile::with_prefix_in(PASSING, &self.folder)?;
        serde_json::to_writer(&mut file, &plugin.given)?;
        file.flush()?;
        file.persist(self.given_path(&plugin.manifest.id))?;
        Ok(())
    }

    fn given(&self, id: &str) -> Given {
        let text = match fs::read(self.given_path(id)) {
            Ok(text) => text,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    warn!(id, %error, "what was given to a plugin cannot be read");
                }
                return Given::default();
            }
        };
        serde_json::from_slice(&text).unwrap_or_else(|error| {
            warn!(id, %error, "what was given to a plugin is damaged");
            Given::default()
        })
    }

    fn given_path(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.json"))
    }
}

/// Unpacks the archive of a plugin in `folder`, which is created, within the bounds of a
/// plugin. Archives made on Windows do not say which files are programs, so that all may run.
fn unpack(archive: &mut Archive, folder: &Path, interrupt: &Interrupt) -> Result<(), StoreError> {
    if archive.len() as u64 > ENTRY_LIMIT {
        return Err(StoreError::TooLarge);
    }
    fs::create_dir(folder)?;
    let mut names = Names::default();
    let mut left = SIZE_LIMIT;
    let mut block = vec![0; BLOCK];
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(package::from_zip)?;
        let name = entry.name().map_err(package::from_zip)?.into_owned();
        if entry.is_dir() {
            let name = name.trim_end_matches('/');
            names.add(name)?;
            fs::create_dir_all(folder.join(name))?;
            continue;
        }
        names.add(&name)?;
        package::check_readable(&entry)?;
        let path = folder.join(&name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = File::create_new(path)?;
        loop {
            if interrupt.get().is_some() {
                return Err(StoreError::Stopped);
            }
            let read = entry.read(&mut block).map_err(package::from_io)?;
            if read == 0 {
                break;
            }
            left = left.checked_sub(read as u64).ok_or(StoreError::TooLarge)?;
            file.write_all(&block[..read])?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            file.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}
