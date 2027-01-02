//! Playing with someone on another console (`docs/design/experience.md`, "Play together"): the
//! question when both games look for each other, the list of quick access, and the wait for the
//! other player.

use bathynomos_design::navigation::Direction;
use bathynomos_design::sounds::Sound;
use bathynomos_games::{GameLink, LinkState};

use super::{Act, Effect, MenuOver, NoticeKind, Screen, Shell, Sleep, Subject};
use crate::home_devices::{Command, DeviceId, LinkEnd, Named, NotLinked, OpenGame, Partner};

#[derive(Debug, Clone, Default, Hash)]
pub(super) struct Together {
    /// That of the open game, unless it cannot be linked.
    link: Option<GameLink>,
    /// Who can play with the open game, on other consoles.
    partners: Vec<Partner>,
    /// The focused row of the list of those, while it is open.
    list: Option<usize>,
    invitation: Option<Invitation>,
    /// The player of the last link, and their console.
    with: Option<(DeviceId, Named)>,
    /// Whether the open game is being linked.
    is_linking: bool,
    /// What the other consoles were last told of the open game.
    told: Option<OpenGame>,
    /// Whether they were last told that the player looks for someone.
    told_looking: bool,
}

/// The dialog over the game in front.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Invitation {
    pub partner: Partner,
    pub stage: InvitationStage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InvitationStage {
    /// The player is asked whether to play; the button that accepts is focused or not.
    Asked { accepts: bool },
    /// The player agreed, and waits for the other one.
    Waits,
}

impl Together {
    pub(super) fn is_list_open(&self) -> bool {
        self.list.is_some()
    }

    /// Whether the open game is linked, or about to be.
    fn is_linked(&self) -> bool {
        let link = self.link.as_ref();
        self.is_linking
            || link.is_some_and(|link| matches!(link.state, LinkState::Linked | LinkState::Held))
    }

    fn seeks(&self) -> bool {
        let link = self.link.as_ref();
        link.is_some_and(|link| link.state == LinkState::Seeking)
    }

    /// Whether the player of this console has to answer `partner`, or both games look for each
    /// other.
    fn asks(&self, partner: &Partner) -> bool {
        partner.agrees || partner.game.seeks && self.seeks()
    }

    fn partner(&self, device: DeviceId) -> Option<&Partner> {
        self.partners.iter().find(|one| one.device == device)
    }

    /// The player is not asked about this one again until their game seeks anew. The keeper of
    /// the devices tells so too, but not before the question could show again.
    fn is_done_with(&mut self, device: DeviceId) {
        let mut partners = self.partners.iter_mut();
        if let Some(partner) = partners.find(|one| one.device == device) {
            partner.agrees = false;
            partner.game.seeks = false;
        }
    }

    /// The open game ended.
    pub(super) fn end(&mut self) {
        *self = Self {
            told: self.told.take(),
            told_looking: self.told_looking,
            ..Self::default()
        };
    }
}

impl Shell {
    /// Whether the game under quick access can be played with someone on another console.
    pub(super) fn plays_together(&self) -> bool {
        self.game_under_menu().is_some()
            && self.together.link.is_some()
            && !self.together.is_linked()
            && self.receivers().next().is_some()
    }

    /// Whether the game under quick access is linked to that of another console.
    pub(super) fn is_playing_together(&self) -> bool {
        self.game_under_menu().is_some() && self.together.is_linked()
    }

    /// Those that the player can choose between, while their list is open.
    pub fn partners(&self) -> &[Partner] {
        if self.together.is_list_open() {
            &self.together.partners
        } else {
            &[]
        }
    }

    /// The focused row of that list; none while it is closed, 0 while it is empty.
    pub fn partner_list(&self) -> Option<usize> {
        self.together.list
    }

    pub fn invitation(&self) -> Option<&Invitation> {
        self.together.invitation.as_ref()
    }

    pub(super) fn open_partner_list(&mut self) {
        self.together.list = Some(0);
    }

    pub(super) fn close_partner_list(&mut self) {
        self.together.list = None;
    }

