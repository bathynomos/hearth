//! The games that a player sends to another console. That one asks its own player before it
//! takes any, and then gets the game as it gets those that it asks for itself.
//!
//! The consoles tell each other so with a [`Word`], in the requests of the programs of the
//! consoles ([ADR 0093](../../../../docs/adr/0093-the-protocol-between-devices.md)).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bathynomos_games::{GameId, SystemId};
use bathynomos_library::{Error, shown_game};
use bathynomos_peer::{
    self as peer, DeviceKind, GameKey, ListedGame, PublicKey, Request, RequestError,
};
use futures_util::future::{BoxFuture, FutureExt as _};
use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};

use super::games::{key_of, read_apart, version_id};
use super::{Answer, Keeper, device_id, key};
use crate::home_devices::{DeviceId, News, NotTaken, ProposedGame, Report, VersionId};

/// The name of the service that takes a [`Word`].
pub(super) const SERVICE: &str = "send-game";

/// How many times a console may ask the player in a while: one that is stolen could ask without
/// end.
pub(super) const MAX_ASKED: usize = 5;
const ASKED_WHILE: Duration = Duration::from_secs(10 * 60);

/// When each console asked the player since they last said yes to it.
#[derive(Default)]
pub(super) struct Questions(BTreeMap<PublicKey, VecDeque<Instant>>);

impl Questions {
    /// Whether `from` may ask once more, which is counted.
    pub(super) fn may_ask(&mut self, from: PublicKey) -> bool {
        let asked = self.0.entry(from).or_default();
        while asked.front().is_some_and(|at| at.elapsed() >= ASKED_WHILE) {
            asked.pop_front();
        }
        let may_ask = asked.len() < MAX_ASKED;
        if may_ask {
            asked.push_back(Instant::now());
        }
        may_ask
    }

    pub(super) fn trust_again(&mut self, console: &PublicKey) {
        self.0.remove(console);
    }
}

/// What a console tells another of a game that is sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Word {
    /// The player sends this game.
    Sends(Box<ListedGame>),
    /// The player there is asked whether to take it.
    Asks(GameKey),
    Takes(GameKey),
    DoesNotTake(GameKey, Why),
    /// The console that sent the game no longer gives it that way.
    DoesNotGive(GameKey),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Why {
    /// The player there said no.
    Declined,
    AlreadyHere,
    CannotRun,
    /// Something went wrong there.
    #[serde(other)]
    Failed,
}

/// The games that go from a console to another once a player says so.
#[derive(Default)]
pub(super) struct Sent {
    /// Those of this console whose files are being read before they leave.
    unread: BTreeSet<(PublicKey, GameId)>,
    /// Those of this console that another one was asked to take.
    out: BTreeSet<(PublicKey, GameKey)>,
    /// Those that the player of this console was not asked about yet, one for each device.
    proposed: Vec<Proposed>,
    asked: Questions,
}

struct Proposed {
    from: PublicKey,
    game: ListedGame,
}

impl<R: Fn(Report)> Keeper<R> {
    pub(super) fn send_game(&mut self, game: GameId, to: DeviceId) {
        let device = key(to);
        match self.library.game_to_send(&game) {
            Ok(Some(listed)) => self.offer(device, listed),
            Ok(None) => self.read_then_send(device, game),
            Err(error) => {
                error!(%game, %error, "cannot read a game to send");
                self.tell_of(&device, |name| News::GameNotSent(game, name));
            }
        }
    }

    fn offer(&mut self, to: PublicKey, game: ListedGame) {
        self.sent.out.insert((to, game.key.clone()));
        self.say(to, Word::Sends(Box::new(game)));
    }

    /// Its files are read before the others know it, which nothing else waits for.
    fn read_then_send(&mut self, to: PublicKey, game: GameId) {
        if !self.sent.unread.insert((to, game)) {
            return;
        }
        self.tell_of(&to, |name| News::GameMadeReady(game, name));
        let library = Arc::clone(&self.library);
        let read = read_apart(move || library.read_game_to_send(&game));
        let answer = read.map(move |listed| {
            let listed = listed.transpose().unwrap_or_else(|error| {
                error!(%game, %error, "cannot read a game to send");
                None
            });
            let listed = listed.flatten();
            Answer::ReadToSend(to, game, listed.map(Box::new))
        });
        self.awaited_answers.push(answer.boxed());
    }

