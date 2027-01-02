//! What the program reads: the values of the console's registers, the commands of its
//! graphics processor, its save, and the requests it sends to the system of a Wii.

use crate::code::GAME;
use crate::disc::TITLE;
use crate::{COLOURS, Game, PICTURE, PLAYERS, Region, SIGNATURE, System, TOP, id};

/// Where the program is in memory, and its data from there.
pub const ORIGIN: u32 = 0x8001_0000;
const DATA: usize = 0x1_0000;

/// Where the data are in memory for the parts of the console other than its processor.
const PHYSICAL: u32 = 0x0002_0000;

/// The start of the second memory of a Wii, not cached.
const SECOND_MEMORY: u32 = 0xD000_0000;

/// Where the program finds each part of its data, as its code has it.
const READ_SAVE: usize = 0x10;
/// How many requests connect one Wii Remote.
const REQUESTS: usize = 0x14;
/// Whether the program tells the language of its console.
const TELLS_LANGUAGE: usize = 0x18;
const CARD_READ: usize = 0x20;
const CARD_WRITES: usize = 0x40;
const FILE_READ: usize = 0x300;
const BLUETOOTH: usize = 0x440;
const EVENTS: usize = 0x480;
const REPORTS: usize = 0x4A0;
const REGISTERS: usize = 0x600;
const SETUP: usize = 0x900;
const FINISH: usize = 0xC00;
const CORNERS: usize = 0x1000;
const REMOTES: usize = 0x1200;
const TONE: usize = 0x3000;
const FILE_WRITE: usize = 0x3C00;
const SETTINGS_READ: usize = 0x3E00;
/// What only the data above point to.
const REST: usize = 0x4000;
const EVENT_BUFFER: u32 = 0xF000;
const REPORT_BUFFER: u32 = 0x1_0000;
const SETTINGS_BUFFER: u32 = 0x1_1000;

/// The picture that the screen shows, and the commands on their way to the graphics processor.
const SCREEN: u32 = 0x30_0000;
const COMMANDS: u32 = 0x20_0000;
const COMMANDS_END: u32 = 0x20_FFE0;

/// The program and its data as they are in memory.
pub fn with_program(game: Game) -> Vec<u8> {
    let Game {
        system,
        region,
        step,
        quits,
        tells_language,
        ..
    } = game;
    let mut data = Data {
        bytes: vec![0; REST],
    };
    let console = u32::from(system == System::Wii);
    data.words(0, &[console, step, u32::from_be_bytes(SIGNATURE)]);
    let registers: Vec<u32> = registers(system, region)
        .into_iter()
        .flat_map(|(at, value)| match value {
            Value::Word(value) => [at, value],
            Value::Half(value) => [at + 1, value.into()],
        })
        .collect();
    data.words(TELLS_LANGUAGE, &[tells_language.into()]);
    data.words(REGISTERS, &registers);
    data.commands(SETUP, setup());
    data.commands(FINISH, finish());
    data.words(CORNERS, &corners());
    data.put(TONE, &tone());
    match system {
        System::GameCube => data.card(region),
        System::Wii => {
            data.file();
            data.settings();
            if quits {
                data.menu();
            } else {
                data.remotes();
            }
        }
    }

    let mut image: Vec<u8> = GAME.iter().flat_map(|word| word.to_be_bytes()).collect();
    image.resize(DATA, 0);
    image.extend(data.bytes);
    image
}

enum Value {
    Word(u32),
    Half(u16),
}