    pub(super) fn act_partner_list(
        &mut self,
        focus: usize,
        action: Act,
        repeat: bool,
    ) -> Vec<Effect> {
        match action {
            Act::Move(direction) => {
                let next = match direction {
                    Direction::Up => focus.checked_sub(1),
                    Direction::Down => Some(focus + 1),
                    Direction::Left | Direction::Right => None,
                };
                let next = next.filter(|&next| next < self.together.partners.len());
                if next.is_none() {
                    return self.boundary(Some(direction), repeat);
                }
                self.together.list = next;
                Vec::new()
            }
            Act::Accept => {
                let Some(partner) = self.together.partners.get(focus).cloned() else {
                    return Vec::new();
                };
                self.close_partner_list();
                self.close_menu(MenuOver::Game);
                self.agree_to_play(partner)
            }
            Act::Back => {
                self.close_partner_list();
                Vec::new()
            }
        }
    }

    fn agree_to_play(&mut self, partner: Partner) -> Vec<Effect> {
        let device = partner.device;
        self.together.invitation = Some(Invitation {
            partner,
            stage: InvitationStage::Waits,
        });
        vec![Effect::HomeDevices(Command::AnswerPartner(device, true))]
    }

    pub(super) fn act_invitation(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        let Some(invitation) = &mut self.together.invitation else {
            return Vec::new();
        };
        match (action, &mut invitation.stage) {
            (Act::Move(direction), InvitationStage::Asked { accepts }) => {
                let next = match direction {
                    Direction::Left => false,
                    Direction::Right => true,
                    Direction::Up | Direction::Down => *accepts,
                };
                if next == *accepts {
                    return self.boundary(Some(direction), repeat);
                }
                *accepts = next;
                Vec::new()
            }
            (Act::Move(direction), InvitationStage::Waits) => {
                self.boundary(Some(direction), repeat)
            }
            (Act::Accept, InvitationStage::Asked { accepts: true }) => {
                let partner = invitation.partner.clone();
                self.agree_to_play(partner)
            }
            (Act::Accept | Act::Back, _) => self.decline_to_play().into_iter().collect(),
        }
    }

    /// The player does not play, or no longer waits.
    fn decline_to_play(&mut self) -> Option<Effect> {
        let invitation = self.together.invitation.take()?;
        let device = invitation.partner.device;
        self.together.is_done_with(device);
        Some(Effect::HomeDevices(Command::AnswerPartner(device, false)))
    }

    pub(super) fn partners_changed(&mut self, partners: Vec<Partner>) {
        let focused = self
            .together
            .list
            .and_then(|row| self.together.partners.get(row));
        let focused = focused.map(|partner| partner.device);
        self.together.partners = partners;
        if self.together.is_list_open() {
            let mut devices = self.together.partners.iter().map(|partner| partner.device);
            let row = devices.position(|device| Some(device) == focused);
            self.together.list = Some(row.unwrap_or(0));
            if row.is_none() {
                // What the player pressed was for the one who was there.
                self.swallow_accept();
            }
        }
    }

    pub(super) fn game_link_changed(&mut self, link: GameLink) {
        self.together.link = Some(link);
        self.together.is_linking = false;
    }

    pub(super) fn plays_with(&mut self, device: DeviceId, end: LinkEnd) -> Vec<Effect> {
        let waited = |invitation: &mut Invitation| {
            invitation.partner.device == device && invitation.stage == InvitationStage::Waits
        };
        let Some(invitation) = self.together.invitation.take_if(waited) else {
            // The player gave up meanwhile: the end that goes away tells the other game.
            return Vec::new();
        };
        self.uncover_game();
        self.together.with = Some((device, invitation.partner.game.player));
        self.together.is_linking = true;
        vec![Effect::LinkGame(end)]
    }

    pub(super) fn plays_alone(&mut self, device: DeviceId, why: NotLinked) {
        let waits = |invitation: &mut Invitation| {
            invitation.partner.device == device && invitation.stage == InvitationStage::Waits
        };
        if let Some(invitation) = self.together.invitation.take_if(waits) {
            self.together.is_done_with(device);
            self.uncover_game();
            self.tell_not_linked(invitation.partner.game.player, why);
        } else if let Some((_, player)) = self.together.with.take_if(|(with, _)| *with == device) {
            // That player gave up while the games were being linked.
            self.tell_not_linked(player, why);
        }
    }

