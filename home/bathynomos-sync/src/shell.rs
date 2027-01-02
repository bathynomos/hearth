//! The end of the shell: it lets the program use the store, tells it what to do, and passes
//! on what happens.

mod sinks;
mod store;

use std::io;
use std::net::{Shutdown, SocketAddr};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use bathynomos_peer::{
    Answer, CandidateId, Digits, Event, Friend, GameKey, NodeSettings, PublicKey, Request,
    RequestError, Store,
};

use crate::frame::{End, Frame, FrameError, Kind};
use crate::link::{Load, Outbox, Pending, lock, read_within};
use crate::message::{Answered, Asked, Command, Linked, Start, Started};
use crate::pairing::Pairing;
use serde::Serialize;
use store::Server;

/// The socket of the program, in the runtime directory of the user.
pub const SOCKET_NAME: &str = "bathynomos-sync";

/// How long the program takes at most to start and to open the network.
const STARTING: Duration = Duration::from_secs(60);

/// How long a request to another device takes at most. The node gives up well before.
const REQUEST_TIME: Duration = Duration::from_secs(300);

/// Requests that wait for an answer at once.
const REQUESTS_AT_ONCE: usize = 64;

/// Notices that wait for the shell to read them. The program waits beyond.
const NOTICES: usize = 256;

/// How long the shell waits before it connects again: twice as long each time, since a
/// program that fails as it starts, or upon what a device sends, would do so for ever.
const FIRST_DELAY: Duration = Duration::from_millis(250);
const LONGEST_DELAY: Duration = Duration::from_secs(120);

/// A program that stood this long starts again at once.
const STANDING: Duration = Duration::from_secs(600);

/// Ends the program that the socket started, if one is there, and waits until it is gone. One
/// that was taken over ends by itself neither with its link nor when it is asked to, and would
/// stay on the network, or answer in the place of the next one: only whoever started it can end
/// it. In the image, this stops the unit `bathynomos-sync.service`. Blocks.
pub type Stop = Box<dyn Fn() -> io::Result<()> + Send>;

/// What the other programs of the console answer to other devices. Blocks.
pub trait Services: Send + Sync + 'static {
    /// What a program answers; `None` when nothing serves `service`.
    fn answer(&self, from: &PublicKey, service: &str, body: &str) -> Option<String>;

    /// The socket of the game to link to that of the console `from`, as
    /// `protocols/game-link.md` has it; `None` when no player agreed to what `about` tells.
    fn link(&self, from: &PublicKey, about: &str) -> Option<OwnedFd>;
}

/// What the program tells the shell.
#[derive(Clone, PartialEq, Debug)]
pub enum Notice {
    /// The program is on the network, on this port, and knows nothing but the store: friends,
    /// games to bring and games to hold are to be told again.
    Started {
        port: u16,
    },
    Event(Event),
    /// The program is gone, and nobody is connected any more. Another one is on its way.
    Ended,
}

/// The program, for as long as this is kept. Once it is dropped the program ends, a little
/// later: [`Self::end`] waits for it. Its methods are those of [`Node`](bathynomos_peer::Node), return at
/// once, and do nothing while the program is not there, which [`Notice::Started`] ends.
pub struct Client {
    shared: Arc<Shared>,
    notices: Sender<Notice>,
    keeper: Option<JoinHandle<io::Result<()>>>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// Told once the client is dropped.
    dropped: Condvar,
}

#[derive(Default)]
struct State {
    is_over: bool,
    link: Option<UnixStream>,
    session: Option<Session>,
}

/// A program that has started.
struct Session {
    outbox: Outbox,
    requests: Arc<Pending<Sender<Frame>>>,
    pairing: Pairing,
}

impl Client {
    /// Has the program started by connecting to `socket`, again each time that it ends. `stop`
    /// is called after each connection, and nothing connects again before it succeeds.
    pub fn start(
        socket: PathBuf,
        stop: Stop,
        settings: &NodeSettings,
        store: Arc<dyn Store>,
        services: Arc<dyn Services>,
    ) -> io::Result<(Self, Receiver<Notice>)> {
        let (notices, receiver) = async_channel::bounded(NOTICES);
        let shared = Arc::new(Shared::default());
        let link = Link {
            socket,
            stop,
            start: Start::new(settings),
            server: Arc::new(Server::new(store, services)),
            shared: Arc::clone(&shared),
            notices: notices.clone(),
        };
        let keeper = thread::Builder::new()
            .name("sync-link".to_owned())
            .spawn(move || link.keep())?;
        let client = Self {
            shared,
            notices,
            keeper: Some(keeper),
        };
        Ok((client, receiver))
    }

