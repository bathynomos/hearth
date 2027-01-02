//! Disc images that the tests write.

use std::io::Write as _;

use zip::ZipWriter;
use zip::write::SimpleFileOptions;

pub mod iso;

pub use iso::{SECTOR, iso, playstation};

pub const RAW_SECTOR: usize = 2352;

/// The word that marks the discs of a console, and where it is.
pub type Mark = (usize, [u8; 4]);
pub const GAMECUBE: Mark = (0x1C, [0xC2, 0x33, 0x9F, 0x3D]);

/// Where a disc of the Wii tells that it is not encrypted.
pub const NOT_ENCRYPTED: usize = 0x61;

/// The start of the disc `number` of a game, from 0, for the console of `mark`.
pub fn nintendo((at, word): Mark, number: u8) -> Vec<u8> {
    let mut image = vec![0; SECTOR];
    image[..6].copy_from_slice(b"GHTE01");
    image[6] = number;
    image[at..][..4].copy_from_slice(&word);
    image[NOT_ENCRYPTED] = 1;
    image
}

/// The start of the disc `number` of a game for the Dreamcast.
pub fn dreamcast(number: u8) -> Vec<u8> {
    let mut image = iso("", None);
    image[..16].copy_from_slice(b"SEGA SEGAKATANA ");
    image[16] = number;
    image
}

/// The sectors of an image as a drive reads them from a CD in `mode`.
pub fn raw(image: &[u8], mode: u8) -> Vec<u8> {
    let sectors = image.as_chunks::<SECTOR>().0.iter().map(|data| {
        let mut sector = vec![0; 15];
        sector.push(mode);
        sector.resize(if mode == 2 { 24 } else { 16 }, 0);
        sector.extend(data);
        sector.resize(RAW_SECTOR, 0);
        sector
    });
    sectors.flatten().collect()
}

/// A CHD file whose sectors, stored as they are, take `unit` bytes each.
pub fn chd(sectors: &[u8], unit: usize, tag: &[u8; 4], descriptions: &[&str]) -> Vec<u8> {
    const HEADER: usize = 124;
    const UNITS: usize = 4;
    let hunk = UNITS * unit;
    let mut sectors = sectors.to_vec();
    sectors.resize(sectors.len().next_multiple_of(hunk), 0);
    let hunks = sectors.len() / hunk;
    let map = HEADER;
    let metadata = map + 4 * hunks;
    let described: usize = descriptions.iter().map(|text| 16 + text.len() + 1).sum();
    // The offsets of hunks are in hunks.
    let data = (metadata + described).next_multiple_of(hunk);

    let mut file = b"MComprHD".to_vec();
    file.extend((HEADER as u32).to_be_bytes());
    file.extend(5_u32.to_be_bytes());
    file.extend([0; 16]); // not compressed
    for size in [sectors.len(), map, metadata] {
        file.extend((size as u64).to_be_bytes());
    }
    for size in [hunk, unit] {
        file.extend((size as u32).to_be_bytes());
    }
    file.resize(HEADER, 0);
    for index in 0..hunks {
        file.extend(((data / hunk + index) as u32).to_be_bytes());
    }
    for (index, text) in descriptions.iter().enumerate() {
        let end = file.len() + 16 + text.len() + 1;
        let next = if index + 1 < descriptions.len() {
            end
        } else {
            0
        };
        file.extend(tag);
        file.extend((text.len() as u32 + 1).to_be_bytes());
        file.extend((next as u64).to_be_bytes());
        file.extend(text.as_bytes());
        file.push(0);
    }
    file.resize(data, 0);
    file.extend(sectors);
    file
}

/// The sectors of a CD as CHD files have them, each with the 96 bytes of its subchannels.
pub fn with_subchannels(sectors: &[u8], size: usize) -> Vec<u8> {
    let padded = sectors.chunks_exact(size).map(|sector| {
        let mut unit = sector.to_vec();
        unit.resize(RAW_SECTOR + 96, 0);
        unit
    });
    padded.flatten().collect()
}

pub fn cd_chd(sectors: &[u8], size: usize, description: &str) -> Vec<u8> {
    chd(
        &with_subchannels(sectors, size),
        RAW_SECTOR + 96,
        b"CHT2",
        &[description],
    )
}

pub const TRACK: &str = "TRACK:1 TYPE:MODE2_RAW SUBTYPE:NONE FRAMES:19 PREGAP:0 PGTYPE:MODE1 PGSUB:RW \
                     POSTGAP:0";

pub fn zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, SimpleFileOptions::default())?;
        zip.write_all(bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}
