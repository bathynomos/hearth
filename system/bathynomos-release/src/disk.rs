//! The partitions of a disk image.

use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::command::spawn_error;

/// GPT type of the EFI system partition.
pub const BOOT_PARTITION: &str = "C12A7328-F81F-11D2-BA4B-00A0C93EC93B";

/// Offset in bytes of the first partition of the GPT type `kind` in the disk image `image`.
pub fn partition_offset(image: &Path, kind: &str) -> Result<u64> {
    Ok(partition(image, kind)?.offset)
}

/// Number, from 1, of the first partition of the GPT type `kind` in the disk image `image`.
pub fn partition_number(image: &Path, kind: &str) -> Result<usize> {
    Ok(partition(image, kind)?.number)
}

#[derive(Debug, PartialEq)]
struct Partition {
    number: usize,
    /// In bytes.
    offset: u64,
}

fn partition(image: &Path, kind: &str) -> Result<Partition> {
    let output = Command::new("sfdisk")
        .arg("--json")
        .arg(image)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|err| spawn_error("sfdisk", err))?;
    if !output.status.success() {
        bail!("`sfdisk` failed with {}", output.status);
    }
    find_in_table(&output.stdout, kind)
        .with_context(|| format!("no partition of type {kind} in {}", image.display()))
}

/// Finds a partition in the partition table that `sfdisk --json` printed, in which the images
/// of BathynomOS leave no number out.
fn find_in_table(table: &[u8], kind: &str) -> Option<Partition> {
    let table: serde_json::Value = serde_json::from_slice(table).ok()?;
    let table = &table["partitiontable"];
    let partitions = table["partitions"].as_array()?;
    let index = partitions
        .iter()
        .position(|partition| partition["type"] == kind)?;
    Some(Partition {
        number: index + 1,
        offset: partitions[index]["start"].as_u64()? * table["sectorsize"].as_u64()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_partition_by_its_type() {
        const OTHER: &str = "8484680C-9521-48C6-9C11-B0720656F69E";
        let table = br#"{"partitiontable": {"label": "gpt", "sectorsize": 512, "partitions": [
            {"start": 2048, "type": "C12A7328-F81F-11D2-BA4B-00A0C93EC93B"},
            {"start": 2361344, "type": "8484680C-9521-48C6-9C11-B0720656F69E"}
        ]}}"#;
        let found = |number, offset| Some(Partition { number, offset });
        assert_eq!(find_in_table(table, BOOT_PARTITION), found(1, 2048 * 512));
        assert_eq!(find_in_table(table, OTHER), found(2, 2_361_344 * 512));
        assert_eq!(find_in_table(b"{}", OTHER), None);
    }
}
