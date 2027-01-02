//! hekate, which starts the card of a Switch. BathynomOS does not ship it: its author's
//! latest release goes on the card that a player prepares.

use std::fs::{self, File};
use std::io::{Read, Seek};
use std::ops::Range;
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use zip::ZipArchive;

use crate::pull::{Check, Pull};
use crate::release::{Source, file_url};

const LATEST: &str = "https://api.github.com/repos/CTCaer/hekate/releases/latest";
const DOWNLOADS: &str = "https://github.com/CTCaer/hekate/releases/download/";
/// How the names of its files start, before their version.
const NAME: &str = "hekate_ctcaer_";
/// What it needs on the card.
const DIRECTORY: &str = "bootloader/";
/// What the image of the system has there already, and which tells hekate how to start it.
const OURS: [&str; 2] = ["bootloader/hekate_ipl.ini", "bootloader/ini/"];
/// Where a chip inside the console looks for what it starts.
const PAYLOAD: &str = "payload.bin";

/// The description of a release takes some tens of kilobytes.
const MAX_DESCRIPTION: u64 = 4 * 1024 * 1024;
/// The archive takes less than a megabyte.
const MAX_ARCHIVE: u64 = 16 * 1024 * 1024;
/// Of the archive or of the partition, in bytes: each takes less than 10 MB.
const MAX_CONTENT: u64 = 32 * 1024 * 1024;
const BLOCK: usize = 64 * 1024;

const SECTOR: u64 = 512;
/// The type of a partition of files, as a GPT writes it.
const BASIC_DATA: [u8; 16] = [
    0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7,
];

fn is_archive(name: &str) -> bool {
    name.starts_with(NAME) && name.ends_with(".zip")
}

/// The numbers in `name`, which order the versions.
fn version(name: &str) -> Vec<u32> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter_map(|number| number.parse().ok())
        .collect()
}

/// The latest archive of hekate among the files of a release on a drive.
pub fn beside(source: &Source) -> Result<Option<PathBuf>> {
    let Source::Directory(directory) = source else {
        return Ok(None);
    };
    let mut archives = Vec::new();
    for entry in directory.read_dir()? {
        let entry = entry?;
        if let Some(name) = entry.file_name().to_str()
            && is_archive(name)
        {
            archives.push((version(name), entry.path()));
        }
    }
    Ok(archives.into_iter().max().map(|(_, path)| path))
}

/// What GitHub tells of a release.
#[derive(Deserialize)]
struct Description {
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    /// Such as `sha256:5d45…`.
    digest: Option<String>,
}

impl Description {
    /// The address of the archive, and its SHA-256 digest.
    fn archive(&self) -> Result<(&str, &str)> {
        let asset = self.assets.iter().find(|asset| is_archive(&asset.name));
        let asset = asset.context("the latest hekate has no archive")?;
        let url = &asset.browser_download_url;
        ensure!(url.starts_with(DOWNLOADS), "{url} is not of its author");
        let digest = asset.digest.as_deref();
        let digest = digest
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .filter(|digest| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
            .with_context(|| format!("{url} has no digest"))?;
        Ok((url, digest))
    }
}

/// Its files, each with its path on the card.
pub struct Hekate(Vec<(String, Vec<u8>)>);

impl Hekate {
    /// That beside the files of `source`, or else its author's latest.
    pub fn get(pull: &Pull, source: &Source) -> Result<Self> {
        if let Some(path) = beside(source)? {
            let url = file_url(&path);
            let hekate = pulled(pull, &url, Check::Server, MAX_ARCHIVE).and_then(Self::read);
            match &hekate {
                Ok(_) => return hekate,
                Err(error) => tracing::warn!(url, "not a hekate to use: {error:#}"),
            }
        }
        let description = pulled(pull, LATEST, Check::Server, MAX_DESCRIPTION)?;
        let description: Description =
            serde_json::from_reader(description).context("the latest hekate is not known")?;
        let (url, digest) = description.archive()?;
        tracing::info!(url, "hekate");
        Self::read(pulled(pull, url, Check::Digest(digest), MAX_ARCHIVE)?)
    }

