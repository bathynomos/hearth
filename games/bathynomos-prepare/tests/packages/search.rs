//! What the tool finds where the player points.

use std::path::Path;
use std::{fs, io};

use bathynomos_prepare::{Found, FoundGame, Interrupt, search};

use crate::player::discs::zip;
use crate::player::programs::program;
use crate::player::{PNG, Player, TestResult, chd, find};

fn titles(games: &[FoundGame]) -> Vec<&str> {
    games.iter().map(FoundGame::title).collect()
}

fn refused(found: &Found) -> Vec<&str> {
    let names = found.refused.iter();
    names.map(|refused| refused.file.file.as_str()).collect()
}

#[test]
fn a_file_is_found_among_others_of_its_name_and_size() -> TestResult {
    let player = Player::with(&[
        ("Quest.gba", b"one"),
        ("a.zip", &zip(&[("Quest.gba", b"two")])?),
        ("b.zip", &zip(&[("Quest.gba", b"six")])?),
    ])?;
    for name in ["Quest.gba", "a.zip", "b.zip"] {
        let game = player.game(&format!("games/{name}"))?;
        assert!(game.path().ends_with(name));
    }
    assert_eq!(find(&player.at("games"))?.games.len(), 3);
    Ok(())
}

#[test]
fn any_disc_of_a_set_leads_to_the_set() -> TestResult {
    let player = Player::with(&[
        ("Epic (Disc 1).chd", &chd(1)),
        ("Epic (Disc 2).chd", &chd(2)),
    ])?;
    for number in [1, 2] {
        let game = player.game(&format!("games/Epic (Disc {number}).chd"))?;
        assert_eq!(game.title(), "Epic");
    }
    Ok(())
}

#[test]
fn the_folder_of_a_windows_game_is_the_game_with_the_cover_beside_it() -> TestResult {
    let player = Player::with(&[
        ("Quest/Quest.exe", &program(300)),
        ("Quest/levels.pak", b"levels"),
        ("Quest.png", PNG),
    ])?;
    for path in ["games/Quest", "games/Quest/../Quest/."] {
        let found = find(&player.at(path))?;
        assert_eq!(titles(&found.games), ["Quest"]);
        assert!(found.games[0].has_cover());
        assert_eq!(found.within, []);
    }
    Ok(())
}

/// A folder of downloads with a program in it looks like a game.
#[test]
fn the_games_within_a_game_are_told() -> TestResult {
    let player = Player::with(&[
        ("tool.exe", &program(300)),
        ("Star/Star.exe", &program(300)),
        ("Moon/Moon.exe", &program(300)),
        ("holiday.jpg", b"the player's"),
    ])?;
    let found = find(&player.at("games"))?;
    assert_eq!(titles(&found.games), ["games"]);
    assert!(found.is_one_game);
    assert_eq!(titles(&found.within), ["Moon", "Star"]);
    Ok(())
}

#[test]
fn an_archive_that_cannot_be_read_is_told() -> TestResult {
    let player = Player::with(&[("a.zip", b"no archive"), ("Quest.gba", b"cartridge")])?;
    let found = find(&player.at("games"))?;
    assert_eq!(titles(&found.games), ["Quest"]);
    assert_eq!(refused(&found), ["a.zip"]);
    Ok(())
}

#[test]
fn a_folder_with_a_console_game_beside_a_program_is_not_one_game() -> TestResult {
    let player = Player::with(&[
        ("Quest.exe", &program(300)),
        ("extra/bonus.gba", b"cartridge"),
    ])?;
    let found = find(&player.at("games"))?;
    assert_eq!(titles(&found.games), ["bonus"]);
    assert!(!found.is_one_game);
    Ok(())
}

#[test]
fn files_for_plugins_are_told_but_not_those_of_a_game() -> TestResult {
    let player = Player::with(&[
        ("Quest.gba", b"cartridge"),
        ("Star.old", b"an old archive"),
        ("notes.txt", b"the player's"),
    ])?;
    let listed = |path: &str| {
        let found = search(
            &player.at(path),
            &["old", "gba"],
            Path::new("none"),
            &Interrupt::new(),
        )?;
        Ok::<_, io::Error>(found.unwrap_or_default().listed)
    };
    let star = vec![fs::canonicalize(player.at("games/Star.old"))?];
    assert_eq!(listed("games")?, star);
    assert_eq!(listed("games/Star.old")?, star);
    assert!(listed("games/Quest.gba")?.is_empty());
    Ok(())
}
