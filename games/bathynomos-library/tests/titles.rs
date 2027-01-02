//! Updates and add-ons that say which game they are for: those of the Nintendo 3DS.

use std::fs::{self, File};
use std::io::{Cursor, Write as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use bathynomos_games::{GameId, SystemId};
use bathynomos_library::{
    Candidate, DISC_READER, DriveContents, Game, GameTypes, ImportReport, Interrupt, Library,
    MoveEnd, NotImported, Place, Reason, TitleKind, Unchanged, arrange,
};
use bathynomos_test_n3ds::{ADD_ON, DEMO, GAME, Title, UPDATE};
use rusqlite::Connection;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The low half of the number of the game Quest, and of its titles.
const QUEST: u32 = 0x0ff3_ff00;
const OTHER: u32 = 0x0ff3_fe00;

const GAMES_DRIVE: &str = "0c2ff6b7-4b1c-4e1a-9d2e-1f0a5c3b7d90";

/// The version `major.minor.0` of a title.
fn version(major: u16, minor: u16) -> u16 {
    major << 10 | minor << 4
}

/// The program of a title, or its data: a header alone, then `text`.
fn content(game: u32, text: &str, encrypted: bool) -> Vec<u8> {
    let mut content = bathynomos_test_n3ds::program(game);
    if encrypted {
        content[0x18f] = 0;
    }
    content.extend_from_slice(text.as_bytes());
    content
}

fn program(game: u32) -> Vec<u8> {
    content(game, "the game", false)
}

/// A title of `game` with one content.
fn title(kind: u32, game: u32, version: u16) -> Vec<u8> {
    title_with(kind, game, version, &[0], &[])
}

fn title_with(kind: u32, game: u32, version: u16, present: &[u16], absent: &[u16]) -> Vec<u8> {
    let text = |index| format!("content {index} of {kind:x} at {version}");
    let contents: Vec<_> = present
        .iter()
        .map(|index| (*index, content(game, &text(index), false)))
        .collect();
    let contents: Vec<_> = contents
        .iter()
        .map(|(index, content)| (*index, &**content))
        .collect();
    Title {
        kind,
        game,
        version,
        contents: &contents,
        absent,
        name: None,
        encrypted: false,
    }
    .build()
}

fn update(minor: u16) -> Vec<u8> {
    title(UPDATE, QUEST, version(1, minor))
}

fn zip(entries: &[(&str, &[u8])]) -> TestResult<Vec<u8>> {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        archive.start_file(*name, SimpleFileOptions::default())?;
        archive.write_all(bytes)?;
    }
    Ok(archive.finish()?.into_inner())
}

struct Console {
    dir: TempDir,
    library: Library,
    place: Place,
}

impl Console {
    fn new() -> TestResult<Self> {
        let dir = tempfile::tempdir()?;
        for name in ["drive", "bathynomos", "catalog"] {
            fs::create_dir(dir.path().join(name))?;
        }
        let library = Self::open(dir.path())?;
        Ok(Self {
            dir,
            library,
            place: Place::Console,
        })
    }

    /// A console with the game Quest.
    fn with_quest() -> TestResult<Self> {
        let console = Self::new()?;
        console.bring(&[("Quest.cxi", &program(QUEST))])?;
        Ok(console)
    }

    fn open(dir: &Path) -> TestResult<Library> {
        let (bathynomos, catalog) = (dir.join("bathynomos"), dir.join("catalog"));
        Ok(Library::open(
            &bathynomos,
            &catalog,
            Path::new(DISC_READER),
        )?)
    }

    /// Runs `sql` on the database while the console is off.
    fn restart_after(self, sql: &str) -> TestResult<Self> {
        let Self {
            dir,
            library,
            place,
        } = self;
        drop(library);
        let database = dir.path().join("bathynomos/library/library.sqlite");
        Connection::open(database)?.execute_batch(sql)?;
        let library = Self::open(dir.path())?;
        Ok(Self {
            dir,
            library,
            place,
        })
    }

