//! What two consoles say to each other, in the orders that a network gives it.

use std::cell::{Cell, RefCell};

use super::super::sent;
use super::super::tests::{Console, TestResult, open_game};
use super::*;

/// What another console says of a game that seeks, and of the yes of its player.
fn stance(console: &Console, seeks: bool, yes: Option<Yes>) -> Stance {
    Stance {
        game: Some(open_game(console, "cable", seeks).into()),
        yes,
        no: None,
        asks: false,
    }
}

fn yes(is_answer: bool) -> TestResult<Yes> {
    let number = YesNumber::new()?;
    Ok(Yes { number, is_answer })
}

/// A friend, and a console whose key is the higher, which waits for the link of that friend.
fn friend_and_console() -> TestResult<(Console, Console)> {
    let (one, other) = (Console::new("Salon")?, Console::new("Friend")?);
    let is_first = one.library.home_key()? < other.library.home_key()?;
    Ok(if is_first { (one, other) } else { (other, one) })
}

/// The last report of who there is to play with, and of a player who does not.
#[derive(Default)]
struct Played {
    partners: RefCell<Vec<Partner>>,
    alone: Cell<Option<NotLinked>>,
}

impl Played {
    fn note(&self, report: Report) {
        match report {
            Report::Partners(partners) => drop(self.partners.replace(partners)),
            Report::PlaysAlone(_, why) => self.alone.set(Some(why)),
            _ => {}
        }
    }

    fn is_asked(&self) -> bool {
        let partners = self.partners.borrow();
        partners.iter().any(|one| one.agrees || one.game.seeks)
    }
}

#[test]
fn a_yes_heard_after_its_link_asks_nothing() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let played = Played::default();
    let mut keeper = salon.keeper_without_program(|report| played.note(report));
    let theirs = yes(true)?;
    keeper.open_to_play(Some(open_game(&salon, "cable", true)));
    keeper.hear_stance(from, stance(&friend, true, None));
    keeper.answer_partner(device_id(&from), true);
    let agreed = keeper.together.agreed.as_ref().ok_or("no yes")?;
    let agreement = Agreement {
        from: theirs.number,
        to: agreed.yes.number,
    };
    let seat = keeper.together.seat.clone();
    assert!(seat.take(&from, theirs.number).is_none(), "another yes");
    assert!(seat.take(&from, agreement.to).is_some());
    keeper.link_came(from, agreement);
    keeper.hear_stance(from, stance(&friend, true, Some(theirs)));
    assert!(!played.is_asked());
    assert_eq!(played.alone.get(), None);

    // Its player gave up as the link was made.
    let no = Some(No {
        to: agreement.to,
        why: NotLinked::Declined,
    });
    let gives_up = Stance {
        no,
        ..stance(&friend, true, None)
    };
    keeper.hear_stance(from, gives_up);
    assert_eq!(played.alone.get(), Some(NotLinked::Declined));
    Ok(())
}

#[test]
fn a_yes_ends_with_the_game_it_was_said_to() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let played = Played::default();
    let mut keeper = salon.keeper_without_program(|report| played.note(report));
    let game = open_game(&salon, "cable", false);
    let asks = stance(&friend, false, Some(yes(false)?));
    keeper.open_to_play(Some(game.clone()));
    keeper.hear_stance(from, asks.clone());
    assert!(played.is_asked());
    keeper.open_to_play(None);
    keeper.open_to_play(Some(game));
    keeper.hear_stance(from, asks);
    assert!(!played.is_asked());
    Ok(())
}

#[test]
fn an_answer_to_a_player_who_gave_up_asks_nothing() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let played = Played::default();
    let mut keeper = salon.keeper_without_program(|report| played.note(report));
    keeper.open_to_play(Some(open_game(&salon, "cable", false)));
    keeper.hear_stance(from, stance(&friend, false, None));
    for plays in [true, false] {
        keeper.answer_partner(device_id(&from), plays);
    }
    keeper.hear_stance(from, stance(&friend, false, Some(yes(true)?)));
    assert!(!played.is_asked());
    keeper.hear_stance(from, stance(&friend, false, Some(yes(false)?)));
    assert!(played.is_asked(), "they ask anew");
    Ok(())
}

