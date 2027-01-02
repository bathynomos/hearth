//! Links the servers of the player, and leaves them.

use std::io;
use std::pin::Pin;
use std::sync::Arc;

use bathynomos_audio_core::server::Trouble;
use bathynomos_controller::buttons::Button;
use bathynomos_kit::servers::Account as _;
use bathynomos_kit::worker::Worker;
use bathynomos_media::servers::{self, Account, Found, Line, Servers};
use cxx_qt::{CxxQtType, Threading};
use tracing::warn;

use crate::bridge::{MediaSpace, ffi};
use crate::typing::{Purpose, wait};

pub struct Linking {
    servers: Arc<Servers>,
    /// Keeps them on this device.
    worker: Worker,
    /// Those of the page that lets one be chosen.
    found: Vec<Found>,
    /// The one that the player may remove, by its owner, until they answer.
    leaving: Option<String>,
}

/// The answers to whether a server is removed, by their places.
const KEEPS: i32 = 0;
const REMOVES: i32 = 1;
/// Nothing is asked.
pub const UNASKED: i32 = -1;

impl MediaSpace {
    /// Has the titles of the servers come to the pages.
    pub fn link(mut self: Pin<&mut Self>, servers: Arc<Servers>) -> io::Result<()> {
        let there = self.qt_thread();
        servers.follow(move || {
            // The window may have closed, here and below.
            let _ = there.queue(|mut space| {
                space.as_mut().show_servers();
                space.read_again();
            });
        });
        self.as_mut().rust_mut().linking = Some(Linking {
            servers,
            worker: Worker::new("servers")?,
            found: Vec::new(),
            leaving: None,
        });
        self.as_mut().show_servers();
        self.ask_servers();
        Ok(())
    }

    /// Has every server tell what it has now.
    pub(crate) fn ask_servers(self: Pin<&mut Self>) {
        if let Some(linking) = &self.linking {
            let servers = Arc::clone(&linking.servers);
            // What was told before stays until then.
            let _ = wait(move || servers.ask_all());
        }
    }

    fn show_servers(mut self: Pin<&mut Self>) {
        let mut state = self.as_mut().rust_mut();
        if let Some(linking) = &state.linking {
            let lines = linking.servers.lines();
            state.space.renew_servers(lines);
        }
        self.show();
    }

    pub(crate) fn find_servers(mut self: Pin<&mut Self>, address: String) {
        let there = self.qt_thread();
        let number = self.as_mut().await_answer();
        let is_asked = wait(move || {
            let found = servers::find(&address);
            let _ = there.queue(move |mut space| {
                if !space.as_mut().is_awaited(number) {
                    return;
                }
                match found {
                    Ok(found) => space.choose_server(address, found),
                    Err(trouble) => space.tell_trouble(trouble),
                }
            });
        });
        if !is_asked && self.as_mut().is_awaited(number) {
            self.tell_trouble(Trouble::Failed);
        }
    }

    fn choose_server(mut self: Pin<&mut Self>, address: String, found: Vec<Found>) {
        let mut state = self.as_mut().rust_mut();
        let names = found.iter().map(|it| it.name().to_owned());
        let names: Vec<_> = names.collect();
        let is_only = names.len() == 1;
        if let Some(linking) = &mut state.linking {
            linking.found = found;
        }
        if is_only {
            self.enter(0);
        } else {
            state.space.show_address(address, names);
            self.show_typing();
        }
    }

    /// Asks who the player is on one of the servers that were found.
    pub(crate) fn enter(self: Pin<&mut Self>, place: usize) {
        let Some(linking) = &self.linking else {
            return;
        };
        let Some(found) = linking.found.get(place).cloned() else {
            return;
        };
        if found.is_open() {
            return self.sign_in(found, String::new(), String::new());
        }
        // One who signs in again has the same name.
        let is_closed = |line: &Line| line.trouble.is_some_and(Trouble::is_of_account);
        let mut lines = linking.servers.lines().into_iter();
        let before = lines.find(|line| is_closed(line) && found.is_of(line));
        let name = before.map(|line| line.person).unwrap_or_default();
        self.begin_typing(Purpose::Name(Box::new(found)), name);
    }

