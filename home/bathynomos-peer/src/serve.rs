//! Answering the other devices, each by the rights that follow from what it is at that
//! moment.
//!
//! | | Console | Home service | Application | Friend's console |
//! |---|---|---|---|---|
//! | The list of devices | whole | whole | consoles and home services, from a console alone | |
//! | Players, saves, lists of games, files | yes | yes | | the games sent to it |
//! | Sending a game here | yes | yes | | yes |
//! | Removing a game | yes | | | |
//! | Books | yes | | yes | |
//! | Places in the books | | | yes | |
//! | Asking a program | yes | yes | yes | yes |
//! | Linking two games | yes | | | yes |

use std::fs::{File, Metadata};
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::sync::Arc;
use std::time::Duration;

use quinn::{RecvStream, SendStream, VarInt};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::books::{BookCover, BookKeeper};
use crate::devices::{DeviceKind, Statements};
use crate::games;
use crate::hub::{Hub, Peer, Role};
use crate::link::{self, LinkEnd};
use crate::message::{
    ANSWER_LIMIT, ASK_LIMIT, Answer, BOOK_COVER_LIMIT, COVER_LIMIT, REQUEST_LIMIT, Request,
    SERVICE_LIMIT,
};
use crate::node::Part;
use crate::session::Session;
use crate::store::{Item, SMALL_FILES_COUNT, Store, StoreError, StoreResult};
use crate::transport::Closing;
use crate::wire::{self, CHUNK, WireError, time_for};

/// How long a request waits for the lists of devices to be exchanged.
const PATIENCE: Duration = Duration::from_secs(20);

/// Bytes of a request that many of may be read at once.
const SMALL: usize = 2 * ASK_LIMIT;

/// Requests for small files that are answered at once to a connection, each held whole: one for
/// saves, which wait for no game, and one for each game that is fetched at once.
const SMALL_FILES_OF_SAVES: usize = 1;
const SMALL_FILES_OF_GAMES: usize = games::AT_ONCE;

/// What follows an answer in its stream.
enum Body {
    Nothing,
    Bytes(Vec<u8>),
    File(Opened, Haste),
    SmallFiles(Vec<u8>, Haste),
    /// Packets, which also come the other way.
    Link(LinkEnd),
}

/// The bytes of a file that are to be sent.
struct Opened {
    file: File,
    /// What it was before any was read.
    before: Metadata,
    left: u64,
}

impl Opened {
    /// The bytes from `offset` on, `length` at most; `None` past the end.
    fn new(mut file: File, offset: u64, length: u64) -> io::Result<Option<Self>> {
        let before = file.metadata()?;
        let Some(left) = before.len().checked_sub(offset) else {
            return Ok(None);
        };
        file.seek(SeekFrom::Start(offset))?;
        Ok(Some(Self {
            file,
            before,
            left: left.min(length),
        }))
    }

    /// The last ones only come from a file that nothing wrote in meanwhile: whoever receives
    /// them all does not have half of one content and half of another.
    fn next(&mut self) -> io::Result<Vec<u8>> {
        let wanted = self.left.min(CHUNK as u64);
        let mut bytes = Vec::with_capacity(CHUNK);
        (&mut self.file).take(wanted).read_to_end(&mut bytes)?;
        self.left -= wanted;
        if (bytes.len() as u64) < wanted || self.left == 0 && self.has_changed()? {
            return Err(io::Error::other("a file changed while it was sent"));
        }
        Ok(bytes)
    }

    fn has_changed(&self) -> io::Result<bool> {
        let now = self.file.metadata()?;
        Ok(now.len() != self.before.len() || now.modified()? != self.before.modified()?)
    }
}

/// Which bytes go first, also among those of the same moment. All go behind the messages.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Haste {
    /// Saves, and books, for which someone waits.
    Soon,
    /// Games, which also stop while another in front uses the network.
    Later,
}

impl Haste {
    fn of(item: &Item) -> Self {
        match item {
            Item::Save(_) => Self::Soon,
            Item::Game(_) => Self::Later,
        }
    }
}

