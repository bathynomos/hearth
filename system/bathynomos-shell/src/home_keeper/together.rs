//! The games of two consoles that play together
//! ([ADR 0088](../../../../docs/adr/0088-play-together.md)).
//!
//! A console tells the others of its open game once that game looks for another one, or its
//! player does. Those with a game open that speaks the same answer with theirs. Each player then
//! agrees or not, and the games are linked once both did.
//!
//! Each console tells another its whole [`Stance`] at each change of it, and only the last one
//! counts: what is lost, late or crosses on the way changes nothing in the end. A player's yes
//! has a number of its own, which the no to it bears too.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_io::Timer;
use bathynomos_library::{ProfileName, is_shown_look, shown_title};
use bathynomos_peer::{self as peer, PlayerLook, PublicKey, RequestError};
use futures_util::FutureExt as _;
use rustix::net::{AddressFamily, SocketFlags, SocketType, socketpair};
use rustix::rand::{GetRandomFlags, getrandom};
use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};

use super::sent::Questions;
use super::{Answer, Keeper, device_id, key, name_of_look};
use crate::home_devices::{DeviceId, LinkEnd, Named, NotLinked, OpenGame, Partner, Report};

#[cfg(test)]
mod tests;

/// The name of the service that takes a [`Stance`].
pub(super) const SERVICE: &str = "play-together";

/// How long a console that did not hear twice is left alone.
const LEFT_ALONE: Duration = Duration::from_secs(5);

/// How long after a link two games that look for each other ask nothing: they still do for a while
/// where a player just stopped.
const REST: Duration = Duration::from_secs(10);

/// How a console stands with another one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Stance {
    /// Its open game, while it can be linked.
    game: Option<Offer>,
    /// Its player agrees to play.
    yes: Option<Yes>,
    /// The last yes of the one told that did not lead to a link.
    no: Option<No>,
    /// Whether the one told is to tell its own stance again: it may have lost this console from
    /// sight unseen from here.
    asks: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Yes {
    number: YesNumber,
    /// Whether it follows a yes of the other player.
    is_answer: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct No {
    to: YesNumber,
    why: NotLinked,
}

/// Tells a yes from every other one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct YesNumber(u64);

impl YesNumber {
    fn new() -> io::Result<Self> {
        let mut bytes = [0; size_of::<u64>()];
        getrandom(&mut bytes, GetRandomFlags::empty())?;
        Ok(Self(u64::from_ne_bytes(bytes)))
    }
}

/// What a link is made for: the yes of both players.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Agreement {
    /// That of the console that makes the link.
    from: YesNumber,
    pub(super) to: YesNumber,
}

/// An [`OpenGame`], as it crosses the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Offer {
    protocol: String,
    title: String,
    player: PlayerLook,
    seeks: bool,
}

impl From<OpenGame> for Offer {
    fn from(game: OpenGame) -> Self {
        let (name, number) = match game.player.name {
            ProfileName::Chosen(name) => (Some(name), None),
            ProfileName::Default(number) => (None, Some(number)),
        };
        Self {
            protocol: game.protocol,
            title: game.title,
            player: PlayerLook {
                name,
                number,
                avatar: game.player.avatar,
            },
            seeks: game.seeks,
        }
    }
}

impl Offer {
    /// What is shown of it; `None` for what no console says of a player.
    fn shown(self) -> Option<OpenGame> {
        is_shown_look(&self.player).then(|| OpenGame {
            protocol: self.protocol,
            title: shown_title(&self.title),
            player: Named {
                avatar: self.player.avatar.clone(),
                name: name_of_look(self.player),
            },
            seeks: self.seeks,
        })
    }
}

/// The end of a link for the console that the player agreed to play with, which takes it.
#[derive(Clone, Default)]
pub(super) struct Seat(Arc<Mutex<Option<SeatFor>>>);

struct SeatFor {
    console: PublicKey,
    yes: YesNumber,
    socket: OwnedFd,
}

