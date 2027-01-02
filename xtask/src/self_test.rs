//! `cargo xtask self-test`: makes the self-test drive from the image, a disk image to write to
//! a USB drive (ADR 0061).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use bathynomos_release::disk::partition_offset;

use crate::{disk, repo_root, run_command};

/// The profile of the kernel image that the drive starts
/// (`image/mkosi.uki-profiles/self-test.conf`).
const PROFILE: &str = "self-test";

/// The partition of the reports, by the name that the image looks for
/// (`image/system-disk/usr/lib/udev/rules.d/91-bathynomos-system-disk.rules`).
const REPORTS_PARTITION: &str = "bathynomos-reports";
/// The name of the drive on a computer.
const REPORTS_LABEL: &str = "BATHYNOMOS";
/// Room for the journals and the core dumps of many starts.
const REPORTS_SIZE: u64 = 512 << 20;

#[derive(clap::Args)]
pub struct Args {
    /// Disk image to start from the drive [default: out/image/prod/bathynomos.raw]
    #[arg(long, value_name = "PATH")]
    image: Option<PathBuf>,
}

pub fn run(args: &Args) -> Result<()> {
    let root = repo_root();
    let image = args
        .image
        .clone()
        .unwrap_or_else(|| root.join("out/image/prod/bathynomos.raw"));
    let dir = root.join("out/self-test");
    fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
    let drive = dir.join("bathynomos-self-test.raw");
    make(&image, &drive)?;
    println!("self-test drive: {}", drive.display());
    Ok(())
}

/// Makes the self-test drive, the file `drive`, from the disk image `image`.
pub fn make(image: &Path, drive: &Path) -> Result<()> {
    disk::copy_to_start(image, drive, PROFILE)?;
    disk::append_fat_partition(drive, REPORTS_PARTITION, REPORTS_LABEL, REPORTS_SIZE)
}

/// Makes the card `card` that tests a machine, from the disk image `image` of a family, which
/// has the partition of the reports already.
pub fn make_card(image: &Path, card: &Path) -> Result<()> {
    disk::copy_to_start(image, card, PROFILE)
}

/// Copies the reports of the drive, the file `drive`, into the directory `to`.
pub fn copy_reports(drive: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to).with_context(|| format!("failed to create {}", to.display()))?;
    let start = partition_offset(drive, disk::DATA_PARTITION)?;
    run_command(
        Command::new("mcopy")
            .args(["-s", "-n", "-i"])
            .arg(format!("{}@@{start}", drive.display()))
            .arg("::*")
            .arg(to),
    )
}
