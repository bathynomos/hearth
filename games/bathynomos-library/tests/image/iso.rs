//! The images of the first track of a disc.

pub const SECTOR: usize = 2048;

/// The sectors of a test disc: those of ISO 9660, then its root folder and the file that
/// names its program.
pub const VOLUME: usize = 16;
pub const ROOT: usize = 17;
const START: usize = 18;
pub const SECTORS: usize = 19;

/// The image of a disc whose volume descriptor names `system`, and whose program is named
/// by `start`, if it has such a file.
pub fn iso(system: &str, start: Option<&str>) -> Vec<u8> {
    let mut image = vec![0; SECTORS * SECTOR];
    let mut put = |at: usize, bytes: &[u8]| image[at..][..bytes.len()].copy_from_slice(bytes);
    let volume = VOLUME * SECTOR;
    put(volume, b"\x01CD001\x01");
    put(volume + 8, format!("{system:32}").as_bytes());
    put(volume + 156, &record(b"\0", ROOT, SECTOR));
    let mut folder = [record(b"\0", ROOT, SECTOR), record(b"\x01", ROOT, SECTOR)].concat();
    if let Some(start) = start {
        folder.extend(record(b"SYSTEM.CNF;1", START, start.len()));
        put(START * SECTOR, start.as_bytes());
    }
    put(ROOT * SECTOR, &folder);
    image
}

pub fn record(name: &[u8], sector: usize, size: usize) -> Vec<u8> {
    let mut record = vec![0; 33];
    record[2..6].copy_from_slice(&(sector as u32).to_le_bytes());
    record[10..14].copy_from_slice(&(size as u32).to_le_bytes());
    record[32] = name.len() as u8;
    record.extend(name);
    record.resize(record.len().next_multiple_of(2), 0);
    record[0] = record.len() as u8;
    record
}

const PROGRAM: &str = "BOOT = cdrom:\\SLUS_000.01;1\r\n";

pub fn playstation() -> Vec<u8> {
    iso("PLAYSTATION", Some(PROGRAM))
}