    /// Ends the program, and waits until it is gone and the store does nothing more for it: to
    /// do before the shell leaves, or starts another client, which the end of this one would
    /// otherwise stop. It fails when the program could not be stopped, and may still be there.
    /// Blocks.
    pub fn end(mut self) -> io::Result<()> {
        let keeper = self.keeper.take();
        drop(self);
        keeper.map_or(Ok(()), |keeper| {
            keeper
                .join()
                .map_err(|_| io::Error::other("the thread that keeps the program failed"))?
        })
    }

    pub fn devices_changed(&self) {
        self.tell(&Command::DevicesChanged);
    }

    pub fn set_friends(&self, friends: Vec<Friend>) {
        self.tell(&Command::SetFriends(friends));
    }

    pub fn changed(&self) {
        self.tell(&Command::Changed);
    }

    pub fn open_pairing(&self) {
        self.tell(&Command::OpenPairing);
    }

    pub fn close_pairing(&self) {
        self.tell(&Command::ClosePairing);
    }

    pub fn pair(&self, with: CandidateId) {
        self.tell(&Command::Pair(with));
    }

    pub fn pair_at(&self, address: SocketAddr) {
        self.tell(&Command::PairAt(address));
    }

    pub fn answer_pairing(&self, digits: Digits, are_the_same: bool) {
        self.tell(&Command::AnswerPairing {
            digits,
            are_the_same,
        });
    }

    pub fn fetch(&self, game: GameKey, sender: Option<PublicKey>) {
        self.tell(&Command::Fetch { game, sender });
    }

    pub fn stop_fetching(&self, game: GameKey, forget: bool) {
        self.tell(&Command::StopFetching { game, forget });
    }

    /// While true, games wait and saves go on: a game that uses the network is in front.
    /// Beside any other game, transfers go on, and give way by the weight of the program's
    /// slice, which gets less of the processor than a game.
    pub fn hold_games(&self, held: bool) {
        self.tell(&Command::HoldGames(held));
    }

    /// One request to a device that is connected. It leaves at once; what comes back is waited
    /// for without this client.
    pub fn request(
        &self,
        device: &PublicKey,
        request: Request,
    ) -> impl Future<Output = Result<Answer, RequestError>> + Send + use<> {
        let asked = Asked {
            device: *device,
            request,
        };
        answered(self.ask(Kind::Request, &asked, None))
    }

    /// Links the game at the other end of `socket` to one of a console that is connected, whose
    /// player agreed to what `about` tells. The link stands upon [`Answer::Done`]; `socket` is
    /// closed at its end, and upon any other answer.
    pub fn link(
        &self,
        device: &PublicKey,
        about: String,
        socket: OwnedFd,
    ) -> impl Future<Output = Result<Answer, RequestError>> + Send + use<> {
        let linked = Linked {
            device: *device,
            about,
        };
        answered(self.ask(Kind::Link, &linked, Some(socket)))
    }

    fn ask(
        &self,
        kind: Kind,
        asked: &impl Serialize,
        socket: Option<OwnedFd>,
    ) -> Result<Receiver<Frame>, RequestError> {
        let (sender, answer) = async_channel::bounded(1);
        let state = lock(&self.shared.state);
        let session = state.session.as_ref().ok_or(RequestError::Offline)?;
        let id = session.requests.add(sender).ok_or(RequestError::Lost)?;
        let frame = Frame::new(kind, id, asked).map_err(|_| {
            session.requests.take(id);
            RequestError::TooLarge
        })?;
        session.outbox.send(frame.with_file(socket));
        Ok(answer)
    }

    fn tell(&self, command: &Command) {
        let mut state = lock(&self.shared.state);
        let Some(session) = &mut state.session else {
            return;
        };
        if let Command::AnswerPairing {
            digits,
            are_the_same,
        } = command
        {
            session.pairing.answer(*digits, *are_the_same);
        }
        match Frame::new(Kind::Command, 0, command) {
            Ok(frame) => session.outbox.send(frame),
            Err(error) => tracing::error!(%error, "a command that bathynomos-sync cannot be told"),
        }
    }
}

/// Waits for the answer to what was sent.
async fn answered(sent: Result<Receiver<Frame>, RequestError>) -> Result<Answer, RequestError> {
    let answer = sent?;
    let in_time = async { answer.recv().await.map_err(|_| RequestError::Lost) };
    let too_late = async {
        async_io::Timer::after(REQUEST_TIME).await;
        Err(RequestError::Lost)
    };
    let frame = futures_lite::future::or(in_time, too_late).await?;
    frame
        .said::<Answered>()
        .map_err(|_| RequestError::Misunderstood)?
        .into()
}

impl Drop for Client {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        state.is_over = true;
        if let Some(link) = &state.link {
            // Fails when the program is already gone.
            let _ = link.shutdown(Shutdown::Both);
        }
        drop(state);
        self.shared.dropped.notify_all();
        self.notices.close();
    }
}