    /// Reads a drive that holds these files alone.
    fn scan(&self, files: &[(&str, &[u8])]) -> TestResult<DriveContents> {
        let drive = self.dir.path().join("drive");
        fs::remove_dir_all(&drive)?;
        fs::create_dir(&drive)?;
        for (name, bytes) in files {
            let path = drive.join(name);
            fs::create_dir_all(path.parent().ok_or("a file without a folder")?)?;
            fs::write(path, bytes)?;
        }
        let found = self.library.scan(
            &[drive],
            &GameTypes::known(&[SystemId::N3ds]),
            &Interrupt::new(),
            |_| {},
        )?;
        Ok(found.ok_or("scan interrupted")?)
    }

    fn import(&self, games: &[Candidate]) -> ImportReport {
        let mut order: Vec<_> = (0..games.len()).collect();
        arrange(games, &mut order);
        let games: Vec<_> = order.into_iter().map(|game| games[game].clone()).collect();
        self.library
            .import(&games, self.place, &Interrupt::new(), |_| {})
    }

    /// Imports all that a drive with these files has.
    fn bring(&self, files: &[(&str, &[u8])]) -> TestResult<ImportReport> {
        Ok(self.import(&self.scan(files)?.games))
    }

    /// The one game of the console.
    fn game(&self) -> TestResult<Game> {
        let mut games = self.library.games()?;
        let game = games.pop().ok_or("no game")?;
        assert_eq!(games, [], "more than one game");
        Ok(game)
    }

    fn game_dir(&self, id: &GameId) -> PathBuf {
        let games = self.dir.path().join("bathynomos/library/games");
        games.join(id.to_string())
    }

    /// The files in the directory of the game that the engine opens.
    fn files(&self) -> TestResult<Vec<String>> {
        let game = self.game()?.reachable_files()?.content.clone();
        let mut names = Vec::new();
        for entry in fs::read_dir(game.parent().ok_or("no directory")?)? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        Ok(names)
    }

    /// The version of the game, and what was added to it.
    fn additions(&self) -> TestResult<(Option<String>, Vec<Added>)> {
        let additions = self.library.additions(&self.game()?.id)?;
        let added = additions.added.into_iter();
        let added = added.map(|added| (added.kind, added.version.unwrap_or_default()));
        Ok((additions.version, added.collect()))
    }

    fn is_tidy(&self) -> TestResult<bool> {
        let incoming = self.dir.path().join("bathynomos/library/incoming");
        Ok(fs::read_dir(incoming)?.next().is_none())
    }
}

type Added = (Option<TitleKind>, String);

fn refusals(refused: &[NotImported]) -> Vec<(&str, Reason, Option<&str>)> {
    refused
        .iter()
        .map(|refusal| (&*refusal.file.file, refusal.reason, refusal.game.as_deref()))
        .collect()
}

#[test]
fn an_update_and_an_add_on_go_beside_their_game() -> TestResult {
    let console = Console::with_quest()?;
    let before = console.game()?;
    let found = console.scan(&[
        ("a.cia", &title(ADD_ON, QUEST, version(1, 0))),
        ("b.cia", &update(2)),
    ])?;
    let kinds: Vec<_> = found.games.iter().map(Candidate::title_kind).collect();
    assert_eq!(kinds, [Some(TitleKind::AddOn), Some(TitleKind::Update)]);
    assert!(
        found
            .games
            .iter()
            .all(|title| title.goes_into() == Some(&before.id) && !title.may_go_into_a_game())
    );

    let report = console.import(&found.games);
    assert_eq!(report.updated, [before.id]);
    assert_eq!(report.not_imported, []);
    let game = console.game()?;
    assert_eq!(
        (game.id, &game.title, game.added),
        (before.id, &before.title, before.added)
    );
    assert_eq!(
        console.files()?,
        ["0004000e0ff3ff00.cia", "0004008c0ff3ff00.cia", "game.cxi"]
    );
    let content = &game.reachable_files()?.content;
    assert_eq!(fs::read(content)?, program(QUEST));
    let in_all: u64 = fs::read_dir(content.parent().ok_or("no directory")?)?
        .map(|entry| Ok(entry?.metadata()?.len()))
        .sum::<std::io::Result<_>>()?;
    assert_eq!(game.size, in_all);
    assert_eq!(
        console.additions()?,
        (
            Some("1.2.0".into()),
            vec![
                (Some(TitleKind::Update), "1.2.0".into()),
                (Some(TitleKind::AddOn), "1.0.0".into())
            ]
        )
    );
    assert!(console.is_tidy()?);

    let again = console.scan(&[("renamed.cia", &update(2))])?;
    assert!(again.games[0].already_on_console());
    Ok(())
}

