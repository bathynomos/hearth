//! Reading the titles of the Nintendo 3DS: which game each is or is for, and whether its
//! console's keys still protect it.
//!
//! A program or its data is an NCCH: a signature of 0x100 bytes, the magic `NCCH`, then a
//! header that is never encrypted and whose flags state whether the rest is. A cartridge
//! image is an NCSD, a table of up to eight of them of which the first is the game. A
//! homebrew program (`3DSX`) is never encrypted.
//!
//! A title to install, a game, an update or an add-on, is a CIA: a header, then certificates,
//! a ticket, the metadata (TMD) that names the title and lists its contents, those contents,
//! each an NCCH, and a last part with its name. The metadata is big-endian, the rest
//! little-endian.
//!
//! BathynomOS holds no console key, so it plays a title only when its owner has decrypted it.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::ops::Range;
use std::path::Path;

use crate::package::{self, PackageError};
use crate::title;
use crate::titles::{GameNumber, Holds, Kind, Title};

const HEADER: usize = 0x200;
/// Unit of the offsets of an NCSD partition table, in bytes.
const MEDIA_UNIT: u64 = 0x200;
/// Offsets in both headers.
const MAGIC: usize = 0x100;
/// Offset of the first partition in the partition table of an NCSD.
const FIRST_PARTITION: usize = 0x120;
/// Offset of the number of the title of an NCCH.
const PROGRAM_ID: usize = 0x118;
/// Offset of the byte of the NCCH flags that describes its encryption.
const CRYPTO_FLAGS: usize = 0x18f;
const NO_CRYPTO: u8 = 1 << 2;
/// Furthest that a file is read to tell what it is: cartridge images hold their game at
/// 0x4000, and one inside an archive is decompressed up to there.
const READ_LIMIT: u64 = 1024 * 1024;

/// The header of a CIA, and the bits in it that say which contents it has.
const CIA_HEADER: u32 = 0x2020;
const CIA_CONTENTS: Range<usize> = 0x20..0x2020;
/// What each part of a CIA is aligned to.
const CIA_ALIGNMENT: u64 = 0x40;

/// In the ticket, after its signature: a list that starts with a word, then its own length.
const TICKET_LIST: usize = 0x164;

/// Offsets in the metadata, after its signature.
const TMD_TITLE: usize = 0x4c;
const TMD_VERSION: usize = 0x9c;
const TMD_COUNT: usize = 0x9e;
/// Where its list of contents starts, and the length of one.
const TMD_CONTENTS: usize = 0x9c4;
const TMD_CONTENT: usize = 0x30;
/// In the type of a content: its title's key encrypts it.
const CONTENT_ENCRYPTED: u16 = 1;

/// What the high half of the number of a title says that it is.
const GAME: u64 = 0x0004_0000;
const DEMO: u64 = 0x0004_0002;
const UPDATE: u64 = 0x0004_000e;
const ADD_ON: u64 = 0x0004_008c;

/// In the last part of a CIA, the icon and names of the title (SMDH), and in these the names,
/// one for each language.
const META_SMDH: u64 = 0x400;
const SMDH_NAMES: usize = 8;
const SMDH_NAME: usize = 0x200;
const SMDH_LANGUAGES: usize = 16;
const SMDH_ENGLISH: usize = 1;
/// The long name of the program, after its short one, in UTF-16.
const SMDH_LONG_NAME: Range<usize> = 0x80..0x180;

/// Reads up to so many bytes of a file, from an offset.
pub type ReadAt<'a> = dyn FnMut(u64, u64) -> Result<Vec<u8>, PackageError> + 'a;

/// What the program or cartridge image that `read` reads is, if it is not encrypted.
pub fn of_program(read: &mut ReadAt<'_>) -> Result<Holds, PackageError> {
    let start = header(read, 0)?;
    if start.starts_with(b"3DSX") {
        return Ok(Holds::Game(None));
    }
    if magic(&start) != b"NCSD" {
        return check_title(&start).map(Holds::Game);
    }
    let offset = u64::from(u32::from_le_bytes(array(&start, FIRST_PARTITION)?)) * MEDIA_UNIT;
    if !(HEADER as u64..=READ_LIMIT).contains(&offset) {
        return Err(PackageError::Damaged);
    }
    check_title(&header(read, offset)?).map(Holds::Game)
}