    pub(super) fn read_to_send(
        &mut self,
        to: PublicKey,
        game: GameId,
        listed: Option<Box<ListedGame>>,
    ) {
        // Otherwise that console went off, which the player was told.
        if !self.sent.unread.remove(&(to, game)) {
            return;
        }
        match listed {
            Some(listed) => self.offer(to, *listed),
            None => {
                let stays = self.library.stays_here(&game).unwrap_or_else(|error| {
                    error!(%game, %error, "cannot tell whether a game can be sent");
                    false
                });
                if stays {
                    self.tell(Report::News(News::GameStays(game)));
                } else {
                    self.tell_of(&to, |name| News::GameNotSent(game, name));
                }
            }
        }
    }

    /// News of a console, unless it left the home meanwhile.
    fn tell_of(&self, console: &PublicKey, news: impl FnOnce(String) -> News) {
        if let Some(name) = self.console_name(console) {
            self.tell(Report::News(news(name)));
        }
    }

    /// The name of another console, of the home or of a friend; none for any other device.
    pub(super) fn console_name(&self, key: &PublicKey) -> Option<String> {
        let devices = self.library.home_devices().unwrap_or_else(|error| {
            error!(%error, "cannot read the devices of the home");
            Vec::new()
        });
        let friends = self.library.friends().unwrap_or_else(|error| {
            error!(%error, "cannot read the consoles of friends");
            Vec::new()
        });
        let of_home = devices
            .into_iter()
            .map(|known| known.device)
            .find(|device| device.key == *key && device.kind == DeviceKind::Console)
            .map(|device| device.name);
        let of_friend = friends.into_iter().find(|friend| friend.key == *key);
        of_home.or(of_friend.map(|friend| friend.name))
    }

    fn say(&mut self, to: PublicKey, word: Word) {
        let asked = self.ask_service(&to, SERVICE, &word);
        let answer = asked.map(move |is_heard| Answer::WordSaid(to, word, is_heard));
        self.awaited_answers.push(answer.boxed());
    }