impl Seat {
    /// The end, if it is for `console` by this yes of the player and still here.
    pub(super) fn take(&self, console: &PublicKey, yes: YesNumber) -> Option<OwnedFd> {
        let mut seat = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let is_for = |seat: &mut SeatFor| seat.console == *console && seat.yes == yes;
        seat.take_if(is_for).map(|seat| seat.socket)
    }

    fn set(&self, seat: Option<SeatFor>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = seat;
    }
}

#[derive(Default)]
pub(super) struct Together {
    /// The open game of this console, if it can be linked.
    game: Option<OpenGame>,
    /// Whether the player looks for someone to play with.
    is_looking: bool,
    others: BTreeMap<PublicKey, Other>,
    agreed: Option<Agreed>,
    /// For the console that the player agreed to play with, if that one makes the link.
    pub(super) seat: Seat,
    /// The last link.
    linked: Option<Linked>,
    rest: Option<Rest>,
    /// The questions that both games ask by looking for each other.
    sought: Questions,
    /// What was last told of those to play with.
    partners: Vec<Partner>,
    /// How many times something was told, to know the answers apart.
    tellings: u64,
}

/// What the player waits for.
struct Agreed {
    console: PublicKey,
    yes: Yes,
    /// The end of the link for the game.
    socket: OwnedFd,
    link: Link,
}

enum Link {
    /// The other console makes it.
    Awaited,
    /// This one does once both players agreed, with the end for the other game.
    ToMake(OwnedFd),
    OnItsWay,
}

struct Linked {
    console: PublicKey,
    /// What it was made for.
    yes: YesNumber,
    /// Whether the shell did not tell of the open game since.
    is_new: bool,
    has_ended: bool,
}

/// The time after a link in which its games ask nothing by looking for each other.
struct Rest {
    console: PublicKey,
    since: Instant,
    /// Whether they would have asked.
    is_held_back: bool,
}

impl Rest {
    /// Whether the games do not ask now because of it, which is noted.
    fn holds_back(&mut self, console: &PublicKey) -> bool {
        let is_about = self.console == *console;
        self.is_held_back |= is_about;
        is_about
    }
}

/// Another console.
#[derive(Default)]
struct Other {
    /// Whether it ever told of itself.
    speaks: bool,
    /// Whether it is told of the open game here.
    is_told: bool,
    game: Option<OpenGame>,
    /// Whether the players are not to be asked because both games look for each other, until
    /// one does so anew.
    is_seek_over: bool,
    /// Its player agrees, which leads to a link or to a no.
    yes: Option<Yes>,
    /// The last yes of it that no longer counts, and why unless it led to a link.
    over: Option<(YesNumber, Option<NotLinked>)>,
    telling: Option<Telling>,
}

impl Other {
    fn refuse(&mut self, why: NotLinked) {
        if let Some(yes) = self.yes.take() {
            self.over = Some((yes.number, Some(why)));
        }
    }
}

/// The stance that is on its way to a console.
struct Telling {
    number: u64,
    asks: bool,
    /// The one to follow, which asks or not.
    next: Option<bool>,
    /// Whether it was lost before. One connection that gives way to another loses what it
    /// carried.
    is_again: bool,
}

impl Telling {
    /// Whether the last stance asks, in the place of one that was lost.
    fn asks_at_last(&self) -> bool {
        self.asks || self.next.unwrap_or_default()
    }
}

