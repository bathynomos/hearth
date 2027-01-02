//! Test support: builds the titles that a Nintendo 3DS installs, a game, an update or an
//! add-on, around contents that a test made. Their signatures and hashes stay empty, and
//! nothing in them is encrypted unless a test asks for a title that says it is.

/// What the high half of the number of a title says that it is.
pub const GAME: u32 = 0x0004_0000;
pub const DEMO: u32 = 0x0004_0002;
pub const UPDATE: u32 = 0x0004_000E;
pub const ADD_ON: u32 = 0x0004_008C;

const HEADER: u32 = 0x2020;
const ALIGNMENT: usize = 0x40;
/// A signature by RSA-2048 with SHA-256, and the length it takes with its type.
const SIGNATURE_TYPE: u32 = 0x1_0004;
const SIGNATURE: usize = 0x140;
const TICKET: usize = 0x350;
const METADATA: usize = 0x9C4;
const CONTENT: usize = 0x30;
/// Where the icon and names (SMDH) are in the last part, and their length.
const NAMES: usize = 0x400;
const NAMES_SIZE: usize = 0x36C0;

/// The header of the program of `game`, which says that it is not encrypted.
pub fn program(game: u32) -> Vec<u8> {
    let mut program = vec![0; 0x200];
    put(&mut program, 0x100, b"NCCH");
    put(&mut program, 0x118, &game.to_le_bytes());
    put(&mut program, 0x11C, &GAME.to_le_bytes());
    program[0x18F] = 4;
    program
}

/// A title (`.cia`).
#[derive(Clone, Debug)]
pub struct Title<'a> {
    /// The halves of its number.
    pub kind: u32,
    pub game: u32,
    pub version: u16,
    /// Its contents, each with its index.
    pub contents: &'a [(u16, &'a [u8])],
    /// Indexes of contents that it lists and has not.
    pub absent: &'a [u16],
    /// Its name in English.
    pub name: Option<&'a str>,
    /// Whether it says that the key of the title encrypts its contents.
    pub encrypted: bool,
}

impl Title<'_> {
    pub fn build(&self) -> Vec<u8> {
        let number = (u64::from(self.kind) << 32 | u64::from(self.game)).to_be_bytes();
        let mut ticket = vec![0; TICKET];
        put(&mut ticket, 0, &SIGNATURE_TYPE.to_be_bytes());
        put(&mut ticket, SIGNATURE + 0x9C, &number);

        let absent = self.absent.iter().map(|index| (*index, &[0; 0x200][..]));
        let listed: Vec<_> = self.contents.iter().copied().chain(absent).collect();
        let mut metadata = vec![0; SIGNATURE + METADATA + listed.len() * CONTENT];
        put(&mut metadata, 0, &SIGNATURE_TYPE.to_be_bytes());
        put(&mut metadata, SIGNATURE + 0x4C, &number);
        put(&mut metadata, SIGNATURE + 0x9C, &self.version.to_be_bytes());
        put(
            &mut metadata,
            SIGNATURE + 0x9E,
            &(listed.len() as u16).to_be_bytes(),
        );
        for (place, (index, content)) in listed.iter().enumerate() {
            let at = SIGNATURE + METADATA + place * CONTENT;
            put(&mut metadata, at, &u32::from(*index).to_be_bytes());
            put(&mut metadata, at + 4, &index.to_be_bytes());
            let kind = u16::from(self.encrypted);
            put(&mut metadata, at + 6, &kind.to_be_bytes());
            put(&mut metadata, at + 8, &(content.len() as u64).to_be_bytes());
        }

        let contents: Vec<u8> = self
            .contents
            .iter()
            .flat_map(|(_, content)| content.iter().copied())
            .collect();
        let names = self.name.map_or_else(Vec::new, names);

        let mut header = vec![0; HEADER as usize];
        put(&mut header, 0, &HEADER.to_le_bytes());
        put(&mut header, 12, &(ticket.len() as u32).to_le_bytes());
        put(&mut header, 16, &(metadata.len() as u32).to_le_bytes());
        put(&mut header, 20, &(names.len() as u32).to_le_bytes());
        put(&mut header, 24, &(contents.len() as u64).to_le_bytes());
        for (index, _) in self.contents {
            header[0x20 + usize::from(index / 8)] |= 0x80 >> (index % 8);
        }

        let mut title = Vec::new();
        for part in [header, ticket, metadata, contents, names] {
            title.resize(title.len().next_multiple_of(ALIGNMENT), 0);
            title.extend(part);
        }
        title
    }
}

/// The last part of a title called `name`.
fn names(name: &str) -> Vec<u8> {
    let mut part = vec![0; NAMES + NAMES_SIZE];
    put(&mut part, NAMES, b"SMDH");
    let long: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    put(&mut part, NAMES + 8 + 0x200 + 0x80, &long);
    part
}

fn put(into: &mut [u8], at: usize, bytes: &[u8]) {
    into[at..at + bytes.len()].copy_from_slice(bytes);
}
