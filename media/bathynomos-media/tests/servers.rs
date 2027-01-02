//! Links a server as the player does, and goes on there with a book.

#[path = "../../bathynomos-kit/tests/server/mod.rs"]
mod server;

use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use bathynomos_audio_core::book::{Bookmark, Place};
use bathynomos_audio_core::server::Trouble;
use bathynomos_kit::servers::Account as _;
use bathynomos_media::servers::{self, Account, Served, Servers};
use bathynomos_media::source::Source;
use bathynomos_media::{Bookmarks, Heard, Songs};
use jiff::Timestamp;
use serde_json::{Value, json};

use server::{Answer, Request, serve};

/// An Audiobookshelf that has one book of two files, 200 seconds long.
#[derive(Clone, Default)]
struct Shelf {
    /// Where the listener stopped there, in seconds.
    told: Arc<Mutex<Vec<f64>>>,
    /// The same when another device went on, and when it did.
    elsewhere: Arc<Mutex<Option<(f64, i64)>>>,
    is_closed: Arc<AtomicBool>,
    /// It knows nothing of the places in its books.
    is_lost: Arc<AtomicBool>,
    is_slow: Arc<AtomicBool>,
}

impl Shelf {
    fn told(&self) -> Vec<f64> {
        let told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
        told.clone()
    }

    fn go_on_elsewhere(&self, at: f64) {
        let mut elsewhere = self
            .elsewhere
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *elsewhere = Some((at, Timestamp::now().as_millisecond()));
    }

    fn answer(&self, request: &Request) -> Answer {
        let user = json!({
            "id": "ada", "username": "Ada", "token": "old",
            "accessToken": "key", "refreshToken": "next"
        });
        match &*request.path {
            "/status" => {
                return (
                    200,
                    json!({
                        "app": "audiobookshelf", "serverVersion": "3.0.1", "isInit": true,
                        "language": "en-us", "authMethods": ["local"]
                    }),
                );
            }
            _ if self.is_closed.load(Ordering::Relaxed) => return (401, Value::Null),
            "/login" if request.body["password"] == "reef" => {
                return (200, json!({ "user": user }));
            }
            _ if request.authorization != "Bearer key" => return (401, Value::Null),
            _ => {}
        }
        if self.is_slow.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_secs(4));
        }
        let mut elsewhere = self
            .elsewhere
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (at, updated) = elsewhere.unwrap_or((120.0, 1_700_000_000_000));
        let progress = json!({
            "libraryItemId": "tides", "episodeId": null, "duration": 200, "progress": at / 200.0,
            "currentTime": at, "isFinished": false, "lastUpdate": updated
        });
        match &*request.path {
            path if path.starts_with("/api/me") && self.is_lost.load(Ordering::Relaxed) => {
                (500, Value::Null)
            }
            "/api/libraries" => (
                200,
                json!({ "libraries": [{ "id": "books", "mediaType": "book" }] }),
            ),
            "/api/libraries/books/items" if request.query.contains("limit=") => (
                200,
                json!({ "results": [{ "id": "tides", "addedAt": 1_700_000_000_000_i64 }], "total": 1 }),
            ),
            "/api/items/batch/get" => (200, json!({ "libraryItems": [tides()] })),
            "/api/me/progress" => (200, json!({ "mediaProgress": [progress] })),
            "/api/me/progress/tides" if request.body.is_null() => (200, progress),
            "/api/me/progress/tides" => {
                let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
                let at = request.body["currentTime"].as_f64();
                told.extend(at);
                *elsewhere = at.zip(request.body["lastUpdate"].as_i64());
                (200, Value::Null)
            }
            _ => (404, Value::Null),
        }
    }
}