#[test]
fn a_game_that_seeks_again_and_again_asks_a_few_times_only() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let played = Played::default();
    let mut keeper = salon.keeper_without_program(|report| played.note(report));
    keeper.open_to_play(Some(open_game(&salon, "cable", true)));
    for turn in 0..=sent::MAX_ASKED {
        keeper.hear_stance(from, stance(&friend, true, None));
        assert_eq!(played.is_asked(), turn < sent::MAX_ASKED, "turn {turn}");
        keeper.answer_partner(device_id(&from), false);
        keeper.hear_stance(from, stance(&friend, true, None));
        assert!(!played.is_asked(), "turn {turn}");
        keeper.hear_stance(from, stance(&friend, false, None));
    }
    Ok(())
}

#[test]
fn a_console_that_says_much_is_answered_once_at_a_time() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let mut keeper = salon.keeper_without_program(drop);
    keeper.open_to_play(Some(open_game(&salon, "cable", false)));
    for _ in 0..100 {
        let asks = Stance {
            asks: true,
            ..stance(&friend, true, Some(yes(false)?))
        };
        keeper.hear_stance(from, asks);
    }
    assert_eq!(keeper.awaited_answers.len(), 1);
    Ok(())
}

#[test]
fn a_game_that_changes_what_it_speaks_asks_a_few_times_only() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let played = Played::default();
    let mut keeper = salon.keeper_without_program(|report| played.note(report));
    keeper.open_to_play(Some(open_game(&salon, "cable", true)));
    for turn in 0..=sent::MAX_ASKED {
        for protocol in ["radio", "cable"] {
            let game = Some(open_game(&friend, protocol, true).into());
            keeper.hear_stance(
                from,
                Stance {
                    game,
                    ..stance(&friend, true, None)
                },
            );
        }
        assert_eq!(played.is_asked(), turn < sent::MAX_ASKED, "turn {turn}");
        keeper.answer_partner(device_id(&from), false);
    }
    // Its player can still ask.
    keeper.hear_stance(from, stance(&friend, true, Some(yes(false)?)));
    assert!(played.is_asked());
    Ok(())
}

/// A console whose game was just linked to that of a friend.
fn linked<R: Fn(Report)>(keeper: &mut Keeper<R>, own: OpenGame, friend: &Console) -> TestResult {
    let from = friend.library.home_key()?;
    keeper.open_to_play(Some(own));
    keeper.hear_stance(from, stance(friend, true, None));
    keeper.answer_partner(device_id(&from), true);
    let agreed = keeper.together.agreed.as_ref().ok_or("no yes")?;
    let agreement = Agreement {
        from: YesNumber::new()?,
        to: agreed.yes.number,
    };
    keeper.link_came(from, agreement);
    Ok(())
}

/// What `keeper` would say to `console` of its last yes.
fn no_to<R: Fn(Report)>(keeper: &Keeper<R>, console: &PublicKey) -> Option<NotLinked> {
    keeper.together.others.get(console)?.over?.1
}

#[test]
fn a_link_that_nobody_took_is_told_of() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let game = open_game(&salon, "cable", true);
    let mut keeper = salon.keeper_without_program(drop);
    linked(&mut keeper, game.clone(), &friend)?;
    keeper.answer_partner(device_id(&from), false);
    assert_eq!(no_to(&keeper, &from), Some(NotLinked::Declined));

    let mut keeper = salon.keeper_without_program(drop);
    linked(&mut keeper, game.clone(), &friend)?;
    keeper.open_to_play(None);
    keeper.link_not_taken(device_id(&from));
    assert_eq!(no_to(&keeper, &from), Some(NotLinked::Failed));

    // Once it was, a no is to what came after.
    let mut keeper = salon.keeper_without_program(drop);
    linked(&mut keeper, game.clone(), &friend)?;
    keeper.open_to_play(None);
    keeper.open_to_play(Some(game));
    keeper.answer_partner(device_id(&from), false);
    assert_eq!(no_to(&keeper, &from), None);
    Ok(())
}

