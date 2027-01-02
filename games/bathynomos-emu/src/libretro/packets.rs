//! The link between the games of several consoles, through libretro's packet interface.
#![allow(unsafe_code)]

use std::ffi::CStr;

use super::core::{Core, poll_packets, send_packet};
use super::{Frontend, ffi};

/// What a console sent to this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    /// The number of the console that sent it.
    pub from: u16,
    pub data: Vec<u8>,
}

/// Where the core stands among the consoles that it speaks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// It looks for another one.
    Alone,
    /// It is linked, with this number.
    Linked(u16),
}

/// The functions of the core that link its console to others.
pub(super) struct PacketInterface {
    callbacks: ffi::NetpacketCallback,
    pub(super) receive: ffi::NetpacketReceiveFn,
    start: ffi::NetpacketStartFn,
    /// What the other console must speak too.
    protocol: String,
}

impl PacketInterface {
    /// The interface that the core declares; `None` when it lacks what a link takes.
    ///
    /// # Safety
    /// `protocol_version` is null or a NUL-terminated string.
    pub(super) unsafe fn from_raw(callbacks: ffi::NetpacketCallback) -> Option<PacketInterface> {
        if callbacks.protocol_version.is_null() {
            return None;
        }
        // SAFETY: guaranteed by the caller.
        let protocol = unsafe { CStr::from_ptr(callbacks.protocol_version) };
        Some(PacketInterface {
            callbacks,
            receive: callbacks.receive?,
            start: callbacks.start?,
            protocol: protocol.to_str().ok()?.to_owned(),
        })
    }
}

// SAFETY, for every call below: the core gave the functions for as long as it is loaded, and
// `Core` has its game loaded; they are called on the thread that runs the core.
impl Core {
    /// What the core of another console must speak too for their games to be linked; `None` when
    /// this one links none.
    pub fn link_protocol(&self) -> Option<&str> {
        let interface = self.library.environment.packets.as_ref()?;
        Some(&interface.protocol)
    }

    /// Has the core look for another console, without one yet: what its game sends meanwhile, if
    /// anything, goes to the `frontend` alone.
    pub fn await_link(&mut self, frontend: &mut dyn Frontend) {
        self.join(0, frontend);
    }

    /// Links the game to that of another console, through the packets of `frontend`. The two
    /// consoles have the numbers 0 and 1, of which `number` is this one's. Whether the core does.
    pub fn link(&mut self, number: u16, frontend: &mut dyn Frontend) -> bool {
        self.unlink(frontend);
        if number != 0 {
            self.leave(Some(frontend));
        }
        self.join(number, frontend);
        let (Some(_), Some(interface)) = (self.place, &self.library.environment.packets) else {
            return false;
        };
        let connected = interface.callbacks.connected;
        // The console numbered 0 is told of the other one apart.
        let is_linked = number != 0
            || connected.is_none_or(|connected| {
                self.library
                    .call(Some(frontend), || unsafe { connected(1) })
            });
        if is_linked {
            self.place = Some(Place::Linked(number));
        }
        is_linked
    }

    /// Ends the link, as a cable pulled out does. The core looks for another console again.
    pub fn unlink(&mut self, frontend: &mut dyn Frontend) {
        match self.place {
            Some(Place::Linked(0)) => {
                let interface = self.library.environment.packets.as_ref();
                let disconnected = interface.and_then(|interface| interface.callbacks.disconnected);
                if let Some(disconnected) = disconnected {
                    self.library
                        .call(Some(frontend), || unsafe { disconnected(1) });
                }
                self.place = Some(Place::Alone);
            }
            Some(Place::Linked(_)) => {
                self.leave(Some(frontend));
                self.await_link(frontend);
            }
            Some(Place::Alone) | None => {}
        }
    }

    fn join(&mut self, number: u16, frontend: &mut dyn Frontend) {
        let (None, Some(interface)) = (self.place, &self.library.environment.packets) else {
            return;
        };
        let start = interface.start;
        self.library.call(Some(frontend), || unsafe {
            start(number, send_packet, poll_packets);
        });
        self.place = Some(Place::Alone);
    }

    /// Has the core look for no console any more, nor speak to one.
    pub(super) fn leave<'s>(&'s mut self, frontend: Option<&'s mut (dyn Frontend + 's)>) {
        let (Some(_), Some(interface)) = (self.place.take(), &self.library.environment.packets)
        else {
            return;
        };
        if let Some(stop) = interface.callbacks.stop {
            self.library.call(frontend, || unsafe { stop() });
        }
    }

    /// Gives the core the packets that have come, between two frames: the game may run on with
    /// them.
    pub fn receive_packets(&mut self, frontend: &mut dyn Frontend) -> anyhow::Result<()> {
        if !matches!(self.place, Some(Place::Linked(_))) {
            return Ok(());
        }
        self.library.enter_hardware()?;
        self.library
            .call(Some(frontend), || unsafe { poll_packets() });
        self.library.leave_hardware().map(drop)
    }

    /// Lets the core send what it does once a frame.
    pub(super) fn poll_link(&mut self, frontend: &mut dyn Frontend) {
        if self.place.is_some()
            && let Some(interface) = &self.library.environment.packets
            && let Some(poll) = interface.callbacks.poll
        {
            self.library.call(Some(frontend), || unsafe { poll() });
        }
    }
}