/// What the answers to one connection may hold in memory.
struct Room {
    large_requests: Semaphore,
    files_of_saves: Semaphore,
    files_of_games: Semaphore,
}

impl Room {
    fn new() -> Self {
        Self {
            large_requests: Semaphore::new(1),
            files_of_saves: Semaphore::new(SMALL_FILES_OF_SAVES),
            files_of_games: Semaphore::new(SMALL_FILES_OF_GAMES),
        }
    }

    fn for_files_of(&self, item: &Item) -> &Semaphore {
        match item {
            Item::Save(_) => &self.files_of_saves,
            Item::Game(_) => &self.files_of_games,
        }
    }
}

impl From<Answer> for (Answer, Body) {
    fn from(answer: Answer) -> Self {
        (answer, Body::Nothing)
    }
}

/// The stream of an answer. Left before its end, for any reason, it says so: otherwise what
/// was written would go on, and end as if it were whole.
struct Sending {
    stream: SendStream,
    is_whole: bool,
}

impl Sending {
    fn finish(mut self) -> Result<(), WireError> {
        self.is_whole = true;
        self.stream.finish().map_err(WireError::lost)
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        if !self.is_whole {
            // It fails once the connection has ended, which says the same.
            let _is_told = self.stream.reset(VarInt::from_u32(0));
        }
    }
}

/// Answers the requests of the other end until the connection ends.
pub(crate) async fn serve(hub: Arc<Hub>, session: Arc<Session>) {
    let places = hub.answering(&session.peer.key);
    let room = Arc::new(Room::new());
    loop {
        let Ok(place) = places.clone().acquire_owned().await else {
            return;
        };
        let Ok((sending, receiving)) = session.connection.streams().accept_bi().await else {
            return;
        };
        let (host, session, room) = (hub.clone(), session.clone(), room.clone());
        hub.spawn(async move {
            let sending = Sending {
                stream: sending,
                is_whole: false,
            };
            match reply(&host, &session, &room, sending, receiving).await {
                Ok(()) => {}
                Err(WireError::Lost(error)) => tracing::debug!(%error, "an answer was cut"),
                Err(error) => {
                    tracing::warn!(%error, device = %session.peer.key, "a device misbehaves");
                    session.connection.close(Closing::Misbehaved);
                }
            }
            drop(place);
        });
    }
}

async fn reply(
    hub: &Arc<Hub>,
    session: &Session,
    room: &Room,
    mut sending: Sending,
    mut receiving: RecvStream,
) -> Result<(), WireError> {
    let text =
        wire::receive_request(&mut receiving, REQUEST_LIMIT, SMALL, &room.large_requests).await?;
    let request = Request::read(&text)?;
    // Kept until the bytes are sent.
    let _place = match &request {
        Some(Request::SmallFiles { item, .. }) => room.for_files_of(item).acquire().await.ok(),
        _ => None,
    };
    let (answer, body) = match request {
        Some(request) => answer(hub, session, request).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "cannot answer a device");
            Answer::Failed.into()
        }),
        None => Answer::Unsupported.into(),
    };
    match wire::send(&mut sending.stream, &answer, ANSWER_LIMIT).await {
        // Nothing of it was sent.
        Err(WireError::TooLarge(size)) => {
            tracing::warn!(size, "an answer is too large");
            wire::send(&mut sending.stream, &Answer::Failed, ANSWER_LIMIT).await?;
        }
        sent => sent?,
    }
    match body {
        Body::Nothing => {}
        Body::Bytes(bytes) => timeout(
            time_for(bytes.len() as u64),
            sending.stream.write_all(&bytes),
        )
        .await
        .map_err(WireError::lost)?
        .map_err(WireError::lost)?,
        Body::File(opened, haste) => {
            timeout(
                time_for(opened.left),
                send_file(hub, &mut sending.stream, opened, haste),
            )
            .await
            .map_err(WireError::lost)??;
        }
        Body::SmallFiles(bytes, haste) => {
            timeout(
                time_for(bytes.len() as u64),
                send_small_files(hub, &mut sending.stream, &bytes, haste),
            )
            .await
            .map_err(WireError::lost)??;
        }
        Body::Link(end) => link::carry(end, &mut sending.stream, &mut receiving).await?,
    }
    sending.finish()
}

