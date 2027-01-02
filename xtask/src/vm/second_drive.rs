//! The drive that the console erases, for games or for another console: a USB disk that is
//! plugged in while the guest runs, and unplugged without a word to it.

use std::fs::File;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde_json::json;

use super::qmp::Qmp;

/// The name of the disk for QEMU, plugged in or not.
const DISK: &str = "second-drive";

pub struct SecondDrive {
    image: PathBuf,
    /// Whether QEMU opened the file, which it keeps while the disk is unplugged.
    opened: bool,
}

impl SecondDrive {
    /// Creates an empty disk of `size` bytes in the sparse file `image`.
    pub fn create(image: PathBuf, size: u64) -> Result<Self> {
        File::create(&image)
            .and_then(|file| file.set_len(size))
            .with_context(|| format!("failed to create {}", image.display()))?;
        Ok(Self {
            image,
            opened: false,
        })
    }

    pub fn plug_in(&mut self, qmp: &mut Qmp) -> Result<()> {
        if !self.opened {
            let file = json!({ "driver": "file", "filename": self.image.display().to_string() });
            let disk = json!({ "driver": "raw", "node-name": DISK, "file": file });
            qmp.execute("blockdev-add", Some(disk))?;
            self.opened = true;
        }
        let device = json!({
            "driver": "usb-storage",
            "bus": "usb.0",
            "id": DISK,
            "drive": DISK,
        });
        qmp.execute("device_add", Some(device))?;
        Ok(())
    }

    pub fn unplug(&self, qmp: &mut Qmp) -> Result<()> {
        qmp.execute("device_del", Some(json!({ "id": DISK })))?;
        Ok(())
    }
}
