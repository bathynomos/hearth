//! "My devices" and the pages it opens, against a double of what keeps the devices of the home.

use bathynomos_library::ProfileName;
use bathynomos_save::RevisionId;

use super::*;
use crate::home_devices::{
    AddAs, Command, Device, DeviceId, DeviceKind, Digits, Found, FoundId, Friend, Home, News,
    NotAdded, Other, Player, PlayerAnswer, PlaysOn, Report, SaveId, Seen, UnknownPlayer,
};
use crate::state::{
    AddingChoice, AddingStep, DeviceRow, DevicesPlace, DevicesRow, DialogButton, RemovalRow,
    SettingsRow,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

pub(in crate::state) const DECK: DeviceId = DeviceId([1; 32]);
pub(in crate::state) const SERVER: DeviceId = DeviceId([2; 32]);
const FRIEND: DeviceId = DeviceId([3; 32]);
const NEW: DeviceId = DeviceId([4; 32]);
const DIGITS: Digits = Digits([4, 8, 2, 9, 1, 3]);

fn device(id: DeviceId, kind: DeviceKind, name: &str, depends_on: &[DeviceId]) -> Device {
    Device {
        id,
        kind,
        name: name.to_owned(),
        seen: Seen::Now,
        depends_on: depends_on.to_vec(),
    }
}

fn player(number: usize, name: &str) -> Player {
    Player {
        id: profile(number).id,
        name: ProfileName::Chosen(name.to_owned()),
        avatar: String::new(),
    }
}

/// The player of another console, who may be the one of this one.
fn unknown(number: usize, name: &str) -> UnknownPlayer {
    UnknownPlayer {
        player: player(number, name),
        plays_on: PlaysOn::Console("Handheld".to_owned()),
        same_as: vec![player(0, "Alex")],
    }
}

/// A home with a console, the server that it added, and the console of a friend.
pub(in crate::state) fn home() -> Home {
    Home {
        name: "Living room".to_owned(),
        shows_games: true,
        devices: vec![
            device(DECK, DeviceKind::Console, "Handheld", &[]),
            device(SERVER, DeviceKind::Server, "Attic", &[DECK]),
        ],
        friends: vec![Friend {
            id: FRIEND,
            name: "Robin's console".to_owned(),
            seen: Seen::Never,
        }],
        ..Home::default()
    }
}

/// What keeps the devices of a home: it does what it is asked, and finds one other console.
struct Keeper {
    home: Home,
    other: Other,
    /// Whom the consoles do not know once the other one is added.
    players: Vec<UnknownPlayer>,
    asked: Vec<Command>,
}

impl Keeper {
    fn of(home: Home) -> Self {
        Self {
            home,
            other: Other {
                kind: DeviceKind::Console,
                name: "Bedroom".to_owned(),
            },
            players: Vec::new(),
            asked: Vec::new(),
        }
    }

    fn told(&self) -> Report {
        Report::Home(Box::new(self.home.clone()))
    }

    fn answer(&mut self, command: Command) -> Vec<Report> {
        self.asked.push(command.clone());
        match command {
            Command::Rename(name) => self.home.name = name,
            Command::RenameDevice(id, name) => {
                for device in &mut self.home.devices {
                    if device.id == id {
                        device.name.clone_from(&name);
                    }
                }
            }
            Command::ShowGames(shows) => self.home.shows_games = shows,
            Command::Look => {
                return vec![Report::Found(vec![Found {
                    id: FoundId(7),
                    name: self.other.name.clone(),
                }])];
            }
            Command::Meet(_) | Command::MeetAt(_) => {
                return vec![Report::Compare(DIGITS, self.other.clone())];
            }
            Command::Compared(true) => return vec![Report::Agreed(self.other.clone())],
            Command::StopLooking
            | Command::Compared(false)
            | Command::PrepareSave(..)
            | Command::ChooseSave(..)
            | Command::FollowEarlierSaves(..)
            | Command::ReturnToSave(..)
            | Command::DeleteSaveEverywhere { .. }
            | Command::ReadCovers(_)
            | Command::Fetch(..)
            | Command::StopFetching(..)
            | Command::SendGame(..)
            | Command::AnswerProposed { .. }
            | Command::OpenToPlay(_)
            | Command::LookForPartners(_)
            | Command::AnswerPartner(..)
            | Command::LinkNotTaken(_)
            | Command::HoldGames(_) => return Vec::new(),
            Command::Add(kind) => {
                let name = self.other.name.clone();
                match kind {
                    AddAs::Member => {
                        let added = device(NEW, self.other.kind, &name, &[]);
                        self.home.devices.push(added);
                    }
                    AddAs::Friend => self.home.friends.push(Friend {
                        id: NEW,
                        name,
                        seen: Seen::Now,
                    }),
                }
                self.home.players.append(&mut self.players);
                return vec![self.told(), Report::Added(NEW)];
            }
            Command::Remove { device, with } => {
                let goes = |id| id == device || with.contains(&id);
                self.home.devices.retain(|device| !goes(device.id));
            }
            Command::ForgetFriend(id) => self.home.friends.retain(|friend| friend.id != id),
            Command::Decide { device: id, stays } => {
                let home = &mut self.home;
                let decided = home.undecided.extract_if(.., |device| device.id == id);
                home.devices.extend(decided.filter(|_| stays));
            }
            Command::Leave => self.home.devices.clear(),
            Command::Match(id, _) => self.home.players.retain(|unknown| unknown.player.id != id),
        }
        vec![self.told()]
    }
}

impl Console {
    /// On the rows of the network, with the devices that `keeper` keeps.
    fn with_devices(keeper: &Keeper) -> Result<Self, Box<dyn std::error::Error>> {
        let mut console = Self::new(1)?;
        let port = Wired {
            enabled: true,
            link: WiredLink::Unplugged,
        };
        let state = State {
            wifi: None,
            wired: Some(port),
        };
        console.network_event(wireless::Event::State(Some(state)));
        console.input(Input::HomeDevices(keeper.told()));
        console.open_settings();
        console.open_section(Section::Network);
        console.focus_setting(SettingsRow::MyDevices);
        Ok(console)
    }

    /// Tells `keeper` what a press asks of it, and the shell what it answers, until neither has
    /// anything to say.
    fn ask(&mut self, keeper: &mut Keeper, action: Action) {
        let effects = self.press(action);
        self.carry(keeper, effects);
    }

    fn carry(&mut self, keeper: &mut Keeper, effects: Vec<Effect>) {
        let mut asked: std::collections::VecDeque<_> = effects.into();
        while let Some(effect) = asked.pop_front() {
            if let Effect::HomeDevices(command) = effect {
                for report in keeper.answer(command) {
                    asked.extend(self.input(Input::HomeDevices(report)));
                }
            }
        }
        // Past the time when a button is swallowed.
        self.settle();
    }

    fn devices_place(&self) -> Option<DevicesPlace> {
        self.shell.devices_place()
    }

    fn focus_devices_row(&mut self, row: DevicesRow) {
        for _ in 0..self.shell.devices_rows().len() {
            self.press(Action::Up);
        }
        while self.devices_place() != Some(DevicesPlace::List(row)) {
            let before = self.devices_place();
            self.press(Action::Down);
            assert_ne!(self.devices_place(), before, "{row:?} is not in the list");
        }
    }
}

#[test]
fn the_page_shows_once_something_keeps_the_devices() -> TestResult {
    let mut console = Console::new(1)?;
    let port = Wired {
        enabled: true,
        link: WiredLink::Unplugged,
    };
    let state = State {
        wifi: None,
        wired: Some(port),
    };
    console.network_event(wireless::Event::State(Some(state)));
    console.open_settings();
    console.open_section(Section::Network);
    assert!(
        !console
            .shell
            .settings_rows()
            .contains(&SettingsRow::MyDevices)
    );
    let home = Report::Home(Box::default());
    console.input(Input::HomeDevices(home));
    console.focus_setting(SettingsRow::MyDevices);
    console.press(Action::Accept);
    assert_eq!(
        console.shell.devices_rows(),
        [DevicesRow::Add, DevicesRow::Name, DevicesRow::ShowGames],
        "a console alone has nothing to leave"
    );
    Ok(())
}

#[test]
fn a_console_is_added_once_both_players_compared_the_digits() -> TestResult {
    let mut keeper = Keeper::of(Home::default());
    keeper.players = vec![unknown(1, "Sam"), unknown(2, "Kim")];
    let mut console = Console::with_devices(&keeper)?;
    console.press(Action::Accept);
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::List(DevicesRow::Add))
    );

    console.ask(&mut keeper, Action::Accept);
    assert_eq!(keeper.asked, [Command::Look]);
    let found = AddingChoice::Found(FoundId(7));
    assert_eq!(
        console.shell.adding_choices(),
        [found, AddingChoice::Address]
    );
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::Adding(Some(found)))
    );

    console.ask(&mut keeper, Action::Accept);
    let digits = AddingStep::Compare(DIGITS, keeper.other.clone());
    assert_eq!(console.shell.adding_device(), Some(&digits));
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::Adding(Some(AddingChoice::DigitsDiffer))),
        "nobody says without looking that they are the same"
    );
    console.press(Action::Up);
    console.ask(&mut keeper, Action::Accept);
    let kind = AddingStep::AskingKind(keeper.other.clone());
    assert_eq!(console.shell.adding_device(), Some(&kind));

    console.ask(&mut keeper, Action::Accept);
    assert_eq!(
        keeper.asked,
        [
            Command::Look,
            Command::Meet(FoundId(7)),
            Command::Compared(true),
            Command::Add(AddAs::Member),
            Command::StopLooking,
        ]
    );
    let (sam, kim) = (profile(1).id, profile(2).id);
    let alex = PlayerAnswer::SameAs(profile(0).id);
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::Player(sam, alex)),
        "the question about each player comes next"
    );
    console.ask(&mut keeper, Action::Accept);
    assert_eq!(keeper.asked.last(), Some(&Command::Match(sam, alex)));
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::Player(kim, alex))
    );

    // It can be left, and is found again on the page.
    console.press(Action::Back);
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::List(DevicesRow::Player(kim)))
    );
    console.press(Action::Accept);
    console.press(Action::Down);
    console.ask(&mut keeper, Action::Accept);
    let added = Command::Match(kim, PlayerAnswer::Add);
    assert_eq!(keeper.asked.last(), Some(&added));
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::List(DevicesRow::Device(NEW)))
    );
    Ok(())
}

