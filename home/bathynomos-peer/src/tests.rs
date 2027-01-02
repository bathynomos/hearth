//! A node before a device that does not keep to the protocol.

#[path = "../tests/home/mod.rs"]
mod home;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bathynomos_save::Digest;
use home::{Error, Member, TestResult, bytes, game, introduce, player};
use quinn::RecvStream;
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::devices::{DeviceKind, Statements};
use crate::key::SecretKey;
use crate::link::PACKET_LIMIT;
use crate::message::{Answer, REQUEST_LIMIT, Request};
use crate::node::{Event, PairingFailure};
use crate::pairing::{Introduction, Random, Side};
use crate::store::{Item, SMALL_FILE, SMALL_FILES_COUNT};
use crate::transport::{Connection, Guests, Transport, TransportError, Use};
use crate::wire;

const LIMIT: usize = 1 << 20;

/// The other end of a connection, which says whatever a test wants.
struct Stranger {
    key: SecretKey,
    transport_key: SecretKey,
    guests: Arc<Guests>,
    transport: Transport,
}

impl Stranger {
    fn new() -> Result<Self, Error> {
        Self::with_keys(SecretKey::generate()?, SecretKey::generate()?)
    }

    fn with_keys(key: SecretKey, transport_key: SecretKey) -> Result<Self, Error> {
        let guests = Arc::new(Guests::default());
        guests.set_pairing(true);
        let address = SocketAddr::from(([127, 0, 0, 1], 0));
        Ok(Self {
            transport: Transport::open_at(&transport_key, guests.clone(), address, &[])?,
            key,
            transport_key,
            guests,
        })
    }

    fn introduction(&self, name: &str) -> Introduction {
        Introduction::new(&self.key, &self.transport_key, DeviceKind::Console, name)
    }

    fn side(&self) -> Side {
        Side {
            key: self.key.public(),
            transport: self.transport_key.public(),
        }
    }

    /// Asks `member` to pair, and returns its reply and what is needed to go on.
    async fn ask_to_pair(
        &self,
        member: &Member,
        introduction: &Introduction,
        random: &Random,
    ) -> Result<(Connection, quinn::SendStream, RecvStream), Error> {
        let connection = self
            .transport
            .connect(member.address(), Use::Pairing)
            .await?;
        let (mut sending, receiving) = connection.streams().open_bi().await?;
        let opening = json!({ "pair": {
            "introduction": introduction,
            "commitment": random.commitment(&self.side()),
        }});
        wire::send(&mut sending, &opening, LIMIT).await?;
        Ok((connection, sending, receiving))
    }
}

/// The next event about the pairing itself.
async fn next_step(member: &mut Member) -> Result<Event, Error> {
    member
        .wait_for("a step of the pairing", |event| {
            (!matches!(event, Event::Candidates(_))).then_some(event)
        })
        .await
}

/// Sends `text` as it is, and gives the answer.
async fn say(connection: &Connection, text: &[u8]) -> Result<Answer, Error> {
    let (mut sending, mut receiving) = connection.streams().open_bi().await?;
    let size = u32::try_from(text.len())?;
    sending.write_all(&size.to_be_bytes()).await?;
    sending.write_all(text).await?;
    sending.finish()?;
    Ok(wire::receive(&mut receiving, LIMIT).await?)
}

/// A console, and a connection of its home that the test speaks over.
async fn known_connection() -> Result<(Member, Stranger, Connection), Error> {
    let one = Member::console("One").await?;
    let other = Member::off("Other", DeviceKind::Console)?;
    introduce(&one, &other)?;
    let (stranger, connection) = connection_as(&one, other).await?;
    Ok((one, stranger, connection))
}

/// A connection to `one` that the test speaks over in the place of `other`, which `one` knows.
async fn connection_as(one: &Member, other: Member) -> Result<(Stranger, Connection), Error> {
    let Member { key, transport, .. } = other;
    let stranger = Stranger::with_keys(key, transport)?;
    stranger.guests.set([one.device().transport], []);
    // The console may not have read its list yet.
    let connection = loop {
        let connected = stranger.transport.connect(one.address(), Use::Exchange);
        let connection = match connected.await {
            Ok(connection) => connection,
            Err(TransportError::Refused) => continue,
            Err(error) => return Err(error.into()),
        };
        if say(&connection, br#""changed""#).await.is_ok() {
            break connection;
        }
    };
    Ok((stranger, connection))
}