fn tides() -> Value {
    let file = |ino: &str, start: u32| {
        json!({
            "index": 1, "ino": ino, "title": ino, "duration": 100, "startOffset": start,
            "contentUrl": format!("/api/items/tides/file/{ino}")
        })
    };
    json!({
        "id": "tides", "addedAt": 1_700_000_000_000_i64, "updatedAt": 5, "isMissing": false,
        "mediaType": "book",
        "media": {
            "metadata": {
                "title": "Tides", "subtitle": null, "genres": [], "publishedYear": "2004",
                "authors": [{ "id": "1", "name": "Ada Morel" }]
            },
            "coverPath": null, "chapters": [],
            "tracks": [file("11", 0), file("12", 100)]
        }
    })
}

type Opened = (Arc<Songs>, Arc<Bookmarks>, Servers);

fn open(directory: &Path) -> Result<Opened, Box<dyn Error>> {
    let bookmarks = Arc::new(Bookmarks::open(&directory.join("heard.json"))?);
    let keys = directory.join("keys");
    let songs = Arc::new(Songs::new(Vec::new(), Arc::clone(&bookmarks), keys, None));
    let file = directory.join("linked.json");
    let servers = Servers::open(file, vec![Arc::clone(&songs) as Arc<dyn Served>]);
    Ok((songs, bookmarks, servers))
}

fn sign_in(shelf: &Shelf) -> Result<Account, Box<dyn Error>> {
    let here = shelf.clone();
    let address = serve(move |request| here.answer(request))?;
    let found = servers::find(&address).map_err(|it| format!("{it:?}"))?;
    let account = found[0].sign_in("Ada", "reef");
    Ok(account.map_err(|it| format!("{it:?}"))?)
}

#[test]
fn an_old_place_takes_the_room_of_none_that_was_reached_elsewhere() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let shelf = Shelf::default();
    let account = sign_in(&shelf)?;
    let (songs, bookmarks, servers) = open(directory.path())?;
    servers.link(&account)?;
    servers.ask(&account.owner());
    let book = songs.collection().held.remove(0);
    let hear = || match songs.heard(&book) {
        Some(Heard::Book(listening, tracks)) => Ok((listening, tracks)),
        _ => Err("the book is not heard"),
    };
    let (listening, tracks) = hear()?;
    let id = listening.id().to_owned();
    let keep = |file: usize, at| {
        let place = Place {
            file: tracks[file].song().id.clone(),
            at: Duration::from_secs(at),
            is_finished: false,
            heard: Timestamp::now(),
        };
        songs.keep_place(&id, Bookmark { place, speed: 1.0 })
    };
    keep(0, 50)?;
    songs.tell_place(&id);
    assert_eq!(shelf.told(), [50.0], "even back to what comes before");

    // Another device goes further while this one plays: it is not taken back, nor is the
    // place changed under the one who listens here.
    shelf.go_on_elsewhere(180.0);
    keep(0, 60)?;
    songs.tell_place(&id);
    servers.ask(&account.owner());
    assert_eq!(shelf.told(), [50.0]);
    assert_eq!(bookmarks.of(&id).map(|it| it.place.at.as_secs()), Some(60));
    songs.catch_up(&id);
    // What the player tells too late of the one before is not kept.
    keep(0, 70)?;
    let (file, at) = hear()?.0.heard();
    assert_eq!((file, at.as_secs()), (1, 75), "a little before");

    // The listener does not wait for a slow server, whose answer then changes nothing.
    shelf.go_on_elsewhere(199.0);
    shelf.is_slow.store(true, Ordering::Relaxed);
    songs.catch_up(&id);
    hear()?;
    shelf.is_slow.store(false, Ordering::Relaxed);
    songs.tell_place(&id);
    assert_eq!(bookmarks.of(&id).map(|it| it.place.at.as_secs()), Some(80));
    shelf.go_on_elsewhere(180.0);

    // One who does not wait for the answer stays where the book was left here, or hears of the
    // other place the next time.
    shelf.go_on_elsewhere(150.0);
    let left = bookmarks.of(&id).ok_or("the book was not left")?.place;
    for _ in 0..2 {
        songs.catch_up(&id);
        assert!(!songs.follow_from(&id, &left));
    }
    keep(0, 20)?;
    let place = bookmarks.of(&id).ok_or("the book was not left")?.place;
    assert!(songs.follow_from(&id, &place));

    // What fails for the places hides no book, and is told later.
    shelf.is_lost.store(true, Ordering::Relaxed);
    keep(1, 90)?;
    songs.tell_place(&id);
    let (songs, _, servers) = open(directory.path())?;
    servers.ask_all();
    assert_eq!(songs.collection().held.len(), 1);
    assert_eq!(servers.lines()[0].trouble, None);
    shelf.is_lost.store(false, Ordering::Relaxed);
    servers.ask_all();
    assert_eq!(shelf.told(), [50.0, 190.0]);
    servers.ask_all();
    assert_eq!(shelf.told(), [50.0, 190.0], "it is told once");
    Ok(())
}