#[test]
fn digits_that_differ_add_nothing() -> TestResult {
    let mut keeper = Keeper::of(Home::default());
    let mut console = Console::with_devices(&keeper)?;
    console.press(Action::Accept);
    for _ in 0..3 {
        console.ask(&mut keeper, Action::Accept);
    }
    let failed = AddingStep::Failed(NotAdded::DigitsDiffer, Some(keeper.other.clone()));
    assert_eq!(console.shell.adding_device(), Some(&failed));
    console.input(Input::HomeDevices(Report::NotAdded(NotAdded::Lost)));
    assert_eq!(console.shell.adding_device(), Some(&failed), "told once");
    assert_eq!(keeper.asked.last(), Some(&Command::Compared(false)));
    assert!(keeper.home.devices.is_empty());

    console.ask(&mut keeper, Action::Accept);
    assert_eq!(console.shell.adding_device(), Some(&AddingStep::Looking));
    console.ask(&mut keeper, Action::Back);
    assert_eq!(keeper.asked.last(), Some(&Command::StopLooking));
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::List(DevicesRow::Add))
    );
    Ok(())
}

#[test]
fn a_console_that_is_not_found_is_met_at_its_address() -> TestResult {
    let mut keeper = Keeper::of(Home::default());
    let mut console = Console::with_devices(&keeper)?;
    console.press(Action::Accept);
    console.ask(&mut keeper, Action::Accept);
    console.input(Input::HomeDevices(Report::Found(Vec::new())));
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::Adding(Some(AddingChoice::Address))),
        "the focus leaves the console that is gone"
    );
    console.settle();
    console.press(Action::Accept);
    assert_eq!(console.text_subject(), Some(TextSubject::DeviceAddress));
    let effects = console.type_text("bedroom.local");
    let asked = Command::MeetAt("bedroom.local".to_owned());
    assert_eq!(effects, [Effect::HomeDevices(asked)]);

    console.input(Input::HomeDevices(Report::NotAdded(NotAdded::NotFound)));
    let failed = AddingStep::Failed(NotAdded::NotFound, None);
    assert_eq!(console.shell.adding_device(), Some(&failed));
    Ok(())
}

