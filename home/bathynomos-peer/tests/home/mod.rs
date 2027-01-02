//! A home for the tests of this crate: devices whose stores are kept in memory, but for the
//! bytes of files, and a relay that cuts what goes between two of them.

#![allow(dead_code, reason = "each test program uses a part of it")]

pub mod relay;
pub mod store;

use std::fs::File;
use std::io::Read as _;
use std::io::Write as _;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bathynomos_id::{GameId, ProfileId};
use bathynomos_peer::{
    BookCover, BookDetails, BookFile, BookFormat, BookId, BookKeeper, BookList, BookPlace,
    BookShelf, ChosenReader, Device, DeviceKind, Digits, Event, Friend, GameKey, Introduction,
    KeptPlace, LinkEnd, ListedBook, ListedSeries, Moved, Node, NodeSettings, Place, PlaceList,
    PlaceMove, PublicKey, SecretKey, Services, StoreError, StoreResult,
};
use bathynomos_save::Digest;
use tempfile::NamedTempFile;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::timeout;

use store::MemoryStore;

pub type Error = Box<dyn std::error::Error>;
pub type TestResult = Result<(), Error>;

/// How long anything may take. Nothing waits for it to pass unless a test fails.
pub const LIMIT: Duration = Duration::from_secs(30);

/// A device, whose node can stop and start again at the same address.
pub struct Member {
    pub key: SecretKey,
    pub transport: SecretKey,
    pub kind: DeviceKind,
    pub name: String,
    pub store: Arc<MemoryStore>,
    /// Its one book, if it keeps books, given once it is on.
    pub book: Option<OneBook>,
    address: SocketAddr,
    is_announced: bool,
    running: Option<(Node, UnboundedReceiver<Event>)>,
}

impl Member {
    /// A console that is on.
    pub async fn console(name: &str) -> Result<Self, Error> {
        Self::new(name, DeviceKind::Console).await
    }

    pub async fn new(name: &str, kind: DeviceKind) -> Result<Self, Error> {
        let mut member = Self::off(name, kind)?;
        member.start().await?;
        Ok(member)
    }

    pub fn off(name: &str, kind: DeviceKind) -> Result<Self, Error> {
        let key = SecretKey::generate()?;
        Ok(Self {
            store: Arc::new(MemoryStore::new(SecretKey::from_pkcs8(key.to_pkcs8())?)?),
            key,
            transport: SecretKey::generate()?,
            kind,
            name: name.to_owned(),
            book: None,
            address: SocketAddr::from(([127, 0, 0, 1], 0)),
            is_announced: false,
            running: None,
        })
    }

    /// Makes it look for the others with DNS-SD once it is on.
    pub fn announced(mut self) -> Self {
        self.is_announced = true;
        self.address = SocketAddr::from(([0, 0, 0, 0], 0));
        self
    }

