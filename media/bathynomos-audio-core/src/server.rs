//! The music of a server at home, whichever kind it is.

pub mod account;
pub mod audiobookshelf;
pub mod feeds;
pub mod jellyfin;
pub mod keys;
pub mod scoped;
pub mod subsonic;

use std::collections::HashSet;
use std::time::Duration;

use bathynomos_kit::copying::{Halt, Part};
use bathynomos_kit::http::{self, LARGEST_ANSWER};
use jiff::Timestamp;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use tracing::warn;
use ureq::http::Response;
use ureq::{Body, http::header::CONTENT_TYPE};

use crate::book::Mark;
use crate::library::{Clue, Song};
use crate::lyrics::Lyrics;

const SONGS_PER_REQUEST: usize = 500;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Http(#[from] http::Error),
    /// Its listeners are kept elsewhere, and it only takes their password.
    #[error("the server does not take tokens")]
    NoTokens,
    #[error("the server fails: {message} ({code})")]
    Failed { code: u32, message: String },
}

impl From<Error> for Halt {
    fn from(error: Error) -> Self {
        let error = match error {
            Error::Http(error) => error,
            Error::NoTokens => http::Error::Refused,
            error => http::Error::Failed(ureq::Error::Other(Box::new(error))),
        };
        error.into()
    }
}

/// What keeps the listener out of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    Unreachable,
    Untrusted,
    Starting,
    /// Something else answers at this address.
    NoServer,
    Refused,
    Forbidden,
    /// The server does not let applications in with this account.
    NoTokens,
    Failed,
}

impl Trouble {
    /// Whether the server answers, and does not let this account in.
    pub fn is_of_account(self) -> bool {
        matches!(self, Self::Refused | Self::Forbidden | Self::NoTokens)
    }
}

impl From<&http::Error> for Trouble {
    fn from(error: &http::Error) -> Self {
        match error {
            http::Error::Unreachable(_) => Self::Unreachable,
            http::Error::Untrusted(_) => Self::Untrusted,
            http::Error::Starting => Self::Starting,
            http::Error::AnotherServer => Self::NoServer,
            http::Error::Refused => Self::Refused,
            http::Error::Forbidden => Self::Forbidden,
            http::Error::Missing | http::Error::Failed(_) => Self::Failed,
        }
    }
}

impl From<&Error> for Trouble {
    fn from(error: &Error) -> Self {
        match error {
            Error::Http(error) => error.into(),
            Error::NoTokens => Self::NoTokens,
            Error::Failed { .. } => Self::Failed,
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    PlayedLately,
    AddedLately,
}

/// What happens to a song.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    Started,
    /// Before its end, at this place. Another that starts says as much.
    Stopped(Duration),
    /// Long enough to count. It can be told late.
    Played {
        since: Timestamp,
        /// Whether the server took that it [started](Self::Started).
        start_is_known: bool,
    },
}

/// Where the listener stopped in a book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    /// The [shelf](Song::shelf) of its files.
    pub shelf: String,
    /// In the whole book.
    pub at: Duration,
    /// That of the book; zero when the server does not tell it.
    pub length: Duration,
    pub is_finished: bool,
    pub heard: Timestamp,
}

/// A server where a listener is signed in. Its calls block.
pub trait Server: Send + Sync {
    /// All that the listener may play.
    fn songs(&self) -> Result<Vec<Song>>;

    /// For [`Library::row`](crate::library::Library::row), which shows them.
    fn row(&self, row: Row) -> Result<Vec<Clue>>;

    fn playlists(&self) -> Result<Vec<Playlist>>;

    fn playlist(&self, id: &str) -> Result<Vec<Song>>;

    /// The songs of the listener's own list.
    fn list(&self) -> Result<Vec<Song>>;

    fn put_in_list(&self, song: &str, is_in: bool) -> Result<()>;

    fn lyrics(&self, song: &str) -> Result<Option<Lyrics>>;

    /// The [cover](Song::cover) with this name, as wide as this at most; `None`
    /// when it is not there.
    fn cover(&self, name: &str, width: u32) -> Result<Option<Vec<u8>>>;