#[test]
fn a_newer_update_takes_the_place_of_the_older_one() -> TestResult {
    let console = Console::with_quest()?;
    let report = console.bring(&[("a.cia", &update(3)), ("b.cia", &update(2))])?;
    assert_eq!(report.updated, [console.game()?.id]);
    assert_eq!(report.not_imported, []);
    let latest = (
        Some("1.3.0".to_owned()),
        vec![(Some(TitleKind::Update), "1.3.0".to_owned())],
    );
    assert_eq!(console.additions()?, latest);

    // One that is offered as already there can still be asked for.
    let older = console.scan(&[("b.cia", &update(1))])?;
    assert!(older.games[0].already_on_console());
    let report = console.import(&older.games);
    assert_eq!(
        refusals(&report.not_imported),
        [("b.cia", Reason::Older, Some("Quest"))]
    );
    assert_eq!(console.additions()?, latest);
    assert_eq!(console.files()?.len(), 2);
    assert!(console.is_tidy()?);
    Ok(())
}

#[test]
fn going_back_leaves_the_game_before_the_import() -> TestResult {
    let console = Console::with_quest()?;
    let id = console.game()?.id;
    console.bring(&[("a.cia", &update(1))])?;
    let add_on = title(ADD_ON, QUEST, version(1, 0));
    console.bring(&[("b.cia", &update(2)), ("c.cia", &add_on)])?;
    let previous = console.library.additions(&id)?.previous;
    let previous = previous.ok_or("no previous version")?;
    assert_eq!(previous.version.as_deref(), Some("1.1.0"));
    assert_eq!(previous.size, update(1).len() as u64);

    let console = console.restart_after("")?;
    console.library.go_back(&id)?;
    assert_eq!(console.files()?, ["0004000e0ff3ff00.cia", "game.cxi"]);
    assert_eq!(console.additions()?.0.as_deref(), Some("1.1.0"));
    assert!(matches!(
        console.library.go_back(&id),
        Err(Unchanged::NoPrevious)
    ));

    // What was undone can be added again.
    let again = console.scan(&[("b.cia", &update(2))])?;
    assert!(!again.games[0].already_on_console());
    assert_eq!(console.import(&again.games).updated, [id]);
    assert!(console.library.delete_previous(&id)?);
    let file = console.game()?.reachable_files()?.content.clone();
    assert_eq!(fs::metadata(file)?.nlink(), 1);
    assert!(console.is_tidy()?);
    Ok(())
}

#[test]
fn the_first_update_can_be_undone_too() -> TestResult {
    let console = Console::with_quest()?;
    let before = console.game()?;
    console.bring(&[("a.cia", &update(1))])?;
    let game = console.library.go_back(&before.id)?;
    assert_eq!((game.id, game.size), (before.id, before.size));
    assert_eq!(console.files()?, ["game.cxi"]);
    assert_eq!(console.additions()?, (None, Vec::new()));
    assert!(console.scan(&[("Quest.cxi", &program(QUEST))])?.games[0].already_on_console());
    Ok(())
}

#[test]
fn a_title_comes_with_its_game_in_any_order() -> TestResult {
    let console = Console::new()?;
    let update = update(1);
    let found = console.scan(&[("a.cia", &update), ("Quest.cxi", &program(QUEST))])?;
    let [title, game] = &found.games[..] else {
        return Err("not two games".into());
    };
    assert_eq!(found.game_of(title), Some(1));
    assert_eq!(found.game_of(game), None);
    assert!(!found.lacks_its_game(title));
    assert_eq!(title.goes_into(), None);

    let alone = console.import(std::slice::from_ref(title));
    assert_eq!(
        refusals(&alone.not_imported),
        [("a.cia", Reason::GameMissing, Some("a"))]
    );
    let report = console.import(&found.games);
    assert_eq!(report.imported, [console.game()?.id]);
    assert_eq!(report.updated, report.imported);
    assert_eq!(console.additions()?.0.as_deref(), Some("1.1.0"));
    Ok(())
}