fn registers(system: System, region: Region) -> Vec<(u32, Value)> {
    use Value::{Half, Word};

    // How the lines of a picture are timed, which the region tells.
    let timing: [u32; 7] = match region {
        Region::America => [
            0x0F06_0001,
            0x4769_01AD,
            0x02EA_5140,
            0x0003_0018,
            0x0002_0019,
            0x410C_410C,
            0x40ED_40ED,
        ],
        Region::Europe => [
            0x0F05_0101,
            0x4B6A_01B0,
            0x02F8_5640,
            0x0030_0052,
            0x002F_0053,
            0x4D2B_4D6D,
            0x4D8A_4D4C,
        ],
    };
    let at = [
        0xCC00_2000,
        0xCC00_2004,
        0xCC00_2008,
        0xCC00_200C,
        0xCC00_2010,
        0xCC00_2014,
        0xCC00_2018,
    ];
    let mut registers: Vec<_> = at.into_iter().zip(timing.map(Word)).collect();
    let field = |start: u32| 0x1000_0000 | start >> 5;
    registers.extend([
        // Each half of the picture has every other line.
        (0xCC00_201C, Word(field(SCREEN))),
        (0xCC00_2024, Word(field(SCREEN + 2 * PICTURE.0))),
        (0xCC00_2048, Word(0x2850_0100)),
        (0xCC00_206C, Half(0)), // not twice as fast
    ]);

    let halves = |at: u32, value: u32| {
        [
            (at, Half(value as u16)),
            (at + 2, Half((value >> 16) as u16)),
        ]
    };
    registers.push((0xCC00_0002, Half(0)));
    registers.extend(halves(0xCC00_0020, COMMANDS));
    registers.extend(halves(0xCC00_0024, COMMANDS_END));
    registers.extend(halves(0xCC00_0028, 0xC000)); // too many commands wait
    registers.extend(halves(0xCC00_002C, 0x8000)); // few enough again
    registers.extend(halves(0xCC00_0030, 0)); // none waits
    registers.extend(halves(0xCC00_0034, COMMANDS));
    registers.extend(halves(0xCC00_0038, COMMANDS));
    registers.extend([
        (0xCC00_300C, Word(COMMANDS)),
        (0xCC00_3010, Word(COMMANDS_END)),
        (0xCC00_3014, Word(COMMANDS)),
        (0xCC00_0002, Half(0x11)), // reads commands as the processor writes them
    ]);

    let tone = PHYSICAL + TONE as u32;
    registers.extend([
        (0xCC00_5030, Half((tone >> 16) as u16)),
        (0xCC00_5032, Half(tone as u16)),
        (0xCC00_5036, Half(0x8000 | (TONE_SIZE / 32) as u16)), // plays, over and over
    ]);
    if system == System::GameCube {
        for player in 0..PLAYERS as u32 {
            let vibrates = u32::from(player == 0);
            registers.push((0xCC00_6400 + 12 * player, Word(0x0040_0300 | vibrates)));
        }
        registers.extend([
            (0xCC00_6430, Word(0x00F7_02F0)), // asks all controllers, twice a picture
            (0xCC00_6438, Word(0x8000_0000)),
        ]);
    } else {
        registers.extend([
            (0xCD00_00C0, Word(0x100)), // the lights that the pointers look at
            (SECOND_MEMORY, Word(u32::from_be_bytes(SIGNATURE))),
        ]);
    }
    registers
}

const TONE_SIZE: usize = 3072;

/// A square wave in samples of 16 bits for two sides.
fn tone() -> Vec<u8> {
    (0..TONE_SIZE / 4)
        .flat_map(|sample| {
            let level: i16 = if sample / 48 % 2 == 0 { 8192 } else { -8192 };
            [level.to_be_bytes(); 2].concat()
        })
        .collect()
}

/// A register of the part of the graphics processor that makes pixels.
fn pixels(register: u8, value: u32) -> Vec<u8> {
    let [_, value @ ..] = value.to_be_bytes();
    [&[0x61, register], &value[..]].concat()
}

/// A register that says how vertices are written.
fn vertices(register: u8, value: u32) -> Vec<u8> {
    [&[0x08, register], &value.to_be_bytes()[..]].concat()
}

/// Registers of the part that places vertices.
fn transform(first: u16, values: &[u32]) -> Vec<u8> {
    let mut command = vec![0x10];
    command.extend((values.len() as u16 - 1).to_be_bytes());
    command.extend(first.to_be_bytes());
    command.extend(values.iter().flat_map(|value| value.to_be_bytes()));
    command
}