fn put_behind(stream: &SendStream, haste: Haste) -> Result<(), WireError> {
    let priority = match haste {
        Haste::Soon => -1,
        Haste::Later => -2,
    };
    stream.set_priority(priority).map_err(WireError::lost)
}

/// Fails for a game while another in front uses the network.
fn check_not_held(hub: &Hub, haste: Haste) -> Result<(), WireError> {
    if haste == Haste::Later && hub.jobs.are_held() {
        return Err(WireError::lost("a game in front uses the network"));
    }
    Ok(())
}

async fn send_small_files(
    hub: &Hub,
    stream: &mut SendStream,
    bytes: &[u8],
    haste: Haste,
) -> Result<(), WireError> {
    put_behind(stream, haste)?;
    for chunk in bytes.chunks(CHUNK) {
        check_not_held(hub, haste)?;
        stream.write_all(chunk).await.map_err(WireError::lost)?;
    }
    Ok(())
}

async fn send_file(
    hub: &Hub,
    stream: &mut SendStream,
    mut opened: Opened,
    haste: Haste,
) -> Result<(), WireError> {
    put_behind(stream, haste)?;
    while opened.left > 0 {
        check_not_held(hub, haste)?;
        let read = hub.blocking(move || {
            let bytes = opened.next()?;
            Ok((opened, bytes))
        });
        let (back, bytes) = read.await.map_err(WireError::lost)?;
        opened = back;
        stream.write_all(&bytes).await.map_err(WireError::lost)?;
    }
    Ok(())
}