#[test]
fn a_title_without_its_game_says_which_one_is_missing() -> TestResult {
    let console = Console::new()?;
    console.bring(&[("Other.cxi", &program(OTHER))])?;
    let contents = content(QUEST, "", false);
    let named = Title {
        kind: UPDATE,
        game: QUEST,
        version: version(1, 0),
        contents: &[(0, &contents)],
        absent: &[],
        name: Some("Quest\nof the Test"),
        encrypted: false,
    };
    let found = console.scan(&[
        ("a.cia", &named.build()),
        ("Quest (Update) (Europe).cia", &update(2)),
    ])?;
    assert!(found.games.iter().all(|title| found.lacks_its_game(title)));
    assert_eq!(
        refusals(&console.import(&found.games).not_imported),
        [
            ("a.cia", Reason::GameMissing, Some("Quest of the Test")),
            (
                "Quest (Update) (Europe).cia",
                Reason::GameMissing,
                Some("Quest")
            ),
        ]
    );
    Ok(())
}

#[test]
fn a_game_as_a_title_is_the_same_game() -> TestResult {
    let console = Console::new()?;
    let (game, manual) = (program(QUEST), content(QUEST, "manual", false));
    let title = Title {
        kind: GAME,
        game: QUEST,
        version: 0,
        contents: &[(0, &game), (1, &manual)],
        absent: &[],
        name: None,
        encrypted: false,
    };
    let found = console.scan(&[("Quest.cia", &title.build())])?;
    assert_eq!(found.games[0].title(), "Quest");
    assert_eq!(found.games[0].size(), game.len() as u64);
    console.import(&found.games);
    assert_eq!(console.game()?.system, SystemId::N3ds);
    let file = console.game()?.reachable_files()?.content.clone();
    assert_eq!(file.file_name(), Some("game.cxi".as_ref()));
    assert_eq!(fs::read(file)?, game);

    assert_eq!(console.bring(&[("a.cxi", &game)])?.already_on_console, 1);
    let archive = zip(&[("Quest.cia", &title.build())])?;
    let other = Console::new()?;
    other.bring(&[("a.zip", &archive)])?;
    assert_eq!(other.game()?.id, console.game()?.id);
    let update = update(1);
    console.bring(&[("both.zip", &zip(&[("u.cia", &update)])?)])?;
    assert_eq!(console.files()?, ["0004000e0ff3ff00.cia", "game.cxi"]);
    Ok(())
}