/// The graphics processor counts pixels from there.
const FIRST_PIXEL: u32 = 342;

/// Vertices have a place in pixels and a colour, which is that of the pixels between them.
fn setup() -> Vec<u8> {
    let (width, height) = PICTURE;
    let float = |value: f32| value.to_bits();
    let (half_width, half_height) = (width as f32 / 2.0, height as f32 / 2.0);
    let depth = 16_777_215.0;
    let first = FIRST_PIXEL as f32;
    let one = float(1.0);
    let corner = |x: u32, y: u32| (x + FIRST_PIXEL) << 12 | (y + FIRST_PIXEL);
    [
        vertices(0x30, 0),
        vertices(0x40, 0),
        vertices(0x50, 0x2200), // a place, then a colour
        vertices(0x60, 0),
        vertices(0x70, 0x4001_6006), // two numbers of 16 bits, four of 8 bits
        vertices(0x80, 0x8000_0000),
        vertices(0x90, 0),
        transform(0, &[one, 0, 0, 0, 0, one, 0, 0, 0, 0, one, 0]),
        transform(0x1008, &[1, 1]), // one colour
        transform(0x100E, &[1]),    // that of the vertex, not lit
        transform(0x1010, &[1]),
        transform(0x1018, &[0, 0]),
        transform(
            0x101A,
            &[
                half_width,
                -half_height,
                depth,
                half_width + first,
                half_height + first,
                depth,
            ]
            .map(float),
        ),
        transform(
            0x1020,
            &[
                float(1.0 / half_width),
                float(-1.0),
                float(-1.0 / half_height),
                float(1.0),
                float(-1.0),
                float(-0.5),
                1, // no perspective
            ],
        ),
        transform(0x103F, &[0]), // no texture
        pixels(0x00, 0x10),      // one colour, one step
        pixels(0x20, corner(0, 0)),
        pixels(0x21, corner(width - 1, height - 1)),
        pixels(0x59, ((FIRST_PIXEL / 2) << 10) | (FIRST_PIXEL / 2)),
        pixels(0x28, 0),
        pixels(0xC0, 0x08_FFFA), // the colour as it is
        pixels(0xC1, 0x08_FFD0),
        pixels(0xF6, 0x4),
        pixels(0xF7, 0xE),
        pixels(0xF3, 0x3F_0000), // whatever its opacity
        pixels(0x40, 0),         // whatever is there already
        pixels(0x41, 0x18),
        pixels(0x42, 0),
        pixels(0x43, 0),
    ]
    .concat()
}

/// Copies what is drawn to the picture on the screen, and leaves black behind.
fn finish() -> Vec<u8> {
    let (width, height) = PICTURE;
    [
        pixels(0x49, 0),
        pixels(0x4A, (height - 1) << 10 | (width - 1)),
        pixels(0x4B, SCREEN >> 5),
        pixels(0x4D, (2 * width) >> 5),
        pixels(0x4E, 0x100),
        pixels(0x4F, 0),
        pixels(0x50, 0),
        pixels(0x51, 0xFF_FFFF),
        pixels(0x53, 0x59_5000), // each line for itself
        pixels(0x54, 0x00_0015),
        pixels(0x52, 0x4803),
        pixels(0x45, 2),
    ]
    .concat()
}

/// The corners of the upper part, then of each colour of each player.
fn corners() -> Vec<u32> {
    let (width, height) = PICTURE;
    let quad = |x: u32, y: u32, width: u32, height: u32| {
        [
            (x, y),
            (x + width, y),
            (x + width, y + height),
            (x, y + height),
        ]
        .map(|(x, y)| x << 16 | y)
    };
    let (column, row) = (width / PLAYERS as u32, (height - TOP) / COLOURS as u32);
    let mut corners = quad(0, 0, width, TOP).to_vec();
    for player in 0..PLAYERS as u32 {
        for colour in 0..COLOURS as u32 {
            corners.extend(quad(player * column, TOP + colour * row, column, row));
        }
    }
    corners
}