/// What the thread that reads the link holds.
struct Link {
    socket: PathBuf,
    stop: Stop,
    start: Start,
    server: Arc<Server>,
    shared: Arc<Shared>,
    notices: Sender<Notice>,
}

impl Link {
    /// Connects until the client is dropped. It fails when the last program could not be stopped.
    fn keep(&self) -> io::Result<()> {
        let mut delay = FIRST_DELAY;
        loop {
            let begin = Instant::now();
            let load = Arc::new(Load::default());
            let end = self.connect(&load);
            let has_started = {
                let mut state = lock(&self.shared.state);
                state.link = None;
                if let Some(session) = state.session.take() {
                    session.requests.end();
                    true
                } else {
                    false
                }
            };
            if let Err(error) = &end
                && !self.is_dropped_within(Duration::ZERO)
            {
                tracing::warn!(%error, "bathynomos-sync is gone, and is started again");
            }
            let mut stopped = (self.stop)();
            if has_started {
                // Fails once the client is dropped.
                let _ = self.notices.send_blocking(Notice::Ended);
            }
            while let Err(error) = &stopped {
                tracing::error!(%error, "bathynomos-sync cannot be stopped");
                let is_dropped = self.is_dropped_within(LONGEST_DELAY);
                stopped = (self.stop)();
                if is_dropped {
                    break;
                }
            }
            // The next program finds nothing of this one under way in the store.
            load.wait_calls();
            stopped?;
            if begin.elapsed() >= STANDING {
                delay = FIRST_DELAY;
            }
            if self.is_dropped_within(delay) {
                return Ok(());
            }
            delay = (delay * 2).min(LONGEST_DELAY);
        }
    }

    fn is_dropped_within(&self, delay: Duration) -> bool {
        let (state, _) = self
            .shared
            .dropped
            .wait_timeout_while(lock(&self.shared.state), delay, |state| !state.is_over)
            .unwrap_or_else(PoisonError::into_inner);
        state.is_over
    }

    /// Serves one program until its end.
    fn connect(&self, load: &Arc<Load>) -> Result<(), FrameError> {
        let link = UnixStream::connect(&self.socket)?;
        {
            let mut state = lock(&self.shared.state);
            if state.is_over {
                return Ok(());
            }
            state.link = Some(link.try_clone()?);
        }
        let outbox = Outbox::open(link.try_clone()?)?;
        let end = self.serve(&link, &outbox, load);
        // Those who still answer a call hold the outbox, which alone would keep the program.
        let _ = link.shutdown(Shutdown::Both);
        end
    }

    fn serve(
        &self,
        link: &UnixStream,
        outbox: &Outbox,
        load: &Arc<Load>,
    ) -> Result<(), FrameError> {
        outbox.send(Frame::new(Kind::Start, 0, &self.start)?);
        let requests = Arc::new(Pending::new(REQUESTS_AT_ONCE));
        let begin = Instant::now();
        let mut has_started = false;
        loop {
            // The node reads the store before the program has started.
            let limit = (!has_started).then(|| STARTING.saturating_sub(begin.elapsed()));
            let frame = read_within(link, End::Shell, limit)?;
            match frame.kind {
                Kind::Started if !has_started => {
                    let port = match frame.said()? {
                        Started::Port(port) => port,
                        Started::Failed(error) => return Err(io::Error::other(error).into()),
                    };
                    has_started = true;
                    lock(&self.shared.state).session = Some(Session {
                        outbox: outbox.clone(),
                        requests: Arc::clone(&requests),
                        pairing: Pairing::default(),
                    });
                    self.notify(Notice::Started { port })?;
                }
                Kind::Event => {
                    let event: Event = frame.said()?;
                    let is_sound = lock(&self.shared.state)
                        .session
                        .as_mut()
                        .is_some_and(|session| session.pairing.hear(&event));
                    if !is_sound {
                        return Err(FrameError::OutOfTurn);
                    }
                    self.notify(Notice::Event(event))?;
                }
                Kind::Call | Kind::Ask => {
                    let held = load.hold(&frame).ok_or(FrameError::OutOfTurn)?;
                    self.server.answer(frame, held, outbox.clone());
                }
                Kind::Answer => {
                    let waiter = requests.take(frame.id).ok_or(FrameError::OutOfTurn)?;
                    // Refused by a request that was given up.
                    let _ = waiter.try_send(frame);
                }
                _ => return Err(FrameError::OutOfTurn),
            }
        }
    }

    fn notify(&self, notice: Notice) -> Result<(), FrameError> {
        self.notices
            .send_blocking(notice)
            .map_err(|_| FrameError::Ended)
    }
}
