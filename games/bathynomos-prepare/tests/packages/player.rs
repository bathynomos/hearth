//! A player's computer, with games that the tests write.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::slice;

use bathynomos_prepare::{Found, FoundGame, Interrupt, Order, PackError, Packed, Packer, search};
use tempfile::TempDir;

#[path = "../../../bathynomos-library/tests/image/mod.rs"]
pub mod discs;
#[path = "../../../bathynomos-library/tests/program/mod.rs"]
pub mod programs;

pub type TestResult<T = ()> = Result<T, Box<dyn Error>>;

pub const DISC_READER: &str = env!("CARGO_BIN_EXE_bathynomos-prepare-disc");

pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0\
                         \0\0\0\0IDAT\0\0\0\0";

/// A disc of the PlayStation in one file, another one for each `number`.
pub fn chd(number: u8) -> Vec<u8> {
    let image = [discs::playstation(), vec![number; discs::SECTOR]].concat();
    let sectors = discs::raw(&image, 2);
    discs::cd_chd(&sectors, discs::RAW_SECTOR, discs::TRACK)
}

/// The sheet of a disc whose track is `file`.
pub fn cue(file: &str) -> Vec<u8> {
    format!("FILE \"{file}\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n").into_bytes()
}

/// The files of the disc `number` of a game for the Dreamcast, from 0.
pub fn dreamcast(name: &str, number: u8) -> Vec<(String, Vec<u8>)> {
    let sheet = format!(
        "3\n1 0 4 2352 \"{name}1.bin\" 0\n2 9 0 2352 \"{name}2.raw\" 0\n\
         3 45000 4 2352 \"{name}3.bin\" 0\n"
    );
    vec![
        (format!("{name}.gdi"), sheet.into_bytes()),
        (format!("{name}1.bin"), discs::raw(&discs::iso("", None), 1)),
        (format!("{name}2.raw"), vec![0; discs::RAW_SECTOR]),
        (
            format!("{name}3.bin"),
            discs::raw(&discs::dreamcast(number), 1),
        ),
    ]
}

/// What a Nintendo 3DS installs: a game, or a title of `kind` for it.
pub fn n3ds(kind: u32) -> Vec<u8> {
    bathynomos_test_n3ds::Title {
        kind,
        game: 1,
        version: 1,
        contents: &[(0, &bathynomos_test_n3ds::program(1))],
        absent: &[],
        name: None,
        encrypted: false,
    }
    .build()
}

pub struct Player {
    dir: TempDir,
}

impl Player {
    pub fn with(files: &[(&str, &[u8])]) -> TestResult<Self> {
        let player = Self {
            dir: tempfile::tempdir()?,
        };
        for folder in ["games", "catalog"] {
            fs::create_dir(player.at(folder))?;
        }
        for (path, bytes) in files {
            player.put(&format!("games/{path}"), bytes)?;
        }
        Ok(player)
    }

    pub fn at(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    pub fn put(&self, path: &str, bytes: &[u8]) -> TestResult<PathBuf> {
        let path = self.at(path);
        fs::create_dir_all(path.parent().ok_or("no parent")?)?;
        fs::write(&path, bytes)?;
        Ok(path)
    }

    /// The only game at `path`, a folder or a file.
    pub fn game(&self, path: &str) -> TestResult<FoundGame> {
        self.game_at(&self.at(path))
    }

    pub fn game_at(&self, path: &Path) -> TestResult<FoundGame> {
        let mut found = find(path)?;
        if found.games.len() != 1 || !found.refused.is_empty() {
            return Err(format!("{found:?}").into());
        }
        Ok(found.games.remove(0))
    }

    /// Makes a package of all the games there are, with one packer.
    pub fn pack_each(&self, replaces: bool) -> TestResult<Vec<Result<Packed, PackError>>> {
        self.pack_each_of("games", replaces)
    }

    /// The same for the games in `folder`.
    pub fn pack_each_of(
        &self,
        folder: &str,
        replaces: bool,
    ) -> TestResult<Vec<Result<Packed, PackError>>> {
        let games = find(&self.at(folder))?.games;
        let mut packer = self.packer(replaces, &games);
        Ok(games
            .iter()
            .map(|game| packer.pack(plain(game), &Interrupt::new(), &mut |_, _| {}))
            .collect())
    }

    pub fn packer(&self, replaces: bool, games: &[FoundGame]) -> Packer {
        Packer::new(
            &self.at("packages"),
            Path::new(DISC_READER),
            &self.at("catalog"),
            replaces,
            games,
        )
    }

    pub fn pack(&self, order: Order<'_>) -> Result<Packed, PackError> {
        self.packer(false, slice::from_ref(order.game)).pack(
            order,
            &Interrupt::new(),
            &mut |_, _| {},
        )
    }

    /// The package of the only game there is, with nothing asked of it.
    pub fn pack_all(&self) -> TestResult<Packed> {
        Ok(self.pack(plain(&self.game("games")?))?)
    }

    /// What the folder of the packages holds.
    pub fn packages(&self) -> TestResult<Vec<String>> {
        let entries = fs::read_dir(self.at("packages"))?;
        let mut names = entries
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<TestResult<Vec<_>>>()?;
        names.sort();
        Ok(names)
    }
}

/// What the tool finds at `path`.
pub fn find(path: &Path) -> TestResult<Found> {
    Ok(search(path, &[], Path::new(DISC_READER), &Interrupt::new())?.ok_or("stopped")?)
}

/// An order for `game` as it is.
pub fn plain(game: &FoundGame) -> Order<'_> {
    Order {
        game,
        title: None,
        cover: None,
        patch: None,
    }
}