/// Kinds of requests to the system of a Wii.
const OPEN: u32 = 1;
const CLOSE: u32 = 2;
const READ: u32 = 3;
const WRITE: u32 = 4;
const CONTROL: u32 = 6;
const VECTORS: u32 = 7;
const REQUEST_SIZE: usize = 0x20;

struct Data {
    bytes: Vec<u8>,
}

impl Data {
    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.bytes[at..][..bytes.len()].copy_from_slice(bytes);
    }

    fn words(&mut self, at: usize, words: &[u32]) {
        for (word, bytes) in words.iter().zip(self.bytes[at..].as_chunks_mut::<4>().0) {
            *bytes = word.to_be_bytes();
        }
    }

    /// Commands after how many words they are, in whole groups of 32 bytes, which is what
    /// reaches the graphics processor. A command of zeros does nothing.
    fn commands(&mut self, at: usize, mut commands: Vec<u8>) {
        // The quads, right before the last commands, end 4 bytes after a group.
        let before = if at == FINISH { 4 } else { 0 };
        commands.resize((before + commands.len()).next_multiple_of(32) - before, 0);
        self.words(at, &[commands.len() as u32 / 4]);
        self.put(at + 4, &commands);
    }

    /// Adds bytes that only other data point to, and tells where they are in memory.
    fn add(&mut self, bytes: &[u8]) -> u32 {
        let at = self.bytes.len().next_multiple_of(32);
        self.bytes.resize(at, 0);
        self.bytes.extend(bytes);
        PHYSICAL + at as u32
    }

    fn request(&mut self, at: usize, kind: u32, arguments: &[u32]) {
        self.words(at, &[kind]);
        self.words(at + 0xC, arguments);
    }

    /// The transfers that read the save and write it, for a memory card in the first slot.
    fn card(&mut self, region: Region) {
        const BLOCK: u32 = 0x2000;
        const PAGE: usize = 0x80;
        let command = |command: u8, at: u32| {
            [
                command,
                (at >> 17) as u8,
                (at >> 9) as u8,
                (at >> 7) as u8 & 3,
                at as u8 & 0x7F,
            ]
        };
        let save = 5 * BLOCK;
        self.put(CARD_READ, &command(0x52, save));

        // The second copies of the card's own blocks are the ones in use from there on. Which
        // blocks are taken: the first one, of one file.
        let mut blocks = [0; PAGE];
        blocks[4..12].copy_from_slice(&[0, 1, 0, 0x7A, 0, 5, 0xFF, 0xFF]);
        // Which files there are.
        let mut files = [0xFF; PAGE];
        files[..64].fill(0);
        files[..6].copy_from_slice(&id(System::GameCube, region));
        files[6] = 0xFF;
        files[8..12].copy_from_slice(b"save");
        files[0x34..0x40].copy_from_slice(&[4, 0, 0, 5, 0, 1, 0xFF, 0xFF, 0, 0, 0, 0]);
        let mut end_of_files = [0xFF; PAGE];
        end_of_files[0x7A..].copy_from_slice(&[0, 1, 0, 0, 0, 0]);
        let mut start = [0; PAGE];
        start[..4].copy_from_slice(&SIGNATURE);
        let directory = [(2 * BLOCK, files), (3 * BLOCK - PAGE as u32, end_of_files)];
        // As the consoles' own library does, it writes them again once the save is whole.
        let pages = [
            (4 * BLOCK, blocks),
            directory[0],
            directory[1],
            (save, start),
            (save + BLOCK - PAGE as u32, [0; PAGE]),
            directory[0],
            directory[1],
        ];
        for (index, (at, page)) in pages.into_iter().enumerate() {
            let transfer = [&command(0xF2, at)[..], &page].concat();
            self.put(CARD_WRITES + 136 * index, &transfer);
        }
    }

    /// The requests that read the save and write it, for the memory of a Wii. It is written
    /// apart, then takes the place of the one before.
    fn file(&mut self) {
        const PATH: usize = 64;
        let saved = format!("/title/{:08x}/{:08x}/data/save.bin\0", TITLE[0], TITLE[1]);
        let name = self.add(saved.as_bytes());
        let read = PHYSICAL + READ_SAVE as u32;
        self.request(FILE_READ, OPEN, &[name, 1]);
        self.request(FILE_READ + REQUEST_SIZE, READ, &[read, 4]);

        let written = b"/tmp/save.bin\0";
        let system = self.add(b"/dev/fs\0");
        let mut file = vec![0; 0x4C];
        file[6..][..written.len()].copy_from_slice(written);
        file[70..73].fill(3); // read and written by all
        let file = self.add(&file);
        let name = self.add(written);
        let signature = self.add(&SIGNATURE);
        let mut names = vec![0; 2 * PATH];
        names[..written.len()].copy_from_slice(written);
        names[PATH..][..saved.len()].copy_from_slice(saved.as_bytes());
        let names = self.add(&names);
        for (index, (kind, arguments)) in [
            (OPEN, &[system, 0][..]),
            (CONTROL, &[9, file, 0x4C, 0, 0]),
            (OPEN, &[name, 2]),
            (WRITE, &[signature, 4]),
            (CLOSE, &[]),
            (OPEN, &[system, 0]),
            (CONTROL, &[8, names, 2 * PATH as u32, 0, 0]),
        ]
        .into_iter()
        .enumerate()
        {
            self.request(FILE_WRITE + REQUEST_SIZE * index, kind, arguments);
        }
    }

    /// The requests that read the settings of a Wii.
    fn settings(&mut self) {
        const SIZE: u32 = 0x4000;
        let name = self.add(b"/shared2/sys/SYSCONF\0");
        let buffer = PHYSICAL + SETTINGS_BUFFER;
        for (index, (kind, arguments)) in [
            (OPEN, &[name, 1][..]),
            (READ, &[buffer, SIZE]),
            (CLOSE, &[]),
        ]
        .into_iter()
        .enumerate()
        {
            self.request(SETTINGS_READ + REQUEST_SIZE * index, kind, arguments);
        }
    }

    /// The requests that start the console's menu in place of the game.
    fn menu(&mut self) {
        const MENU: [u8; 8] = [0, 0, 0, 1, 0, 0, 0, 2];
        const START_TITLE: u32 = 8;
        const TICKET: [u8; 0xD8] = [0; 0xD8];
        let name = self.add(b"/dev/es\0");
        self.request(BLUETOOTH, OPEN, &[name, 0]);
        let at = BLUETOOTH + REQUEST_SIZE;
        self.vectors(at, START_TITLE, &[&MENU, &TICKET], None);
    }

    /// A request with what goes in, then what comes out of it or in with it.
    fn vectors(&mut self, at: usize, number: u32, inputs: &[&[u8]], output: Option<(u32, u32)>) {
        let mut vectors: Vec<u32> = Vec::new();
        for input in inputs {
            vectors.extend([self.add(input), input.len() as u32]);
        }
        vectors.extend(output.into_iter().flat_map(|(data, size)| [data, size]));
        let vectors: Vec<u8> = vectors.iter().flat_map(|word| word.to_be_bytes()).collect();
        let vectors = self.add(&vectors);
        self.request(
            at,
            VECTORS,
            &[
                number,
                inputs.len() as u32,
                output.iter().len() as u32,
                vectors,
            ],
        );
    }

    /// The requests that connect the Wii Remotes of all players, as many for each, and those
    /// that wait for what they tell.
    fn remotes(&mut self) {
        let name = self.add(b"/dev/usb/oh1/57e/305\0");
        self.request(BLUETOOTH, OPEN, &[name, 0]);
        const SIZE: u16 = 0x200;
        for (at, number, endpoint, buffer) in [
            (EVENTS, 2, 0x81, EVENT_BUFFER),
            (REPORTS, 1, 0x82, REPORT_BUFFER),
        ] {
            let inputs: [&[u8]; 2] = [&[endpoint], &SIZE.to_be_bytes()];
            self.vectors(at, number, &inputs, Some((PHYSICAL + buffer, SIZE.into())));
            self.words(at, &[8]); // as answered: the program sends it anew
        }

        let mut at = REMOTES;
        for player in 0..PLAYERS as u8 {
            let first = at;
            // What an earlier attempt left is forgotten first.
            let disconnect = [0x06, 0x04, 3, player, 1, 0x13];
            let connect = [
                0x05, 0x04, 13, 0x11, 0x02, 0x19, 0x79, 0, player, 0x18, 0xCC, 1, 0, 0, 0, 0,
            ];
            for command in [&disconnect[..], &connect] {
                let data = (self.add(command), command.len() as u32);
                let length = (command.len() as u16).to_le_bytes();
                let inputs: [&[u8]; 6] = [&[0x20], &[0], &[0, 0], &[0, 0], &length, &[0]];
                self.vectors(at, 0, &inputs, Some(data));
                at += REQUEST_SIZE;
            }
            for (channel, packet) in conversation(player == 0) {
                let packet = [
                    &[player, 0x21][..],
                    &(packet.len() as u16 + 4).to_le_bytes(),
                    &(packet.len() as u16).to_le_bytes(),
                    &channel.to_le_bytes(),
                    &packet,
                ]
                .concat();
                let data = (self.add(&packet), packet.len() as u32);
                let length = (packet.len() as u16).to_be_bytes();
                self.vectors(at, 1, &[&[0x02], &length], Some(data));
                at += REQUEST_SIZE;
            }
            self.words(REQUESTS, &[((at - first) / REQUEST_SIZE) as u32]);
        }
        assert!(at < TONE);
    }
}

