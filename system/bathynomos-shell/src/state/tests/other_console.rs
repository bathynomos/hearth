//! The stage that prepares another console.

use bathynomos_card::machines::MACHINES;
use bathynomos_card::release::{Release, Source};
use bathynomos_card::write::Request;

use super::*;
use crate::cards::{self, Command, LookId, Places};
use crate::drives::RemovableDisk;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const MOUNT: &str = "/run/media/release";
const GB: u64 = 1_000_000_000;

fn disk(name: &str, size: u64) -> Disk {
    Disk {
        size,
        ..games_disk(name)
    }
}

fn card(name: &str, size: u64) -> RemovableDisk {
    RemovableDisk {
        disk: disk(name, size),
        mounts: Vec::new(),
    }
}

fn release_drive() -> RemovableDisk {
    RemovableDisk {
        mounts: vec![MOUNT.into()],
        ..card("release", 64 * GB)
    }
}

/// A release of `machines`, or of all of them.
fn found(source: Source, machines: Option<&[&'static str]>) -> cards::Found {
    let all = MACHINES.iter().map(|machine| machine.id);
    cards::Found {
        source,
        release: Release {
            version: "0.4.0".into(),
            machines: machines.map_or_else(|| all.collect(), <[_]>::to_vec),
            brings_hekate: false,
        },
    }
}

impl Console {
    fn at_other_console_row(connected: bool) -> Result<Self, InvalidGameId> {
        let mut console = Self::new(3)?;
        console.shell.preferences.look_for_updates = false;
        console.cable(connected);
        console.open_settings();
        console.open_section(Section::System);
        console.focus_setting(SettingsRow::OtherConsole);
        Ok(console)
    }

    fn card(&mut self, report: cards::Report) -> Vec<Effect> {
        self.input(Input::Card(report))
    }

    fn removable(&mut self, removable: Vec<RemovableDisk>) -> Vec<Effect> {
        self.input(Input::GamesDrives(GamesDrives {
            disks: removable.iter().map(|card| card.disk.clone()).collect(),
            removable,
            ..GamesDrives::default()
        }))
    }

    /// The look that `effects` ask for, and nothing else.
    fn looked(effects: &[Effect]) -> Result<(LookId, Places), String> {
        match effects {
            [Effect::Card(Command::Look(look, places))] => Ok((*look, places.clone())),
            others => Err(format!("no look alone: {others:?}")),
        }
    }

    /// Opens the stage, up to its consoles.
    fn show_consoles(&mut self, release: cards::Found) -> Result<(), String> {
        let (look, _) = Self::looked(&self.press(Action::Accept))?;
        self.card(cards::Report::Looked(look, Some(release)));
        self.wait(SPINNER_MINIMUM_MS);
        assert_eq!(self.preparing(), Some(OtherConsoleStep::Consoles));
        Ok(())
    }

    /// Asks to erase the first card for the PC, which the first row prepares.
    fn write_card(&mut self) -> Result<(Disk, Request), String> {
        self.show_consoles(found(Source::Online, None))?;
        self.removable(vec![card("sdb", 64 * GB)]);
        self.press(Action::Accept);
        assert_eq!(self.press(Action::Accept), []);
        assert_eq!(self.shell.settings_dialog(), Some(Confirm::PrepareCard));
        assert_eq!(self.shell.asked_card(), Some(&disk("sdb", 64 * GB)));
        self.press(Action::Right);
        match &*self.press(Action::Accept) {
            [Effect::Card(Command::Write(disk, request))] => Ok((disk.clone(), request.clone())),
            others => Err(format!("nothing is written: {others:?}")),
        }
    }

    fn preparing(&self) -> Option<OtherConsoleStep> {
        self.shell.other_console_step()
    }
}

fn names(rows: &[ConsoleRow]) -> Vec<&'static str> {
    rows.iter()
        .map(|row| match row {
            ConsoleRow::Maker(maker) => *maker,
            ConsoleRow::Console(machine) => machine.id,
        })
        .collect()
}