    fn read(archive: impl Read + Seek) -> Result<Self> {
        let mut archive = ZipArchive::new(archive).context("the archive cannot be read")?;
        let mut files = Vec::new();
        let mut left = MAX_CONTENT;
        for index in 0..archive.len() {
            let mut file = archive.by_index(index)?;
            if !file.is_file() {
                continue;
            }
            let path = file.enclosed_name();
            let path = path.as_deref().and_then(Path::to_str);
            let mut path = path.context("the archive has a wrong name")?.to_owned();
            if path.starts_with(NAME) && path.ends_with(".bin") {
                PAYLOAD.clone_into(&mut path);
            } else if !path.starts_with(DIRECTORY) || OURS.iter().any(|it| path.starts_with(it)) {
                continue;
            }
            left = left
                .checked_sub(file.size())
                .context("the archive holds too much")?;
            let mut content = Vec::new();
            (&mut file).take(MAX_CONTENT).read_to_end(&mut content)?;
            files.push((path, content));
        }
        let has = |wanted: &dyn Fn(&str) -> bool| files.iter().any(|(path, _)| wanted(path));
        ensure!(
            has(&|path| path == PAYLOAD) && has(&|path| path.starts_with(DIRECTORY)),
            "the archive is not one of hekate"
        );
        Ok(Self(files))
    }

    /// Adds its files to the first partition of `disk`, where it looks for them. Stops
    /// once `may_go_on` fails, which is asked before each block that is written.
    pub fn put(&self, disk: &File, may_go_on: impl Fn() -> Result<()>) -> Result<()> {
        let partition = first_partition(disk)?;
        let scratch = tempfile::tempdir().context("no room to prepare the partition")?;
        let files = scratch.path().join("files");
        for (path, content) in &self.0 {
            let path = files.join(path);
            if let Some(directory) = path.parent() {
                fs::create_dir_all(directory)?;
            }
            fs::write(path, content)?;
        }
        // mtools opens what it changes by a path, and the player's user has none to the disk.
        let volume = scratch.path().join("volume");
        let copy = File::create_new(&volume)?;
        copy.set_len(partition.end - partition.start)?;
        copy_content(disk, &partition, |at, block| {
            Ok(copy.write_all_at(block, at - partition.start)?)
        })?;
        drop(copy);
        add(&files, &volume)?;
        // Files were only added: nothing that the partition held became empty.
        let volume = File::open(&volume)?;
        let whole = 0..partition.end - partition.start;
        copy_content(&volume, &whole, |at, block| {
            may_go_on()?;
            Ok(disk.write_all_at(block, partition.start + at)?)
        })
    }
}

/// Gives `write` each block of `range` in `from` that is not empty, with its place.
fn copy_content(
    from: &File,
    range: &Range<u64>,
    write: impl Fn(u64, &[u8]) -> Result<()>,
) -> Result<()> {
    let mut left = MAX_CONTENT;
    let mut block = vec![0; BLOCK];
    let mut at = range.start;
    while at < range.end {
        let size = usize::try_from(range.end - at).map_or(BLOCK, |left| left.min(BLOCK));
        let block = &mut block[..size];
        from.read_exact_at(block, at)?;
        if block.iter().any(|&byte| byte != 0) {
            left = left
                .checked_sub(size as u64)
                .context("the partition holds too much")?;
            write(at, block)?;
        }
        at += size as u64;
    }
    Ok(())
}

/// Adds what the directory `files` holds to the file system in `volume`.
fn add(files: &Path, volume: &Path) -> Result<()> {
    let mut mcopy = Command::new("mcopy");
    mcopy.args(["-s", "-D", "o", "-i"]).arg(volume);
    for entry in files.read_dir()? {
        mcopy.arg(entry?.path());
    }
    let status = mcopy.arg("::/").stdin(Stdio::null()).status();
    let status = status.context("cannot start mcopy")?;
    ensure!(status.success(), "mcopy failed with {status}");
    Ok(())
}

/// Where the first partition of `disk` is, in bytes, if it is one for files.
fn first_partition(disk: &File) -> Result<Range<u64>> {
    let number = |bytes: &[u8], at: usize| {
        let mut number = [0; 8];
        number.copy_from_slice(&bytes[at..at + 8]);
        u64::from_le_bytes(number)
    };
    let bytes = |sectors: u64| {
        let bytes = sectors.checked_mul(SECTOR);
        bytes.context("the partitions of the card are out of it")
    };
    let mut header = [0; 512];
    disk.read_exact_at(&mut header, SECTOR)?;
    ensure!(
        header.starts_with(b"EFI PART"),
        "the card has no partitions"
    );
    let mut entry = [0; 128];
    disk.read_exact_at(&mut entry, bytes(number(&header, 72))?)?;
    ensure!(
        entry.starts_with(&BASIC_DATA),
        "the card does not start with a partition of files"
    );
    let range = bytes(number(&entry, 32))?..bytes(number(&entry, 40).saturating_add(1))?;
    ensure!(
        !range.is_empty(),
        "the first partition of the card has no size"
    );
    Ok(range)
}

fn pulled(pull: &Pull, url: &str, check: Check, max_size: u64) -> Result<File> {
    let mut file = tempfile::tempfile().context("cannot keep what is read")?;
    pull.read(url, check, max_size, file.try_clone()?.into())?;
    file.rewind()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write as _};

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    const START: u64 = 2048;
    const SECTORS: u64 = 128 * 1024;