/// The player sees the same servers everywhere, even when the disk takes none.
#[test]
fn what_is_not_kept_is_there_or_gone_until_the_next_run() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let account = sign_in(&Shelf::default())?;
    let (songs, _, servers) = open(directory.path())?;
    let file = directory.path().join("linked.json");
    fs::create_dir(&file)?;
    assert!(servers.link(&account).is_err());
    servers.ask_all();
    assert_eq!(
        (servers.lines().len(), songs.collection().held.len()),
        (1, 1)
    );
    assert!(servers.unlink(&account.owner()).is_err());
    servers.ask(&account.owner());
    assert!(servers.lines().is_empty() && songs.collection().held.is_empty());
    Ok(())
}

#[test]
fn a_book_goes_on_from_where_its_server_was_told() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let shelf = Shelf::default();
    let here = shelf.clone();
    let address = serve(move |request| here.answer(request))?;
    let found = servers::find(&address).map_err(|it| format!("{it:?}"))?;
    let [found] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(found.name(), "Audiobookshelf");
    assert_eq!(found.sign_in("Ada", "sea").err(), Some(Trouble::Refused));
    let account = found.sign_in("Ada", "reef");
    let account = account.map_err(|it| format!("{it:?}"))?;
    assert_eq!(format!("{account:?}"), "Account(Audiobookshelf)");
    open(directory.path())?.2.link(&account)?;

    // At the next run, it is still there.
    let (songs, bookmarks, servers) = open(directory.path())?;
    let times = Arc::new(AtomicUsize::new(0));
    let told = Arc::clone(&times);
    servers.follow(move || {
        told.fetch_add(1, Ordering::Relaxed);
    });
    servers.ask_all();
    servers.ask_all();
    assert_eq!(times.load(Ordering::Relaxed), 1, "nothing changed since");
    let collection = songs.collection();
    let [book] = &collection.held[..] else {
        panic!("{collection:?}");
    };
    assert_eq!((&*book.name, &*book.by), ("Tides", "Ada Morel"));
    assert_eq!(book.reached.map(|it| it.share), Some(0.6));
    assert_eq!(&collection.started, std::slice::from_ref(book));
    let Some(Heard::Book(listening, tracks)) = songs.heard(book) else {
        panic!("the book is not heard");
    };
    assert_eq!((listening.heard().0, tracks.len()), (1, 2));

    // The listener goes on here: the server hears of it at once, or later.
    let keep = |at| {
        let place = Place {
            file: tracks[1].song().id.clone(),
            at: Duration::from_secs(at),
            is_finished: false,
            heard: Timestamp::now(),
        };
        bookmarks.keep(listening.id().to_owned(), Bookmark { place, speed: 1.0 })
    };
    keep(30)?;
    songs.tell_place(listening.id());
    keep(40)?;
    servers.ask_all();
    assert_eq!(shelf.told(), [130.0, 140.0]);

    shelf.is_closed.store(true, Ordering::Relaxed);
    servers.ask_all();
    let lines = servers.lines();
    assert_eq!(lines[0].trouble, Some(Trouble::Refused));
    assert_eq!(songs.collection().held.len(), 1);
    servers.unlink(&lines[0].owner)?;
    assert!(servers.lines().is_empty() && songs.collection().held.is_empty());
    assert!(open(directory.path())?.2.lines().is_empty());
    Ok(())
}
