//! A device of the home on the network: it finds the others, pairs with new ones, and keeps
//! what they share up to date, by what its [`Store`] holds and takes in.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::Arc;

use bathynomos_id::{GameId, ProfileId};
use bathynomos_save::Digest;
use quinn::RecvStream;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::address::Network;
use crate::books::{BookKeeper, BookPart};
use crate::devices::DeviceKind;
use crate::discovery::Discovery;
use crate::hub::Hub;
use crate::key::{PublicKey, SecretKey};
use crate::link::{self, LinkEnd};
use crate::message::{ASK_LIMIT, Answer, BOOK_COVER_LIMIT, Request, SERVICE_LIMIT};
use crate::pairing::{Digits, Introduction};
use crate::shared::GameKey;
use crate::store::Store;
use crate::transport::{Closing, Guests, Transport, TransportError};
use crate::wire::CHUNK;
use crate::{dial, session, wire};

pub struct NodeSettings {
    /// The key by which this device proves itself on the network.
    pub transport: SecretKey,
    /// Who it says it is while it is being paired.
    pub introduction: Introduction,
    /// Where it listens. Another port is taken when this one is not free.
    pub address: SocketAddr,
    /// Whether it looks for the others with DNS-SD, and lets itself be found.
    pub is_announced: bool,
    /// The addresses that it speaks to besides those of the network of the home.
    pub allowed: Vec<Network>,
}

/// A device paired outside the home: a friend's console. It may ask ([`Request::Ask`]), offer
/// a game ([`Request::TakeGame`]), get the files of those sent to it, and link its game to one
/// here ([`Request::Link`]); nothing else.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Friend {
    pub key: PublicKey,
    pub transport: PublicKey,
    pub name: String,
    /// The games that were sent to it.
    pub games: BTreeSet<GameKey>,
}

/// What other devices may ask of this one besides what its [`Store`] holds. Blocks.
pub trait Services: Send + Sync + 'static {
    /// What a program of this console answers; `None` when nothing serves `service`.
    fn answer(&self, from: &PublicKey, service: &str, body: &str) -> Option<String>;

    /// The end of the game here that is linked to that of the console `from`; `None` when no
    /// player agreed to what `about` tells.
    fn link(&self, _from: &PublicKey, _about: &str) -> Option<LinkEnd> {
        None
    }

    /// The books that this device keeps, if it keeps any.
    fn books(&self) -> Option<&dyn BookKeeper> {
        None
    }
}

/// Names a [`Candidate`], as long as the player adds a device.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct CandidateId(pub(crate) PublicKey);

/// A device that is also adding one.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Candidate {
    pub id: CandidateId,
    pub name: String,
    pub kind: DeviceKind,
}

/// Why two devices were not paired.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PairingFailure {
    /// The digits are not the same, or something was altered on the way.
    Different,
    /// The other device adds none now, or is pairing with a third one.
    Refused,
    /// The other device is a copy of this one, key included.
    SameKey,
    /// The other device went away, or nobody answered in time.
    Lost,
    /// Nothing answers there.
    NotFound,
    /// Too many attempts in a row ended before the player compared their digits: no other device
    /// may ask until pairing is opened again.
    TooMany,
}

/// A part of what a device keeps of its home.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Part {
    Devices,
    Players,
    Marks,
    Layouts,
    Saves,
    Games,
    Wanted,
}

/// Why a game was not brought here.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TransferFailure {
    NoRoom,
    /// This device does not take it.
    Refused,
    /// No device gives whole files of it.
    Damaged,
    /// The devices that had it have it no more.
    Gone,
    /// It could not be written here.
    Failed,
}

/// Where a game that was asked for is.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TransferState {
    /// No device that has it answers.
    Waiting,
    Copying {
        from: PublicKey,
        received: u64,
        size: u64,
    },
    Installing,
    Done,
    Failed(TransferFailure),
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    /// The devices that also are adding one, by name; the whole list each time, of
    /// [`MAX_CANDIDATES`](crate::MAX_CANDIDATES) at most.
    Candidates(Vec<Candidate>),
    /// The digits to show and compare, and who the other end says it is.
    Compare {
        digits: Digits,
        with: Box<Introduction>,
    },
    /// Both players confirmed. The user of [`Node`] then signs the entry of the device and
    /// calls [`Node::devices_changed`].
    Paired {
        with: Box<Introduction>,
        transport: PublicKey,
        address: SocketAddr,
    },
    PairingFailed(PairingFailure),
    Online {
        device: PublicKey,
        address: SocketAddr,
    },
    Offline {
        device: PublicKey,
    },
    /// Another device refuses this one because it was removed from the home.
    RemovedFromHome {
        by: PublicKey,
    },
    /// The store took something in: the interface reads it again.
    Learnt(Part),
    /// Saves of a game are being received from a device, or no longer are.
    SavesArriving {
        from: PublicKey,
        player: ProfileId,
        game: GameId,
        is_over: bool,
    },
    Transfer {
        game: GameKey,
        state: TransferState,
    },
}

