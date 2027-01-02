//! Test support: a game for the GameCube and the Wii, written for the tests in the machine
//! code of their processor. It plays a tone, keeps a save, shows what its controllers tell and
//! makes the first one vibrate.

mod code;
mod data;
mod disc;

/// A colour of the picture, in red, green and blue.
pub type Rgb = [u8; 3];

/// What the game writes at the start of its save, and of the second memory of a Wii.
pub const SIGNATURE: [u8; 4] = *b"HRTH";

/// The size of the picture that the game draws. A console draws up to 528 lines.
pub const PICTURE: (u32, u32) = (640, 480);

/// The upper part of the picture, in lines: one colour tells whether the game found its save.
pub const TOP: u32 = 130;

/// The colour of that part in a first run, and in one that finds the save.
pub const FIRST: Rgb = [0xFF, 0, 0];
pub const AGAIN: Rgb = [0, 0, 0xFF];

/// The two, in that order.
pub const TOP_COLOURS: [Rgb; 2] = [FIRST, AGAIN];

/// Under it, a column for each player holds what their controller tells, three bytes in a
/// colour, from top to bottom.
pub const PLAYERS: usize = 4;
pub const COLOURS: usize = 7;

/// Which byte of the first column is the number of the disc in the drive of a GameCube, and
/// what it is when there is none.
pub const DISC_AT: usize = 8;
pub const NO_DISC: u8 = 0xFF;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    GameCube,
    Wii,
}

/// Where a game is sold, which sets the speed of its picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    /// 59.94 pictures in a second.
    America,
    /// 50 pictures in a second.
    Europe,
}

/// The game, for one console and one region.
#[derive(Clone, Copy, Debug)]
pub struct Game {
    pub system: System,
    pub region: Region,
    /// Which of the discs of the game it is, from 0.
    pub disc: u8,
    /// How much the upper part of the picture goes up by at each picture: a colour of four
    /// bytes, whose last one is its opacity.
    pub step: u32,
    /// Whether a Wii goes back to its menu once the game has its save, before the first picture.
    pub quits: bool,
    /// Whether the green of the upper part of the picture is the number that the console has
    /// for its language.
    pub tells_language: bool,
}

impl Game {
    pub fn new(system: System) -> Game {
        Game {
            system,
            region: Region::America,
            disc: 0,
            step: 0,
            quits: false,
            tells_language: false,
        }
    }

    /// Its disc, as an image of it.
    pub fn disc(self) -> Vec<u8> {
        let program = self.program();
        match self.system {
            System::GameCube => disc::gamecube(self.region, self.disc, &program),
            System::Wii => disc::wii(self.region, &program),
        }
    }

    /// The disc of a Wii as it is sold, in an RVZ file, which holds its partition decrypted.
    pub fn rvz(self) -> Vec<u8> {
        disc::rvz(&disc::wii(self.region, &self.program()))
    }

    /// Its program and data as they are in memory, from 0x80010000.
    pub fn program(self) -> Vec<u8> {
        data::with_program(self)
    }
}

/// The six characters that tell the game apart, the fourth its region.
fn id(system: System, region: Region) -> [u8; 6] {
    let console = match system {
        System::GameCube => b'G',
        System::Wii => b'R',
    };
    let region = match region {
        Region::America => b'E',
        Region::Europe => b'P',
    };
    [console, b'H', b'T', region, b'0', b'1']
}
