//! The files of an update and of a release: their names, their compression, and the list
//! of their hashes.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::arch::Arch;
use crate::command::{run_command, spawn_error};

/// The identifier of the image that has no family, `ImageId=` in mkosi's configuration. The
/// names of its files start with it.
pub const IMAGE_ID: &str = "bathynomos";

/// Name of the files' list of hashes, whose signature consoles check.
pub const CHECKSUMS: &str = "SHA256SUMS";

/// The families of machines whose updates a release holds (ADR 0069), all for 64-bit ARM.
pub const FAMILIES: [&str; 2] = ["h700", "switch"];

/// The identifier of the image, that of `family` if there is one. The files of an update start
/// with it, so a console takes its own only.
pub fn image_id(family: Option<&str>) -> String {
    match family {
        Some(family) => format!("{IMAGE_ID}-{family}"),
        None => IMAGE_ID.to_owned(),
    }
}

/// The names of the files of an update of one image.
#[derive(Debug, PartialEq, Eq)]
pub struct UpdateFiles {
    pub kernel: String,
    pub hash_tree: String,
    pub system: String,
}

impl UpdateFiles {
    /// Finds those of `image` among `names`, which hold the identifiers of the partitions.
    pub fn find(names: &[String], image: &str, version: &str, arch: Arch) -> Result<Self> {
        let system = format!("{image}_{version}.usr-{}", arch.name());
        Ok(Self {
            kernel: only(names, &kernel_image(image, version, arch), "")?,
            hash_tree: only(names, &format!("{system}-verity."), ".raw.zst")?,
            system: only(names, &format!("{system}."), ".raw.zst")?,
        })
    }

    pub fn names(&self) -> [&str; 3] {
        [&self.kernel, &self.hash_tree, &self.system]
    }
}

/// The names of the files of a release for one processor: the update, and the medium that
/// installs it.
#[derive(Debug, PartialEq, Eq)]
pub struct ReleaseFiles {
    pub arch: Arch,
    pub update: UpdateFiles,
    pub medium: String,
}

impl ReleaseFiles {
    /// Finds them among `names`.
    pub fn find(names: &[String], version: &str, arch: Arch) -> Result<Self> {
        Ok(Self {
            arch,
            update: UpdateFiles::find(names, IMAGE_ID, version, arch)?,
            medium: only(names, &medium_name(version, arch), "")?,
        })
    }
}

/// The one of `names` with this start and this end.
fn only(names: &[String], prefix: &str, suffix: &str) -> Result<String> {
    let mut matching = names
        .iter()
        .filter(|name| name.starts_with(prefix) && name.ends_with(suffix));
    match (matching.next(), matching.next()) {
        (Some(name), None) => Ok(name.clone()),
        _ => bail!("there is not exactly one file {prefix}*{suffix}"),
    }
}

/// The name of the installation medium of `version` for `arch`.
pub fn medium_name(version: &str, arch: Arch) -> String {
    format!("bathynomos-installer_{version}.{}.raw.zst", arch.name())
}

/// The name of the kernel image of `version` for `arch` in an update of `image`.
pub fn kernel_image(image: &str, version: &str, arch: Arch) -> String {
    format!("{image}_{version}.{}.efi", arch.name())
}

/// The names of the files in `dir`, sorted.
pub fn file_names(dir: &Path) -> Result<Vec<String>> {
    let mut names = fs::read_dir(dir)
        .and_then(|entries| {
            entries
                .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
                .collect::<std::io::Result<Vec<_>>>()
        })
        .with_context(|| format!("failed to list {}", dir.display()))?;
    names.sort_unstable();
    Ok(names)
}

/// Compresses `file` into `compressed`, as systemd-sysupdate reads it.
pub fn compress(file: &Path, compressed: &Path) -> Result<()> {
    run_command(
        Command::new("zstd")
            .args(["--quiet", "--force", "-T0", "-10", "-o"])
            .arg(compressed)
            .arg(file),
    )
}

/// Writes the list of hashes of `files`, which are in `dir`.
pub fn write_list(dir: &Path, files: &[String]) -> Result<()> {
    let checksums = Command::new("sha256sum")
        .args(files)
        .current_dir(dir)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|err| spawn_error("sha256sum", err))?;
    if !checksums.status.success() {
        bail!("`sha256sum` failed with {}", checksums.status);
    }
    fs::write(dir.join(CHECKSUMS), checksums.stdout)
        .with_context(|| format!("failed to write {CHECKSUMS}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        [
            "bathynomos-installer_1.2.0.arm64.raw.zst",
            "bathynomos-installer_1.2.0.x86-64.raw.zst",
            "bathynomos_1.2.0.arm64.efi",
            "bathynomos_1.2.0.usr-arm64-verity.b1.raw.zst",
            "bathynomos_1.2.0.usr-arm64.b2.raw.zst",
            "bathynomos_1.2.0.usr-x86-64-verity.a1.raw.zst",
            "bathynomos_1.2.0.usr-x86-64.a2.raw.zst",
            "bathynomos_1.2.0.x86-64.efi",
        ]
        .map(str::to_owned)
        .into()
    }

    #[test]
    fn a_release_has_four_files_for_each_processor() -> Result<()> {
        let files = ReleaseFiles::find(&names(), "1.2.0", Arch::Arm64)?;
        assert_eq!(
            files.update.names(),
            [
                "bathynomos_1.2.0.arm64.efi",
                "bathynomos_1.2.0.usr-arm64-verity.b1.raw.zst",
                "bathynomos_1.2.0.usr-arm64.b2.raw.zst",
            ]
        );
        assert_eq!(files.medium, "bathynomos-installer_1.2.0.arm64.raw.zst");
        assert!(ReleaseFiles::find(&names(), "1.2.0", Arch::X86_64).is_ok());
        Ok(())
    }

    #[test]
    fn a_release_that_lacks_or_repeats_a_file_is_refused() {
        let mut repeated = names();
        repeated.push("bathynomos_1.2.0.usr-x86-64.a3.raw.zst".to_owned());
        assert!(ReleaseFiles::find(&repeated, "1.2.0", Arch::X86_64).is_err());
        assert!(ReleaseFiles::find(&names()[..7], "1.2.0", Arch::X86_64).is_err());
        assert!(ReleaseFiles::find(&names(), "1.2", Arch::X86_64).is_err());
    }

    #[test]
    fn the_update_of_a_family_is_apart_from_the_others() -> Result<()> {
        let image = image_id(Some("h700"));
        let family: Vec<_> = names()[2..5]
            .iter()
            .map(|name| name.replacen(IMAGE_ID, &image, 1))
            .collect();
        let all = [names(), family.clone()].concat();
        let find =
            |names: &[String], image: &str| UpdateFiles::find(names, image, "1.2.0", Arch::Arm64);
        assert_eq!(find(&all, &image)?.names().map(str::to_owned), family[..]);
        assert_eq!(find(&all, IMAGE_ID)?, find(&names(), IMAGE_ID)?);
        assert!(find(&names(), &image).is_err());
        Ok(())
    }
}