#[test]
fn the_console_chosen_from_the_other_end_shows_the_digits() -> TestResult {
    let mut keeper = Keeper::of(Home::default());
    let mut console = Console::with_devices(&keeper)?;
    let met = Report::Compare(DIGITS, keeper.other.clone());
    console.input(Input::HomeDevices(met.clone()));
    assert_eq!(console.shell.adding_device(), None, "the page is not open");

    console.press(Action::Accept);
    console.ask(&mut keeper, Action::Accept);
    console.press(Action::Down);
    console.press(Action::Accept);
    assert_eq!(console.text_subject(), Some(TextSubject::DeviceAddress));
    console.input(Input::HomeDevices(met));
    assert_eq!(console.text_subject(), None, "no address is needed");
    let digits = AddingStep::Compare(DIGITS, keeper.other.clone());
    assert_eq!(console.shell.adding_device(), Some(&digits));

    // Giving up ends what was begun, and looks again.
    let effects = console.press(Action::Back);
    let ends = [Command::StopLooking, Command::Look].map(Effect::HomeDevices);
    assert_eq!(effects, ends);
    Ok(())
}

#[test]
fn an_agreement_that_the_player_gave_up_asks_nothing() -> TestResult {
    let mut keeper = Keeper::of(Home::default());
    let mut console = Console::with_devices(&keeper)?;
    console.press(Action::Accept);
    console.ask(&mut keeper, Action::Accept);
    let agreed = Report::Agreed(keeper.other.clone());
    console.input(Input::HomeDevices(agreed));
    assert_eq!(console.shell.adding_device(), Some(&AddingStep::Looking));
    Ok(())
}

