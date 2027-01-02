//! The games that players on two consoles play together.

use std::os::unix::net::UnixStream;

use bathynomos_games::{GameLink, LinkState};
use bathynomos_library::ProfileName;

use super::my_devices::{DECK, home};
use super::*;
use crate::home_devices::{Command, LinkEnd, Named, NotLinked, OpenGame, Partner, Report};
use crate::state::notices::FAILURE_MS;
use crate::state::{Invitation, InvitationStage};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const PROTOCOL: &str = "sameboy-link";
const ASKED: InvitationStage = InvitationStage::Asked { accepts: true };

fn robin() -> Named {
    Named {
        name: ProfileName::Chosen("Robin".to_owned()),
        avatar: String::new(),
    }
}

fn partner(seeks: bool, agrees: bool) -> Partner {
    Partner {
        device: DECK,
        console: "Handheld".to_owned(),
        game: OpenGame {
            protocol: PROTOCOL.to_owned(),
            title: "Their game".to_owned(),
            player: robin(),
            seeks,
        },
        agrees,
    }
}

fn answer(plays: bool) -> Effect {
    Effect::HomeDevices(Command::AnswerPartner(DECK, plays))
}

impl Console {
    /// In a game that can be linked, on a console that knows another one.
    fn in_linkable_game() -> Result<Self, InvalidGameId> {
        let mut console = Self::new(20)?;
        console.play(3, UNIT);
        console.input(Input::HomeDevices(Report::Home(Box::new(home()))));
        console.link_is(LinkState::Alone);
        Ok(console)
    }

    fn link_is(&mut self, state: LinkState) -> Vec<Effect> {
        self.input(Input::GameLink(GameLink {
            protocol: PROTOCOL.to_owned(),
            state,
        }))
    }

    fn partners_are(&mut self, partners: &[Partner]) -> Vec<Effect> {
        self.input(Input::HomeDevices(Report::Partners(partners.to_vec())))
    }

    fn stage(&self) -> Option<InvitationStage> {
        self.shell.invitation().map(|invitation| invitation.stage)
    }

    fn offers_to_play(&self) -> bool {
        let entries = self.shell.menu_entries();
        entries.contains(&MenuEntry::PlayTogether)
    }

    /// Presses A, once it is no longer taken as meant for the game.
    fn accept(&mut self) -> Vec<Effect> {
        self.wait(ACCEPT_SWALLOW_MS);
        self.press(Action::Accept)
    }

    /// The other player agreed too, and the games are linked.
    fn is_linked(&mut self) -> Result<Vec<Effect>, std::io::Error> {
        let (end, _) = UnixStream::pair()?;
        let end = LinkEnd::new(end.into(), 0);
        let effects = self.input(Input::HomeDevices(Report::PlaysWith(DECK, end)));
        self.link_is(LinkState::Linked);
        Ok(effects)
    }

    fn plays_alone(&mut self, why: NotLinked) {
        self.input(Input::HomeDevices(Report::PlaysAlone(DECK, why)));
    }

    fn told_together(&self) -> Vec<NoticeKind> {
        let about =
            |notice: &&Notice| matches!(notice.subject, Subject::Together | Subject::Partner);
        let notices = self.shell.notices().iter().filter(about);
        notices.map(|notice| notice.kind.clone()).collect()
    }
}

#[test]
fn two_games_that_look_for_each_other_ask_their_players() -> TestResult {
    let mut console = Console::in_linkable_game()?;
    console.partners_are(&[partner(true, false)]);
    assert_eq!(console.stage(), None, "the game here looks for nobody");

    let effects = console.link_is(LinkState::Seeking);
    let pauses = Effect::PauseGame;
    assert!(effects.contains(&pauses), "{effects:?}");
    assert_eq!(console.stage(), Some(ASKED));

    assert!(console.accept().contains(&answer(true)));
    assert_eq!(console.stage(), Some(InvitationStage::Waits));

    let effects = console.is_linked()?;
    let links = |effect: &Effect| matches!(effect, Effect::LinkGame(end) if end.number == 0);
    assert!(effects.iter().any(links), "{effects:?}");
    assert_eq!(console.stage(), None);
    assert_eq!(console.screen(), &Screen::Playing);
    Ok(())
}