/// What the CIA of `size` bytes that `read` reads is, if nothing at its start is encrypted.
/// Its name is only read when `is_near`, that is when the end is as near as the start.
pub fn of_cia(read: &mut ReadAt<'_>, size: u64, is_near: bool) -> Result<Holds, PackageError> {
    let cia = Cia::read(read, size)?;
    let first = cia.contents.first().ok_or(PackageError::Damaged)?;
    let number = check_title(&header(read, first.place.start)?)?;
    let kind = match cia.title >> 32 {
        GAME | DEMO | UPDATE if !first.is_program => return Err(PackageError::Damaged),
        GAME | DEMO => return Ok(Holds::GameIn(number, first.place.clone())),
        UPDATE => Kind::Update,
        ADD_ON => Kind::AddOn,
        _ => return Err(PackageError::NotRecognised),
    };
    let name = if is_near { cia.name(read)? } else { None };
    Ok(Holds::Title(Title {
        kind,
        game: game_number(cia.title),
        file: format!("{:016x}.cia", cia.title),
        version: cia.version,
        shown_version: shown_version(cia.version),
        contents: cia.contents.iter().map(|content| content.index).collect(),
        name,
    }))
}

/// The update or add-on in the file at `path`, no content of which is encrypted.
pub fn whole_title(path: &Path) -> Result<Title, PackageError> {
    let file = File::open(path).map_err(package::from_io)?;
    let size = file.metadata().map_err(package::from_io)?.len();
    let mut read = read_file(&file);
    let Holds::Title(title) = of_cia(&mut read, size, false)? else {
        return Err(PackageError::NotRecognised);
    };
    for content in Cia::read(&mut read, size)?.contents {
        check_title(&header(&mut read, content.place.start)?)?;
    }
    Ok(title)
}

/// The number of the game in the file at `path`.
pub fn number_of(path: &Path) -> Result<Option<GameNumber>, PackageError> {
    let file = File::open(path).map_err(package::from_io)?;
    match of_program(&mut read_file(&file))? {
        Holds::Game(number) => Ok(number),
        Holds::GameIn(..) | Holds::Title(_) => Ok(None),
    }
}

/// The version of a title as its console shows it.
fn shown_version(version: u16) -> String {
    format!(
        "{}.{}.{}",
        version >> 10,
        version >> 4 & 0x3f,
        version & 0xf
    )
}

fn read_file(mut file: &File) -> impl FnMut(u64, u64) -> Result<Vec<u8>, PackageError> {
    move |offset, limit| {
        let mut bytes = vec![0; usize::try_from(limit).map_err(|_| PackageError::Damaged)?];
        file.seek(SeekFrom::Start(offset))
            .and_then(|_| file.read_exact(&mut bytes))
            .map_err(package::from_io)?;
        Ok(bytes)
    }
}

/// An update and an add-on have the low half of the number of their game.
fn game_number(title: u64) -> GameNumber {
    GameNumber(title & u64::from(u32::MAX))
}

fn header(read: &mut ReadAt<'_>, offset: u64) -> Result<[u8; HEADER], PackageError> {
    read(offset, HEADER as u64)?
        .try_into()
        .map_err(|_| PackageError::Damaged)
}

fn array<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N], PackageError> {
    bytes
        .get(at..)
        .and_then(<[u8]>::first_chunk)
        .copied()
        .ok_or(PackageError::Damaged)
}

fn magic(header: &[u8; HEADER]) -> &[u8] {
    &header[MAGIC..MAGIC + 4]
}

/// The number of the game whose header this is, or `None` for the program of something else,
/// such as a demo, which may share the low half; fails when it is encrypted.
fn check_title(header: &[u8; HEADER]) -> Result<Option<GameNumber>, PackageError> {
    if magic(header) != b"NCCH" {
        return Err(PackageError::NotRecognised);
    }
    if header[CRYPTO_FLAGS] & NO_CRYPTO == 0 {
        return Err(PackageError::Encrypted);
    }
    let number = u64::from_le_bytes(array(header, PROGRAM_ID)?);
    Ok((number >> 32 == GAME).then(|| game_number(number)))
}

/// What follows the signature of a ticket or of the metadata.
fn signed(part: &[u8]) -> Result<&[u8], PackageError> {
    let signature = match u32::from_be_bytes(array(part, 0)?) {
        0x1_0000 | 0x1_0003 => 0x240,
        0x1_0001 | 0x1_0004 => 0x140,
        _ => return Err(PackageError::Damaged),
    };
    part.get(signature..).ok_or(PackageError::Damaged)
}