impl<R: Fn(Report)> Keeper<R> {
    /// The game that is open here and can be linked is not what it was.
    pub(super) fn open_to_play(&mut self, game: Option<OpenGame>) {
        if self.together.game == game {
            return;
        }
        let protocol = |game: &Option<OpenGame>| game.as_ref().map(|game| game.protocol.clone());
        let seeks = |game: &Option<OpenGame>| game.as_ref().is_some_and(|game| game.seeks);
        let is_another = protocol(&self.together.game) != protocol(&game);
        let seeks_anew = seeks(&game) && !seeks(&self.together.game);
        if let Some(linked) = &mut self.together.linked {
            linked.is_new = false;
            if game.is_some() && !std::mem::replace(&mut linked.has_ended, true) {
                let console = linked.console;
                self.rest_from(console);
            }
        }
        if is_another {
            self.withdraw();
        }
        self.together.game = game;
        let mut to_tell = BTreeSet::new();
        for (console, other) in &mut self.together.others {
            if seeks_anew {
                let rest = self.together.rest.as_mut();
                other.is_seek_over = rest.is_some_and(|rest| rest.holds_back(console));
            }
            if is_another && other.yes.is_some() {
                other.refuse(NotLinked::Failed);
                to_tell.insert(*console);
            }
            if other.is_told {
                to_tell.insert(*console);
            }
        }
        for console in to_tell {
            self.tell_stance(console, false);
        }
        self.tell_open_game();
        self.tell_partners();
    }

    pub(super) fn look_for_partners(&mut self, is_looking: bool) {
        self.together.is_looking = is_looking;
        self.tell_open_game();
    }

    /// Tells the open game to those that do not know of it: every console while another game is
    /// looked for, and otherwise those that have one to play with.
    fn tell_open_game(&mut self) {
        let mut consoles: Vec<_> = self.partners().map(|(console, ..)| *console).collect();
        if self.looks_for_game() {
            let online = self.online.iter().copied();
            consoles.extend(online.filter(|key| self.console_name(key).is_some()));
        }
        for console in consoles {
            let other = self.together.others.entry(console).or_default();
            if !std::mem::replace(&mut other.is_told, true) {
                self.tell_stance(console, true);
            }
        }
    }

    /// A console that just came may have someone to play with. It may also remember what this one
    /// forgot of it, if it never noticed that it was away.
    pub(super) fn greet_player(&mut self, console: PublicKey) {
        if self.console_name(&console).is_some() {
            let looks_for_game = self.looks_for_game();
            let other = self.together.others.entry(console).or_default();
            other.is_told |= looks_for_game;
            self.tell_stance(console, true);
        }
    }

    /// The link with `console` is over.
    fn rest_from(&mut self, console: PublicKey) {
        let before = self.together.rest.take();
        self.together.rest = Some(Rest {
            console,
            since: Instant::now(),
            is_held_back: before.is_some_and(|rest| rest.console == console && rest.is_held_back),
        });
        let over = Timer::after(REST).map(|_| Answer::Rested);
        self.awaited_answers.push(over.boxed());
    }

    /// The games may ask again, and do if they looked for each other meanwhile.
    pub(super) fn rested(&mut self) {
        let is_over = |rest: &mut Rest| rest.since.elapsed() >= REST;
        let Some(rest) = self.together.rest.take_if(is_over) else {
            return;
        };
        if !rest.is_held_back {
            return;
        }
        let own = self.together.game.as_ref();
        let do_both = own.is_some_and(|own| own.seeks) && self.seeks_this_one(&rest.console);
        let is_seek_over = do_both && !self.together.sought.may_ask(rest.console);
        if let Some(other) = self.together.others.get_mut(&rest.console) {
            other.is_seek_over = is_seek_over;
            self.tell_partners();
            self.tell_stance(rest.console, false);
        }
    }

    fn looks_for_game(&self) -> bool {
        let game = self.together.game.as_ref();
        game.is_some_and(|game| game.seeks || self.together.is_looking)
    }

    /// The games of the other consoles that the open one can be linked to.
    fn partners(&self) -> impl Iterator<Item = (&PublicKey, &Other, &OpenGame)> {
        let own = self.together.game.as_ref();
        let others = self.together.others.iter();
        others.filter_map(move |(console, other)| {
            let game = other.game.as_ref()?;
            (own?.protocol == game.protocol).then_some((console, other, game))
        })
    }

