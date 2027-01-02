//! The discs of both consoles, without any file but the game's program.

use sha1::{Digest, Sha1};

use crate::code::LOADER;
use crate::data::ORIGIN;
use crate::{Region, System, id};

/// Where the loader and the program are on the disc.
const LOADER_AT: usize = 0x2440;
const PROGRAM_AT: usize = 0x3000;

fn put(image: &mut [u8], at: usize, bytes: &[u8]) {
    image[at..][..bytes.len()].copy_from_slice(bytes);
}

fn words(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_be_bytes()).collect()
}

/// What the console finds on the disc of the game, or in the partition of a Wii disc.
fn volume(system: System, region: Region, program: &[u8]) -> Vec<u8> {
    let mut image = vec![0; PROGRAM_AT + program.len()];
    put(&mut image, 0, &id(system, region));
    match system {
        System::GameCube => put(&mut image, 0x1C, &words(&[0xC233_9F3D])),
        System::Wii => put(&mut image, 0x18, &words(&[0x5D1C_9EA3])),
    }
    put(&mut image, 0x20, b"BathynomOS games");
    let region = match region {
        Region::America => 1,
        Region::Europe => 2,
    };
    put(&mut image, 0x458, &words(&[region]));

    // Places on a Wii disc are told in words.
    let program_at = match system {
        System::GameCube => PROGRAM_AT,
        System::Wii => PROGRAM_AT / 4,
    };
    let loader = [
        &LOADER[..],
        &[ORIGIN, program.len() as u32, program_at as u32],
    ]
    .concat();
    let header = [0x8120_0000, 4 * loader.len() as u32, 0];
    put(&mut image, LOADER_AT, b"2026/12/25");
    put(&mut image, LOADER_AT + 0x10, &words(&header));
    put(&mut image, LOADER_AT + 0x20, &words(&loader));
    put(&mut image, PROGRAM_AT, program);
    image
}

pub fn gamecube(region: Region, number: u8, program: &[u8]) -> Vec<u8> {
    let mut image = volume(System::GameCube, region, program);
    image[6] = number;
    image
}

/// The name of the game to the system, the same in every region.
pub const TITLE: [u32; 2] = [0x0001_0000, u32::from_be_bytes(*b"RHTE")];

/// Where the disc tells that its partition is not encrypted.
const NOT_ENCRYPTED: usize = 0x61;

/// A sector of a partition, and how much of it is data, after hashes that are not checked.
const SECTOR: usize = 0x8000;
const HASHES: usize = 0x400;

/// Where the partition is on the disc, and its data in the partition.
const PARTITION: usize = 0x5_0000;
const DATA: usize = 0x2_0000;

pub fn wii(region: Region, program: &[u8]) -> Vec<u8> {
    const CONTENTS: usize = 0x2C0;

    let volume = volume(System::Wii, region, program);
    let sectors: Vec<u8> = volume.chunks(SECTOR - HASHES).flat_map(sector).collect();

    let mut image = vec![0; PARTITION + DATA];
    put(&mut image, 0, &volume[..0x60]);
    image[NOT_ENCRYPTED] = 1;
    // One partition, of a game.
    put(&mut image, 0x4_0000, &words(&[1, 0x4_0020 / 4]));
    put(&mut image, 0x4_0020, &words(&[PARTITION as u32 / 4, 0]));
    put(&mut image, 0x4_E000, &volume[0x458..0x45C]);

    let partition = &mut image[PARTITION..];
    // Its ticket, whose signature is of the kind of all games.
    let signature = words(&[0x0001_0001]);
    put(partition, 0, &signature);
    put(partition, 0x1DC, &words(&TITLE));
    let (contents, data) = (CONTENTS as u32 / 4, DATA as u32 / 4);
    let places = [0x208, contents, 0, 0, 0, data, sectors.len() as u32 / 4];
    put(partition, 0x2A4, &words(&places));

    // What the game needs: a version of the system, and one part, the disc.
    let contents = &mut partition[CONTENTS..];
    put(contents, 0, &signature);
    put(contents, 0x184, &words(&[1, 35, TITLE[0], TITLE[1], 1]));
    put(contents, 0x198, b"01");
    put(contents, 0x1DE, &[0, 1]);

    image.extend(sectors);
    image
}

/// A sector, its hashes all zeros.
fn sector(data: &[u8]) -> Vec<u8> {
    let mut sector = vec![0; SECTOR];
    put(&mut sector, HASHES, data);
    sector
}

/// An RVZ file of the disc `image`, without compression. Its header says that the partition is
/// encrypted, as on the disc that it would be made from.
pub fn rvz(image: &[u8]) -> Vec<u8> {
    const HEADERS: usize = 0x48 + 0xDC;
    const ENTRIES: usize = 0x30 + 0x18 + 2 * 0xC;
    const WII: u32 = 2;
    const CHUNK: u32 = 2 << 20;
    /// The start of the disc, which the header holds.
    const START: usize = 0x80;

    let (before, sectors) = image.split_at(PARTITION + DATA);
    // The data of the partition follows the list of the hashes to change, which is empty.
    let mut partition = vec![0; 4];
    for sector in sectors.chunks(SECTOR) {
        partition.extend(&sector[HASHES..]);
    }

    let before_at = HEADERS + ENTRIES;
    let partition_at = before_at + before.len();
    let count = (sectors.len() / SECTOR) as u32;
    let mut partitions = vec![0; 16]; // the key of the partition, for what reads it encrypted
    partitions.extend(words(&[(before.len() / SECTOR) as u32, count, 1, 1]));
    partitions.extend([0; 16]);
    let rest = (before.len() - START) as u32;
    let others = words(&[0, START as u32, 0, rest, 0, 1]);
    let groups = words(&[
        before_at as u32 / 4,
        before.len() as u32,
        0,
        partition_at as u32 / 4,
        partition.len() as u32,
        0,
    ]);

    let mut second = words(&[WII, 0, 0, CHUNK]);
    second.extend(&image[..START]);
    second[16 + NOT_ENCRYPTED] = 0;
    let others_at = (HEADERS + partitions.len()) as u32;
    let groups_at = others_at + others.len() as u32;
    second.extend(words(&[1, partitions.len() as u32, 0, HEADERS as u32]));
    second.extend(Sha1::digest(&partitions));
    second.extend(words(&[1, 0, others_at, others.len() as u32]));
    second.extend(words(&[2, 0, groups_at, groups.len() as u32]));
    second.extend([0; 8]); // nothing for the compression

    let mut file = b"RVZ\x01".to_vec();
    file.extend(words(&[0x0100_0000, 0x0003_0000, second.len() as u32]));
    file.extend(Sha1::digest(&second));
    let size = partition_at + partition.len();
    file.extend(words(&[0, image.len() as u32, 0, size as u32]));
    file.extend(Sha1::digest(&file));
    [
        file,
        second,
        partitions,
        others,
        groups,
        before.to_vec(),
        partition,
    ]
    .concat()
}