    pub async fn start(&mut self) -> TestResult {
        // Where the others knew it before it stopped, once the port is free again.
        let freed = async {
            while std::net::UdpSocket::bind(self.address).is_err() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(LIMIT, freed).await?;
        let settings = NodeSettings {
            transport: SecretKey::from_pkcs8(self.transport.to_pkcs8())?,
            introduction: Introduction::new(&self.key, &self.transport, self.kind, &self.name),
            address: self.address,
            is_announced: self.is_announced,
            allowed: Vec::new(),
        };
        let services = Arc::new(Given {
            books: self.book.clone(),
        });
        let (node, events) = Node::start(settings, self.store.clone(), services).await?;
        self.address.set_port(node.port());
        self.running = Some((node, events));
        Ok(())
    }

    pub async fn stop(&mut self) {
        if let Some((node, _)) = self.running.take() {
            node.stop().await;
        }
    }

    pub fn node(&self) -> Result<&Node, Error> {
        let (node, _) = self.running.as_ref().ok_or("the device is off")?;
        Ok(node)
    }

    pub fn id(&self) -> PublicKey {
        self.key.public()
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn device(&self) -> Device {
        Device {
            key: self.id(),
            transport: self.transport.public(),
            proof: Introduction::new(&self.key, &self.transport, self.kind, &self.name).proof,
            kind: self.kind,
            name: self.name.clone(),
            version: 1,
        }
    }

    /// As a friend that may get `games`.
    pub fn as_friend(&self, games: &[GameKey]) -> Friend {
        Friend {
            games: games.iter().cloned().collect(),
            key: self.id(),
            transport: self.transport.public(),
            name: self.name.clone(),
        }
    }

    /// Signs the entry of another device, as its player confirmed it here.
    pub fn sign(&self, other: &Device) -> TestResult {
        self.store.with_devices(|list| list.add(&self.key, other))?;
        if let Ok(node) = self.node() {
            node.devices_changed();
        }
        Ok(())
    }

    pub fn remove(&self, other: &PublicKey) -> TestResult {
        self.store
            .with_devices(|list| list.remove(&self.key, other))?;
        if let Ok(node) = self.node() {
            node.devices_changed();
        }
        Ok(())
    }

    /// The first event that `pick` takes; those before it are dropped.
    pub async fn wait_for<T>(
        &mut self,
        what: &str,
        mut pick: impl FnMut(Event) -> Option<T>,
    ) -> Result<T, Error> {
        let name = &self.name;
        let (_, events) = self.running.as_mut().ok_or("the device is off")?;
        let waiting = async {
            while let Some(event) = events.recv().await {
                if let Some(picked) = pick(event) {
                    return Some(picked);
                }
            }
            None
        };
        let waited = timeout(LIMIT, waiting).await;
        waited
            .ok()
            .flatten()
            .ok_or_else(|| format!("{name}: {what} never came").into())
    }

    /// Waits until the store is as `is_so` wants, which only events change.
    pub async fn wait_until(
        &mut self,
        what: &str,
        mut is_so: impl FnMut(&MemoryStore) -> bool,
    ) -> TestResult {
        let store = self.store.clone();
        if is_so(&store) {
            return Ok(());
        }
        self.wait_for(what, |_| is_so(&store).then_some(())).await
    }

    pub async fn wait_online(&mut self, other: &PublicKey) -> TestResult {
        self.wait_for("the other device", |event| {
            matches!(event, Event::Online { device, .. } if device == *other).then_some(())
        })
        .await
    }

    pub async fn wait_offline(&mut self, other: &PublicKey) -> TestResult {
        self.wait_for("the end of the connection", |event| {
            matches!(event, Event::Offline { device } if device == *other).then_some(())
        })
        .await
    }

    pub async fn wait_digits(&mut self) -> Result<(Digits, Introduction), Error> {
        self.wait_for("the digits", |event| match event {
            Event::Compare { digits, with } => Some((digits, *with)),
            _ => None,
        })
        .await
    }
}

/// Pairs two devices that are off, or on, without their players.
pub fn introduce(one: &Member, other: &Member) -> TestResult {
    one.sign(&other.device())?;
    other.sign(&one.device())
}

/// Connects two devices of a home that are on.
pub async fn connect(one: &mut Member, other: &mut Member) -> TestResult {
    one.node()?.pair_at(other.address());
    let (one_id, other_id) = (one.id(), other.id());
    one.wait_online(&other_id).await?;
    other.wait_online(&one_id).await
}

/// Two devices of a home that are connected.
pub async fn two_connected() -> Result<(Member, Member), Error> {
    let mut one = Member::console("One").await?;
    let mut other = Member::console("Other").await?;
    introduce(&one, &other)?;
    connect(&mut one, &mut other).await?;
    Ok((one, other))
}

/// The program `echo` says back what it is told, in capitals; `long` says too much.
struct Given {
    books: Option<OneBook>,
}

/// Who reads [`OneBook`] on every device.
pub const READER: ChosenReader = ChosenReader(1);

/// Keeps one book, and one place in it.
#[derive(Clone)]
pub struct OneBook {
    pub file: Arc<NamedTempFile>,
    digest: Digest,
    list: BookList,
    place: Arc<Mutex<Option<Place>>>,
}

impl OneBook {
    pub fn new(content: &[u8]) -> Result<Self, Error> {
        let mut file = NamedTempFile::new()?;
        file.write_all(content)?;
        Ok(Self {
            file: Arc::new(file),
            digest: Digest::of(content),
            list: list_of(content),
            place: Arc::default(),
        })
    }
}

/// What a device tells that keeps one book, of this content.
pub fn list_of(content: &[u8]) -> BookList {
    let digest = Digest::of(content);
    let book = ListedBook {
        id: digest,
        file: BookFile {
            digest,
            size: content.len() as u64,
        },
        format: BookFormat::Text,
        number: "1".to_owned(),
        is_chapter: false,
        title: "The Tower".to_owned(),
        is_right_to_left: None,
    };
    BookList {
        version: digest,
        series: vec![ListedSeries {
            title: "Lantern".to_owned(),
            edition: None,
            shelf: BookShelf::Novels,
            authors: vec!["A. Author".to_owned()],
            year: None,
            books: vec![book],
        }],
        next: None,
    }
}

pub fn kept(place: Place) -> KeptPlace {
    KeptPlace {
        place,
        version: Digest::of(&place.part.to_le_bytes()),
    }
}

impl BookKeeper for OneBook {
    fn list(&self, known: Option<&Digest>, from: usize) -> StoreResult<Option<BookList>> {
        let mut list = self.list.clone();
        if from > 0 || known == Some(&list.version) {
            list.series.clear();
        }
        Ok(Some(list))
    }

    fn details(&self, book: &BookId) -> StoreResult<Option<BookDetails>> {
        Ok((self.digest == *book).then(BookDetails::default))
    }

    fn open(&self, digest: &Digest) -> StoreResult<File> {
        if self.digest != *digest {
            return Err(StoreError::Gone);
        }
        Ok(self.file.reopen()?)
    }

    /// Its whole file stands for its cover.
    fn cover(&self, digest: &Digest) -> StoreResult<BookCover> {
        let mut cover = Vec::new();
        self.open(digest)?.read_to_end(&mut cover)?;
        Ok(BookCover::Picture(cover))
    }

    fn places(
        &self,
        _device: &PublicKey,
        _known: Option<&Digest>,
    ) -> StoreResult<Option<PlaceList>> {
        let place = *self.place.lock().unwrap_or_else(PoisonError::into_inner);
        let places = place.map(|place| BookPlace {
            book: self.digest,
            kept: kept(place),
        });
        Ok(Some(PlaceList {
            reader: READER,
            version: self.digest,
            places: places.into_iter().collect(),
        }))
    }

    fn move_place(&self, _device: &PublicKey, asked: &PlaceMove) -> StoreResult<Option<Moved>> {
        if asked.book != self.digest {
            return Err(StoreError::Gone);
        }
        let mut place = self.place.lock().unwrap_or_else(PoisonError::into_inner);
        let is_done = place.map(|place| kept(place).version) == asked.from;
        if is_done {
            *place = asked.to;
        }
        Ok((asked.reader == READER).then_some(Moved {
            is_done,
            kept: place.map(kept),
        }))
    }
}

impl Services for Given {
    fn books(&self) -> Option<&dyn BookKeeper> {
        self.books.as_ref().map(|books| books as &dyn BookKeeper)
    }

    fn answer(&self, _from: &PublicKey, service: &str, body: &str) -> Option<String> {
        match service {
            "echo" => Some(body.to_uppercase()),
            "long" => Some("x".repeat(bathynomos_peer::ASK_LIMIT + 1)),
            _ => None,
        }
    }

    /// Links to a game that sends a few packets and leaves, or sends back each packet.
    fn link(&self, _from: &PublicKey, about: &str) -> Option<LinkEnd> {
        let (mut own, game) = (!about.is_empty()).then(LinkEnd::pair)?;
        let leaves = about == "a game that leaves";
        tokio::spawn(async move {
            if leaves {
                for last in [&b"one"[..], b"two", b"three"] {
                    own.sender.send(last.to_vec()).await.ok()?;
                }
                return Some(());
            }
            while let Some(packet) = own.receiver.recv().await {
                own.sender.send(packet).await.ok()?;
            }
            Some(())
        });
        Some(game)
    }
}

pub fn player() -> ProfileId {
    ProfileId::generate()
}

pub fn game(name: &str) -> GameId {
    GameId::from_digest(*Digest::of(name.as_bytes()).as_bytes())
}

/// Bytes that do not repeat, the same for one `seed`.
pub fn bytes(seed: u64, size: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut bytes = Vec::with_capacity(size + 8);
    while bytes.len() < size {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        bytes.extend_from_slice(&state.to_le_bytes());
    }
    bytes.truncate(size);
    bytes
}