#[tokio::test]
async fn a_changed_random_value_shows_no_digits() -> TestResult {
    let mut one = Member::console("One").await?;
    one.node()?.open_pairing(None);
    let stranger = Stranger::new()?;
    let introduction = stranger.introduction("Stranger");
    let (_connection, mut sending, mut receiving) = stranger
        .ask_to_pair(&one, &introduction, &Random::generate()?)
        .await?;
    let _reply: Value = wire::receive(&mut receiving, LIMIT).await?;
    wire::send(&mut sending, &Random::generate()?, LIMIT).await?;
    assert_eq!(
        next_step(&mut one).await?,
        Event::PairingFailed(PairingFailure::Different)
    );
    let verdict: String = wire::receive(&mut receiving, LIMIT).await?;
    assert_eq!(verdict, "different");
    Ok(())
}

#[tokio::test]
async fn a_device_that_proves_no_key_is_refused_and_not_told_of() -> TestResult {
    let mut one = Member::console("One").await?;
    one.node()?.open_pairing(None);
    let stranger = Stranger::new()?;
    let stolen = Introduction {
        key: SecretKey::generate()?.public(),
        ..stranger.introduction("Stolen")
    };
    let unreadable = stranger.introduction("a\nb");
    let copy = Introduction {
        key: one.id(),
        ..stranger.introduction("Copy")
    };
    for introduction in [stolen, unreadable, copy] {
        let random = Random::generate()?;
        let (connection, ..) = stranger.ask_to_pair(&one, &introduction, &random).await?;
        let ended = timeout(Duration::from_secs(5), connection.closed()).await?;
        assert!(matches!(ended, TransportError::Refused), "{ended}");
    }
    // The first thing told is the attempt of a device that is sound.
    let (connection, _sending, mut receiving) = stranger
        .ask_to_pair(&one, &stranger.introduction("Sound"), &Random::generate()?)
        .await?;
    let _reply: Value = wire::receive(&mut receiving, LIMIT).await?;
    connection.close(crate::transport::Closing::Done);
    assert_eq!(
        one.wait_for("a step", Some).await?,
        Event::PairingFailed(PairingFailure::Lost)
    );
    Ok(())
}

#[tokio::test]
async fn one_device_pairs_at_a_time() -> TestResult {
    let mut one = Member::console("One").await?;
    one.node()?.open_pairing(None);
    let (first, second) = (Stranger::new()?, Stranger::new()?);
    let random = Random::generate()?;
    let introduction = first.introduction("First");
    let (connection, mut sending, mut receiving) =
        first.ask_to_pair(&one, &introduction, &random).await?;
    let reply: Value = wire::receive(&mut receiving, LIMIT).await?;
    assert_eq!(reply["pair"]["introduction"]["name"], "One");
    wire::send(&mut sending, &random, LIMIT).await?;
    assert!(matches!(next_step(&mut one).await?, Event::Compare { .. }));

    let introduction = second.introduction("Second");
    let (_other, _sending, mut receiving) =
        second.ask_to_pair(&one, &introduction, &random).await?;
    let reply: Value = wire::receive(&mut receiving, LIMIT).await?;
    assert_eq!(reply, json!({ "no": "busy" }));
    // The first leaves while the player compares.
    connection.close(crate::transport::Closing::Done);
    assert_eq!(
        next_step(&mut one).await?,
        Event::PairingFailed(PairingFailure::Lost)
    );
    Ok(())
}

#[tokio::test]
async fn a_stranger_can_leave_little_unread() -> TestResult {
    let (one, other) = (Stranger::new()?, Stranger::new()?);
    one.guests.set([other.transport_key.public()], []);
    other.guests.set([one.transport_key.public()], []);
    let sent = bytes(1, 1 << 20);
    for (purpose, fits) in [(Use::Pairing, false), (Use::Exchange, true)] {
        let arriving = async {
            let arrival = other.transport.next().await.ok_or("closed")?;
            Ok::<_, Error>(other.transport.admit(arrival).await?)
        };
        let address = ([127, 0, 0, 1], other.transport.port()?).into();
        let connecting = async { Ok(one.transport.connect(address, purpose).await?) };
        let (_unread, connection) = tokio::try_join!(arriving, connecting)?;
        let (mut sending, _receiving) = connection.streams().open_bi().await?;
        let sent = timeout(Duration::from_secs(1), sending.write_all(&sent)).await;
        assert_eq!(sent.is_ok(), fits, "{purpose:?}");
    }
    Ok(())
}

