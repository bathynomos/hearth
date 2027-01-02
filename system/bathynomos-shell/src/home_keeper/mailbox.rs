//! What the other consoles say and ask of this one, for the keeper to hear.

use std::os::fd::OwnedFd;

use async_channel::Sender;
use bathynomos_peer::PublicKey;
use bathynomos_sync::Services;
use serde::de::DeserializeOwned;
use tracing::warn;

use super::together::{Agreement, Seat};
use super::{sent, together};

/// What a device said, and that device.
pub(super) struct Heard {
    pub(super) from: PublicKey,
    pub(super) said: Said,
}

pub(super) enum Said {
    /// Of a game that goes from one console to another.
    Sent(sent::Word),
    /// Of the games that are open on both.
    Together(together::Stance),
    /// It linked its game to the one here, as both players agreed.
    Linked(Agreement),
}

pub(super) struct Mailbox {
    pub(super) words: Sender<Heard>,
    pub(super) seat: Seat,
}

impl Services for Mailbox {
    fn answer(&self, from: &PublicKey, service: &str, body: &str) -> Option<String> {
        let said = match service {
            sent::SERVICE => Said::Sent(read(from, body)?),
            together::SERVICE => Said::Together(read(from, body)?),
            _ => return None,
        };
        self.words.try_send(Heard { from: *from, said }).ok()?;
        Some(String::new())
    }

    fn link(&self, from: &PublicKey, about: &str) -> Option<OwnedFd> {
        let agreement: Agreement = read(from, about)?;
        let socket = self.seat.take(from, agreement.to)?;
        let said = Said::Linked(agreement);
        self.words.try_send(Heard { from: *from, said }).ok()?;
        Some(socket)
    }
}

fn read<T: DeserializeOwned>(from: &PublicKey, body: &str) -> Option<T> {
    serde_json::from_str(body)
        .inspect_err(|error| warn!(%from, %error, "a console speaks in unknown words"))
        .ok()
}
