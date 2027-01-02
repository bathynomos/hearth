//! What the view shows of those that the player plays with (`docs/design/experience.md`, "Play
//! together").

use cxx_qt_lib::{QList, QString, QVariant};

use crate::controller::{ProfileView, QVariantMap, ShellController, map, maps, optional_index};
use crate::home_devices::{Named, Partner};
use crate::state::{Invitation, InvitationStage, Shell};

#[derive(Clone, PartialEq)]
pub struct TogetherView {
    partners: Vec<Partner>,
    /// The focused one; -1 while their list is closed.
    focus: i32,
    invitation: Option<Invitation>,
    is_invited: bool,
}

impl TogetherView {
    pub fn of(shell: &Shell) -> Self {
        Self {
            partners: shell.partners().to_vec(),
            focus: optional_index(shell.partner_list()),
            invitation: shell.invitation().cloned(),
            is_invited: shell.invitation().is_some(),
        }
    }

    /// As it follows `before`: what a list or a dialog says stands while it fades out.
    pub fn after(mut self, before: &Self) -> Self {
        if self.focus < 0 {
            self.partners.clone_from(&before.partners);
        }
        if !self.is_invited {
            self.invitation.clone_from(&before.invitation);
        }
        self
    }
}

fn player(player: &Named) -> QVariant {
    QVariant::from(&ProfileView::named(&player.name, &player.avatar).to_map())
}

impl ShellController {
    pub(crate) fn partners(&self) -> QList<QVariant> {
        maps(self.together_view().partners.iter().map(|partner| {
            [
                ("player", player(&partner.game.player)),
                ("game", QVariant::from(&QString::from(&partner.game.title))),
                ("console", QVariant::from(&QString::from(&partner.console))),
            ]
        }))
    }

    pub(crate) fn partner_focus(&self) -> i32 {
        self.together_view().focus
    }

    pub(crate) fn is_invited(&self) -> bool {
        self.together_view().is_invited
    }

    pub(crate) fn invitation(&self) -> QVariantMap {
        let Some(Invitation { partner, stage }) = &self.together_view().invitation else {
            return QVariantMap::default();
        };
        let accepts = *stage == InvitationStage::Asked { accepts: true };
        map([
            ("player", player(&partner.game.player)),
            ("game", QVariant::from(&QString::from(&partner.game.title))),
            ("agrees", QVariant::from(&partner.agrees)),
            ("waits", QVariant::from(&(*stage == InvitationStage::Waits))),
            ("focus", QVariant::from(&i32::from(accepts))),
        ])
    }
}