#[test]
fn a_protected_or_damaged_title_is_refused() -> TestResult {
    let console = Console::with_quest()?;
    let (open, locked) = (content(QUEST, "", false), content(QUEST, "", true));
    let build = |contents: &[(u16, &[u8])], encrypted| {
        Title {
            kind: UPDATE,
            game: QUEST,
            version: version(1, 1),
            contents,
            absent: &[],
            name: None,
            encrypted,
        }
        .build()
    };
    let whole = update(1);
    let mut header = whole.clone();
    header[0] = 0;
    let mut ticketless = whole.clone();
    // Where the ticket starts, by its signature.
    ticketless[0x2040] = 0xff;
    let named = Title {
        kind: UPDATE,
        game: QUEST,
        version: version(1, 1),
        contents: &[(0, &open)],
        absent: &[],
        name: Some("Quest"),
        encrypted: false,
    }
    .build();
    let found = console.scan(&[
        ("key.cia", &build(&[(0, &open)], true)),
        ("locked.cia", &build(&[(0, &locked)], false)),
        ("none.cia", &build(&[], false)),
        ("other header.cia", &header),
        ("system.cia", &title(0x0004_0010, QUEST, 0)),
        ("empty.cia", &build(&[(0, &[]), (1, &open)], false)),
        ("no program.cia", &build(&[(1, &open)], false)),
        ("no ticket.cia", &ticketless),
        ("truncated.cia", &whole[..whole.len() - 0x40]),
        ("truncated name.cia", &named[..named.len() - 0x40]),
    ])?;
    assert_eq!(found.games, []);
    let mut refused: Vec<_> = refusals(&found.refused);
    refused.sort_by_key(|refusal| refusal.0);
    assert_eq!(
        refused,
        [
            ("empty.cia", Reason::Damaged, None),
            ("key.cia", Reason::Encrypted, None),
            ("locked.cia", Reason::Encrypted, None),
            ("no program.cia", Reason::Damaged, None),
            ("no ticket.cia", Reason::Damaged, None),
            ("none.cia", Reason::Damaged, None),
            ("other header.cia", Reason::NotRecognised, None),
            ("system.cia", Reason::NotRecognised, None),
            ("truncated name.cia", Reason::Damaged, None),
            ("truncated.cia", Reason::Damaged, None),
        ]
    );

    // One that is only protected further on is found once it is copied.
    let before = console.game()?;
    let report = console.bring(&[("a.cia", &build(&[(0, &open), (1, &locked)], false))])?;
    assert_eq!(
        refusals(&report.not_imported),
        [("a.cia", Reason::Encrypted, Some("Quest"))]
    );
    assert_eq!(console.game()?, before);
    assert!(console.is_tidy()?);
    Ok(())
}

#[test]
fn a_newer_update_in_a_file_of_the_same_name_and_size_is_new() -> TestResult {
    let console = Console::with_quest()?;
    console.bring(&[("update.cia", &update(1))])?;
    let found = console.scan(&[("a/update.cia", &update(2)), ("b/update.cia", &update(3))])?;
    assert_eq!(found.new_games().count(), 2);
    Ok(())
}

#[test]
fn a_demo_of_the_game_does_not_take_its_update() -> TestResult {
    let console = Console::with_quest()?;
    let quest = console.game()?.id;
    let mut demo = content(QUEST, "a demo", false);
    demo[0x11c..0x120].copy_from_slice(&DEMO.to_le_bytes());
    let title = Title {
        kind: DEMO,
        game: QUEST,
        version: 0,
        contents: &[(0, &demo)],
        absent: &[],
        name: None,
        encrypted: false,
    };
    assert_eq!(
        console
            .bring(&[("Demo.cia", &title.build())])?
            .imported
            .len(),
        1
    );
    assert_eq!(console.bring(&[("Demo.cxi", &demo)])?.already_on_console, 1);
    let report = console.bring(&[("a.cia", &update(1))])?;
    assert_eq!(report.updated, [quest]);
    Ok(())
}

#[test]
fn an_add_on_never_loses_what_the_game_has_of_it() -> TestResult {
    let console = Console::with_quest()?;
    let add_on =
        |present: &[u16], absent: &[u16]| title_with(ADD_ON, QUEST, version(1, 0), present, absent);
    console.bring(&[("a.cia", &add_on(&[0, 1], &[2]))])?;
    let part = console.scan(&[("b.cia", &add_on(&[0], &[1, 2]))])?;
    assert!(part.games[0].already_on_console());
    let report = console.bring(&[("c.cia", &add_on(&[0, 2], &[1]))])?;
    assert_eq!(
        refusals(&report.not_imported),
        [("c.cia", Reason::DoesNotGoWith, Some("Quest"))]
    );
    let report = console.bring(&[("d.cia", &add_on(&[0, 1, 2], &[]))])?;
    assert_eq!(report.not_imported, []);
    assert_eq!(console.additions()?.1.len(), 1);
    Ok(())
}