    pub(crate) fn sign_in(mut self: Pin<&mut Self>, found: Found, name: String, password: String) {
        let there = self.qt_thread();
        let number = self.as_mut().await_answer();
        let is_asked = wait(move || {
            let account = found.sign_in(&name, &password);
            let _ = there.queue(move |mut space| {
                if !space.as_mut().is_awaited(number) {
                    return;
                }
                match account {
                    Ok(account) => space.keep(account),
                    Err(trouble) => space.refuse(&found, trouble),
                }
            });
        });
        if !is_asked && self.as_mut().is_awaited(number) {
            self.tell_trouble(Trouble::Failed);
        }
    }

    /// Tells why the player does not get in, over the keyboard: one that asks for no name
    /// has it come back, with its address.
    fn refuse(mut self: Pin<&mut Self>, found: &Found, trouble: Trouble) {
        if !self.is_typing() {
            let address = found.address().to_owned();
            self.as_mut().begin_typing(Purpose::Address, address);
        }
        self.tell_trouble(trouble);
    }

    fn keep(mut self: Pin<&mut Self>, account: Account) {
        self.as_mut().rust_mut().space.show_servers();
        self.as_mut().end_typing();
        let owner = account.owner();
        self.change(move |servers| servers.link(&account), Some(owner));
    }

    /// Asks before a server is removed: to have it again, the player would type their
    /// password.
    pub(crate) fn ask_removal(mut self: Pin<&mut Self>, owner: String) {
        if let Some(linking) = &mut self.as_mut().rust_mut().linking {
            linking.leaving = Some(owner);
            self.set_removal_focus(KEEPS);
        }
    }

    /// Tells whether the button went to the question.
    pub(crate) fn press_removal(mut self: Pin<&mut Self>, button: Button) -> bool {
        if self.removal_focus == UNASKED {
            return false;
        }
        match button {
            Button::Left => self.set_removal_focus(KEEPS),
            Button::Right => self.set_removal_focus(REMOVES),
            Button::Confirm => {
                let removes = self.removal_focus == REMOVES;
                self.answer_removal(removes);
            }
            Button::Back => self.as_mut().answer_removal(false),
            _ => {}
        }
        true
    }

    pub(crate) fn answer_removal(mut self: Pin<&mut Self>, removes: bool) {
        self.as_mut().set_removal_focus(UNASKED);
        let mut state = self.as_mut().rust_mut();
        let leaving = state.linking.as_mut().and_then(|it| it.leaving.take());
        if let Some(owner) = leaving.filter(|_| removes) {
            self.change(move |servers| servers.unlink(&owner), None);
        }
    }

    /// Changes the servers, which may wait for the disk, then asks the one of `new`.
    fn change(
        self: Pin<&mut Self>,
        change: impl FnOnce(&Servers) -> io::Result<()> + Send + 'static,
        new: Option<String>,
    ) {
        let there = self.qt_thread();
        let Some(linking) = &self.linking else {
            return;
        };
        let servers = Arc::clone(&linking.servers);
        linking.worker.run(move || {
            let changed = change(&servers);
            let _ = there.queue(move |mut space| {
                if let Err(error) = changed {
                    warn!(%error, "the servers are not kept as the player wants them");
                    space.as_mut().set_trouble(ffi::Trouble::ServersNotKept);
                }
                space.as_mut().show_servers();
                space.read_again();
            });
            if let Some(owner) = new {
                // Its titles come at the next run at the latest.
                let _ = wait(move || servers.ask(&owner));
            }
        });
    }

    /// Looks for a server that does not let the player in any more, to sign in again.
    pub(crate) fn sign_in_again(mut self: Pin<&mut Self>, line: Line) {
        let address = line.address;
        self.as_mut()
            .begin_typing(Purpose::Address, address.clone());
        self.find_servers(address);
    }
}