async fn answer(
    hub: &Arc<Hub>,
    session: &Session,
    request: Request,
) -> StoreResult<(Answer, Body)> {
    let is_first = matches!(request, Request::Devices(_) | Request::Changed);
    if !is_first && timeout(PATIENCE, session.meeting()).await.is_err() {
        return Ok(Answer::Failed.into());
    }
    // Looked up after the wait: the device may just have been removed.
    let Some(peer) = hub.peer(&session.connection.peer) else {
        return Ok(Answer::Refused.into());
    };
    if !may_ask(hub, &peer, &request) {
        return Ok(Answer::Refused.into());
    }
    let answer = match request {
        Request::Changed => {
            session.look();
            Answer::Done
        }
        Request::Devices(statements) => learn_devices(hub, session, statements).await?,
        Request::Overview => Answer::Overview(hub.store(|store| store.overview()).await?),
        Request::Players => Answer::Players(hub.store(|store| store.players()).await?),
        Request::Marks => Answer::Marks(hub.store(|store| store.marks()).await?),
        Request::Layouts => Answer::Layouts(hub.store(|store| store.layouts()).await?),
        Request::Saves => Answer::Saves(hub.store(|store| store.saves()).await?),
        Request::EarlierSaves(of) => {
            Answer::EarlierSaves(hub.store(move |store| store.earlier_saves(&of)).await?)
        }
        Request::Games(device) => {
            Answer::Games(hub.store(move |store| store.games(&device)).await?)
        }
        Request::Wanted => Answer::Wanted(hub.store(|store| store.wanted()).await?),
        Request::Offer(Item::Game(_))
        | Request::SmallFiles {
            item: Item::Game(_),
            ..
        } if hub.jobs.are_held() => Answer::Failed,
        Request::Offer(item) => Answer::Offer(hub.store(move |store| store.offer(&item)).await?),
        Request::File {
            item,
            digest,
            offset,
        } => {
            let of = item.clone();
            let opened = hub.store(move |store| {
                Ok(Opened::new(store.source(&of, &digest)?, offset, u64::MAX)?)
            });
            return Ok(match opened.await {
                Ok(Some(opened)) => (
                    Answer::Bytes(opened.left),
                    Body::File(opened, Haste::of(&item)),
                ),
                Ok(None) | Err(StoreError::Gone) => Answer::Gone.into(),
                Err(error) => return Err(error),
            });
        }
        Request::SmallFiles { item, digests } => {
            if digests.len() > SMALL_FILES_COUNT {
                return Ok(Answer::Refused.into());
            }
            let of = item.clone();
            let read = hub.store(move |store| store.small_files(&of, &digests));
            return Ok(match read.await {
                Ok(bytes) => (
                    Answer::Bytes(bytes.len() as u64),
                    Body::SmallFiles(bytes, Haste::of(&item)),
                ),
                Err(StoreError::Gone) => Answer::Gone.into(),
                Err(error) => return Err(error),
            });
        }
        Request::Cover { game, size } => {
            let cover = hub.store(move |store| store.cover(&game, size)).await?;
            return Ok(match cover {
                Some(image) if image.len() as u64 <= COVER_LIMIT => {
                    (Answer::Bytes(image.len() as u64), Body::Bytes(image))
                }
                _ => Answer::Gone.into(),
            });
        }
        Request::TakeGame(game) => {
            let of = game.clone();
            let is_taken = change_games(hub, move |store| store.take_game(&peer.key, &of)).await?;
            if is_taken {
                let friend = (peer.role == Role::Friend).then_some(peer.key);
                hub.jobs.fetch(hub, game, friend);
            }
            yes_or_no(is_taken)
        }
        Request::KeepsGame(game) => {
            yes_or_no(hub.store(move |store| store.keeps_game(&game)).await?)
        }
        Request::RemoveGame(game) => {
            yes_or_no(change_games(hub, move |store| store.remove_game(&game)).await?)
        }
        Request::Books { known, from } => {
            let list = ask_books(hub, move |books| books.list(known.as_ref(), from));
            list.await?.map_or(Answer::Unsupported, Answer::Books)
        }
        Request::Book(book) => match ask_books(hub, move |books| books.details(&book)).await? {
            Some(details) => details.map_or(Answer::Gone, Answer::Book),
            None => Answer::Unsupported,
        },
        Request::Places { known } => {
            let places = ask_books(hub, move |books| books.places(&peer.key, known.as_ref()));
            match places.await? {
                Some(places) => places.map_or(Answer::NoReader, Answer::Places),
                None => Answer::Unsupported,
            }
        }
        Request::MovePlace(asked) => {
            if !asked.to.is_none_or(|place| place.is_sound()) {
                return Ok(Answer::Refused.into());
            }
            let moved = ask_books(hub, move |books| books.move_place(&peer.key, &asked));
            match moved.await {
                Ok(Some(moved)) => moved.map_or(Answer::NoReader, Answer::PlaceMoved),
                Ok(None) => Answer::Unsupported,
                Err(StoreError::Gone) => Answer::Gone,
                Err(error) => return Err(error),
            }
        }
        Request::BookPart(part) => {
            let opened = ask_books(hub, move |books| {
                Ok(Opened::new(
                    books.open(&part.file)?,
                    part.offset,
                    part.length,
                )?)
            });
            return Ok(match opened.await {
                Ok(Some(Some(opened))) => {
                    (Answer::Bytes(opened.left), Body::File(opened, Haste::Soon))
                }
                Ok(Some(None)) => Answer::Bytes(0).into(),
                Ok(None) => Answer::Unsupported.into(),
                Err(StoreError::Gone) => Answer::Gone.into(),
                Err(error) => return Err(error),
            });
        }
        Request::BookCover(file) => {
            let cover = ask_books(hub, move |books| books.cover(&file));
            return Ok(match cover.await {
                Ok(Some(BookCover::Missing)) => Answer::Bytes(0).into(),
                Ok(Some(BookCover::Later)) => Answer::Later.into(),
                Ok(Some(BookCover::Picture(cover))) => {
                    if cover.len() as u64 > BOOK_COVER_LIMIT {
                        tracing::warn!(size = cover.len(), "the cover of a book is too large");
                        return Ok(Answer::Failed.into());
                    }
                    (Answer::Bytes(cover.len() as u64), Body::Bytes(cover))
                }
                Ok(None) => Answer::Unsupported.into(),
                Err(StoreError::Gone) => Answer::Gone.into(),
                Err(error) => return Err(error),
            });
        }
        Request::Ask { service, body } => {
            if service.len() > SERVICE_LIMIT || body.len() > ASK_LIMIT {
                return Ok(Answer::Refused.into());
            }
            let services = hub.services.clone();
            let told = hub
                .blocking(move || Ok(services.answer(&peer.key, &service, &body)))
                .await?;
            match told {
                Some(text) if text.len() <= ASK_LIMIT => Answer::Told(text),
                Some(text) => {
                    tracing::warn!(size = text.len(), "the answer of a program is too large");
                    Answer::Failed
                }
                None => Answer::Unsupported,
            }
        }
        Request::Link { about } => {
            if about.len() > ASK_LIMIT {
                return Ok(Answer::Refused.into());
            }
            let services = hub.services.clone();
            let end = hub
                .blocking(move || Ok(services.link(&peer.key, &about)))
                .await?;
            return Ok(end.map_or_else(|| Answer::No.into(), |end| (Answer::Done, Body::Link(end))));
        }
    };
    Ok(answer.into())
}

