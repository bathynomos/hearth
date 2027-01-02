//! Prepares the files of a release for one processor (`cargo xtask release pack`), from what
//! `cargo xtask update` built. The workflow `release` then signs those of every processor
//! together (ADR 0107).

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use bathynomos_card::machines::MACHINES;
use bathynomos_release::arch::Arch;
use bathynomos_release::files::{
    self, FAMILIES, ReleaseFiles, card_name, loader_name, medium_name,
};
use clap::Subcommand;

use crate::family::Family;
use crate::{image, installer, recreate_dir, repo_root, update};

/// GitHub refuses larger files in a release.
const MAX_FILE_SIZE: u64 = (2 << 30) - 1;

#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    step: Step,
}

#[derive(Subcommand)]
enum Step {
    /// Gather in out/release the update that `cargo xtask update` built and its installation
    /// medium.
    Pack {
        /// Version of the update.
        version: String,
        /// Family of machines whose image the update is for, as in `cargo xtask update`. In
        /// place of a medium, it has a card, and the boot loaders of its machines if they differ.
        #[arg(long, value_name = "NAME", value_parser = FAMILIES)]
        family: Option<String>,
    },
}

pub fn run(args: &Args) -> Result<()> {
    match &args.step {
        Step::Pack { version, family } => pack(version, family.as_deref()),
    }
}

fn pack(version: &str, family: Option<&str>) -> Result<()> {
    let root = repo_root();
    let release = root.join("out/release");
    recreate_dir(&release)?;

    let update = root.join(update::UPDATE_DIR);
    for name in files::file_names(&update)? {
        if name != files::CHECKSUMS && name != update::SIGNATURE {
            fs::copy(update.join(&name), release.join(&name))
                .with_context(|| format!("failed to copy {name}"))?;
        }
    }
    let built = image::output_dir(&root, family, update::BUILD).join("bathynomos.raw");
    if let Some(family) = family {
        files::compress(&built, &release.join(card_name(family, version)))?;
        copy_loaders(&root, &release, family, version)?;
    } else {
        let medium = release.join("medium.raw");
        installer::make(&built, &medium)?;
        files::compress(&medium, &release.join(medium_name(version, Arch::HOST)))?;
        fs::remove_file(&medium)
            .with_context(|| format!("failed to remove {}", medium.display()))?;
    }

    let names = files::file_names(&release)?;
    match family {
        Some(family) => ReleaseFiles::of_family(&names, version, family)?,
        None => ReleaseFiles::find(&names, version, Arch::HOST)?,
    };
    for name in &names {
        let size = fs::metadata(release.join(name))?.len();
        if size > MAX_FILE_SIZE {
            bail!("{name} has {size} bytes, more than GitHub takes");
        }
    }
    println!("release: {}", release.display());
    Ok(())
}

/// Copies the boot loaders that a console puts on the card of each machine of `family`
/// (ADR 0115).
fn copy_loaders(root: &Path, release: &Path, family: &str, version: &str) -> Result<()> {
    let loaders = Family::open(root, family)?.loaders();
    for machine in MACHINES.iter() {
        if machine.family.is_none_or(|it| it.name != family) {
            continue;
        }
        let name = loader_name(family, version, machine.id);
        if machine.parts(version).iter().any(|part| part.file == name) {
            let loader = loaders.join(format!("{}.bin", machine.id));
            fs::copy(&loader, release.join(name))
                .with_context(|| format!("failed to copy {}", loader.display()))?;
        }
    }
    Ok(())
}
