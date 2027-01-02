//! Plugins that the player adds, and the games that they make: the program of these ones is the
//! example `plugin`. Cargo builds it with all the tests of the package, but not when it is given
//! the name of one: `cargo build -p bathynomos-prepare --example plugin` does.

use std::fs;
use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_prepare::plugin::{
    Chain, ChainError, Made, NoChain, PLUGIN_EXTENSION, Plugin, Plugins, Proposal, RunError,
    StoreError, Value,
};
use bathynomos_prepare::{Interrupt, Order};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::player::{DISC_READER, Player, TestResult, n3ds, plain};

/// The name of the program in a plugin.
const PROGRAM: &str = "program.exe";

/// How long a plugin may take to start another program.
const PATIENCE: Duration = Duration::from_secs(30);

/// The manifest of a plugin that turns `takes` into `gives`, with `more` at its end.
fn manifest(id: &str, takes: &str, gives: &str, more: &str) -> String {
    format!(
        r#"
format = 1
id = "{id}"
name = "The {id}"
version = "1.0"
gives = "{gives}"
takes = {{ {takes} }}

[exec]
{system} = ["{{plugin_dir}}/{PROGRAM}"]

[[options]]
id = "fault"
type = "choice"
label = "What it does wrong"
default = "nothing"
choices = ["nothing", "says why", "says nothing", "changes a file", "gives too much", "proposes nothing", "never ends"]
{more}
"#,
        system = system(),
    )
}