    fn is_partner(&self, console: &PublicKey) -> bool {
        self.partners().any(|(partner, ..)| partner == console)
    }

    fn agreed_with(&self, console: &PublicKey) -> Option<&Agreed> {
        let agreed = self.together.agreed.as_ref();
        agreed.filter(|agreed| agreed.console == *console)
    }

    /// Tells `console` how this one stands with it, once what is on its way there arrived.
    fn tell_stance(&mut self, console: PublicKey, asks: bool) {
        let other = self.together.others.entry(console).or_default();
        if let Some(telling) = &mut other.telling {
            telling.next = Some(asks || telling.next.unwrap_or_default());
        } else {
            self.say_stance(console, asks, false);
        }
    }

    fn say_stance(&mut self, console: PublicKey, asks: bool, is_again: bool) {
        let yes = self.agreed_with(&console).map(|agreed| agreed.yes);
        let Some(other) = self.together.others.get_mut(&console) else {
            return;
        };
        let game = self.together.game.clone().filter(|_| other.is_told);
        other.is_told = game.is_some();
        let game = game.map(|game| OpenGame {
            seeks: game.seeks && !other.is_seek_over,
            ..game
        });
        let no = other.over.and_then(|(to, why)| Some(No { to, why: why? }));
        self.together.tellings += 1;
        let number = self.together.tellings;
        other.telling = Some(Telling {
            number,
            asks,
            next: None,
            is_again,
        });
        let stance = Stance {
            game: game.map(Offer::from),
            yes,
            no,
            asks,
        };
        let asked = self.ask_service(&console, SERVICE, &stance);
        let answer = asked.map(move |is_heard| Answer::StanceTold(console, number, is_heard));
        self.awaited_answers.push(answer.boxed());
    }

    /// Another console heard the stance of this one or not.
    pub(super) fn stance_told(&mut self, console: PublicKey, number: u64, is_heard: bool) {
        let Some(other) = self.together.others.get_mut(&console) else {
            return;
        };
        let Some(telling) = other.telling.take_if(|telling| telling.number == number) else {
            return;
        };
        if is_heard {
            if let Some(asks) = telling.next {
                self.say_stance(console, asks, false);
            }
        } else if !telling.is_again {
            self.say_stance(console, telling.asks_at_last(), true);
        } else if other.speaks {
            other.telling = Some(telling);
            let later = Timer::after(LEFT_ALONE).map(move |_| Answer::TellAgain(console, number));
            self.awaited_answers.push(later.boxed());
            let agreed = self.agreed_with(&console);
            if agreed.is_some_and(|agreed| !matches!(agreed.link, Link::OnItsWay)) {
                self.not_linked(NotLinked::Failed);
            }
        }
    }

    /// A console that did not hear was left alone for a while.
    pub(super) fn tell_again(&mut self, console: PublicKey, number: u64) {
        let other = self.together.others.get(&console);
        let telling = other.and_then(|other| other.telling.as_ref());
        if let Some(telling) = telling.filter(|telling| telling.number == number) {
            let asks = telling.asks_at_last();
            self.say_stance(console, asks, false);
        }
    }

    pub(super) fn hear_stance(&mut self, from: PublicKey, stance: Stance) {
        if self.console_name(&from).is_none() {
            warn!(%from, "a device that is no console speaks of an open game");
            return;
        }
        let is_offered = stance.game.is_some();
        let game = stance.game.and_then(Offer::shown);
        if is_offered && game.is_none() {
            warn!(%from, "a console tells of a player who cannot be shown");
            return;
        }
        if let Some(no) = stance.no {
            self.hear_no(from, no);
        }
        let changes_by_game = self.hear_game(from, game);
        let changes_by_yes = self.hear_yes(from, stance.yes);
        // That of a link on its way is taken, and says so itself if it is not.
        let agreed = self.agreed_with(&from);
        if agreed.is_some_and(|agreed| !matches!(agreed.link, Link::OnItsWay))
            && !self.is_partner(&from)
        {
            self.not_linked(NotLinked::Failed);
        }
        self.tell_partners();
        if changes_by_game || changes_by_yes || stance.asks {
            self.tell_stance(from, false);
        }
        self.link_if_both_agree(from);
    }

