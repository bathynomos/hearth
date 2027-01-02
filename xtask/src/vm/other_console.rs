//! What the other console scenario writes to a card, and what the card must then hold.

use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use bathynomos_card::machines::{MACHINES, Machine, Part};
use bathynomos_release::arch::Arch;
use bathynomos_release::files::{self, kernel_image, write_list};

use crate::update;

/// The family of the machines that the release can prepare. A card takes its image and the boot
/// loader of its machine.
const FAMILY: &str = "h700";
/// Two machines of a maker, whose row then opens over them, in their order on the screen. The
/// player chooses the second.
const OFFERED: usize = 2;
const VERSION: &str = "1000.0.0";
const IMAGE_SIZE: usize = 256 << 20;
const LOADER_SIZE: usize = 700 << 10;

/// Makes, in `dir`, a release that the image under test accepts: signed with the test key of the
/// repository `root`, with an image that tells its bytes apart in place of a system.
pub fn make_release(root: &Path, dir: PathBuf) -> Result<PathBuf> {
    fs::create_dir(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
    let write = |name: &str, content: &[u8]| {
        fs::write(dir.join(name), content).with_context(|| format!("failed to write {name}"))
    };
    let kernel = kernel_image(files::IMAGE_ID, VERSION, Arch::HOST);
    write(&kernel, b"kernel")?;
    let mut names = vec![kernel];
    for (index, part) in parts() {
        if part.offset.is_some() {
            write(&part.file, &loader(index))?;
        } else if names.contains(&part.file) {
            continue;
        } else {
            let whole = dir.join("image");
            write("image", &image())?;
            files::compress(&whole, &dir.join(&part.file))?;
            fs::remove_file(&whole)?;
        }
        names.push(part.file);
    }
    write_list(&dir, &names)?;
    update::sign_list(root, &dir)?;
    Ok(dir)
}

/// Checks that `card` holds the image, and the boot loader of the second machine in its place.
pub fn check_card(card: &Path) -> Result<()> {
    let mut expected = image();
    for (index, part) in parts() {
        if let Some(offset) = part.offset
            && index == OFFERED - 1
        {
            let start = usize::try_from(offset)?;
            expected[start..start + LOADER_SIZE].copy_from_slice(&loader(index));
        }
    }
    let mut written = vec![0; IMAGE_SIZE];
    File::open(card)
        .and_then(|mut card| card.read_exact(&mut written))
        .with_context(|| format!("failed to read {}", card.display()))?;
    if let Some(at) = expected.iter().zip(&written).position(|(a, b)| a != b) {
        bail!("the card does not hold what the release has from byte {at}");
    }
    Ok(())
}

/// What the cards of the machines take, each with the place of its machine among them.
fn parts() -> impl Iterator<Item = (usize, Part)> {
    let of_family = |machine: &&Machine| machine.family.is_some_and(|it| it.name == FAMILY);
    let machines = MACHINES.iter().filter(of_family).take(OFFERED).enumerate();
    machines.flat_map(|(index, machine)| {
        let parts = machine.parts(VERSION).into_iter();
        parts.map(move |part| (index, part))
    })
}

fn loader(machine: usize) -> Vec<u8> {
    vec![0xa0 + machine as u8; LOADER_SIZE]
}

/// Each word says where it is.
fn image() -> Vec<u8> {
    (0..IMAGE_SIZE / 8)
        .flat_map(|word| word.to_le_bytes())
        .collect()
}