/// What the game tells a Wii Remote once connected, on which channel. The two agree on a
/// channel for commands and one for data, then the game asks for all that the Remote and its
/// extension can tell. It `vibrates` from there on, or not.
fn conversation(vibrates: bool) -> Vec<(u16, Vec<u8>)> {
    const SIGNALS: u16 = 1;
    /// Numbers of the two channels on the side of the Remote, then on ours.
    const THEIRS: [u8; 2] = [0x40, 0x41];
    const OURS: [u8; 2] = [0x60, 0x61];
    let mut packets = Vec::new();
    for ((kind, theirs), ours) in [0x11, 0x13].into_iter().zip(THEIRS).zip(OURS) {
        packets.extend([
            (SIGNALS, vec![2, 1, 4, 0, kind, 0, ours, 0]),
            (SIGNALS, vec![4, 2, 8, 0, theirs, 0, 0, 0, 1, 2, 0xB9, 0]),
            (SIGNALS, vec![5, 4, 6, 0, theirs, 0, 0, 0, 0, 0]),
        ]);
    }
    let write = |at: u32, bytes: &[u8]| {
        let mut packet = vec![0x16];
        packet.extend((at | 0x0400_0000).to_be_bytes());
        packet.push(bytes.len() as u8);
        packet.extend(bytes);
        packet.resize(22, 0);
        packet
    };
    let commands = [
        vec![0x11, 0x10],          // the first light
        write(0xA4_00F0, &[0x55]), // the extension, as it is
        write(0xA4_00FB, &[0]),
        vec![0x13, 4], // the camera of the pointer
        vec![0x1A, 4],
        write(0xB0_0030, &[1]),
        write(0xB0_0000, &[2, 0, 0, 0x71, 1, 0, 0xAA, 0, 0x64]),
        write(0xB0_001A, &[0x63, 3]),
        write(0xB0_0033, &[1]),
        write(0xB0_0030, &[8]),
        vec![0x12, 4 | u8::from(vibrates), 0x37], // buttons, motion, pointer and extension
    ];
    let data = u16::from(THEIRS[1]);
    packets.extend(
        commands
            .into_iter()
            .map(|command| (data, [&[0xA2], &command[..]].concat())),
    );
    packets
}