#[tokio::test]
async fn whoever_leaves_with_the_digits_tries_only_a_few_times() -> TestResult {
    let mut one = Member::console("One").await?;
    one.node()?.open_pairing(None);
    let stranger = Stranger::new()?;
    let introduction = stranger.introduction("Stranger");
    let mut given = 0;
    loop {
        let (connection, _sending, mut receiving) = stranger
            .ask_to_pair(&one, &introduction, &Random::generate()?)
            .await?;
        let reply: Value = wire::receive(&mut receiving, LIMIT).await?;
        if reply == json!({ "no": "busy" }) {
            break;
        }
        // The stranger now knows the digits, and the player saw nothing.
        given += 1;
        connection.close(crate::transport::Closing::Done);
        let why = if given < 3 {
            PairingFailure::Lost
        } else {
            PairingFailure::TooMany
        };
        assert_eq!(next_step(&mut one).await?, Event::PairingFailed(why));
    }
    assert_eq!(given, 3);
    one.node()?.close_pairing();
    one.node()?.open_pairing(None);
    let (_connection, _sending, mut receiving) = stranger
        .ask_to_pair(&one, &introduction, &Random::generate()?)
        .await?;
    let reply: Value = wire::receive(&mut receiving, LIMIT).await?;
    assert_eq!(reply["pair"]["introduction"]["name"], "One");
    Ok(())
}

#[tokio::test]
async fn a_device_of_another_kind_learns_no_digits() -> TestResult {
    let mut one = Member::console("One").await?;
    one.node()?.open_pairing(Some(DeviceKind::Application));
    let stranger = Stranger::new()?;
    let console = stranger.introduction("Console");
    let application = Introduction::new(
        &stranger.key,
        &stranger.transport_key,
        DeviceKind::Application,
        "Application",
    );
    for why in [
        PairingFailure::Lost,
        PairingFailure::Lost,
        PairingFailure::TooMany,
    ] {
        let random = Random::generate()?;
        let (_connection, _sending, mut receiving) =
            stranger.ask_to_pair(&one, &console, &random).await?;
        let reply: Value = wire::receive(&mut receiving, LIMIT).await?;
        assert_eq!(reply, json!({ "no": "busy" }));
        // Nor does it make room for more attempts of the awaited kind.
        let (connection, _sending, mut receiving) =
            stranger.ask_to_pair(&one, &application, &random).await?;
        let reply: Value = wire::receive(&mut receiving, LIMIT).await?;
        assert_eq!(reply["pair"]["introduction"]["name"], "One");
        connection.close(crate::transport::Closing::Done);
        assert_eq!(next_step(&mut one).await?, Event::PairingFailed(why));
    }
    Ok(())
}

#[tokio::test]
async fn a_device_that_says_nothing_is_given_up() -> TestResult {
    let mut one = Member::console("One").await?;
    one.node()?.open_pairing(None);
    let stranger = Stranger::new()?;
    let introduction = stranger.introduction("Silent");
    let _asked = stranger
        .ask_to_pair(&one, &introduction, &Random::generate()?)
        .await?;
    assert_eq!(
        next_step(&mut one).await?,
        Event::PairingFailed(PairingFailure::Lost)
    );
    Ok(())
}