/// Why a request to another device has no answer.
#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    #[error("the device is not connected")]
    Offline,
    #[error("the request is too large")]
    TooLarge,
    #[error("the device went away, or did not answer in time")]
    Lost,
    #[error("the device answered nothing that this one understands")]
    Misunderstood,
    /// Files come with the save or the game that they belong to, [`Node::read`] and
    /// [`Node::book_cover`] give what books have, and [`Node::link`] links games.
    #[error("not a request to send alone")]
    NotAlone,
    #[error("what the device gave cannot be kept: {0}")]
    NotKept(String),
}

/// Bytes that come from another device. Dropped before their end, they stop coming.
pub struct Bytes {
    stream: RecvStream,
    left: u64,
}

impl Bytes {
    /// The next ones, none after the last.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, RequestError> {
        if self.left == 0 {
            return Ok(None);
        }
        let wanted = usize::try_from(self.left).map_or(CHUNK, |left| left.min(CHUNK));
        let bytes = wire::receive_bytes(&mut self.stream, wanted)
            .await
            .map_err(|_| RequestError::Lost)?;
        self.left -= bytes.len() as u64;
        Ok(Some(bytes))
    }
}

/// A device of the home on the network. Cheap to clone; everything runs on tokio, and ends when
/// the last clone is dropped.
#[derive(Clone)]
pub struct Node(Arc<Running>);

struct Running {
    hub: Arc<Hub>,
    port: u16,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.hub.routes.stop_discovery();
        self.hub.end();
        self.hub.transport.hang_up();
    }
}

impl Node {
    /// Opens the network, and speaks to the devices that `store` says are of the home.
    pub async fn start(
        settings: NodeSettings,
        store: Arc<dyn Store>,
        services: Arc<dyn Services>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), TransportError> {
        let guests = Arc::new(Guests::default());
        let own_transport = settings.transport.public();
        let transport = Transport::open_at(
            &settings.transport,
            guests.clone(),
            settings.address,
            &settings.allowed,
        )?;
        let port = transport.port()?;
        let (sender, events) = mpsc::unbounded_channel();
        let hub = Arc::new(Hub::new(
            settings.introduction,
            (transport, own_transport, guests),
            store,
            services,
            sender,
        ));
        let node = Self(Arc::new(Running {
            hub: hub.clone(),
            port,
        }));
        hub.refresh().await;
        if settings.is_announced {
            match Discovery::start(port, &own_transport) {
                Ok((discovery, sightings)) => {
                    hub.routes.set_discovery(discovery);
                    hub.spawn(dial::watch(hub.clone(), sightings));
                }
                // The addresses that are known still lead to the others.
                Err(error) => tracing::warn!(%error, "cannot look for devices on the network"),
            }
        }
        hub.spawn(dial::welcome(hub.clone()));
        hub.spawn(dial::dial(hub.clone()));
        Ok((node, events))
    }

    /// The port on which it listens.
    pub fn port(&self) -> u16 {
        self.0.port
    }

    /// The list of devices of the store changed on this device: who may connect follows at
    /// once.
    pub fn devices_changed(&self) {
        let hub = self.0.hub.clone();
        self.0.hub.spawn(async move {
            hub.refresh().await;
            for session in hub.sessions() {
                session.look_again();
                hub.tell_changed(&session, Some(Part::Devices));
            }
        });
    }

    /// Replaces the friends' consoles that may connect, and the games that they may get.
    pub fn set_friends(&self, friends: Vec<Friend>) {
        self.0.hub.set_friends(friends);
    }

    /// Something else changed in the store: those connected are told.
    pub fn changed(&self) {
        for session in self.0.hub.sessions() {
            // A player who was added here makes saves of the others wanted.
            session.look_again();
            self.0.hub.tell_changed(&session, None);
        }
    }

    /// The player adds a device: this one looks for those that do too, and shows itself. When
    /// it is known which kind of device comes, no other may ask to pair.
    pub fn open_pairing(&self, awaited: Option<DeviceKind>) {
        self.0.hub.meeting.open(&self.0.hub, awaited);
    }

    /// Ends the pairing under way too. No event follows here.
    pub fn close_pairing(&self) {
        self.0.hub.meeting.close(&self.0.hub);
    }

    /// The player chose a device of [`Event::Candidates`]. It is ignored while another is being
    /// paired.
    pub fn pair(&self, with: CandidateId) {
        self.0.hub.meeting.pair(&self.0.hub, with);
    }

    /// The player typed the address of a device, for a network where none finds the others:
    /// one to pair with while pairing is open, and otherwise one of the home.
    pub fn pair_at(&self, address: SocketAddr) {
        let hub = &self.0.hub;
        if hub.meeting.is_open() {
            hub.meeting.pair_at(hub, address);
        } else {
            hub.routes.try_at(address);
        }
    }

    /// The player compared `digits`, those of [`Event::Compare`].
    pub fn answer_pairing(&self, digits: Digits, are_the_same: bool) {
        self.0.hub.meeting.answer(digits, are_the_same);
    }