#[test]
fn a_console_with_all_its_profiles_takes_no_other_player() -> TestResult {
    for (profiles, plays_on, can_be_added) in [
        (MAX_PROFILES - 1, PlaysOn::AnotherConsole, true),
        (MAX_PROFILES, PlaysOn::AnotherConsole, false),
        (MAX_PROFILES, PlaysOn::ThisConsole, true),
    ] {
        let console = Console::with_profiles(1, profiles)?;
        let unknown = UnknownPlayer {
            plays_on,
            ..unknown(MAX_PROFILES, "Sam")
        };
        let answers = console.shell.player_answers(&unknown);
        assert_eq!(answers.contains(&PlayerAnswer::Add), can_be_added);
        assert_eq!(answers.last(), Some(&PlayerAnswer::KeepApart));
    }
    Ok(())
}

#[test]
fn sleep_ends_the_search() -> TestResult {
    let mut keeper = Keeper::of(Home::default());
    let mut console = Console::with_devices(&keeper)?;
    console.press(Action::Accept);
    console.ask(&mut keeper, Action::Accept);
    let effects = console.input(Input::GoingToSleep);
    assert!(effects.contains(&Effect::HomeDevices(Command::StopLooking)));
    Ok(())
}

#[test]
fn a_device_is_removed_with_those_it_added_that_do_not_stay() -> TestResult {
    let mut keeper = Keeper::of(home());
    let mut console = Console::with_devices(&keeper)?;
    console.press(Action::Accept);
    console.focus_devices_row(DevicesRow::Device(DECK));
    console.press(Action::Accept);
    console.press(Action::Down);
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::Device(DECK, DeviceRow::Remove))
    );
    console.press(Action::Accept);
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::Removing(DECK, RemovalRow::Stays(SERVER)))
    );
    let stays = |console: &Console| {
        let added = console.shell.added_by(DECK).into_iter();
        added.map(|(_, stays)| stays).collect::<Vec<_>>()
    };
    assert_eq!(
        stays(&console),
        [true],
        "nothing goes unless the player says so"
    );
    console.press(Action::Accept);
    assert_eq!(stays(&console), [false]);

    console.press(Action::Down);
    console.press(Action::Accept);
    assert_eq!(console.network_dialog(), Some(Confirm::RemoveDevice));
    console.press(Action::Accept);
    assert_eq!(console.network_dialog(), None, "Cancel has the focus");
    assert_eq!(keeper.asked, []);
    console.press(Action::Accept);
    console.press(Action::Right);
    console.ask(&mut keeper, Action::Accept);
    let removed = Command::Remove {
        device: DECK,
        with: vec![SERVER],
    };
    assert_eq!(keeper.asked, [removed]);
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::List(DevicesRow::Add))
    );
    Ok(())
}

#[test]
fn a_device_that_a_removed_one_had_added_waits_for_an_answer() -> TestResult {
    let mut keeper = Keeper::of(home());
    let server = keeper.home.devices.remove(1);
    keeper.home.undecided = vec![server];
    let mut console = Console::with_devices(&keeper)?;
    console.press(Action::Accept);
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::List(DevicesRow::Device(SERVER)))
    );
    console.press(Action::Accept);
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::Device(SERVER, DeviceRow::Keep))
    );
    console.ask(&mut keeper, Action::Accept);
    let kept = Command::Decide {
        device: SERVER,
        stays: true,
    };
    assert_eq!(keeper.asked, [kept]);
    assert_eq!(keeper.home.devices.len(), 2);
    Ok(())
}