#[tokio::test]
async fn nothing_is_given_before_the_lists_are_exchanged() -> TestResult {
    let (one, stranger, connection) = known_connection().await?;
    let key = one
        .store
        .play(player(), game("A"), &[("a", bytes(1, 10))])?;
    // The console asks for the list first, and this device keeps it waiting.
    let (mut sending, mut receiving) = connection.streams().accept_bi().await?;
    let asked: Request = wire::receive(&mut receiving, LIMIT).await?;
    assert!(matches!(asked, Request::Devices(_)));
    let saves = connection.clone();
    let mut saves = tokio::spawn(async move {
        say(&saves, br#""saves""#)
            .await
            .map_err(|error| error.to_string())
    });
    let players = connection.clone();
    tokio::select! {
        answer = &mut saves => return Err(format!("told too soon: {answer:?}").into()),
        // An answer that needs no list comes meanwhile.
        done = say(&players, br#""changed""#) => assert_eq!(done?, Answer::Done),
    }
    wire::send(&mut sending, &Answer::Devices(Statements::default()), LIMIT).await?;
    let Answer::Saves(heads) = saves.await?? else {
        return Err("no saves".into());
    };
    assert_eq!(heads.len(), 1);
    assert_eq!(heads[0].key, key);
    drop(stranger);
    Ok(())
}

/// Answers the request for the list of devices, which comes before anything is given.
async fn give_no_devices(connection: &Connection) -> TestResult {
    let (mut sending, mut receiving) = connection.streams().accept_bi().await?;
    let _asked: Request = wire::receive(&mut receiving, LIMIT).await?;
    wire::send(&mut sending, &Answer::Devices(Statements::default()), LIMIT).await?;
    Ok(())
}

#[tokio::test]
async fn small_files_go_to_whoever_may_have_them() -> TestResult {
    let one = Member::console("One").await?;
    let file = bytes(1, 10);
    let digest = Digest::of(&file);
    let item = Item::Game(one.store.install("Game", &[("rom", file)])?);
    let request = |count| Request::SmallFiles {
        item: item.clone(),
        digests: vec![digest; count],
    };
    let application = Member::off("Phone", DeviceKind::Application)?;
    introduce(&one, &application)?;
    let friend = Member::off("Friend", DeviceKind::Console)?;
    one.node()?.set_friends(vec![friend.as_friend(&[])]);
    let console = Member::off("Other", DeviceKind::Console)?;
    introduce(&one, &console)?;
    let other_console = Member::off("Another", DeviceKind::Console)?;
    introduce(&one, &other_console)?;
    for (other, count, expected) in [
        (application, 1, Answer::Refused),
        (friend, 1, Answer::Refused),
        (console, SMALL_FILES_COUNT + 1, Answer::Refused),
        (
            other_console,
            SMALL_FILES_COUNT,
            Answer::Bytes(10 * SMALL_FILES_COUNT as u64),
        ),
    ] {
        let (_stranger, connection) = connection_as(&one, other).await?;
        let request = request(count);
        let asked = wire::ask(&connection, &request);
        let (asked, _) = tokio::join!(asked, async {
            timeout(Duration::from_secs(1), give_no_devices(&connection)).await
        });
        assert_eq!(asked?.0, expected);
    }
    Ok(())
}

#[tokio::test]
async fn a_save_does_not_wait_for_the_small_files_of_games() -> TestResult {
    let (one, _stranger, connection) = known_connection().await?;
    let files = [1, 2, 3, 4].map(|seed| bytes(seed, usize::try_from(SMALL_FILE).unwrap_or(0)));
    let digests = files.each_ref().map(|file| Digest::of(file)).to_vec();
    let named: Vec<_> = ["a", "b", "c", "d"].into_iter().zip(files).collect();
    let game_item = Item::Game(one.store.install("Game", &named)?);
    let small = bytes(5, 10);
    let of_save = Request::SmallFiles {
        digests: vec![Digest::of(&small)],
        item: Item::Save(one.store.play(player(), game("A"), &[("a", small)])?),
    };
    let of_game = Request::SmallFiles {
        item: game_item,
        digests,
    };
    give_no_devices(&connection).await?;
    // Two games that come at once, on a link that is too slow for either.
    let mut unread = Vec::new();
    for _ in 0..2 {
        let (answer, stream) = wire::ask(&connection, &of_game).await?;
        assert_eq!(answer, Answer::Bytes(4 * SMALL_FILE));
        unread.push(stream);
    }
    let (answer, mut stream) = wire::ask(&connection, &of_save).await?;
    assert_eq!(answer, Answer::Bytes(10));
    assert_eq!(stream.read_to_end(LIMIT).await?, bytes(5, 10));
    Ok(())
}

#[tokio::test]
async fn a_friend_links_its_game_and_keeps_to_the_size_of_packets() -> TestResult {
    let one = Member::console("One").await?;
    let friend = Member::off("Friend", DeviceKind::Console)?;
    one.node()?.set_friends(vec![friend.as_friend(&[])]);
    let (_stranger, connection) = connection_as(&one, friend).await?;
    // The console tells a friend that it is there, and gives nothing before the answer.
    let (mut sending, mut receiving) = connection.streams().accept_bi().await?;
    assert_eq!(
        wire::receive::<Request>(&mut receiving, LIMIT).await?,
        Request::Changed
    );
    wire::send(&mut sending, &Answer::Done, LIMIT).await?;

    let about = "an echo".to_owned();
    let (answer, mut sending, mut receiving) =
        wire::open(&connection, &Request::Link { about }).await?;
    assert_eq!(answer, Answer::Done);
    sending.write_all(b"\0\0\0\x03abc").await?;
    let mut echo = [0; 7];
    receiving.read_exact(&mut echo).await?;
    assert_eq!(echo, *b"\0\0\0\x03abc");
    let too_large = u32::try_from(PACKET_LIMIT + 1)?;
    sending.write_all(&too_large.to_be_bytes()).await?;
    timeout(Duration::from_secs(30), connection.closed()).await?;
    Ok(())
}

#[tokio::test]
async fn an_unknown_request_is_answered_and_noise_is_not() -> TestResult {
    let (_one, stranger, connection) = known_connection().await?;
    give_no_devices(&connection).await?;
    for later in [&br#""later""#[..], br#"{"later":{"a":[1]}}"#] {
        assert_eq!(say(&connection, later).await?, Answer::Unsupported);
    }
    assert!(say(&connection, b"{").await.is_err());
    connection.closed().await;
    drop(stranger);

    // So is one that announces too much, before any of it is read.
    let (_one, _stranger, connection) = known_connection().await?;
    let (mut sending, _receiving) = connection.streams().open_bi().await?;
    let size = u32::try_from(REQUEST_LIMIT + 1)?;
    sending.write_all(&size.to_be_bytes()).await?;
    connection.closed().await;
    Ok(())
}