/// What a CIA says of its title.
struct Cia {
    title: u64,
    version: u16,
    /// Those that it has, in their order.
    contents: Vec<Content>,
    /// Where its last part starts, and its length.
    meta: Range<u64>,
}

struct Content {
    /// Whether it is the program of a game or of an update: the first of the list.
    is_program: bool,
    index: u16,
    place: Range<u64>,
}

impl Cia {
    fn read(read: &mut ReadAt<'_>, size: u64) -> Result<Self, PackageError> {
        let start = read(0, CIA_HEADER.into())?;
        if u32::from_le_bytes(array(&start, 0)?) != CIA_HEADER {
            return Err(PackageError::NotRecognised);
        }
        let present = start.get(CIA_CONTENTS).ok_or(PackageError::Damaged)?;
        let length = |at| Ok::<_, PackageError>(u32::from_le_bytes(array(&start, at)?).into());
        let [certificates, ticket, metadata, meta] =
            [length(8)?, length(12)?, length(16)?, length(20)?];
        let contents_size = u64::from_le_bytes(array(&start, 24)?);

        let after = |place: &Range<u64>, length: u64| {
            let start = place.end.checked_next_multiple_of(CIA_ALIGNMENT);
            let place = start.and_then(|start| Some(start..start.checked_add(length)?));
            place.ok_or(PackageError::Damaged)
        };
        let certificates = after(&(0..CIA_HEADER.into()), certificates)?;
        let ticket = after(&certificates, ticket)?;
        let metadata = after(&ticket, metadata)?;
        let contents_place = after(&metadata, contents_size)?;
        let meta = after(&contents_place, meta)?;
        let end = if meta.is_empty() {
            contents_place.end
        } else {
            meta.end
        };
        let is_meta_whole = meta.is_empty() || meta.end - meta.start >= META_SMDH;
        if metadata.end > READ_LIMIT || end > size || !is_meta_whole {
            return Err(PackageError::Damaged);
        }

        // The engine takes no title without a whole ticket.
        let ticket = read(ticket.start, ticket.end - ticket.start)?;
        let list = signed(&ticket)?
            .get(TICKET_LIST..)
            .ok_or(PackageError::Damaged)?;
        if (list.len() as u64) < u64::from(u32::from_be_bytes(array(list, 4)?)) {
            return Err(PackageError::Damaged);
        }

        let tmd = read(metadata.start, metadata.end - metadata.start)?;
        let body = signed(&tmd)?;
        let count = u16::from_be_bytes(array(body, TMD_COUNT)?);
        let listed = body
            .get(TMD_CONTENTS..)
            .and_then(|list| list.get(..usize::from(count) * TMD_CONTENT))
            .ok_or(PackageError::Damaged)?;
        let mut contents = Vec::new();
        let mut end = contents_place.start;
        for (position, content) in listed.as_chunks::<TMD_CONTENT>().0.iter().enumerate() {
            let index = u16::from_be_bytes(array(content, 4)?);
            let bits = present.get(usize::from(index / 8)).copied();
            if bits.unwrap_or_default() & (0x80 >> (index % 8)) == 0 {
                continue;
            }
            if u16::from_be_bytes(array(content, 6)?) & CONTENT_ENCRYPTED != 0 {
                return Err(PackageError::Encrypted);
            }
            let size = u64::from_be_bytes(array(content, 8)?);
            if size < HEADER as u64 {
                return Err(PackageError::Damaged);
            }
            let place = end..end.checked_add(size).ok_or(PackageError::Damaged)?;
            end = place.end;
            contents.push(Content {
                is_program: (position, index) == (0, 0),
                index,
                place,
            });
        }
        if end > contents_place.end {
            return Err(PackageError::Damaged);
        }
        Ok(Self {
            title: u64::from_be_bytes(array(body, TMD_TITLE)?),
            version: u16::from_be_bytes(array(body, TMD_VERSION)?),
            contents,
            meta,
        })
    }

