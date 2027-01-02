//! The answers of Audiobookshelf 3.0, where a key soon ends.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bathynomos_audio_core::book::Mark;
use bathynomos_audio_core::library::{Clue, InBook, Kind};
use bathynomos_audio_core::server::account::{Account, Password, sign_in};
use bathynomos_audio_core::server::keys::Keyring;
use bathynomos_audio_core::server::{Error, Row, Stop};
use bathynomos_kit::http;
use bathynomos_kit::servers::Account as _;
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::Outcome;
use crate::account::find;
use crate::server::{Answer, Request, serve};

/// Its keys are counted, and only the last one lets the listener in.
#[derive(Clone, Default)]
struct Shelf {
    keys: Arc<AtomicU32>,
    told: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Shelf {
    fn give_key(&self) -> Answer {
        let key = self.keys.fetch_add(1, Ordering::Relaxed) + 1;
        let user = json!({
            "id": "ada", "username": "Ada", "token": "old",
            "accessToken": format!("key{key}"), "refreshToken": format!("next{key}")
        });
        (200, json!({ "user": user }))
    }

    fn answer(&self, request: &Request) -> Answer {
        match &*request.path {
            "/status" => return (200, status(&["local"])),
            "/login" if request.body["password"] == "secret" => return self.give_key(),
            "/auth/refresh" => return self.give_key(),
            "/logout" => return (200, json!({ "redirect_url": null })),
            _ => {}
        }
        let key = format!("Bearer key{}", self.keys.load(Ordering::Relaxed));
        if request.authorization != key {
            return (401, Value::Null);
        }
        match &*request.path {
            "/api/libraries" => (
                200,
                json!({ "libraries": [
                    { "id": "books", "mediaType": "book" },
                    { "id": "shows", "mediaType": "podcast" }
                ] }),
            ),
            "/api/libraries/books/items" => (
                200,
                json!({ "results": [
                    { "id": "tides", "addedAt": 1_700_000_000_000_i64 },
                    { "id": "text", "addedAt": 1_600_000_000_000_i64 }
                ], "total": 2 }),
            ),
            "/api/items/batch/get" => (200, json!({ "libraryItems": [tides(), text()] })),
            "/api/me/progress" => (
                200,
                json!({ "mediaProgress": [progress("tides", None), progress("show", Some("one"))] }),
            ),
            "/api/me/progress/tides" if request.body.is_null() => (200, progress("tides", None)),
            path => {
                let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
                told.push((path.to_owned(), request.body.clone()));
                (200, Value::Null)
            }
        }
    }
}

fn status(methods: &[&str]) -> Value {
    json!({
        "app": "audiobookshelf", "serverVersion": "3.0.1", "isInit": true, "language": "en-us",
        "authMethods": methods
    })
}

fn tides() -> Value {
    let file = |ino, name, start| {
        json!({
            "index": 1, "ino": ino, "title": name, "duration": 100.5, "startOffset": start,
            "contentUrl": format!("/api/items/tides/file/{ino}")
        })
    };
    json!({
        "id": "tides", "addedAt": 1_700_000_000_000_i64, "updatedAt": 5, "isMissing": false,
        "mediaType": "book",
        "media": {
            "metadata": {
                "title": "Tides", "subtitle": null, "genres": ["Sea"], "publishedYear": "2004",
                "authors": [{ "id": "1", "name": "Ada" }, { "id": "2", "name": "Bo" }]
            },
            "coverPath": "/metadata/items/tides/cover.jpg",
            "chapters": [
                { "id": 0, "start": 0, "end": 50, "title": "Low" },
                { "id": 1, "start": 50, "end": 100.5, "title": "High" },
                { "id": 2, "start": 100.5, "end": 201, "title": "Slack" }
            ],
            "tracks": [file("11", "01.mp3", 0.0), file("12", "02.mp3", 100.5)]
        }
    })
}

/// A book that has nothing to listen to.
fn text() -> Value {
    json!({
        "id": "text", "media": {
            "metadata": { "title": "Text", "authors": [], "publishedYear": null, "genres": [] },
            "coverPath": null, "chapters": [], "tracks": []
        }
    })
}

fn progress(book: &str, episode: Option<&str>) -> Value {
    json!({
        "libraryItemId": book, "episodeId": episode, "duration": 201, "progress": 0.6,
        "currentTime": 120.5, "isFinished": false, "lastUpdate": 1_700_000_000_000_i64
    })
}

fn signed_in(shelf: &Shelf) -> Result<Account, Box<dyn std::error::Error>> {
    let here = shelf.clone();
    let found = find(&serve(move |request| here.answer(request))?)?;
    assert_eq!(found.name(), "Audiobookshelf");
    Ok(sign_in(
        &found,
        "Ada",
        &Password("secret".to_owned()),
        &http::agent(),
    )?)
}

fn named(account: &Account, name: &str) -> String {
    format!("{}/{name}", account.owner())
}

#[test]
fn its_books_come_with_their_chapters() -> Outcome {
    let account = signed_in(&Shelf::default())?;
    let server = account.open(&Keyring::default());
    let songs = server.songs()?;
    let [first, second] = &*songs else {
        panic!("there are {} files", songs.len());
    };
    assert_eq!(first.id, named(&account, "tides/11"));
    assert_eq!((first.kind, &*first.title), (Kind::Book, "01"));
    assert_eq!(first.album.as_deref(), Some("Tides"));
    assert_eq!(first.album_artist.as_deref(), Some("Ada, Bo"));
    assert_eq!((first.track, first.year), (Some(1), Some(2004)));
    assert_eq!(first.length, Duration::from_millis(100_500));
    assert_eq!(first.cover, Some(named(&account, "tides/5")));
    assert_eq!(first.shelf, named(&account, "tides"));
    let mark = |title: &str, start| Mark {
        title: Some(title.to_owned()),
        start: Duration::from_secs(start),
    };
    let in_book = InBook {
        marks: vec![mark("Low", 0), mark("High", 50)],
        start: Duration::ZERO,
        length: Duration::from_secs(201),
    };
    assert_eq!(first.in_book, Some(in_book));
    let start = second.in_book.as_ref().map(|it| it.start);
    assert_eq!(start, Some(first.length));
    // A file that is one chapter has its name.
    assert_eq!((&*second.title, second.track), ("Slack", Some(2)));
    let added = ["tides", "text"].map(|it| Clue::Shelf(named(&account, it)));
    assert_eq!(server.row(Row::AddedLately)?, added);
    assert_eq!(server.address_of(&first.id), None);
    Ok(())
}

#[test]
fn a_key_that_ended_is_renewed_for_all_and_from_one_run_to_the_next() -> Outcome {
    let directory = tempfile::tempdir()?;
    let shelf = Shelf::default();
    let account = signed_in(&shelf)?;
    let keys = || Keyring::new(directory.path().to_owned());
    let ring = keys();
    let (one, other) = (account.open(&ring), account.open(&ring));
    // The one that was given ends.
    shelf.give_key();
    assert_eq!(one.songs()?.len(), 2);
    let count = shelf.keys.load(Ordering::Relaxed);
    assert_eq!(other.songs()?.len(), 2);
    assert_eq!(account.open(&keys()).songs()?.len(), 2);
    assert_eq!(shelf.keys.load(Ordering::Relaxed), count);
    account.sign_out(&ring)()?;
    assert_eq!(std::fs::read_dir(directory.path())?.count(), 0);
    Ok(())
}

#[test]
fn where_the_listener_stopped_goes_both_ways() -> Outcome {
    let shelf = Shelf::default();
    let account = signed_in(&shelf)?;
    let server = account.open(&Keyring::default());
    let stop = Stop {
        shelf: named(&account, "tides"),
        at: Duration::from_millis(120_500),
        length: Duration::ZERO,
        is_finished: false,
        heard: Timestamp::from_millisecond(1_700_000_000_000)?,
    };
    assert_eq!(server.stops()?, std::slice::from_ref(&stop));

    let at = |seconds, second| -> Result<Stop, jiff::Error> {
        Ok(Stop {
            at: Duration::from_secs(seconds),
            length: Duration::from_secs(201),
            heard: Timestamp::from_second(second)?,
            ..stop.clone()
        })
    };
    // They went on elsewhere since.
    server.stop_at(&at(10, 1_600_000_000)?)?;
    server.stop_at(&at(150, 1_800_000_000)?)?;
    server.stop_at(&at(0, 1_800_000_001)?)?;
    let finished = Stop {
        is_finished: true,
        ..at(201, 1_800_000_002)?
    };
    server.stop_at(&finished)?;
    let told = shelf.told.lock().unwrap_or_else(PoisonError::into_inner);
    let path = "/api/me/progress/tides".to_owned();
    let expected = [
        json!({ "duration": 201.0, "lastUpdate": 1_800_000_000_000_i64, "currentTime": 150.0 }),
        json!({
            "duration": 201.0, "lastUpdate": 1_800_000_001_000_i64, "currentTime": 0.0,
            "isFinished": false
        }),
        json!({ "duration": 201.0, "lastUpdate": 1_800_000_002_000_i64, "isFinished": true }),
    ];
    assert_eq!(*told, expected.map(|it| (path.clone(), it)));
    Ok(())
}

#[test]
fn a_server_that_takes_no_password_says_so() -> Outcome {
    let found = find(&serve(|_| (200, status(&["openid"])))?)?;
    let refused = sign_in(
        &found,
        "Ada",
        &Password("secret".to_owned()),
        &http::agent(),
    );
    assert!(matches!(refused, Err(Error::NoTokens)));
    let wrong = Shelf::default();
    let found = find(&serve(move |request| wrong.answer(request))?)?;
    let refused = sign_in(&found, "Ada", &Password("wrong".to_owned()), &http::agent());
    assert!(matches!(refused, Err(Error::Http(http::Error::Refused))));
    Ok(())
}