#[test]
fn a_press_meant_for_the_game_accepts_nothing() -> TestResult {
    let mut console = Console::in_linkable_game()?;
    console.link_is(LinkState::Seeking);
    let at = console.now;
    console.partners_are(&[partner(true, false)]);
    assert_eq!(console.stage(), Some(ASKED));
    console.shell.handle(at, Input::Pressed(Action::Accept));
    assert_eq!(console.stage(), Some(ASKED));
    Ok(())
}

#[test]
fn a_player_who_says_no_is_not_asked_again_at_once() -> TestResult {
    for action in [Action::Back, Action::Guide] {
        let mut console = Console::in_linkable_game()?;
        console.partners_are(&[partner(false, true)]);
        assert_eq!(console.stage(), Some(ASKED));
        let effects = console.press(action);
        assert!(effects.contains(&answer(false)), "{action:?}: {effects:?}");
        assert_eq!(console.stage(), None, "{action:?}");
    }
    let mut console = Console::in_linkable_game()?;
    console.partners_are(&[partner(false, true)]);
    console.press(Action::Left);
    assert!(console.accept().contains(&answer(false)));
    assert_eq!(console.stage(), None);
    assert_eq!(console.screen(), &Screen::Playing);
    Ok(())
}

#[test]
fn the_question_goes_with_the_one_who_asked() -> TestResult {
    let mut console = Console::in_linkable_game()?;
    console.partners_are(&[partner(false, true)]);
    assert_eq!(console.stage(), Some(ASKED));
    console.partners_are(&[partner(false, false)]);
    assert_eq!(console.stage(), None);
    Ok(())
}

#[test]
fn the_question_waits_for_the_game_to_be_alone_in_front() -> TestResult {
    let mut console = Console::in_linkable_game()?;
    console.press(Action::Quick);
    console.partners_are(&[partner(false, true)]);
    assert_eq!(console.stage(), None);
    console.press(Action::Quick);
    assert_eq!(console.stage(), Some(ASKED));
    Ok(())
}

#[test]
fn a_player_is_chosen_from_quick_access() -> TestResult {
    let mut console = Console::in_linkable_game()?;
    console.press(Action::Quick);
    let effects = console.choose(MenuEntry::PlayTogether);
    let looks = |looks| Effect::HomeDevices(Command::LookForPartners(looks));
    assert!(effects.contains(&looks(true)), "{effects:?}");
    assert_eq!(console.shell.partner_list(), Some(0));
    console.accept();
    assert_eq!(console.stage(), None, "nobody is there");

    console.partners_are(&[partner(false, false)]);
    let effects = console.accept();
    assert!(effects.contains(&answer(true)), "{effects:?}");
    assert!(effects.contains(&looks(false)), "{effects:?}");
    assert_eq!(
        console.shell.invitation(),
        Some(&Invitation {
            partner: partner(false, false),
            stage: InvitationStage::Waits
        })
    );
    assert_eq!(console.screen(), &Screen::Playing);
    Ok(())
}

#[test]
fn a_player_who_does_not_play_is_told_of() -> TestResult {
    for why in [NotLinked::Declined, NotLinked::Failed] {
        let mut console = Console::in_linkable_game()?;
        console.partners_are(&[partner(false, true)]);
        console.accept();
        console.plays_alone(why);
        assert_eq!(console.stage(), None);
        assert_eq!(
            console.told_together(),
            [NoticeKind::NotLinked(robin(), why)]
        );
        console.wait(FAILURE_MS);
        assert_eq!(console.told_together(), []);
    }
    Ok(())
}