    /// The name of the title, in English if it has one.
    fn name(&self, read: &mut ReadAt<'_>) -> Result<Option<String>, PackageError> {
        let start = self.meta.start + META_SMDH;
        let length = SMDH_NAMES + SMDH_LANGUAGES * SMDH_NAME;
        if start + length as u64 > self.meta.end {
            return Ok(None);
        }
        let smdh = read(start, length as u64)?;
        if !smdh.starts_with(b"SMDH") {
            return Ok(None);
        }
        let names = smdh[SMDH_NAMES..].as_chunks::<SMDH_NAME>().0;
        let name = |language: &[u8; SMDH_NAME]| {
            let units = language[SMDH_LONG_NAME].as_chunks::<2>().0;
            let units: Vec<_> = units
                .iter()
                .map(|unit| u16::from_le_bytes(*unit))
                .take_while(|unit| *unit != 0)
                .collect();
            Some(title::sanitize(&String::from_utf16_lossy(&units))).filter(|name| !name.is_empty())
        };
        let english = names.get(SMDH_ENGLISH);
        Ok(english.into_iter().chain(names).find_map(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_file(bytes: &[u8]) -> Result<(), PackageError> {
        let mut read = |at: u64, limit: u64| {
            let rest = bytes.get(at as usize..).unwrap_or_default();
            Ok(rest[..rest.len().min(limit as usize)].to_vec())
        };
        of_program(&mut read).map(|_| ())
    }

    fn title(flags: u8) -> Vec<u8> {
        let mut header = vec![0; HEADER];
        header[MAGIC..MAGIC + 4].copy_from_slice(b"NCCH");
        header[CRYPTO_FLAGS] = flags;
        header
    }

    fn cartridge(partition: u32, title: &[u8]) -> Vec<u8> {
        let mut image = vec![0; HEADER];
        image[MAGIC..MAGIC + 4].copy_from_slice(b"NCSD");
        image[FIRST_PARTITION..FIRST_PARTITION + 4].copy_from_slice(&partition.to_le_bytes());
        image.resize(partition as usize * HEADER, 0);
        image.extend(title);
        image
    }

    #[test]
    fn decrypted_games_and_homebrew_are_accepted() {
        assert_eq!(check_file(&title(NO_CRYPTO)), Ok(()));
        assert_eq!(check_file(&cartridge(0x20, &title(NO_CRYPTO | 2))), Ok(()));
        let mut homebrew = b"3DSX".to_vec();
        homebrew.resize(HEADER, 0);
        assert_eq!(check_file(&homebrew), Ok(()));
    }

    #[test]
    fn encrypted_games_are_refused() {
        for flags in [0, 1, 0x20] {
            let encrypted = Err(PackageError::Encrypted);
            assert_eq!(check_file(&title(flags)), encrypted);
            assert_eq!(check_file(&cartridge(0x20, &title(flags))), encrypted);
        }
    }

    #[test]
    fn a_game_has_the_low_half_of_its_number() {
        let mut title = title(NO_CRYPTO);
        let mut number_of = |number: u64| {
            title[PROGRAM_ID..PROGRAM_ID + 8].copy_from_slice(&number.to_le_bytes());
            let image = cartridge(0x20, &title);
            of_program(&mut |at, limit| {
                let at = at as usize;
                Ok(image[at..at + limit as usize].to_vec())
            })
        };
        let game = Holds::Game(Some(GameNumber(0x0012_3400)));
        assert_eq!(number_of(0x0004_0000_0012_3400), Ok(game));
        let demo = number_of(0x0004_0002_0012_3400);
        assert_eq!(demo, Ok(Holds::Game(None)));
    }

    #[test]
    fn a_version_is_shown_as_its_console_does() {
        assert_eq!(shown_version(1 << 10 | 2 << 4 | 3), "1.2.3");
        assert_eq!(shown_version(u16::MAX), "63.63.15");
    }

    #[test]
    fn malformed_files_are_refused() {
        let image = cartridge(0x20, &title(NO_CRYPTO));
        let damaged = Err(PackageError::Damaged);
        assert_eq!(check_file(&image[..0x100]), damaged);
        assert_eq!(check_file(&image[..0x4100]), damaged);
        for partition in [0u32, u32::MAX] {
            let mut image = image.clone();
            image[FIRST_PARTITION..FIRST_PARTITION + 4].copy_from_slice(&partition.to_le_bytes());
            assert_eq!(check_file(&image), damaged);
        }
        assert_eq!(check_file(&[0; HEADER]), Err(PackageError::NotRecognised));
    }
}
