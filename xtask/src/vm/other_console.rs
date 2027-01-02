//! What the other console scenario writes to a card, and what the card must then hold.

use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use bathynomos_card::machines::Machine;
use bathynomos_release::arch::Arch;
use bathynomos_release::files::{self, kernel_image, write_list};

use crate::update;

/// The one machine that the release can prepare. Its card takes an image and a boot loader.
const MACHINE: &str = "rg35xx-h";
const VERSION: &str = "1000.0.0";
/// Enough for the console to show how far it is.
const IMAGE_SIZE: usize = 256 << 20;
const LOADER_SIZE: usize = 700 << 10;
const LOADER_BYTE: u8 = 0xa5;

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
    for part in machine()?.parts(VERSION) {
        if part.offset.is_some() {
            write(&part.file, &[LOADER_BYTE; LOADER_SIZE])?;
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

/// Checks that `card` holds the image, and the boot loader in its place.
pub fn check_card(card: &Path) -> Result<()> {
    let mut expected = image();
    for offset in machine()?.parts(VERSION).iter().filter_map(|it| it.offset) {
        let start = usize::try_from(offset)?;
        expected[start..start + LOADER_SIZE].fill(LOADER_BYTE);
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

fn machine() -> Result<&'static Machine> {
    Machine::find(MACHINE).with_context(|| format!("no machine is called {MACHINE}"))
}

/// Each word says where it is.
fn image() -> Vec<u8> {
    (0..IMAGE_SIZE / 8)
        .flat_map(|word| word.to_le_bytes())
        .collect()
}