#[test]
fn a_player_who_gives_up_as_the_games_are_linked_is_told_of() -> TestResult {
    let mut console = Console::in_linkable_game()?;
    console.partners_are(&[partner(false, true)]);
    console.accept();
    console.is_linked()?;
    console.link_is(LinkState::Alone);
    assert_eq!(console.told_together(), []);
    console.plays_alone(NotLinked::Declined);
    let declined = NoticeKind::NotLinked(robin(), NotLinked::Declined);
    assert_eq!(console.told_together(), [declined]);
    Ok(())
}

#[test]
fn a_link_that_the_game_did_not_take_is_told_to_both() -> TestResult {
    let mut console = Console::in_linkable_game()?;
    console.partners_are(&[partner(false, true)]);
    console.accept();
    let (end, _) = UnixStream::pair()?;
    let end = LinkEnd::new(end.into(), 0);
    console.input(Input::HomeDevices(Report::PlaysWith(DECK, end)));
    let effects = console.input(Input::GameNotLinked);
    let told = Effect::HomeDevices(Command::LinkNotTaken(DECK));
    assert!(effects.contains(&told), "{effects:?}");
    let failed = NoticeKind::NotLinked(robin(), NotLinked::Failed);
    assert_eq!(console.told_together(), [failed]);
    console.press(Action::Quick);
    assert!(console.offers_to_play());
    Ok(())
}

#[test]
fn nobody_asks_while_the_games_are_being_linked() -> TestResult {
    let mut console = Console::in_linkable_game()?;
    console.partners_are(&[partner(false, true)]);
    console.accept();
    let (end, _) = UnixStream::pair()?;
    let end = LinkEnd::new(end.into(), 0);
    console.input(Input::HomeDevices(Report::PlaysWith(DECK, end)));
    assert_eq!(console.stage(), None);
    console.link_is(LinkState::Linked);
    assert_eq!(console.stage(), None);
    console.link_is(LinkState::Alone);
    assert_eq!(console.stage(), Some(ASKED));
    Ok(())
}

#[test]
fn a_game_held_by_the_other_one_says_why_as_long_as_it_is() -> TestResult {
    let mut console = Console::in_linkable_game()?;
    console.partners_are(&[partner(false, true)]);
    console.accept();
    console.is_linked()?;
    console.link_is(LinkState::Held);
    let paused = [NoticeKind::PartnerPaused(robin())];
    assert_eq!(console.told_together(), paused);
    console.wait(60_000);
    assert_eq!(console.told_together(), paused);
    console.link_is(LinkState::Linked);
    assert_eq!(console.told_together(), []);
    Ok(())
}

#[test]
fn quick_access_offers_to_play_only_where_someone_could() -> TestResult {
    let mut alone = Console::new(20)?;
    alone.play(3, UNIT);
    alone.link_is(LinkState::Alone);
    alone.press(Action::Quick);
    assert!(!alone.offers_to_play(), "it knows no other console");

    let mut console = Console::in_linkable_game()?;
    console.press(Action::Quick);
    assert!(console.offers_to_play());
    console.link_is(LinkState::Linked);
    assert!(!console.offers_to_play(), "it is linked");
    let effects = console.choose(MenuEntry::StopPlayingTogether);
    assert!(effects.contains(&Effect::UnlinkGame), "{effects:?}");
    assert_eq!(console.screen(), &Screen::Playing);
    console.link_is(LinkState::Alone);
    console.press(Action::Quick);
    assert!(console.offers_to_play());
    Ok(())
}

#[test]
fn the_other_consoles_know_of_the_open_game_while_it_lasts() -> TestResult {
    let mut console = Console::new(20)?;
    console.play(3, UNIT);
    let effects = console.link_is(LinkState::Seeking);
    let told = effects.iter().find_map(|effect| match effect {
        Effect::HomeDevices(Command::OpenToPlay(game)) => game.as_ref(),
        _ => None,
    });
    let told = told.ok_or("nothing is told")?;
    assert_eq!((told.protocol.as_str(), told.seeks), (PROTOCOL, true));
    let effects = console.end(Exit::Normal);
    let closed = Effect::HomeDevices(Command::OpenToPlay(None));
    assert!(effects.contains(&closed), "{effects:?}");
    Ok(())
}
