//! Disk images and their partitions.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail, ensure};
use bathynomos_release::disk::{BOOT_PARTITION, partition_number, partition_offset};
use memchr::memmem;

use crate::{run_command, spawn_error};

/// GPT type of a partition of files, which every system opens.
pub const DATA_PARTITION: &str = "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7";

const MIB: u64 = 1 << 20;
const SECTOR: u64 = 512;

/// Where every boot loader of `image/arm64/single-board` starts on a disk.
const BOOT_LOADER_START: u64 = 32 << 10;

/// The boot loader's configuration in the image.
const LOADER_CONF: &str = include_str!("../../image/mkosi.extra/usr/lib/bathynomos/loader.conf");

/// How much of an image is searched at a time.
const SEARCH_CHUNK: u64 = 4 << 20;

/// A new random UUID at each read.
const RANDOM_UUID: &str = "/proc/sys/kernel/random/uuid";

/// Offset in bytes of the first occurrence of `pattern` in the disk image `image`, from
/// `start` on.
pub fn find(image: &Path, start: u64, pattern: &[u8]) -> Result<u64> {
    let context = || format!("failed to read {}", image.display());
    let mut file = File::open(image).with_context(context)?;
    file.seek(SeekFrom::Start(start)).with_context(context)?;
    let mut offset = start;
    let mut window = Vec::new();
    loop {
        let read = (&mut file)
            .take(SEARCH_CHUNK)
            .read_to_end(&mut window)
            .with_context(context)?;
        if let Some(position) = memmem::find(&window, pattern) {
            return Ok(offset + position as u64);
        }
        if read == 0 {
            bail!(
                "no {:?} in {}",
                String::from_utf8_lossy(pattern),
                image.display()
            );
        }
        // The pattern may straddle two chunks.
        let searched = window.len().saturating_sub(pattern.len());
        window.drain(..searched);
        offset += searched as u64;
    }
}

/// Copies the disk image `image` to the file `medium`, whose boot loader starts the profile
/// `profile` of the kernel image. The boot partition gets an identifier of its own:
/// the system finds the disk it was booted from by it.
pub fn copy_to_start(image: &Path, medium: &Path, profile: &str) -> Result<()> {
    fs::copy(image, medium)
        .with_context(|| format!("failed to copy {} to {}", image.display(), medium.display()))?;
    let boot_partition = partition_offset(medium, BOOT_PARTITION)?;
    let conf = format!("{LOADER_CONF}default *@{profile}\n");
    write_boot_file(medium, boot_partition, "loader/loader.conf", &conf)?;
    renew_boot_partition_uuid(medium)
}

/// Writes `loader`, the boot loader of a single-board computer, to its place in the disk image
/// `medium`: after the partition table, before the first partition (ADR 0095).
pub fn write_boot_loader(medium: &Path, loader: &Path) -> Result<()> {
    let code = fs::read(loader).with_context(|| format!("cannot read {}", loader.display()))?;
    let end = partition_offset(medium, BOOT_PARTITION)?;
    ensure!(
        BOOT_LOADER_START + code.len() as u64 <= end,
        "{} does not fit before the first partition",
        loader.display()
    );
    let context = || format!("failed to write to {}", medium.display());
    let mut file = File::options()
        .write(true)
        .open(medium)
        .with_context(context)?;
    file.seek(SeekFrom::Start(BOOT_LOADER_START))
        .and_then(|_| file.write_all(&code))
        .with_context(context)
}

/// Adds to the disk image `image` a FAT partition `name` of `size` bytes, a file system named
/// `label` that every computer shows.
pub fn append_fat_partition(image: &Path, name: &str, label: &str, size: u64) -> Result<()> {
    let context = || format!("failed to extend {}", image.display());
    let file = File::options()
        .write(true)
        .open(image)
        .with_context(context)?;
    let length = file.metadata().with_context(context)?.len();
    // Partitions start at a whole MiB, and the table's copy follows the last one.
    file.set_len(length.next_multiple_of(MIB) + size + MIB)
        .with_context(context)?;
    drop(file);
    run_command(
        Command::new("sfdisk")
            .args(["--quiet", "--relocate", "gpt-bak-std"])
            .arg(image),
    )?;
    let partition = format!("type={DATA_PARTITION}, name={name}, size={}MiB", size / MIB);
    write_partitions(image, &["--append"], &partition)?;
    let start = partition_offset(image, DATA_PARTITION)?;
    run_command(
        Command::new("mkfs.fat")
            .args(["-F", "32", "-n", label, "--offset"])
            .arg((start / SECTOR).to_string())
            .arg(image)
            .arg((size / 1024).to_string())
            .stdout(Stdio::null()),
    )
}

/// Makes the disk image `drive`, whose only partition is a boot partition with a file `program`
/// that the firmware takes for a boot loader and cannot start.
pub fn make_damaged_boot_drive(drive: &Path, program: &str) -> Result<()> {
    const SIZE: u64 = 64 * MIB;
    let context = || format!("failed to create {}", drive.display());
    File::create(drive)
        .and_then(|file| file.set_len(SIZE))
        .with_context(context)?;
    write_partitions(
        drive,
        &[],
        &format!("label: gpt\nstart=1MiB, type={BOOT_PARTITION}"),
    )?;
    run_command(
        Command::new("mkfs.fat")
            .args(["-F", "16", "--offset"])
            .arg((MIB / SECTOR).to_string())
            .arg(drive)
            .arg(((SIZE - 2 * MIB) / 1024).to_string())
            .stdout(Stdio::null()),
    )?;
    let file_system = format!("{}@@{MIB}", drive.display());
    run_command(Command::new("mmd").args(["-i", &file_system, "::/EFI", "::/EFI/BOOT"]))?;
    write_boot_file(drive, MIB, &format!("EFI/BOOT/{program}"), "damaged")
}