#[test]
fn a_title_that_fails_does_not_stop_the_others() -> TestResult {
    let console = Console::with_quest()?;
    let locked = content(QUEST, "", true);
    let first = content(QUEST, "", false);
    let damaged = Title {
        kind: UPDATE,
        game: QUEST,
        version: version(1, 1),
        contents: &[(0, &first), (1, &locked)],
        absent: &[],
        name: None,
        encrypted: false,
    };
    let add_on = title(ADD_ON, QUEST, version(1, 0));
    let report = console.bring(&[("a.cia", &damaged.build()), ("b.cia", &add_on)])?;
    assert_eq!(report.updated.len(), 1);
    assert_eq!(
        refusals(&report.not_imported),
        [("a.cia", Reason::Encrypted, Some("Quest"))]
    );
    Ok(())
}

#[test]
fn an_open_game_is_not_changed() -> TestResult {
    let console = Console::with_quest()?;
    let before = console.game()?;
    console.library.set_open_games(Some([before.id].into()));
    let report = console.bring(&[("a.cia", &update(1))])?;
    assert_eq!(
        refusals(&report.not_imported),
        [("a.cia", Reason::GameOpen, Some("Quest"))]
    );
    assert_eq!(console.game()?, before);
    Ok(())
}

#[test]
fn a_change_cut_short_after_the_move_is_completed() -> TestResult {
    let console = Console::with_quest()?;
    let id = console.game()?.id;
    console.bring(&[("a.cia", &update(1))])?;
    let changed = console.game()?;
    let console = console.restart_after("UPDATE games SET entry = NULL, size = 1")?;
    assert_eq!(console.game()?, changed);

    console.library.go_back(&id)?;
    let undone = console.game()?;
    let console = console.restart_after("UPDATE games SET size = 1")?;
    assert_eq!(console.game()?, undone);
    assert!(!console.game_dir(&id).join("previous").exists());
    Ok(())
}

#[test]
fn a_game_on_a_drive_is_changed_there() -> TestResult {
    let mut console = Console::new()?;
    let path = console.dir.path().join("games");
    fs::create_dir(&path)?;
    let id = GAMES_DRIVE.parse()?;
    assert!(
        console
            .library
            .add_drive(&id, &File::open(&path)?, "Fast 1 TB", 1_000)?
    );
    assert!(
        console
            .library
            .connect_drive(&id, &path, File::open(&path)?)?
    );
    console.place = Place::Drive(id);
    console.bring(&[("Quest.cxi", &program(QUEST))])?;
    console.place = Place::Console;
    console.bring(&[("a.cia", &update(1))])?;

    let game = console.game()?;
    assert_eq!(game.place, Place::Drive(id));
    assert!(game.reachable_files()?.content.starts_with(&path));
    assert_eq!(console.files()?.len(), 2);
    assert_eq!(fs::read_dir(path.join("incoming"))?.count(), 0);

    console.bring(&[("b.cia", &update(2))])?;
    let previous = console.library.usage()?.previous;
    let older = update(1).len() as u64;
    assert_eq!(previous.get(&game.id), Some(&older));
    let interrupt = Interrupt::new();
    let end = console
        .library
        .move_game(&game.id, Place::Console, &interrupt, |_, _| {});
    assert!(matches!(end, MoveEnd::Moved(_)), "{end:?}");
    assert_eq!(console.additions()?.0.as_deref(), Some("1.2.0"));
    console.library.go_back(&game.id)?;
    assert_eq!(console.additions()?.0.as_deref(), Some("1.1.0"));
    assert_eq!(console.files()?, ["0004000e0ff3ff00.cia", "game.cxi"]);
    Ok(())
}

#[test]
fn two_parts_of_an_add_on_are_not_one() -> TestResult {
    let console = Console::with_quest()?;
    let part =
        |present: &[u16], absent: &[u16]| title_with(ADD_ON, QUEST, version(1, 0), present, absent);
    let (one, other) = (part(&[0, 1], &[2]), part(&[0, 2], &[1]));
    let found = console.scan(&[("a/c.cia", &one), ("b/c.cia", &other), ("d/c.cia", &one)])?;
    assert_eq!(found.games.len(), 2);
    let report = console.import(&found.games);
    assert_eq!(
        refusals(&report.not_imported),
        [("c.cia", Reason::DoesNotGoWith, Some("Quest"))]
    );
    Ok(())
}
