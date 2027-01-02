//! The drives that games can be written to.

use std::path::PathBuf;

use sysinfo::{DiskRefreshKind, Disks};

/// A USB drive or a memory card.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Drive {
    pub name: String,
    pub path: PathBuf,
    /// In bytes.
    pub free: u64,
}

/// Those that are there now, by name.
pub fn list() -> Result<Vec<Drive>, sysinfo::Error> {
    let disks =
        Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing().with_storage())?;
    let mut drives: Vec<_> = disks
        .iter()
        .filter(|disk| disk.is_removable() && !disk.is_read_only())
        .map(|disk| {
            let path = disk.mount_point().to_owned();
            // That of the volume on Windows and macOS. Linux tells the device there, and names
            // the folder after the volume.
            let name = if cfg!(target_os = "linux") {
                path.file_name().unwrap_or(path.as_os_str())
            } else {
                disk.name()
            };
            Drive {
                name: name.to_string_lossy().into_owned(),
                free: disk.available_space(),
                path,
            }
        })
        .collect();
    drives.sort_by_cached_key(|drive| (drive.name.to_lowercase(), drive.path.clone()));
    Ok(drives)
}