fn may_ask(hub: &Hub, peer: &Peer, request: &Request) -> bool {
    match request {
        Request::Ask { .. } | Request::Changed => true,
        Request::Devices(_) => matches!(peer.role, Role::Member(_)),
        Request::TakeGame(_) => peer.role.is_keeper() || peer.role == Role::Friend,
        Request::Link { .. } => {
            peer.role == Role::Member(DeviceKind::Console) || peer.role == Role::Friend
        }
        Request::RemoveGame(_) => peer.role == Role::Member(DeviceKind::Console),
        Request::Books { .. } | Request::Book(_) | Request::BookPart(_) | Request::BookCover(_) => {
            matches!(
                peer.role,
                Role::Member(DeviceKind::Console | DeviceKind::Application)
            )
        }
        Request::Places { .. } | Request::MovePlace(_) => {
            peer.role == Role::Member(DeviceKind::Application)
        }
        Request::Offer(item) | Request::File { item, .. } | Request::SmallFiles { item, .. } => {
            peer.role.is_keeper() || (peer.role == Role::Friend && hub.was_sent(peer.key, item))
        }
        Request::Overview
        | Request::Players
        | Request::Marks
        | Request::Layouts
        | Request::Saves
        | Request::EarlierSaves(_)
        | Request::Games(_)
        | Request::Wanted
        | Request::Cover { .. }
        | Request::KeepsGame(_) => peer.role.is_keeper(),
    }
}

/// Takes in the list of the other device before this one gives its own, which then holds a
/// removal that the other brought.
async fn learn_devices(
    hub: &Arc<Hub>,
    session: &Session,
    statements: Statements,
) -> StoreResult<Answer> {
    let ((), learnt) = hub
        .give(Part::Devices, move |store| store.learn_devices(statements))
        .await?;
    if learnt {
        hub.took_in(Part::Devices, &session.connection.peer).await;
    }
    Ok(match hub.peer(&session.connection.peer) {
        Some(peer) => Answer::Devices(hub.statements_for(peer.role)),
        None => Answer::Refused,
    })
}

/// Asks something of the books of this device; `None` when it keeps none.
async fn ask_books<T: Send + 'static>(
    hub: &Hub,
    ask: impl FnOnce(&dyn BookKeeper) -> StoreResult<T> + Send + 'static,
) -> StoreResult<Option<T>> {
    let services = hub.services.clone();
    hub.blocking(move || services.books().map(ask).transpose())
        .await
}

/// Does what another device asks of the games of this one. Those connected are told of the new
/// list, the device that asked included.
async fn change_games(
    hub: &Arc<Hub>,
    change: impl FnOnce(&dyn Store) -> StoreResult<bool> + Send + 'static,
) -> StoreResult<bool> {
    let (is_done, is_new) = hub.give(Part::Games, change).await?;
    if is_new {
        hub.took_in(Part::Games, &hub.own_transport).await;
    }
    Ok(is_done)
}

fn yes_or_no(is_so: bool) -> Answer {
    if is_so { Answer::Yes } else { Answer::No }
}