    /// Tells `word` to a service of another console, and then whether it heard.
    pub(super) fn ask_service(
        &self,
        to: &PublicKey,
        service: &str,
        word: &impl Serialize,
    ) -> BoxFuture<'static, bool> {
        let body = serde_json::to_string(word)
            .inspect_err(|error| error!(%error, service, "a word cannot be written"));
        let service = service.to_owned();
        let asked = body
            .ok()
            .zip(self.client())
            .map(|(body, client)| client.request(to, Request::Ask { service, body }));
        let heard = async move {
            let Some(asked) = asked else {
                return false;
            };
            is_done(&asked.await, |answer| {
                matches!(answer, peer::Answer::Told(_))
            })
        };
        heard.boxed()
    }

    /// Another console heard a word or not.
    pub(super) fn word_said(&mut self, to: PublicKey, word: Word, is_heard: bool) {
        match word {
            Word::Sends(game) if !is_heard => self.not_sent(to, game.key),
            // One of the home gives it all the same. A friend's does not, and the transfer fails.
            Word::Takes(game) if !is_heard => self.go_on_with(&game),
            _ => {}
        }
    }

    fn not_sent(&mut self, to: PublicKey, game: GameKey) {
        let id = game.game;
        if self.sent.out.remove(&(to, game)) {
            self.tell_of(&to, |name| News::GameNotSent(id, name));
        }
    }

    pub(super) fn hear_word(&mut self, from: PublicKey, word: Word) {
        let Some(name) = self.console_name(&from) else {
            warn!(%from, "a device that is no console speaks of a game");
            return;
        };
        match word {
            Word::Sends(game) => self.game_proposed(from, &name, *game),
            Word::Asks(game) => {
                if self.sent.out.contains(&(from, game.clone())) {
                    self.tell(Report::News(News::GameProposed(game.game, name)));
                }
            }
            Word::Takes(game) => {
                if self.sent.out.contains(&(from, game.clone())) {
                    self.give(from, game);
                } else {
                    self.say(from, Word::DoesNotGive(game));
                }
            }
            Word::DoesNotGive(game) => self.go_on_with(&game),
            Word::DoesNotTake(game, why) => {
                let id = game.game;
                if !self.sent.out.remove(&(from, game)) {
                    return;
                }
                self.tell(Report::News(match why {
                    Why::Declined => News::GameNotTaken(id, name, NotTaken::Declined),
                    Why::AlreadyHere => News::GameNotTaken(id, name, NotTaken::AlreadyThere),
                    Why::CannotRun => News::GameNotTaken(id, name, NotTaken::CannotRun),
                    Why::Failed => News::GameNotSent(id, name),
                }));
            }
        }
    }

    /// The player there takes the game: their console may get it from here.
    fn give(&mut self, to: PublicKey, game: GameKey) {
        // One of the home may get any.
        if !self.is_of_home(&to) {
            if let Err(error) = self.library.give_game(&to, &game) {
                error!(%error, "a game cannot be given to a friend");
                return self.not_given(to, game);
            }
            self.give_friends();
        }
        let Some(client) = self.client() else {
            return self.not_sent(to, game);
        };
        let taken = client.request(&to, Request::TakeGame(game.clone()));
        let answer = taken.map(move |answer| {
            let is_taken = is_done(&answer, |answer| matches!(answer, peer::Answer::Yes));
            Answer::GameTaken(to, game, is_taken)
        });
        self.awaited_answers.push(answer.boxed());
    }

    fn not_given(&mut self, to: PublicKey, game: GameKey) {
        self.not_sent(to, game.clone());
        self.say(to, Word::DoesNotGive(game));
    }

    pub(super) fn game_taken(&mut self, by: PublicKey, game: GameKey, is_taken: bool) {
        if !is_taken {
            return self.not_given(by, game);
        }
        let id = game.game;
        if self.sent.out.remove(&(by, game)) {
            info!(game = %id, "another console takes a game");
            self.tell_of(&by, |name| News::GameSent(id, name));
        }
    }

    fn game_proposed(&mut self, from: PublicKey, name: &str, game: ListedGame) {
        let key = game.key.clone();
        info!(game = %key.game, %name, "a console sends a game");
        let Some(game) = shown_game(game) else {
            return self.say(from, Word::DoesNotTake(key, Why::Failed));
        };
        let refusal = match self.is_here(&key.game) {
            Ok(true) => Some(Why::AlreadyHere),
            // The player said yes before.
            Ok(false) if self.is_expected(&from, &game) => {
                // It is asked for once that console gives it, or did not hear.
                self.try_again(&key);
                return self.say(from, Word::Takes(key));
            }
            Ok(false) => (!self.can_run(&game)).then_some(Why::CannotRun),
            Err(error) => {
                error!(%error, "cannot tell whether a game that is sent is here");
                Some(Why::Failed)
            }
        };
        if let Some(why) = refusal {
            return self.say(from, Word::DoesNotTake(key, why));
        }
        let mut proposed = self.sent.proposed.iter();
        if !proposed.any(|proposed| proposed.from == from && proposed.game.key == key) {
            if !self.may_ask(from) {
                warn!(%name, "a console asks too often");
                return self.say(from, Word::DoesNotTake(key, Why::Failed));
            }
            // The last one that a console sends is the one that its player means.
            self.sent.proposed.retain(|proposed| proposed.from != from);
            self.sent.proposed.push(Proposed { from, game });
            self.tell_proposed();
        }
        self.say(from, Word::Asks(key));
    }

    fn is_here(&self, game: &GameId) -> Result<bool, Error> {
        Ok(self.library.game_known_as(game)?.is_some())
    }

    fn can_run(&self, game: &ListedGame) -> bool {
        let is_known = |system: SystemId| (self.runs)().contains(&system);
        game.save_format.is_none() && game.system.parse().is_ok_and(is_known)
    }

    /// Whether `from` may ask the player something once more, which is counted.
    pub(super) fn may_ask(&mut self, from: PublicKey) -> bool {
        self.sent.asked.may_ask(from)
    }

    /// The player said yes to `console`, which may ask as if it never had.
    pub(super) fn trust_again(&mut self, console: PublicKey) {
        self.sent.asked.trust_again(&console);
    }

    /// Asks no more about the games that came another way.
    pub(super) fn settle_proposed(&mut self) {
        let proposed = std::mem::take(&mut self.sent.proposed);
        let (here, kept): (Vec<_>, Vec<_>) = proposed.into_iter().partition(|proposed| {
            let is_here = self.is_here(&proposed.game.key.game);
            is_here.is_ok_and(|is_here| is_here)
        });
        self.sent.proposed = kept;
        if here.is_empty() {
            return;
        }
        self.tell_proposed();
        for proposed in here {
            let word = Word::DoesNotTake(proposed.game.key, Why::AlreadyHere);
            self.say(proposed.from, word);
        }
    }

    /// The player answers for the game that `from` sends.
    pub(super) fn answer_proposed(
        &mut self,
        from: DeviceId,
        game: GameId,
        version: VersionId,
        takes: bool,
    ) {
        let (from, key) = (key(from), key_of(game, version));
        let mut proposed = self.sent.proposed.iter();
        let place = proposed.position(|it| it.from == from && it.game.key == key);
        let Some(place) = place else {
            // Its console left meanwhile, or sends another one.
            if takes {
                self.tell(Report::News(News::NotChanged));
            }
            return;
        };
        let game = self.sent.proposed.remove(place).game;
        self.tell_proposed();
        if takes {
            self.trust_again(from);
            self.take(from, &game);
        } else {
            self.say(from, Word::DoesNotTake(key, Why::Declined));
        }
    }

    /// Has `game`, to which the player agreed, come from the console that sends it.
    fn take(&mut self, from: PublicKey, game: &ListedGame) {
        if self.is_here(&game.key.game).is_ok_and(|is_here| is_here) {
            // It came another way since.
            let word = Word::DoesNotTake(game.key.clone(), Why::AlreadyHere);
            return self.say(from, word);
        }
        let word = if self.expect_from(from, game) {
            Word::Takes(game.key.clone())
        } else {
            self.tell(Report::News(News::NotChanged));
            Word::DoesNotTake(game.key.clone(), Why::Failed)
        };
        self.say(from, word);
    }

    fn tell_proposed(&self) {
        let games = self.sent.proposed.iter().map(|proposed| ProposedGame {
            from: device_id(&proposed.from),
            console: self.console_name(&proposed.from).unwrap_or_default(),
            game: proposed.game.key.game,
            version: version_id(&proposed.game.key),
            title: proposed.game.title.clone(),
            cover: self.cover_of(&proposed.game.key.game),
            size: proposed.game.size,
        });
        self.tell(Report::Proposed(games.collect()));
    }

    /// Nothing goes to these consoles, nor comes from them, until they are back.
    pub(super) fn forget_sent(&mut self, is_away: impl Fn(&PublicKey) -> bool) {
        for (device, game) in self.sent.out.clone() {
            if is_away(&device) {
                self.not_sent(device, game);
            }
        }
        let (gone, kept) = std::mem::take(&mut self.sent.unread)
            .into_iter()
            .partition::<BTreeSet<_>, _>(|(device, _)| is_away(device));
        self.sent.unread = kept;
        for (device, game) in gone {
            self.tell_of(&device, |name| News::GameNotSent(game, name));
        }
        let before = self.sent.proposed.len();
        self.sent
            .proposed
            .retain(|proposed| !is_away(&proposed.from));
        if self.sent.proposed.len() != before {
            self.tell_proposed();
        }
    }
}

fn is_done(
    answer: &Result<peer::Answer, RequestError>,
    is_yes: impl Fn(&peer::Answer) -> bool,
) -> bool {
    match answer {
        Ok(answer) if is_yes(answer) => true,
        Ok(answer) => {
            warn!(?answer, "a console does not take a word about a game");
            false
        }
        Err(error) => {
            warn!(%error, "a console does not hear of a game");
            false
        }
    }
}