    /// Returns whether this changes what that console is to be told.
    fn hear_game(&mut self, from: PublicKey, game: Option<OpenGame>) -> bool {
        let did_seek = self.seeks_this_one(&from);
        let other = self.together.others.entry(from).or_default();
        other.speaks = true;
        other.game = game;
        let before = (other.is_told, other.is_seek_over);
        let is_partner = self.is_partner(&from);
        let own = self.together.game.as_ref();
        let is_to_ask = own.is_some_and(|own| own.seeks) && self.agreed_with(&from).is_none();
        let is_seek_over = if self.seeks_this_one(&from) && !did_seek {
            let rest = self.together.rest.as_mut();
            rest.is_some_and(|rest| rest.holds_back(&from))
                || is_to_ask && !self.together.sought.may_ask(from)
        } else {
            before.1
        };
        let now = (before.0 || is_partner, is_seek_over);
        if let Some(other) = self.together.others.get_mut(&from) {
            (other.is_told, other.is_seek_over) = now;
        }
        now != before
    }

    /// Whether the game of `console` looks for one like that of this console.
    fn seeks_this_one(&self, console: &PublicKey) -> bool {
        let mut partners = self.partners();
        partners.any(|(partner, _, game)| partner == console && game.seeks)
    }

    /// Returns whether this changes what that console is to be told.
    fn hear_yes(&mut self, from: PublicKey, yes: Option<Yes>) -> bool {
        let Some(other) = self.together.others.get_mut(&from) else {
            return false;
        };
        let is_over = |yes: &Yes| other.over.is_some_and(|(number, _)| number == yes.number);
        let yes = yes.filter(|yes| !is_over(yes));
        let is_new = yes.is_some() && yes != other.yes;
        other.yes = yes;
        let Some(yes) = yes else {
            return false;
        };
        let is_awaited = self.agreed_with(&from).is_some();
        let no = if !self.is_partner(&from) {
            NotLinked::Failed
        } else if !is_new || is_awaited {
            return false;
        } else if yes.is_answer {
            // The player here gave up before it came.
            NotLinked::Declined
        } else if !self.may_ask(from) {
            warn!(%from, "a console asks too often");
            NotLinked::Declined
        } else {
            return false;
        };
        if let Some(other) = self.together.others.get_mut(&from) {
            other.refuse(no);
        }
        true
    }

    fn hear_no(&mut self, from: PublicKey, no: No) {
        let agreed = self.agreed_with(&from);
        if agreed.is_some_and(|agreed| agreed.yes.number == no.to) {
            self.not_linked(no.why);
        } else if let Some(linked) = &self.together.linked
            && (linked.console, linked.yes) == (from, no.to)
        {
            // That player gave up while the link was made.
            self.together.linked = None;
            self.rest_from(from);
            self.tell(Report::PlaysAlone(device_id(&from), no.why));
        }
    }

    /// The player agrees to play with the one of `console`, or does not, or no longer does.
    pub(super) fn answer_partner(&mut self, console: DeviceId, agrees: bool) {
        let console = key(console);
        if agrees {
            self.withdraw();
            self.together.linked = None;
            match self.agree_with(console) {
                Ok(agreed) => {
                    self.together.agreed = Some(agreed);
                    self.tell_stance(console, false);
                    self.link_if_both_agree(console);
                }
                Err(error) => self.cannot_link(console, &error),
            }
        } else {
            if self.agreed_with(&console).is_some() {
                self.leave_seat();
            }
            let linked = self.together.linked.as_ref();
            if linked.is_some_and(|linked| linked.console == console && linked.is_new) {
                // The player did so before the shell heard of the link.
                self.take_back_link(NotLinked::Declined);
            }
            self.part(console, NotLinked::Declined);
        }
    }