#[test]
fn the_consoles_show_under_their_maker() -> TestResult {
    let mut console = Console::at_other_console_row(true)?;
    let some = ["pc", "rg35xx-h", "rg35xx-h-rev6", "rg40xx-v"];
    console.show_consoles(found(Source::Online, Some(&some)))?;
    assert_eq!(names(&console.shell.console_rows()), ["pc", "Anbernic"]);
    assert_eq!(
        console.shell.models_of("Anbernic"),
        2,
        "one has two screens"
    );
    console.press(Action::Down);
    console.press(Action::Accept);
    assert!(console.shell.is_unfolded("Anbernic"));
    assert_eq!(
        names(&console.shell.console_rows()),
        ["pc", "Anbernic", "rg35xx-h", "rg35xx-h-rev6", "rg40xx-v"]
    );
    assert_eq!(console.shell.other_console_focus(), Some(1));
    console.press(Action::Accept);
    assert_eq!(names(&console.shell.console_rows()), ["pc", "Anbernic"]);

    let mut console = Console::at_other_console_row(true)?;
    let one = ["rg35xx-h", "rg35xx-h-rev6"];
    console.show_consoles(found(Source::Online, Some(&one)))?;
    assert_eq!(
        names(&console.shell.console_rows()),
        one,
        "a maker of a single model has nothing to unfold"
    );
    Ok(())
}

#[test]
fn a_card_is_written_while_the_player_does_something_else() -> TestResult {
    let mut console = Console::at_other_console_row(true)?;
    let (written, request) = console.write_card()?;
    assert_eq!(written, disk("sdb", 64 * GB));
    let expected = Request {
        source: Source::Online,
        version: "0.4.0".into(),
        machine: "pc".into(),
    };
    assert_eq!(request, expected);
    let pc = &MACHINES[0];
    assert_eq!(console.preparing(), Some(OtherConsoleStep::Writing(pc, 0)));
    console.card(cards::Report::Progress(40));
    assert_eq!(console.preparing(), Some(OtherConsoleStep::Writing(pc, 40)));
    assert!(console.shell.writing(), "the console stays on");

    console.press(Action::Back);
    assert_eq!(
        console.shell.settings_row(),
        Some(SettingsRow::OtherConsole)
    );
    console.card(cards::Report::Written);
    let notices = console.shell.notices();
    assert!(
        notices
            .iter()
            .any(|notice| notice.kind == NoticeKind::CardReady)
    );
    assert!(!console.shell.writing());
    console.press(Action::Accept);
    assert_eq!(
        console.preparing(),
        Some(OtherConsoleStep::Ready(pc)),
        "what to do with it"
    );
    console.press(Action::Back);
    Console::looked(&console.press(Action::Accept))?;
    Ok(())
}

#[test]
fn an_end_that_was_seen_does_not_come_back() -> TestResult {
    let mut console = Console::at_other_console_row(true)?;
    console.write_card()?;
    console.card(cards::Report::NotWritten { untouched: false });
    assert_eq!(
        console.preparing(),
        Some(OtherConsoleStep::Failed(&MACHINES[0]))
    );
    assert!(console.shell.notices().is_empty(), "the stage tells it");
    console.press(Action::Guide);
    console.press(Action::Down);
    console.settle();
    console.press(Action::Accept);
    assert_eq!(*console.screen(), Screen::SETTINGS);
    console.open_section(Section::System);
    console.focus_setting(SettingsRow::OtherConsole);
    Console::looked(&console.press(Action::Accept))?;
    assert_eq!(console.preparing(), Some(OtherConsoleStep::Searching));
    Ok(())
}

#[test]
fn a_shell_that_starts_again_shows_the_card_being_written() -> TestResult {
    let mut console = Console::at_other_console_row(true)?;
    console.card(cards::Report::UnderWay(Request {
        source: Source::Online,
        version: "0.4.0".into(),
        machine: "rg35xx-h".into(),
    }));
    assert!(console.shell.writing());
    assert_eq!(console.press(Action::Accept), []);
    let step = console.preparing();
    assert!(
        matches!(step, Some(OtherConsoleStep::Writing(machine, 0)) if machine.id == "rg35xx-h")
    );
    Ok(())
}

