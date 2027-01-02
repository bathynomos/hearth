//! Where a card is made from: the latest release online, or its files on a drive.

use std::fmt::Write as _;
use std::io::{Read as _, Seek as _};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result};
use bathynomos_release::files::CHECKSUMS;
use serde::{Deserialize, Serialize};

use crate::hekate;
use crate::machines::{MACHINES, Machine};
use crate::pull::{Check, Pull};

const RELEASES: &str = "https://github.com/bathynomos/bathynomos/releases";
/// The longest that a source is waited for: one that does not answer is no source.
pub(crate) const LOOK_TIMEOUT: Duration = Duration::from_secs(60);
/// The list of a release takes a few kilobytes.
const MAX_LIST: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Online,
    /// The directory that holds the files of a release.
    Directory(PathBuf),
}

impl Source {
    /// Whether `directory` seems to hold a release. Its signature is not looked at.
    #[must_use]
    pub fn is_in(directory: &Path) -> bool {
        directory.join(CHECKSUMS).is_file()
    }

    /// The address of the list of the latest release.
    fn list(&self) -> String {
        match self {
            Self::Online => format!("{RELEASES}/latest/download/{CHECKSUMS}"),
            Self::Directory(directory) => file_url(&directory.join(CHECKSUMS)),
        }
    }

    /// The address of `file`, of the release `version`: another may come out meanwhile.
    #[must_use]
    pub fn file(&self, version: &str, file: &str) -> String {
        match self {
            Self::Online => format!("{RELEASES}/download/v{version}/{file}"),
            Self::Directory(directory) => file_url(&directory.join(file)),
        }
    }
}

pub(crate) fn file_url(path: &Path) -> String {
    let mut url = "file://".to_owned();
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            url.push(char::from(byte));
        } else {
            // Writing to a string does not fail.
            let _ = write!(url, "%{byte:02X}");
        }
    }
    url
}

/// A release that holds what some consoles need.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Release {
    pub version: String,
    /// The identifiers of those consoles, in their order.
    pub machines: Vec<&'static str>,
    /// Whether hekate is beside its files, so that no network is needed for a Switch.
    pub brings_hekate: bool,
}

/// The release that `source` holds, whose list is signed; none when it holds nothing to
/// prepare a console with.
pub fn find(source: &Source) -> Result<Option<Release>> {
    find_with(&Pull::default(), source)
}

fn find_with(pull: &Pull, source: &Source) -> Result<Option<Release>> {
    let mut file = tempfile::tempfile().context("cannot keep the list of the release")?;
    pull.read(
        &source.list(),
        Check::Signature,
        file.try_clone()?.into(),
        LOOK_TIMEOUT,
    )?;
    file.rewind()?;
    let mut list = String::new();
    file.take(MAX_LIST).read_to_string(&mut list)?;
    let Some(mut release) = release(&list) else {
        return Ok(None);
    };
    release.brings_hekate = hekate::beside(source)?.is_some();
    Ok(Some(release))
}

/// The release whose files have these hashes.
fn release(list: &str) -> Option<Release> {
    let files: Vec<&str> = list
        .lines()
        .filter_map(|line| line.split_once("  ").map(|(_, file)| file))
        .collect();
    let version = files.iter().find_map(|file| {
        let (image, rest) = file.split_once('_')?;
        let (version, _) = rest.strip_suffix(".efi")?.rsplit_once('.')?;
        (image == bathynomos_release::files::IMAGE_ID).then_some(version)
    })?;
    let has_all = |machine: &&Machine| {
        let parts = machine.parts(version);
        parts.iter().all(|part| files.contains(&&*part.file))
    };
    let machines: Vec<_> = MACHINES
        .iter()
        .filter(has_all)
        .map(|machine| machine.id)
        .collect();
    (!machines.is_empty()).then(|| Release {
        version: version.to_owned(),
        machines,
        brings_hekate: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "\
01  bathynomos-h700_0.3.0.arm64.efi
02  bathynomos-installer-h700_0.3.0.arm64.raw.zst
03  bathynomos-installer-switch_0.3.0.arm64.raw.zst
03  bathynomos-installer_0.3.0.arm64.raw.zst
04  bathynomos-installer_0.3.0.x86-64.raw.zst
05  bathynomos-loader-h700_0.3.0.rg35xx-h.bin
06  bathynomos-loader-h700_0.3.0.rg28xx.bin
07  bathynomos_0.3.0.arm64.efi
08  bathynomos_0.3.0.x86-64.efi
";

    fn without(file: &str) -> String {
        LIST.lines()
            .filter(|line| !line.contains(file))
            .map(|line| format!("{line}\n"))
            .collect()
    }

    #[test]
    fn a_release_offers_the_consoles_whose_files_it_has() {
        let found = release(LIST);
        let expected = Release {
            version: "0.3.0".into(),
            machines: vec!["pc", "rg28xx", "rg35xx-h", "switch"],
            brings_hekate: false,
        };
        assert_eq!(found, Some(expected));
        let machines = |list: &str| release(list).map(|release| release.machines);
        assert_eq!(
            machines(&without("installer-h700")),
            Some(vec!["pc", "switch"])
        );
        assert_eq!(
            machines(&without("installer_0.3.0.x86-64")),
            Some(vec!["rg28xx", "rg35xx-h", "switch"])
        );
        assert_eq!(machines(&without("installer")), None);
        assert_eq!(release(""), None);
    }

    #[test]
    fn a_source_gives_the_address_of_each_file() {
        let online = Source::Online;
        assert_eq!(
            online.file("0.3.0", "a.raw.zst"),
            "https://github.com/bathynomos/bathynomos/releases/download/v0.3.0/a.raw.zst"
        );
        let drive = Source::Directory("/run/media/My drive/é".into());
        assert_eq!(
            drive.file("0.3.0", "a_0.3.0.bin"),
            "file:///run/media/My%20drive/%C3%A9/a_0.3.0.bin"
        );
    }

    #[test]
    fn a_source_that_cannot_be_read_has_no_release() {
        let nowhere = Source::Directory("/nowhere".into());
        assert!(find_with(&Pull::with(Path::new("false")), &nowhere).is_err());
        assert_eq!(
            find_with(&Pull::with(Path::new("true")), &nowhere).ok(),
            Some(None)
        );
    }
}