#[test]
fn the_page_of_a_device_taken_out_elsewhere_closes() -> TestResult {
    let mut keeper = Keeper::of(home());
    let mut console = Console::with_devices(&keeper)?;
    console.press(Action::Accept);
    console.focus_devices_row(DevicesRow::Device(SERVER));
    console.press(Action::Accept);
    console.press(Action::Down);
    console.press(Action::Accept);
    assert_eq!(console.network_dialog(), Some(Confirm::RemoveDevice));

    keeper.home.devices.remove(1);
    console.input(Input::HomeDevices(keeper.told()));
    assert_eq!(console.network_dialog(), None);
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::List(DevicesRow::Add))
    );
    Ok(())
}

#[test]
fn the_focus_goes_to_the_next_device_then_to_the_one_before() -> TestResult {
    let mut keeper = Keeper::of(home());
    let third = device(NEW, DeviceKind::Console, "Study", &[]);
    keeper.home.devices.push(third);
    let mut console = Console::with_devices(&keeper)?;
    console.press(Action::Accept);
    console.focus_devices_row(DevicesRow::Device(SERVER));
    for next in [DevicesRow::Device(NEW), DevicesRow::Add] {
        let Some(DevicesPlace::List(DevicesRow::Device(id))) = console.devices_place() else {
            return Err("no device has the focus".into());
        };
        keeper.home.devices.retain(|device| device.id != id);
        console.input(Input::HomeDevices(keeper.told()));
        assert_eq!(console.devices_place(), Some(DevicesPlace::List(next)));
    }

    console.focus_devices_row(DevicesRow::Leave);
    keeper.home.devices.clear();
    console.input(Input::HomeDevices(keeper.told()));
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::List(DevicesRow::ShowGames))
    );
    Ok(())
}

#[test]
fn a_removal_asks_about_every_device_that_goes_with_it() -> TestResult {
    let mut keeper = Keeper::of(home());
    let behind = device(NEW, DeviceKind::Console, "Study", &[SERVER, DECK]);
    keeper.home.devices.push(behind);
    let console = Console::with_devices(&keeper)?;
    let ids = |id| -> Vec<_> {
        let added = console.shell.added_by(id).into_iter();
        added.map(|(device, _)| device.id).collect()
    };
    assert_eq!(ids(DECK), [SERVER, NEW]);
    assert_eq!(ids(SERVER), [NEW]);
    Ok(())
}

#[test]
fn a_device_and_this_console_are_renamed() -> TestResult {
    let mut keeper = Keeper::of(home());
    let mut console = Console::with_devices(&keeper)?;
    console.press(Action::Accept);
    console.press(Action::Accept);
    console.press(Action::Accept);
    assert_eq!(console.text_subject(), Some(TextSubject::DeviceName));
    let effects = console.type_text(" 2");
    console.carry(&mut keeper, effects);
    console.press(Action::Back);
    console.focus_devices_row(DevicesRow::Name);
    console.press(Action::Accept);
    assert_eq!(console.text_subject(), Some(TextSubject::ConsoleName));
    let effects = console.type_text(" 2");
    console.carry(&mut keeper, effects);
    assert_eq!(
        keeper.asked,
        [
            Command::RenameDevice(DECK, "Handheld 2".to_owned()),
            Command::Rename("Living room 2".to_owned()),
        ]
    );
    assert_eq!(
        console.devices_place(),
        Some(DevicesPlace::List(DevicesRow::Name))
    );
    Ok(())
}

#[test]
fn a_console_leaves_its_home_once_confirmed() -> TestResult {
    let mut keeper = Keeper::of(home());
    let mut console = Console::with_devices(&keeper)?;
    console.press(Action::Accept);
    console.focus_devices_row(DevicesRow::ShowGames);
    console.ask(&mut keeper, Action::Accept);
    console.press(Action::Down);
    console.press(Action::Accept);
    assert_eq!(console.network_dialog(), Some(Confirm::LeaveDevices));
    console.press(Action::Right);
    console.ask(&mut keeper, Action::Accept);
    assert_eq!(keeper.asked, [Command::ShowGames(false), Command::Leave]);
    assert!(!console.shell.devices_rows().contains(&DevicesRow::Leave));
    Ok(())
}