#[test]
fn a_card_that_goes_is_no_longer_asked_for() -> TestResult {
    let mut console = Console::at_other_console_row(true)?;
    console.show_consoles(found(Source::Online, None))?;
    console.press(Action::Accept);
    console.removable(vec![card("sdb", GB), card("sdc", 64 * GB)]);
    assert_eq!(console.shell.cards().len(), 2);
    console.press(Action::Accept);
    assert_eq!(
        console.shell.settings_dialog(),
        None,
        "the first one is too small"
    );
    console.press(Action::Down);
    console.press(Action::Accept);
    assert_eq!(console.shell.settings_dialog(), Some(Confirm::PrepareCard));
    console.removable(vec![card("sdb", GB)]);
    assert_eq!(console.shell.settings_dialog(), None);
    assert_eq!(console.shell.asked_card(), None);

    let another = vec![card("sda", 64 * GB), card("sdb", GB)];
    console.removable(another);
    assert_eq!(
        console.shell.other_console_focus(),
        Some(1),
        "a card that comes does not take the place of the focused one"
    );
    Ok(())
}

#[test]
fn the_drive_that_holds_the_release_is_never_erased() -> TestResult {
    let mut console = Console::at_other_console_row(false)?;
    assert_eq!(console.press(Action::Accept), []);
    assert_eq!(console.preparing(), Some(OtherConsoleStep::NoRelease));
    assert_eq!(console.shell.other_console_focus(), None);

    let (look, places) = Console::looked(&console.removable(vec![release_drive()]))?;
    let expected = Places {
        mounts: vec![MOUNT.into()],
        online: false,
    };
    assert_eq!(places, expected);
    let source = Source::Directory(MOUNT.into());
    console.card(cards::Report::Looked(look, Some(found(source, None))));
    console.wait(SPINNER_MINIMUM_MS);
    console.press(Action::Accept);
    assert!(matches!(
        console.preparing(),
        Some(OtherConsoleStep::Cards(_))
    ));
    assert_eq!(console.shell.cards(), Vec::<&Disk>::new());
    console.removable(vec![release_drive(), card("sdb", 64 * GB)]);
    assert_eq!(console.shell.cards(), [&disk("sdb", 64 * GB)]);

    assert_eq!(console.removable(vec![card("sdb", 64 * GB)]), []);
    assert_eq!(
        console.preparing(),
        Some(OtherConsoleStep::NoRelease),
        "the release went with its drive"
    );
    Ok(())
}

#[test]
fn a_switch_waits_for_hekate() -> TestResult {
    let mut console = Console::at_other_console_row(false)?;
    console.press(Action::Accept);
    let cards = || vec![release_drive(), card("sdb", 64 * GB)];
    let (look, _) = Console::looked(&console.removable(cards()))?;
    let source = Source::Directory(MOUNT.into());
    let mut release = found(source, Some(&["switch"]));
    console.card(cards::Report::Looked(look, Some(release.clone())));
    console.wait(SPINNER_MINIMUM_MS);
    console.press(Action::Accept);
    assert!(console.shell.lacks_hekate());
    assert_eq!(console.shell.cards(), Vec::<&Disk>::new());

    console.cable(true);
    assert!(!console.shell.lacks_hekate(), "it can be downloaded");
    console.wait(ACCEPT_SWALLOW_MS);
    console.press(Action::Accept);
    assert_eq!(console.shell.settings_dialog(), Some(Confirm::PrepareCard));
    console.cable(false);
    assert_eq!(console.shell.settings_dialog(), None);

    console.press(Action::Back);
    console.press(Action::Back);
    console.wait(ACCEPT_SWALLOW_MS);
    release.release.brings_hekate = true;
    let (look, _) = Console::looked(&console.press(Action::Accept))?;
    console.card(cards::Report::Looked(look, Some(release)));
    console.wait(SPINNER_MINIMUM_MS);
    console.press(Action::Accept);
    assert_eq!(console.shell.cards(), [&disk("sdb", 64 * GB)]);
    Ok(())
}

#[test]
fn an_answer_to_an_earlier_look_is_left() -> TestResult {
    let mut console = Console::at_other_console_row(true)?;
    let (first, _) = Console::looked(&console.press(Action::Accept))?;
    let (second, _) = Console::looked(&console.removable(vec![release_drive()]))?;
    assert_ne!(first, second);
    console.card(cards::Report::Looked(first, None));
    console.wait(SPINNER_MINIMUM_MS);
    assert_eq!(console.preparing(), Some(OtherConsoleStep::Searching));
    Ok(())
}
