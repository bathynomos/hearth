//! What the app keeps between two starts: the settings of the player and their plugins.

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use bathynomos_prepare::plugin::{Plugin, Plugins};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use tracing::warn;

const SETTINGS: &str = "settings.json";

static HOME: OnceLock<Home> = OnceLock::new();

/// What the player chose.
#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Shows plugins, and uses them.
    pub developer: bool,
    /// The ids of the plugins that are turned off.
    pub off: BTreeSet<String>,
}

/// The folder of the app.
pub struct Home {
    folder: PathBuf,
    settings: Mutex<Settings>,
    plugins: Plugins,
    /// Held as long as the app runs.
    _lock: File,
}

/// That of this player, once [`open`] found it.
pub fn home() -> Option<&'static Home> {
    HOME.get()
}

/// Opens the folder of the app. A second window of the app has none: what both would write
/// there would be lost.
pub fn open() -> io::Result<()> {
    let folder = place().ok_or(io::ErrorKind::NotFound)?;
    if let Some(home) = Home::open(&folder)? {
        // Only the start of the app opens it.
        let _ = HOME.set(home);
    }
    Ok(())
}

/// Where programs of this system keep what is theirs.
fn place() -> Option<PathBuf> {
    let named = |name: &str| {
        let path = env::var_os(name).filter(|path: &OsString| Path::new(path).is_absolute());
        path.map(PathBuf::from)
    };
    if cfg!(windows) {
        return Some(named("LOCALAPPDATA")?.join("BathynomOS"));
    }
    if cfg!(target_os = "macos") {
        return Some(env::home_dir()?.join("Library/Application Support/BathynomOS"));
    }
    let data = named("XDG_DATA_HOME").or_else(|| Some(env::home_dir()?.join(".local/share")))?;
    Some(data.join("bathynomos-companion"))
}

impl Home {
    /// `None` when another program has it open.
    fn open(folder: &Path) -> io::Result<Option<Self>> {
        fs::create_dir_all(folder)?;
        let lock = File::create(folder.join("lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }
        let home = Self {
            settings: Mutex::new(read(&folder.join(SETTINGS))),
            plugins: Plugins::open(&folder.join("plugins"))?,
            folder: folder.to_owned(),
            _lock: lock,
        };
        // What plugins were doing when the computer lost power.
        match fs::remove_dir_all(home.work()) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                warn!(%error, "what is left of some work stays");
            }
            _ => {}
        }
        fs::create_dir_all(home.work())?;
        Ok(Some(home))
    }

    /// Where plugins work.
    pub fn work(&self) -> PathBuf {
        self.folder.join("work")
    }

    pub fn plugins(&self) -> &Plugins {
        &self.plugins
    }

    /// The plugins that are used: none outside developer mode.
    pub fn used_plugins(&self) -> Vec<Plugin> {
        let settings = self.settings();
        if !settings.developer {
            return Vec::new();
        }
        let mut plugins = self.plugins.list().unwrap_or_else(|error| {
            warn!(%error, "the plugins cannot be read");
            Vec::new()
        });
        plugins.retain(|plugin| !settings.off.contains(&plugin.manifest.id));
        plugins
    }

    pub fn settings(&self) -> Settings {
        self.held().clone()
    }

    /// Changes the settings, and keeps them.
    pub fn change(&self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        let mut settings = self.held();
        change(&mut settings);
        let mut file = NamedTempFile::new_in(&self.folder)?;
        serde_json::to_writer_pretty(&mut file, &*settings)?;
        file.flush()?;
        file.persist(self.folder.join(SETTINGS))?;
        Ok(())
    }

    fn held(&self) -> MutexGuard<'_, Settings> {
        // A change that panicked left either the old value or the new one.
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn read(path: &Path) -> Settings {
    match fs::read(path) {
        Ok(text) => serde_json::from_slice(&text).unwrap_or_else(|error| {
            warn!(%error, "the settings are damaged");
            Settings::default()
        }),
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                warn!(%error, "the settings cannot be read");
            }
            Settings::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;

    #[test]
    fn the_settings_are_kept_and_one_window_has_them() -> Result<(), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        let home = Home::open(folder.path())?.ok_or("held")?;
        assert_eq!(home.settings(), Settings::default());
        home.change(|settings| settings.developer = true)?;
        fs::write(home.work().join("left"), b"half a game")?;
        assert!(Home::open(folder.path())?.is_none());
        drop(home);

        let home = Home::open(folder.path())?.ok_or("held")?;
        assert!(home.settings().developer);
        assert_eq!(fs::read_dir(home.work())?.count(), 0);
        Ok(())
    }

    #[test]
    fn damaged_settings_are_those_of_a_first_start() -> Result<(), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        fs::write(folder.path().join(SETTINGS), b"{")?;
        let home = Home::open(folder.path())?.ok_or("held")?;
        assert_eq!(home.settings(), Settings::default());
        Ok(())
    }
}