    /// Brings a game from whichever device has this version, now or when one appears. The node
    /// forgets it when it stops: its user asks again at the next start. The console that sent
    /// it may give it too, whether it is of the home or that of a friend.
    pub fn fetch(&self, game: GameKey, sender: Option<PublicKey>) {
        self.0.hub.jobs.fetch(&self.0.hub, game, sender);
    }

    /// Stops bringing it. What was received stays, unless `forget`.
    pub fn stop_fetching(&self, game: &GameKey, forget: bool) {
        self.0.hub.jobs.stop(&self.0.hub, game, forget);
    }

    /// While true, games wait and saves go on: a game that uses the network is in front. Those
    /// that others fetch from here wait too.
    pub fn hold_games(&self, held: bool) {
        let hub = &self.0.hub;
        hub.jobs.hold(held);
        if !held {
            // They try again once they are told of something.
            for session in hub.sessions() {
                self.0.hub.tell_changed(&session, None);
            }
        }
    }

    /// One request to a device that is connected. A cover goes to the store, and the answer
    /// only says its size. A device that is not to know the whole list of devices gets its part
    /// of it, whatever `request` holds.
    pub async fn request(
        &self,
        device: &PublicKey,
        request: Request,
    ) -> Result<Answer, RequestError> {
        let hub = &self.0.hub;
        let session = hub.session_with(device).ok_or(RequestError::Offline)?;
        let role = session.peer.role;
        let request = match request {
            Request::Devices(_) if !role.is_keeper() => {
                // The list may have just changed.
                hub.refresh().await;
                Request::Devices(hub.statements_for(role))
            }
            request => request,
        };
        match request {
            Request::File { .. }
            | Request::SmallFiles { .. }
            | Request::BookPart(_)
            | Request::BookCover(_)
            | Request::Link { .. } => Err(RequestError::NotAlone),
            Request::Cover { game, size } => session::fetch_cover(hub, &session, game, size).await,
            request => {
                match &request {
                    Request::Ask { service, body }
                        if service.len() > SERVICE_LIMIT || body.len() > ASK_LIMIT =>
                    {
                        return Err(RequestError::TooLarge);
                    }
                    _ => {}
                }
                Ok(wire::ask(&session.connection, &request).await?.0)
            }
        }
    }

    /// Links a game to one of a console that is connected, whose player agreed to what `about`
    /// tells. `end` is linked upon [`Answer::Done`], until one side is dropped or the
    /// connection ends, and is dropped upon any other answer.
    pub async fn link(
        &self,
        device: &PublicKey,
        about: String,
        end: LinkEnd,
    ) -> Result<Answer, RequestError> {
        if about.len() > ASK_LIMIT {
            return Err(RequestError::TooLarge);
        }
        let hub = &self.0.hub;
        let session = hub.session_with(device).ok_or(RequestError::Offline)?;
        let request = Request::Link { about };
        let (answer, mut sending, mut receiving) =
            wire::open(&session.connection, &request).await?;
        if answer == Answer::Done {
            hub.spawn(async move {
                if let Err(error) = link::carry(end, &mut sending, &mut receiving).await {
                    tracing::warn!(%error, device = %session.peer.key, "a device misbehaves");
                    session.connection.close(Closing::Misbehaved);
                }
            });
        }
        Ok(answer)
    }

    /// Some bytes of a book of a device that is connected. The answer says how many there are;
    /// there are none when it is not [`Answer::Bytes`].
    pub async fn read(
        &self,
        device: &PublicKey,
        part: BookPart,
    ) -> Result<(Answer, Bytes), RequestError> {
        let request = Request::BookPart(part);
        self.ask_for_bytes(device, &request, part.length).await
    }

    /// The small cover of the book whose file has this digest, from a device that is connected:
    /// a JPEG, or no bytes for a book without one. [`Answer::Later`] when it cannot be made now.
    /// Whoever needs many asks for a few at once, else its other
    /// requests wait behind them. The rest is as in [`Node::read`].
    pub async fn book_cover(
        &self,
        device: &PublicKey,
        file: Digest,
    ) -> Result<(Answer, Bytes), RequestError> {
        let request = Request::BookCover(file);
        self.ask_for_bytes(device, &request, BOOK_COVER_LIMIT).await
    }

    async fn ask_for_bytes(
        &self,
        device: &PublicKey,
        request: &Request,
        most: u64,
    ) -> Result<(Answer, Bytes), RequestError> {
        let session = (self.0.hub.session_with(device)).ok_or(RequestError::Offline)?;
        let (answer, stream) = wire::ask(&session.connection, request).await?;
        let left = match answer {
            Answer::Bytes(length) if length <= most => length,
            Answer::Bytes(_) => return Err(RequestError::Misunderstood),
            _ => 0,
        };
        Ok((answer, Bytes { stream, left }))
    }

    /// Leaves the network, and returns once nothing reads or writes the store any more. The port
    /// is free a moment after the last clone is dropped.
    pub async fn stop(&self) {
        let hub = &self.0.hub;
        hub.routes.stop_discovery();
        hub.end();
        hub.leave().await;
    }
}