/// Writes the file `path` of the FAT file system at `offset` in the disk image `image`.
fn write_boot_file(image: &Path, offset: u64, path: &str, content: &str) -> Result<()> {
    let mut mcopy = Command::new("mcopy")
        .args(["-o", "-i"])
        .arg(format!("{}@@{offset}", image.display()))
        .arg("-")
        .arg(format!("::/{path}"))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|err| spawn_error("mcopy", err))?;
    if let Some(mut stdin) = mcopy.stdin.take() {
        stdin
            .write_all(content.as_bytes())
            .with_context(|| format!("failed to write {path}"))?;
    }
    let status = mcopy.wait().context("failed to wait for `mcopy`")?;
    if !status.success() {
        bail!("`mcopy` failed with {status}");
    }
    Ok(())
}

/// Has `sfdisk` write the partitions that `script` describes into the disk image `image`.
fn write_partitions(image: &Path, options: &[&str], script: &str) -> Result<()> {
    let mut sfdisk = Command::new("sfdisk")
        .arg("--quiet")
        .args(options)
        .arg(image)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|err| spawn_error("sfdisk", err))?;
    if let Some(mut stdin) = sfdisk.stdin.take() {
        writeln!(stdin, "{script}").context("failed to describe the partitions")?;
    }
    let status = sfdisk.wait().context("failed to wait for `sfdisk`")?;
    if !status.success() {
        bail!("`sfdisk` failed with {status}");
    }
    Ok(())
}

/// Gives the boot partition of the disk image `image` a new unique identifier.
fn renew_boot_partition_uuid(image: &Path) -> Result<()> {
    let number = partition_number(image, BOOT_PARTITION)?;
    let uuid =
        fs::read_to_string(RANDOM_UUID).with_context(|| format!("failed to read {RANDOM_UUID}"))?;
    let status = Command::new("sfdisk")
        .args(["--quiet", "--part-uuid"])
        .arg(image)
        .args([number.to_string().as_str(), uuid.trim_end()])
        .status()
        .map_err(|err| spawn_error("sfdisk", err))?;
    if !status.success() {
        bail!("`sfdisk` failed with {status}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn make_table(image: &Path, table: &str) -> Result<()> {
        let mut sfdisk = Command::new("sfdisk")
            .arg("--quiet")
            .arg(image)
            .stdin(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = sfdisk.stdin.take() {
            stdin.write_all(table.as_bytes())?;
        }
        ensure!(sfdisk.wait()?.success(), "`sfdisk` failed");
        Ok(())
    }

    #[test]
    fn finds_bytes_across_chunks_from_an_offset() -> Result<()> {
        let mut image = tempfile::NamedTempFile::new()?;
        let mut content = vec![0; SEARCH_CHUNK as usize - 3];
        content[..4].copy_from_slice(b"here");
        content.extend_from_slice(b"here");
        image.write_all(&content)?;
        assert_eq!(find(image.path(), 0, b"here")?, 0);
        assert_eq!(find(image.path(), 1, b"here")?, SEARCH_CHUNK - 3);
        assert!(find(image.path(), 0, b"there").is_err());
        Ok(())
    }

    #[test]
    fn a_partition_of_files_is_added_after_the_others() -> Result<()> {
        let image = tempfile::NamedTempFile::new()?;
        image.as_file().set_len(12 * MIB)?;
        let table = "label: gpt\nsize=2MiB, type=uefi\nsize=8MiB, type=linux\n";
        make_table(image.path(), table)?;

        append_fat_partition(image.path(), "files", "FILES", 40 * MIB)?;
        let start = partition_offset(image.path(), DATA_PARTITION)?;
        assert_eq!(start, 11 * MIB);
        assert_eq!(partition_offset(image.path(), BOOT_PARTITION)?, MIB);
        let drive = format!("{}@@{start}", image.path().display());
        run_command(Command::new("mmd").args(["-i", &drive, "::/folder"]))
    }

    #[test]
    fn a_damaged_boot_drive_holds_the_program() -> Result<()> {
        let drive = tempfile::NamedTempFile::new()?;
        make_damaged_boot_drive(drive.path(), "BOOTAA64.EFI")?;
        assert_eq!(partition_offset(drive.path(), BOOT_PARTITION)?, MIB);
        let file_system = format!("{}@@{MIB}", drive.path().display());
        let program = Command::new("mtype")
            .args(["-i", &file_system, "::/EFI/BOOT/BOOTAA64.EFI"])
            .output()?;
        assert_eq!(program.stdout, b"damaged");
        Ok(())
    }

    #[test]
    fn a_boot_loader_lies_between_the_table_and_the_first_partition() -> Result<()> {
        let medium = tempfile::NamedTempFile::new()?;
        medium.as_file().set_len(12 * MIB)?;
        let table = "label: gpt\nsize=2MiB, type=uefi\n";
        make_table(medium.path(), table)?;

        let mut loader = tempfile::NamedTempFile::new()?;
        loader.write_all(&vec![7; (MIB - BOOT_LOADER_START) as usize])?;
        write_boot_loader(medium.path(), loader.path())?;
        assert_eq!(partition_offset(medium.path(), BOOT_PARTITION)?, MIB);
        let content = fs::read(medium.path())?;
        assert_eq!(find(medium.path(), 0, &[7; 512])?, BOOT_LOADER_START);
        assert_eq!(content[MIB as usize - 1..][..2], [7, 0]);

        loader.write_all(&[7])?;
        assert!(write_boot_loader(medium.path(), loader.path()).is_err());
        Ok(())
    }
}
