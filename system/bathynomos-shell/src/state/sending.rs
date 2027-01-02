//! The games that go from a console to another because a player sends them: from the page of a
//! game here (`docs/design/content.md`, "Send a game"), and to this console once its player
//! takes them ("A game that another console sends").

use bathynomos_library::Game;

use super::{
    Act, Confirm, Dialog, DialogButton, Effect, MAX_ROWS, NoticeKind, Screen, Shell, Sleep, Subject,
};
use crate::home_devices::{Command, DeviceId, DeviceKind, ProposedGame, Seen};

/// The consoles that a game is sent to, or that send one.
#[derive(Debug, Clone, Default)]
pub(super) struct Sending {
    /// The rows of [`Confirm::SendGame`].
    to: Vec<DeviceId>,
    /// Those that wait for the player, each from another console.
    proposed: Vec<ProposedGame>,
}

/// A console that a game can be sent to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receiver<'a> {
    pub id: DeviceId,
    pub name: &'a str,
    pub seen: Seen,
}

impl Shell {
    /// The consoles of the home, then those of friends.
    pub(super) fn receivers(&self) -> impl Iterator<Item = Receiver<'_>> {
        let home = self.home_devices();
        let devices = home.devices.iter();
        let consoles = devices.filter(|device| device.kind == DeviceKind::Console);
        let consoles = consoles.map(|device| (device.id, &device.name, device.seen));
        let friends = home.friends.iter();
        let friends = friends.map(|friend| (friend.id, &friend.name, friend.seen));
        consoles
            .chain(friends)
            .map(|(id, name, seen)| Receiver { id, name, seen })
    }

    fn receiver(&self, id: DeviceId) -> Option<Receiver<'_>> {
        self.receivers().find(|receiver| receiver.id == id)
    }

    /// Whether `game` can be sent to another console, on or not.
    pub(super) fn is_sendable(&self, game: usize) -> bool {
        self.library.get(game).is_some_and(Game::can_leave)
            && self.missing_drive(game).is_none()
            && self.receivers().next().is_some()
    }

    /// Sends `game` to the only other console, or asks which one.
    pub(super) fn ask_where_to_send(&mut self, game: usize) -> Vec<Effect> {
        let to: Vec<_> = self.receivers().take(usize::from(MAX_ROWS)).collect();
        if let [only] = to[..] {
            return self.send_to(game, only.id);
        }
        let first_on = to.iter().position(|receiver| receiver.seen == Seen::Now);
        let count = u8::try_from(to.len()).unwrap_or(MAX_ROWS);
        let to = to.into_iter().map(|receiver| receiver.id).collect();
        self.sending.to = to;
        let confirm = Confirm::SendGame { game, count };
        let focus = confirm.buttons()[first_on.unwrap_or(0)];
        self.screen = Screen::Home {
            options: self.options(),
            dialog: Some(Dialog { confirm, focus }),
        };
        Vec::new()
    }

    /// The rows of the dialog that asks where to send a game.
    pub fn offered_receivers(&self) -> impl Iterator<Item = Receiver<'_>> {
        let to = self.sending.to.iter();
        to.filter_map(|&id| self.receiver(id))
    }

    /// The player chose the console at this place of the dialog.
    pub(super) fn send_to_row(&mut self, game: usize, place: u8) -> Vec<Effect> {
        match self.sending.to.get(usize::from(place)) {
            Some(&to) => self.send_to(game, to),
            None => Vec::new(),
        }
    }

    fn send_to(&mut self, game: usize, to: DeviceId) -> Vec<Effect> {
        let Some((receiver, id)) = self.receiver(to).zip(self.id_of(game)) else {
            return Vec::new();
        };
        if receiver.seen != Seen::Now {
            let is_off = NoticeKind::ReceiverIsOff(receiver.name.to_owned());
            self.notify(is_off, Subject::HomeDevice(to));
            return Vec::new();
        }
        self.dismiss_dialog();
        vec![Effect::HomeDevices(Command::SendGame(id, to))]
    }

    /// A console that left can no longer be chosen: the list it was in closes.
    pub(super) fn settle_receivers(&mut self) {
        if self.offered_receivers().count() != self.sending.to.len() {
            self.dismiss_home_dialog(|confirm| matches!(confirm, Confirm::SendGame { .. }));
        }
    }

    /// Tells the player of a game that comes while something else shows; home asks about it
    /// later.
    pub(super) fn games_are_proposed(&mut self, proposed: Vec<ProposedGame>) {
        let asked = self.proposed_game().cloned();
        let before = std::mem::replace(&mut self.sending.proposed, proposed);
        let still_asked = self.proposed_game().zip(asked.as_ref());
        if !still_asked.is_some_and(|(now, before)| now.is_same(before)) {
            // The answer is about the game that shows, not about the one that replaces it.
            self.dismiss_home_dialog(|confirm| matches!(confirm, Confirm::TakeGame { .. }));
        }
        if self.can_ask_about_proposed() {
            return;
        }
        let is_new = |game: &&ProposedGame| !before.iter().any(|known| known.is_same(game));
        let new = self.sending.proposed.iter().filter(is_new);
        let new: Vec<_> = new.map(|game| (game.from, game.console.clone())).collect();
        for (from, console) in new {
            self.notify(NoticeKind::GameComes(console), Subject::HomeDevice(from));
        }
    }

    /// The game that a dialog asks whether to take.
    pub fn proposed_game(&self) -> Option<&ProposedGame> {
        let (Screen::Home { dialog, .. }
        | Screen::QuickAccess {
            over: super::MenuOver::Home { dialog, .. },
            ..
        }) = self.screen
        else {
            return None;
        };
        let Some(Confirm::TakeGame { from }) = dialog.map(|dialog| dialog.confirm) else {
            return None;
        };
        let mut proposed = self.sending.proposed.iter();
        proposed.find(|game| game.from == from)
    }

    /// Whether home shows with nothing over it.
    fn can_ask_about_proposed(&self) -> bool {
        self.screen == Screen::HOME
            && self.sleep == Sleep::Awake
            && !self.system_layer_open()
            && !self.no_controller.is_open()
            && self.home.sorting.is_none()
            && self.asked_text.is_none()
    }

    /// Asks about the first game that waits, once home shows; the question goes with the
    /// console that sends it.
    pub(super) fn follow_proposed(&mut self) {
        if self.proposed_game().is_none() {
            self.dismiss_home_dialog(|confirm| matches!(confirm, Confirm::TakeGame { .. }));
        }
        let first = self.sending.proposed.first().map(|game| game.from);
        if let Some(from) = first.filter(|_| self.can_ask_about_proposed()) {
            self.ask(Confirm::TakeGame { from });
            // What the player pressed was meant for home.
            self.swallow_accept();
        }
    }

    pub(super) fn act_take_game(&mut self, focus: DialogButton, action: Act) -> Vec<Effect> {
        let takes = action == Act::Accept && focus == DialogButton::Confirm;
        let asked = self.proposed_game().cloned();
        self.dismiss_dialog();
        let Some(asked) = asked else {
            return Vec::new();
        };
        self.sending.proposed.retain(|game| game.from != asked.from);
        vec![Effect::HomeDevices(Command::AnswerProposed {
            from: asked.from,
            game: asked.game,
            version: asked.version,
            takes,
        })]
    }
}