#[test]
fn games_that_were_just_linked_ask_nothing() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let played = Played::default();
    let mut keeper = salon.keeper_without_program(|report| played.note(report));
    let game = open_game(&salon, "cable", true);
    linked(&mut keeper, game.clone(), &friend)?;
    let quiet = Stance {
        game: None,
        ..stance(&friend, false, None)
    };
    keeper.open_to_play(None);
    keeper.hear_stance(from, quiet.clone());
    keeper.open_to_play(Some(game.clone()));
    keeper.hear_stance(from, stance(&friend, true, None));
    assert!(!played.is_asked());

    let end_rest = |keeper: &mut Keeper<_>| -> TestResult {
        let rest = keeper.together.rest.as_mut().ok_or("no rest")?;
        rest.since = Instant::now().checked_sub(REST).ok_or("no time")?;
        keeper.rested();
        Ok(())
    };
    keeper.rested();
    assert!(!played.is_asked(), "the rest is not over");
    end_rest(&mut keeper)?;
    assert!(played.is_asked(), "they still look for each other");

    // A player who gives up as the games are linked is not asked at once either.
    linked(&mut keeper, game.clone(), &friend)?;
    keeper.answer_partner(device_id(&from), false);
    keeper.hear_stance(from, quiet);
    keeper.hear_stance(from, stance(&friend, true, None));
    assert!(!played.is_asked());
    Ok(())
}

#[test]
fn greetings_that_cross_come_to_rest() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let keys = [salon.befriend(&friend)?, friend.befriend(&salon)?];
    let mut keepers = [
        salon.keeper_without_program(drop),
        friend.keeper_without_program(drop),
    ];
    let telling = |keeper: &Keeper<_>, to: &PublicKey| {
        let telling = keeper.together.others.get(to)?.telling.as_ref()?;
        Some((telling.number, telling.asks))
    };
    for (keeper, to) in keepers.iter_mut().zip(keys) {
        keeper.greet_player(to);
    }
    for _ in 0..3 {
        // What both say crosses, and is heard before either knows that its own was.
        let said = [0, 1].map(|one| telling(&keepers[one], &keys[one]));
        for (one, other) in [(0, 1), (1, 0)] {
            if let Some((_, asks)) = said[other] {
                let game = None;
                let (yes, no) = (None, None);
                keepers[one].hear_stance(
                    keys[one],
                    Stance {
                        game,
                        yes,
                        no,
                        asks,
                    },
                );
            }
        }
        for one in [0, 1] {
            if let Some((number, _)) = said[one] {
                keepers[one].stance_told(keys[one], number, true);
            }
        }
    }
    for (keeper, to) in keepers.iter().zip(&keys) {
        assert_eq!(telling(keeper, to), None);
    }
    Ok(())
}

#[test]
fn a_console_that_was_away_unseen_learns_what_was_forgotten() -> TestResult {
    let (friend, salon) = friend_and_console()?;
    let from = salon.befriend(&friend)?;
    let mut keeper = salon.keeper_without_program(drop);
    keeper.open_to_play(Some(open_game(&salon, "cable", false)));
    keeper.hear_stance(from, stance(&friend, false, Some(yes(false)?)));
    keeper.forget_others(|_| true);
    let before = keeper.awaited_answers.len();
    keeper.greet_player(from);
    assert_eq!(
        keeper.awaited_answers.len(),
        before + 1,
        "it is told nothing"
    );
    Ok(())
}