    fn tell_of(&self, song: &str, moment: Moment) -> Result<()>;

    /// Where the listener stopped in their books, if the server keeps it.
    fn stops(&self) -> Result<Vec<Stop>> {
        Ok(Vec::new())
    }

    /// The same for the book of this shelf; `None` when they have not begun it.
    fn stop_of(&self, _: &str) -> Result<Option<Stop>> {
        Ok(None)
    }

    /// Keeps that they stopped there, unless they went on elsewhere since.
    fn stop_at(&self, _: &Stop) -> Result<()> {
        Ok(())
    }

    /// The chapters of a file, when they are told beside it.
    fn marks(&self, _: &str) -> Result<Option<Vec<Mark>>> {
        Ok(None)
    }

    /// Where the file of a song is, as the server has it; `None` when it is only read
    /// [in parts](Self::part). It can let anyone in: it must not be written down.
    fn address_of(&self, song: &str) -> Option<String>;

    /// The same file from `start` on, as [`Part::request`] asks for it.
    fn part(&self, song: &str, start: u64, length: u64, version: Option<&str>) -> Result<Part>;
}

/// The error, unless it would write the address down, with the token in it.
pub(crate) fn without_address(error: ureq::Error) -> http::Error {
    match error {
        ureq::Error::BadUri(_) => http::Error::AnotherServer,
        error => error.into(),
    }
}

/// Reads all the songs, from pages that start after so many songs.
fn all_pages(page: impl Fn(usize) -> Result<Vec<Song>>) -> Result<Vec<Song>> {
    let mut songs = Vec::new();
    let mut known = HashSet::new();
    loop {
        let before = songs.len();
        // Pages overlap when the server gave fewer songs than it counted.
        let page = page(before)?.into_iter();
        songs.extend(page.filter(|song| known.insert(song.id.clone())));
        if songs.len() == before {
            return Ok(songs);
        }
    }
}

fn is_picture(answer: &Response<Body>) -> bool {
    is_of(answer, &["image/"])
}

/// Whether the server says something in place of the file that it was asked for.
fn is_said(answer: &Response<Body>) -> bool {
    is_of(answer, &["text/", "application/json"])
}

/// Whether its type starts with one of these.
fn is_of(answer: &Response<Body>, kinds: &[&str]) -> bool {
    let kind = answer.headers().get(CONTENT_TYPE);
    kind.is_some_and(|kind| {
        kinds
            .iter()
            .any(|it| kind.as_bytes().starts_with(it.as_bytes()))
    })
}

fn picture(mut answer: Response<Body>) -> http::Result<Vec<u8>> {
    let body = answer.body_mut().with_config().limit(LARGEST_ANSWER);
    Ok(body.read_to_vec()?)
}

/// Takes a value as missing when it is null, or not what it should be.
fn lenient<'a, T: DeserializeOwned + Default, D: Deserializer<'a>>(
    value: D,
) -> std::result::Result<T, D::Error> {
    let value = Value::deserialize(value)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Leaves out what cannot be read, rather than losing the others.
fn whole<'a, T: DeserializeOwned, D: Deserializer<'a>>(
    all: D,
) -> std::result::Result<Vec<T>, D::Error> {
    let all = Option::<Vec<Value>>::deserialize(all)?.unwrap_or_default();
    let read = all.into_iter().filter_map(|it| {
        serde_json::from_value(it)
            .inspect_err(|error| warn!(%error, "something of the server is left out"))
            .ok()
    });
    Ok(read.collect())
}

/// Nothing in place of what the server fails to give, as the rest can do without it,
/// unless it gives nothing at all for now.
pub fn unless_absent<T>(given: Result<Vec<T>>) -> Result<Vec<T>> {
    match given {
        Err(Error::Http(error)) if error.is_absence() => Err(error.into()),
        Err(error) => {
            warn!(%error, "a part of what the server has is not read");
            Ok(Vec::new())
        }
        given => given,
    }
}
