//! A console prepares the card or the drive that installs BathynomOS on another one
//! ([ADR 0115](../../../docs/adr/0115-a-console-prepares-another.md)): which consoles a
//! release can be written for, and the writing, in which systemd-pull reads and
//! checks the files of a release.

mod hekate;
pub mod machines;
pub mod pull;
pub mod release;
mod sequence;
pub mod write;

/// What the shell shares with the unit that writes, both as the player's user.
pub const DIRECTORY: &str = "/run/bathynomos-card";

const UNIT_PREFIX: &str = "bathynomos-write-card@";
const UNIT_SUFFIX: &str = ".service";

/// The unit that writes the disk whose kernel's name is `disk`.
#[must_use]
pub fn unit(disk: &str) -> String {
    format!("{UNIT_PREFIX}{disk}{UNIT_SUFFIX}")
}

/// The name of the disk that `unit` writes, if it is such a unit.
#[must_use]
pub fn disk_of(unit: &str) -> Option<&str> {
    unit.strip_prefix(UNIT_PREFIX)?.strip_suffix(UNIT_SUFFIX)
}
