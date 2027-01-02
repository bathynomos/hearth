//! Tells the cartridges of the Mega Drive from the Markdown texts that share their extension.

use std::ops::Range;
use std::path::Path;

use crate::files::Found;
use crate::format;
use crate::package::{Archive, PackageError};

/// Extension of both.
const SHARED_EXTENSION: &str = "md";

/// What the size of a cartridge is a multiple of, but for some games made since.
const BANK: u64 = 0x1_0000;

/// The part of the header that names the console, and the word that games under licence
/// have in it.
const CONSOLE_NAME: Range<usize> = 0x100..0x110;
const MAKER: &[u8] = b"SEGA";

/// Whether the file `found`, called `name`, has the extension of a cartridge and is none.
/// An entry is read from `archive`, which is at `source`.
pub fn is_text(
    name: &str,
    found: &Found,
    source: &Path,
    archive: Option<&mut Archive>,
) -> Result<bool, PackageError> {
    if format::extension_of(name).as_deref() != Some(SHARED_EXTENSION) {
        return Ok(false);
    }
    is_cartridge(found.size, |limit| found.at.read(source, archive, limit)).map(|is_one| !is_one)
}

/// Whether a file of `size` bytes with this extension is a cartridge. `read_start` gives its
/// first bytes, as many as said, and is called only when the size does not tell.
fn is_cartridge(
    size: u64,
    read_start: impl FnOnce(u64) -> Result<Vec<u8>, PackageError>,
) -> Result<bool, PackageError> {
    if size < CONSOLE_NAME.end as u64 {
        return Ok(false);
    }
    if size.is_multiple_of(BANK) {
        return Ok(true);
    }
    let start = read_start(CONSOLE_NAME.end as u64)?;
    let name = start.get(CONSOLE_NAME).unwrap_or_default();
    Ok(name.windows(MAKER.len()).any(|part| part == MAKER))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_cartridge_of(content: &[u8]) -> Result<bool, PackageError> {
        is_cartridge(content.len() as u64, |limit| {
            Ok(content[..limit as usize].to_vec())
        })
    }

    #[test]
    fn a_text_is_no_cartridge() {
        assert_eq!(is_cartridge_of(b""), Ok(false));
        assert_eq!(is_cartridge_of(b"# Read me"), Ok(false));
        assert_eq!(is_cartridge_of(&b"How to install. ".repeat(40)), Ok(false));
    }

    #[test]
    fn a_cartridge_has_whole_banks_or_the_header_of_its_console() {
        assert_eq!(is_cartridge_of(&[0; 0x8_0000]), Ok(true));
        let mut small = vec![0; 5321];
        assert_eq!(is_cartridge_of(&small), Ok(false));
        small[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
        assert_eq!(is_cartridge_of(&small), Ok(true));
        small[0x100..0x110].copy_from_slice(b" SEGA GENESIS   ");
        assert_eq!(is_cartridge_of(&small), Ok(true));
    }
}