    /// The open game did not take the last link.
    pub(super) fn link_not_taken(&mut self, console: DeviceId) {
        let linked = self.together.linked.as_ref();
        if linked.is_some_and(|linked| linked.console == key(console)) {
            self.take_back_link(NotLinked::Failed);
        }
    }

    /// Tells the other console of the last link that its player is alone.
    fn take_back_link(&mut self, why: NotLinked) {
        let Some(linked) = self.together.linked.take() else {
            return;
        };
        self.rest_from(linked.console);
        let other = self.together.others.get_mut(&linked.console);
        if let Some((_, reason)) = other.and_then(|other| other.over.as_mut()) {
            reason.get_or_insert(why);
            self.tell_stance(linked.console, false);
        }
    }

    fn agree_with(&self, console: PublicKey) -> io::Result<Agreed> {
        let mut partners = self.partners();
        let partner = partners.find(|(partner, ..)| **partner == console);
        let (_, other, _) = partner.ok_or(io::ErrorKind::NotConnected)?;
        let is_answer = other.yes.is_some();
        let number = YesNumber::new()?;
        let (socket, theirs) = socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        )?;
        let link = if self.number_beside(&console)? == 0 {
            Link::ToMake(theirs)
        } else {
            self.together.seat.set(Some(SeatFor {
                console,
                yes: number,
                socket: theirs,
            }));
            Link::Awaited
        };
        Ok(Agreed {
            console,
            yes: Yes { number, is_answer },
            socket,
            link,
        })
    }

    /// The number of this console in a link with `console`, which the one with the number 0
    /// makes.
    fn number_beside(&self, console: &PublicKey) -> io::Result<u16> {
        let own = self.library.home_key().map_err(io::Error::other)?;
        Ok(u16::from(own > *console))
    }

    fn link_if_both_agree(&mut self, console: PublicKey) {
        let other = self.together.others.get(&console);
        let Some(yes) = other.and_then(|other| other.yes) else {
            return;
        };
        let agreed = self.together.agreed.as_mut();
        let Some(agreed) = agreed.filter(|agreed| agreed.console == console) else {
            return;
        };
        let socket = match std::mem::replace(&mut agreed.link, Link::OnItsWay) {
            Link::ToMake(socket) => socket,
            link => {
                agreed.link = link;
                return;
            }
        };
        let agreement = Agreement {
            from: agreed.yes.number,
            to: yes.number,
        };
        let about = serde_json::to_string(&agreement)
            .inspect_err(|error| error!(%error, "an agreement cannot be written"));
        let Some((client, about)) = self.client().zip(about.ok()) else {
            return self.not_linked(NotLinked::Failed);
        };
        let linked = client.link(&console, about, socket);
        let answer =
            linked.map(move |answer| Answer::LinkMade(console, agreement, is_linked(&answer)));
        self.awaited_answers.push(answer.boxed());
    }

    /// The link that this console makes stands, or does not.
    pub(super) fn link_made(&mut self, with: PublicKey, agreement: Agreement, is_made: bool) {
        let agreed = self.agreed_with(&with);
        if agreed.is_none_or(|agreed| agreed.yes.number != agreement.from) {
            return;
        }
        if is_made {
            self.games_linked(agreement.to);
        } else {
            self.not_linked(NotLinked::Failed);
        }
    }

    /// Another console made the link, and took its seat.
    pub(super) fn link_came(&mut self, from: PublicKey, agreement: Agreement) {
        let agreed = self.agreed_with(&from);
        if agreed.is_some_and(|agreed| agreed.yes.number == agreement.to) {
            self.games_linked(agreement.from);
        } else {
            // The player gave up meanwhile.
            let other = self.together.others.entry(from).or_default();
            other.yes = None;
            other.over = Some((agreement.from, Some(NotLinked::Declined)));
            self.tell_partners();
            self.tell_stance(from, false);
        }
    }

    /// The programs of both consoles carry the packets of the games.
    fn games_linked(&mut self, their_yes: YesNumber) {
        let Some(agreed) = self.leave_seat() else {
            return;
        };
        let console = agreed.console;
        let number = match self.number_beside(&console) {
            Ok(number) => number,
            Err(error) => return self.cannot_link(console, &error),
        };
        info!(number, "two consoles play together");
        self.trust_again(console);
        self.together.sought.trust_again(&console);
        self.together.linked = Some(Linked {
            console,
            yes: agreed.yes.number,
            is_new: true,
            has_ended: false,
        });
        let other = self.together.others.entry(console).or_default();
        other.yes = None;
        other.over = Some((their_yes, None));
        other.is_seek_over = true;
        self.tell_partners();
        self.tell_stance(console, false);
        let end = LinkEnd::new(agreed.socket, number);
        self.tell(Report::PlaysWith(device_id(&console), end));
    }

    /// The player waits for nobody any more.
    fn not_linked(&mut self, why: NotLinked) {
        if let Some(agreed) = self.leave_seat() {
            self.part(agreed.console, NotLinked::Failed);
            self.tell(Report::PlaysAlone(device_id(&agreed.console), why));
        }
    }

    fn cannot_link(&mut self, console: PublicKey, error: &io::Error) {
        warn!(%error, "two games cannot be linked");
        self.part(console, NotLinked::Failed);
        self.tell(Report::PlaysAlone(device_id(&console), NotLinked::Failed));
    }

    fn leave_seat(&mut self) -> Option<Agreed> {
        self.together.seat.set(None);
        self.together.agreed.take()
    }

    /// The player no longer agrees with the console they chose, if there is one.
    fn withdraw(&mut self) {
        if let Some(agreed) = self.leave_seat() {
            self.part(agreed.console, NotLinked::Declined);
        }
    }

    /// Neither player is asked about the other again until a game seeks anew, or one of them
    /// asks.
    fn part(&mut self, console: PublicKey, why: NotLinked) {
        let rest = self.together.rest.as_mut();
        if let Some(rest) = rest.filter(|rest| rest.console == console) {
            rest.is_held_back = false;
        }
        if let Some(other) = self.together.others.get_mut(&console) {
            other.refuse(why);
            other.is_seek_over = true;
            self.tell_partners();
            self.tell_stance(console, false);
        }
    }

    /// These consoles are away, and know nothing of this one once back.
    pub(super) fn forget_others(&mut self, is_away: impl Fn(&PublicKey) -> bool) {
        self.together.others.retain(|console, _| !is_away(console));
        self.tell_partners();
        let agreed = self.together.agreed.as_ref();
        if agreed.is_some_and(|agreed| is_away(&agreed.console)) {
            self.not_linked(NotLinked::Failed);
        }
    }

    fn tell_partners(&mut self) {
        let partners = self.partners().map(|(console, other, game)| Partner {
            device: device_id(console),
            console: self.console_name(console).unwrap_or_default(),
            game: OpenGame {
                seeks: game.seeks && !other.is_seek_over,
                ..game.clone()
            },
            agrees: other.yes.is_some(),
        });
        let partners: Vec<_> = partners.collect();
        if partners != self.together.partners {
            info!(players = partners.len(), "who can be played with");
            self.together.partners.clone_from(&partners);
            self.tell(Report::Partners(partners));
        }
    }
}

fn is_linked(answer: &Result<peer::Answer, RequestError>) -> bool {
    match answer {
        Ok(peer::Answer::Done) => true,
        Ok(answer) => {
            warn!(?answer, "a console does not link its game");
            false
        }
        Err(error) => {
            warn!(%error, "two games cannot be linked");
            false
        }
    }
}