fn system() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// One that makes a game of `.quest` files.
fn quests(more: &str) -> String {
    manifest("quests", r#"files = ["quest"]"#, "game", more)
}

/// The archive of a plugin.
fn archive(player: &Player, manifest: &str, more: &[(&str, &[u8])]) -> TestResult<PathBuf> {
    let folder = Path::new(DISC_READER).parent().ok_or("no folder")?;
    let program = folder.join("examples/plugin");
    let program = fs::read(program.with_extension(std::env::consts::EXE_EXTENSION))?;
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let files = [("plugin.toml", manifest.as_bytes()), (PROGRAM, &program)];
    for (name, bytes) in files.iter().chain(more) {
        zip.start_file(*name, SimpleFileOptions::default())?;
        zip.write_all(bytes)?;
    }
    let bytes = zip.finish()?.into_inner();
    player.put(&format!("new.{PLUGIN_EXTENSION}"), &bytes)
}

fn plugins(player: &Player) -> TestResult<Plugins> {
    Ok(Plugins::open(&player.at("plugins"))?)
}

fn add(player: &Player, manifest: &str) -> TestResult<Plugin> {
    let archive = archive(player, manifest, &[])?;
    Ok(plugins(player)?.add(&archive, &Interrupt::new())?)
}

/// Has a plugin do something wrong.
fn spoil(plugin: &mut Plugin, fault: &str) {
    let option = plugin.manifest.options[0].clone();
    plugin.choose(&option, Value::Text(fault.into()));
}

fn run(
    player: &Player,
    plugins: &[Plugin],
    files: &[PathBuf],
    interrupt: &Interrupt,
    progress: &mut dyn FnMut(f64),
) -> Result<Made, ChainError> {
    let chains = Chain::all(plugins, files).unwrap_or_default();
    assert_eq!(chains.len(), 1);
    fs::create_dir_all(player.at("work"))?;
    let reader = Path::new(DISC_READER);
    chains[0].run(files, &player.at("work"), "fr", reader, interrupt, progress)
}

fn make(player: &Player, plugins: &[Plugin], files: &[PathBuf]) -> Result<Made, ChainError> {
    run(player, plugins, files, &Interrupt::new(), &mut |_| {})
}

fn is_empty(folder: &Path) -> TestResult<bool> {
    Ok(fs::read_dir(folder)?.next().is_none())
}

#[test]
fn a_plugin_makes_a_game_that_is_packed_with_the_title_it_proposes() -> TestResult {
    let player = Player::with(&[("a.quest", b"quest.sfc=cartridge")])?;
    let plugin = add(&player, &quests(""))?;
    let mut shares = Vec::new();
    let made = run(
        &player,
        &[plugin],
        &[player.at("games/a.quest")],
        &Interrupt::new(),
        &mut |done| shares.push(done),
    )?;
    assert!(
        shares.is_sorted() && shares.last() == Some(&1.0),
        "{shares:?}"
    );
    assert_eq!(made.proposal.title.as_deref(), Some("Made in fr"));
    assert_eq!(made.proposal.cover, None, "the cover it names is not there");
    let game = made.game.as_ref().ok_or("no game")?;
    let packed = player.pack(Order {
        title: made.proposal.title.as_deref(),
        ..plain(game)
    })?;
    assert_eq!(packed.title, "Made in fr");

    drop(made);
    assert!(is_empty(&player.at("work"))?);
    Ok(())
}

#[test]
fn a_title_and_a_cover_that_cannot_be_used_cost_nothing() -> TestResult {
    let player = Player::with(&[("a.quest", b"quest.sfc=cartridge")])?;
    let mut plugin = add(&player, &quests(""))?;
    spoil(&mut plugin, "proposes nothing");
    let made = make(&player, &[plugin], &[player.at("games/a.quest")])?;
    assert_eq!(made.proposal, Proposal::default());
    assert!(made.game.is_some());
    Ok(())
}

#[test]
fn two_plugins_join_several_files_into_one_game() -> TestResult {
    // What the first gives is text again, which the second reads as the files of the player.
    let player = Player::with(&[
        ("one/part.raw", b"a.part=quest.sfc=cartridge"),
        ("two/part.raw", b"b.part=readme.txt=text"),
    ])?;
    let files = ["one", "two"].map(|name| player.at(&format!("games/{name}/part.raw")));
    let takes = r#"files = ["raw"]"#;
    let raw = add(&player, &manifest("raw", takes, "x-parts", ""))?;
    assert_eq!(
        Chain::all(std::slice::from_ref(&raw), &files),
        Err(NoChain::Unfinished("The raw".into()))
    );
    let join = |several| {
        let takes = format!(r#"folder = "x-parts", required = ["*.part"], several = {several}"#);
        add(&player, &manifest("join", &takes, "game", ""))
    };
    let both = [raw.clone(), join(false)?];
    assert_eq!(Chain::all(&both, &files), Err(NoChain::NotTogether));
    let both = [raw, join(true)?];
    assert!(Chain::all(&both, &files[..1])?[0].takes_several());
    let made = make(&player, &both, &files)?;
    let game = made.game.ok_or("no game")?;
    assert_eq!(game.title(), "quest");
    Ok(())
}

#[test]
fn a_mark_tells_which_plugin_takes_a_file() -> TestResult {
    let player = Player::with(&[("a.iso", b"..RIGHT"), ("b.iso", b"..WRONG"), ("c.iso", b"")])?;
    let marked = quests("").replace(
        r#"takes = { files = ["quest"] }"#,
        r#"takes = { files = ["iso"], marks = [{ at = 2, hex = "5249474854" }] }"#,
    );
    let plugins = [add(&player, &marked)?];
    let chains = |name| Chain::all(&plugins, &[player.at(&format!("games/{name}"))]);
    assert_eq!(chains("a.iso")?.len(), 1);
    for other in ["b.iso", "c.iso", "gone.iso"] {
        assert_eq!(chains(other), Err(NoChain::NoPlugin));
    }
    Ok(())
}

#[test]
fn a_plugin_for_other_computers_says_so() -> TestResult {
    let player = Player::with(&[("a.quest", b"quest.sfc=cartridge")])?;
    let plugins = [add(
        &player,
        &quests("").replace(&system(), "other-computer"),
    )?];
    assert_eq!(
        Chain::all(&plugins, &[player.at("games/a.quest")]),
        Err(NoChain::NotForThisComputer("The quests".into()))
    );
    Ok(())
}

#[test]
fn a_plugin_that_fails_makes_no_game_and_leaves_nothing() -> TestResult {
    let file = |player: &Player| [player.at("games/a.quest")];
    let fails = |fault: &str| -> TestResult<ChainError> {
        let player = Player::with(&[("a.quest", b"quest.sfc=cartridge")])?;
        let mut plugin = add(&player, &quests(""))?;
        spoil(&mut plugin, fault);
        let error = make(&player, &[plugin], &file(&player)).err();
        assert!(is_empty(&player.at("work"))?);
        error.ok_or_else(|| fault.into())
    };
    let error = fails("says why")?;
    assert_eq!(error.to_string(), "The quests: Damaged, in fr.");
    assert!(matches!(
        fails("says nothing")?,
        ChainError::Run {
            error: RunError::Silent,
            ..
        }
    ));
    assert!(matches!(fails("changes a file")?, ChainError::Changed(_)));

    let player = Player::with(&[("a.quest", b"readme.txt=no game")])?;
    let plugin = add(&player, &quests(""))?;
    assert!(matches!(
        make(&player, &[plugin], &file(&player)),
        Err(ChainError::NotOneGame(_))
    ));
    Ok(())
}

#[test]
fn a_folder_that_the_next_plugin_does_not_know_goes_no_further() -> TestResult {
    let player = Player::with(&[("a.raw", b"a.part=quest.sfc=cartridge")])?;
    let mut raw = add(
        &player,
        &manifest("raw", r#"files = ["raw"]"#, "x-parts", ""),
    )?;
    let takes = |path| format!(r#"folder = "x-parts", required = ["{path}"]"#);
    let join = add(&player, &manifest("join", &takes("*.part"), "game", ""))?;
    let strict = add(&player, &manifest("join", &takes("all.part"), "game", ""))?;
    let file = [player.at("games/a.raw")];
    assert!(matches!(
        make(&player, &[raw.clone(), strict], &file),
        Err(ChainError::Lacks { missing, .. }) if missing == "all.part"
    ));
    spoil(&mut raw, "gives too much");
    assert!(matches!(
        make(&player, &[raw, join], &file),
        Err(ChainError::Unknown { file, .. }) if file == "more.txt"
    ));
    Ok(())
}

#[test]
fn a_stop_ends_the_plugin_and_what_it_started() -> TestResult {
    let player = Player::with(&[("a.quest", b"quest.sfc=cartridge")])?;
    let mut plugin = add(&player, &quests(""))?;
    spoil(&mut plugin, "never ends");
    let alive = || -> std::io::Result<Vec<PathBuf>> {
        let entries = fs::read_dir(player.at("games"))?;
        let paths = entries.map(|entry| Ok(entry?.path()));
        let paths = paths.collect::<std::io::Result<Vec<_>>>()?;
        let is_alive = |path: &PathBuf| path.to_string_lossy().ends_with("-alive");
        Ok(paths.into_iter().filter(is_alive).collect())
    };
    let interrupt = Interrupt::new();
    let started = Instant::now();
    let mut were_two = false;
    let made = run(
        &player,
        &[plugin],
        &[player.at("games/a.quest")],
        &interrupt,
        &mut |_| {
            were_two = alive().is_ok_and(|alive| alive.len() == 2);
            if were_two || started.elapsed() > PATIENCE {
                interrupt.stop();
            }
        },
    );
    assert!(matches!(made, Err(ChainError::Stopped)));
    assert!(were_two, "the plugin and the program that it starts run");
    for path in alive()? {
        fs::remove_file(path)?;
    }
    // Each writes its file every 10 ms.
    thread::sleep(Duration::from_millis(300));
    assert_eq!(alive()?, [] as [PathBuf; 0]);
    Ok(())
}

#[test]
fn what_the_player_gave_stays_with_a_plugin_until_it_is_removed() -> TestResult {
    let player = Player::with(&[("a.quest", b"quest.sfc=cartridge")])?;
    let asks = "[[files]]\nid = \"extra\"\nlabel = \"A file\"\nrequired = true\n";
    let mut plugin = add(&player, &quests(asks))?;
    let asked = plugin.missing().cloned().ok_or("nothing is asked")?;
    let extra = player.put("extra", b"text")?;
    plugin.give(&asked, Some(extra.clone()));
    spoil(&mut plugin, "says why");
    let store = plugins(&player)?;
    store.keep(&plugin)?;

    let newer = quests(asks).replace(r#""1.0""#, r#""2.0""#);
    add(&player, &newer)?;
    let [kept] = store.list()?.try_into().map_err(|_| "not one plugin")?;
    assert_eq!(kept.manifest.version, "2.0");
    assert_eq!(kept.file(&asked), Some(extra.as_path()));
    assert_eq!(
        kept.value(&kept.manifest.options[0]),
        &Value::Text("says why".into())
    );
    fs::remove_file(&extra)?;
    assert_eq!(kept.missing(), Some(&asked), "it is asked for again");

    store.remove(&kept)?;
    assert!(is_empty(&player.at("plugins"))?);
    assert_eq!(
        add(&player, &newer)?.value(&kept.manifest.options[0]),
        &Value::Text("nothing".into())
    );
    Ok(())
}

#[test]
fn an_archive_that_is_no_plugin_adds_nothing() -> TestResult {
    let player = Player::with(&[("a.zip", b"PK")])?;
    let store = plugins(&player)?;
    let refusal = |path: &Path| store.add(path, &Interrupt::new()).err();
    assert!(refusal(&player.at("games/a.zip")).is_some());
    let outside = archive(&player, &quests(""), &[("../../outside", b"")])?;
    assert!(matches!(refusal(&outside), Some(StoreError::Tree(_))));
    let newer = archive(
        &player,
        &quests("").replace("format = 1", "format = 2"),
        &[],
    )?;
    assert!(matches!(refusal(&newer), Some(StoreError::Manifest(_))));
    assert!(is_empty(&player.at("plugins"))?);
    assert!(!player.at("plugins/outside").exists());
    Ok(())
}

#[test]
fn a_plugin_whose_place_was_not_taken_gets_it_back() -> TestResult {
    let player = Player::with(&[])?;
    let plugin = add(&player, &quests(""))?;
    // What a loss of power leaves between the two halves of a replacement.
    let passing = player.at("plugins/.passing-1");
    fs::create_dir(&passing)?;
    fs::rename(&plugin.folder, passing.join("replaced"))?;
    assert_eq!(plugins(&player)?.list()?, [plugin]);
    assert!(!passing.exists());
    Ok(())
}

#[test]
fn additions_keep_their_names_and_replace_neither_each_other_nor_the_files_of_the_player()
-> TestResult {
    let update = n3ds(bathynomos_test_n3ds::UPDATE);
    let add_on = n3ds(bathynomos_test_n3ds::ADD_ON);
    let player = Player::with(&[("one/Quest.cia", &update), ("two/Quest.cia", &add_on)])?;
    player.put("packages/Quest.cia", b"a file of the player")?;
    let games = ["one", "two"].map(|folder| player.game(&format!("games/{folder}")));
    let [one, two] = games;
    let games = [one?, two?];
    let mut packer = player.packer(true, &games);
    packer.spare(&[player.at("packages/Quest.cia")]);
    for game in &games {
        packer.copy(game, &Interrupt::new(), &mut |_, _| {})?;
    }
    let names = ["Quest (2).cia", "Quest (3).cia", "Quest.cia"];
    assert_eq!(player.packages()?, names);
    for (name, bytes) in names
        .iter()
        .zip([&update, &add_on, &b"a file of the player".to_vec()])
    {
        assert!(
            fs::read(player.at("packages").join(name))? == *bytes,
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn the_command_converts_with_a_plugin_in_its_folder() -> TestResult {
    let player = Player::with(&[("a.quest", b"quest.sfc=cartridge")])?;
    let asks = "[[files]]\nid = \"extra\"\nlabel = \"A file\"\nrequired = true\n";
    let plugin = add(&player, &quests(asks))?;
    let extra = player.put("extra", b"text")?;
    let convert = |given: &[String]| {
        Command::new(env!("CARGO_BIN_EXE_bathynomos-prepare"))
            .args(["convert", "--language", "fr", "--output"])
            .arg(player.at("packages"))
            .arg("--plugin")
            .arg(&plugin.folder)
            .args(given.iter().map(|given| format!("--give={given}")))
            .arg(player.at("games/a.quest"))
            .output()
    };
    let given = format!("extra={}", extra.display());
    for (given, complaint) in [
        (vec![], "give it with --give extra=PATH"),
        (
            vec![given.clone(), format!("other={}", extra.display())],
            "no plugin asks for other",
        ),
        (vec!["extra=gone".into()], "gone is not a file"),
    ] {
        let output = convert(&given)?;
        assert!(!output.status.success());
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.contains(complaint), "{said}");
    }
    let output = convert(&[given])?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(player.packages()?, ["Made in fr.bathynomos"]);
    Ok(())
}
