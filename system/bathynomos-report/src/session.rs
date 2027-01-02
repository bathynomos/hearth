//! What became of the session that starts beside the report.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use async_io::block_on;
use bathynomos_system::bus::{CALL_TIMEOUT, within};
use bathynomos_system::system_units;
use serde::Serialize;
use zbus::connection::Builder;

/// Active once the first screen is shown.
const SHELL: &str = "bathynomos-shell.service";

/// What the programs of the session have reached.
#[derive(Default, Serialize)]
pub struct Session {
    /// Seconds from the start of the kernel until each unit of BathynomOS was seen active, by its
    /// name.
    active_after: BTreeMap<String, u64>,
    /// What `bathynomos-machine` learnt from the drivers, as it wrote it.
    drivers: Option<toml::Table>,
    /// What became of the tests with the player, as `bathynomos-self-test` wrote it.
    tests: Option<toml::Table>,
}

impl Session {
    /// Asks the player's service manager. Nothing answers before the session starts, nor once
    /// it has ended.
    pub fn follow(&mut self) {
        if let (Ok(units), Some(now)) = (block_on(units()), uptime()) {
            for (unit, _) in units.into_iter().filter(|(_, state)| state == "active") {
                self.active_after.entry(unit).or_insert(now);
            }
        }
        self.drivers =
            written("XDG_RUNTIME_DIR", "bathynomos/machine.toml").or(self.drivers.take());
        self.tests =
            written("HOME", ".local/state/bathynomos/self-test.toml").or(self.tests.take());
    }

    /// Whether the shell has shown its first screen.
    pub fn has_first_screen(&self) -> bool {
        self.active_after.contains_key(SHELL)
    }
}

async fn units() -> zbus::Result<Vec<(String, String)>> {
    let bus = Builder::session().method_timeout(CALL_TIMEOUT).build();
    system_units::started(&within(CALL_TIMEOUT, bus).await?, "bathynomos-*").await
}

/// What a program of the session wrote for others to read, at this path in the directory that
/// the variable names.
fn written(directory: &str, path: &str) -> Option<toml::Table> {
    let text = fs::read_to_string(PathBuf::from(std::env::var_os(directory)?).join(path)).ok()?;
    toml::from_str(&text).ok()
}

fn uptime() -> Option<u64> {
    let uptime = fs::read_to_string("/proc/uptime").ok()?;
    uptime.split('.').next()?.parse().ok()
}