    /// The open game did not take the link.
    pub(super) fn game_not_linked(&mut self) -> Vec<Effect> {
        self.together.is_linking = false;
        let Some((device, player)) = self.together.with.take() else {
            return Vec::new();
        };
        self.tell_not_linked(player, NotLinked::Failed);
        vec![Effect::HomeDevices(Command::LinkNotTaken(device))]
    }

    fn tell_not_linked(&mut self, player: Named, why: NotLinked) {
        self.notify(NoticeKind::NotLinked(player, why), Subject::Together);
    }

    /// Opens the invitation once someone asks for the player, or both games look for each
    /// other, and closes it when that is over or the game leaves the front.
    pub(super) fn settle_together(&mut self) -> Option<Effect> {
        let is_playable = self.screen == Screen::Playing
            && self.together.link.is_some()
            && !self.together.is_linked()
            && self.sleep != Sleep::Asleep
            && self.open_game().is_some();
        let Some(invitation) = self.together.invitation.clone() else {
            if is_playable {
                self.open_invitation();
            }
            return None;
        };
        if !is_playable {
            return self.decline_to_play();
        }
        if invitation.stage != InvitationStage::Waits {
            let device = invitation.partner.device;
            let partner = self.together.partner(device);
            let partner = partner
                .filter(|partner| self.together.asks(partner))
                .cloned();
            match (partner, &mut self.together.invitation) {
                (Some(partner), Some(invitation)) => invitation.partner = partner,
                _ => {
                    self.together.invitation = None;
                    self.uncover_game();
                }
            }
        }
        None
    }

    fn open_invitation(&mut self) {
        if self.system_layer_open() || self.no_controller.is_open() || self.request_pending() {
            return;
        }
        let mut partners = self.together.partners.iter();
        let Some(partner) = partners.find(|partner| self.together.asks(partner)) else {
            return;
        };
        self.together.invitation = Some(Invitation {
            partner: partner.clone(),
            stage: InvitationStage::Asked { accepts: true },
        });
        self.guide_pressed_ms = None;
        self.sound = Some(Sound::Notice);
        // What the player pressed was meant for the game.
        self.swallow_accept();
    }

    /// Tells the player why the game stands still while the other one is paused.
    pub(super) fn follow_partner_pause(&mut self) {
        let link = self.together.link.as_ref();
        let is_held = link.is_some_and(|link| link.state == LinkState::Held);
        let with = self.together.with.clone().filter(|_| is_held);
        match with {
            Some((_, player)) if self.playing() => {
                if !self.notices.has(Subject::Partner) {
                    self.notify(NoticeKind::PartnerPaused(player), Subject::Partner);
                }
            }
            _ => self.notices.remove(Subject::Partner),
        }
    }

    /// What the other consoles are told of the open game, once it changes.
    pub(super) fn follow_together(&mut self) -> Vec<Effect> {
        if !self.plays_together() {
            self.close_partner_list();
        }
        let mut effects = Vec::new();
        let game = self.game_to_play();
        if game != self.together.told {
            self.together.told.clone_from(&game);
            effects.push(Effect::HomeDevices(Command::OpenToPlay(game)));
        }
        let is_looking = self.together.is_list_open();
        if std::mem::replace(&mut self.together.told_looking, is_looking) != is_looking {
            effects.push(Effect::HomeDevices(Command::LookForPartners(is_looking)));
        }
        effects
    }

    /// The open game, unless it cannot be linked or is already.
    fn game_to_play(&self) -> Option<OpenGame> {
        let link = self.together.link.as_ref();
        let link = link.filter(|_| !self.together.is_linked())?;
        let game = self.library.get(self.open_game()?)?;
        let current = self.profiles.current();
        let mut profiles = self.profiles.listed();
        let profile = profiles.find(|profile| Some(profile.id) == current)?;
        Some(OpenGame {
            protocol: link.protocol.clone(),
            title: game.title.clone(),
            player: Named {
                name: profile.name.clone(),
                avatar: profile.avatar.clone(),
            },
            seeks: self.together.seeks(),
        })
    }
}