    fn archive(files: &[(&str, &str)]) -> Result<Cursor<Vec<u8>>> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        archive.add_directory("bootloader/", SimpleFileOptions::default())?;
        for (name, content) in files {
            archive.start_file(*name, SimpleFileOptions::default())?;
            archive.write_all(content.as_bytes())?;
        }
        Ok(archive.finish()?)
    }

    /// What `program` says.
    fn run(program: &str, arguments: &[&str], volume: &Path) -> Result<String> {
        let output = Command::new(program).args(arguments).arg(volume).output()?;
        ensure!(output.status.success(), "{program}: {output:?}");
        Ok(String::from_utf8(output.stdout)?)
    }

    /// A card whose first partition holds `volume`.
    fn card(volume: &[u8]) -> Result<File> {
        let disk = tempfile::tempfile()?;
        disk.set_len((START + SECTORS + 1) * SECTOR)?;
        disk.write_all_at(b"EFI PART", SECTOR)?;
        disk.write_all_at(&2_u64.to_le_bytes(), SECTOR + 72)?;
        disk.write_all_at(&BASIC_DATA, 2 * SECTOR)?;
        disk.write_all_at(&START.to_le_bytes(), 2 * SECTOR + 32)?;
        disk.write_all_at(&(START + SECTORS - 1).to_le_bytes(), 2 * SECTOR + 40)?;
        disk.write_all_at(volume, START * SECTOR)?;
        Ok(disk)
    }

    #[test]
    fn a_card_gets_the_files_of_hekate_beside_its_own() -> TestResult {
        let scratch = tempfile::tempdir()?;
        let volume = scratch.path().join("volume");
        File::create(&volume)?.set_len(SECTORS * SECTOR)?;
        run("mkfs.vfat", &["-F32"], &volume)?;
        let own = scratch.path().join("own");
        fs::create_dir_all(own.join("bootloader"))?;
        fs::write(own.join("bootloader/hekate_ipl.ini"), "ours")?;
        add(&own, &volume)?;
        let card = card(&fs::read(&volume)?)?;

        let hekate = Hekate::read(archive(&[
            ("bootloader/hekate_ipl.ini", "theirs"),
            ("bootloader/ini/more.ini", "theirs"),
            ("bootloader/sys/l4t/bpmpfw.bin", "memory"),
            ("hekate_ctcaer_6.5.6.bin", "hekate"),
            ("readme.txt", "no"),
        ])?)?;
        hekate.put(&card, || Ok(()))?;

        let mut content = vec![0; usize::try_from(SECTORS * SECTOR)?];
        card.read_exact_at(&mut content, START * SECTOR)?;
        fs::write(&volume, content)?;
        run("fsck.vfat", &["-n"], &volume)?;
        let found = scratch.path().join("found");
        fs::create_dir(&found)?;
        let status = Command::new("mcopy")
            .args(["-s", "-i"])
            .args([&volume, Path::new("::/"), &found])
            .status()?;
        assert!(status.success());
        for (path, expected) in [
            ("bootloader/hekate_ipl.ini", "ours"),
            ("bootloader/sys/l4t/bpmpfw.bin", "memory"),
            ("payload.bin", "hekate"),
        ] {
            assert_eq!(fs::read_to_string(found.join(path))?, expected, "{path}");
        }
        for path in ["readme.txt", "bootloader/ini"] {
            assert!(!found.join(path).exists(), "{path}");
        }
        let mut beyond = [1; 512];
        card.read_exact_at(&mut beyond, (START + SECTORS) * SECTOR)?;
        assert_eq!(beyond, [0; 512], "what follows the partition is left");
        Ok(())
    }

    #[test]
    fn another_archive_or_another_disk_is_refused() -> TestResult {
        assert!(Hekate::read(archive(&[("bootloader/a", "")])?).is_err());
        assert!(Hekate::read(archive(&[("hekate_ctcaer_1.bin", "")])?).is_err());
        let outside = [("bootloader/../../a", ""), ("hekate_ctcaer_1.bin", "")];
        assert!(Hekate::read(archive(&outside)?).is_err());
        assert!(Hekate::read(Cursor::new(b"none")).is_err());
        let disk = tempfile::tempfile()?;
        disk.set_len(4096)?;
        assert!(Hekate(Vec::new()).put(&disk, || Ok(())).is_err());
        Ok(())
    }

    #[test]
    fn what_starts_bathynomos_is_not_replaced() {
        let image =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../image/arm64/switch/loaders/card");
        for path in OURS {
            assert!(image.join(path).exists(), "{path}");
        }
    }

    #[test]
    fn the_latest_archive_of_a_drive_is_taken() -> TestResult {
        let drive = tempfile::tempdir()?;
        let source = Source::Directory(drive.path().into());
        assert_eq!(beside(&source)?, None);
        let latest = "hekate_ctcaer_6.5.10_Nyx_1.9.9.zip";
        for name in [
            "hekate_ctcaer_6.5.6_Nyx_1.9.5.zip",
            latest,
            "hekate_ctcaer_7.0.0.bin",
            "joiner_scripts.zip",
        ] {
            fs::write(drive.path().join(name), "")?;
        }
        assert_eq!(beside(&source)?, Some(drive.path().join(latest)));
        assert_eq!(beside(&Source::Online)?, None);
        Ok(())
    }

    #[test]
    fn a_download_is_of_its_author_and_has_a_digest() -> TestResult {
        let digest = "879d539350d830c6afb4d8f6baf5a7c604dc63c162899074e38441a663a47cf7";
        let name = "hekate_ctcaer_6.5.6_Nyx_1.9.5.zip";
        let ours = format!("{DOWNLOADS}v6.5.6/{name}");
        let described = |url: &str, digest: serde_json::Value| {
            let other = serde_json::json!({
                "name": "hekate_ctcaer_6.5.6.bin",
                "browser_download_url": "https://github.com/",
            });
            let archive = serde_json::json!({
                "name": name, "browser_download_url": url, "digest": digest,
            });
            let assets = serde_json::json!({ "assets": [other, archive] });
            serde_json::from_value::<Description>(assets)
        };
        let prefixed = || format!("sha256:{digest}").into();
        assert_eq!(described(&ours, prefixed())?.archive()?, (&*ours, digest));
        for (url, digest) in [
            (&*ours, serde_json::Value::Null),
            (&*ours, "sha256:no".into()),
            ("https://example.org/hekate.zip", prefixed()),
        ] {
            assert!(described(url, digest)?.archive().is_err());
        }
        Ok(())
    }
}