#[test]
fn a_change_made_elsewhere_is_told_for_each_device() -> TestResult {
    let mut console = Console::new(1)?;
    let news = [
        News::DeviceAdded(DECK, "Handheld".to_owned()),
        News::DeviceAdded(SERVER, "Attic".to_owned()),
        News::TakenOut("Handheld".to_owned()),
    ];
    for one in news.clone() {
        console.input(Input::HomeDevices(Report::News(one)));
    }
    let [added, other, taken_out] = news.map(NoticeKind::HomeDevices);
    assert_eq!(
        console.notice_kinds(),
        [
            (&taken_out, Subject::HomeDevices),
            (&other, Subject::HomeDevice(SERVER)),
            (&added, Subject::HomeDevice(DECK)),
        ]
    );
    Ok(())
}

#[test]
fn a_save_is_deleted_here_or_everywhere() -> TestResult {
    for (moves, everywhere) in [(1, false), (2, true)] {
        let mut console = Console::new(1)?;
        console.input(Input::HomeDevices(Report::Home(Box::new(home()))));
        let kept = Save {
            arrived: BTreeSet::from([RevisionId::from_bytes([7; 16])]),
            ..save(0, 9, Some("Advance"))?
        };
        console.open_storage(std::slice::from_ref(&kept));
        console.press(Action::Right);
        console.focus_setting(SettingsRow::KeptSaves);
        console.press(Action::Accept);
        console.press(Action::Accept);
        assert!(console.shell.asked_save_is_shared());
        console.presses(Action::Down, moves);
        let Save { profile, game, .. } = kept.clone();
        let deletes = if everywhere {
            Effect::HomeDevices(Command::DeleteSaveEverywhere {
                player: profile,
                game,
                known: BTreeSet::from([SaveId([7; 16])]),
            })
        } else {
            Effect::Storage(StorageCommand::DeleteSave { profile, game })
        };
        assert_eq!(console.press(Action::Accept), [deletes]);
        assert!(console.shell.kept_saves().is_empty());

        if everywhere {
            // What was measured before the deletion still counts the save.
            console.measured(std::slice::from_ref(&kept), STORAGE_RESERVE);
            assert!(console.shell.kept_saves().is_empty());
            let failed = Report::DeletedEverywhere(false);
            let effects = console.input(Input::HomeDevices(failed));
            assert!(effects.contains(&Effect::Storage(StorageCommand::Measure)));
            let notices = console.shell.notices().iter();
            let kinds: Vec<_> = notices.map(|notice| &notice.kind).collect();
            assert_eq!(kinds, [&NoticeKind::SaveNotDeleted]);
            console.measured(std::slice::from_ref(&kept), STORAGE_RESERVE);
            assert_eq!(console.shell.kept_saves(), [kept]);
        }
    }
    Ok(())
}

#[test]
fn a_save_of_a_console_alone_is_deleted_here() -> TestResult {
    let mut console = Console::new(1)?;
    console.input(Input::HomeDevices(Report::Home(Box::default())));
    console.open_storage(&[save(0, 9, Some("Advance"))?]);
    console.press(Action::Right);
    console.focus_setting(SettingsRow::KeptSaves);
    console.press(Action::Accept);
    console.press(Action::Accept);
    assert_eq!(
        Confirm::DeleteSave { shared: false }.buttons(),
        [DialogButton::Cancel, DialogButton::Confirm]
    );
    assert!(!console.shell.asked_save_is_shared());
    Ok(())
}

#[test]
fn the_carried_saves_are_told_as_one_size() -> TestResult {
    let mut console = Console::new(1)?;
    console.open_storage(&[]);
    let other = console.shell.storage_other();
    let shows = |console: &Console| {
        let rows = console.shell.settings_rows();
        rows.contains(&SettingsRow::CarriedSaves)
    };
    assert!(!shows(&console));
    let effects = console.input(Input::HomeDevices(Report::Carried(1_000_000)));
    assert_eq!(effects, [Effect::Storage(StorageCommand::Measure)]);
    assert!(shows(&console));
    console.measured(&[], STORAGE_RESERVE);
    assert_eq!(console.shell.storage_other(), other - 1_000_000);
    Ok(())
}
