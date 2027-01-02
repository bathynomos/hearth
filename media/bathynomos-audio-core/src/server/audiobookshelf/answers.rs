//! The answers of the server, as it writes them.

use std::path::Path;
use std::time::Duration;

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::keys::Tokens;
use super::super::{lenient, whole};
use super::Stop;
use crate::book::Mark;
use crate::library::{InBook, Kind, Song};

/// Chapters and files that are this near start together: the server rounds some of them.
const TOGETHER: Duration = Duration::from_secs(1);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    #[serde(default, deserialize_with = "lenient")]
    pub app: String,
    /// Whether it has its first account.
    #[serde(default, deserialize_with = "lenient")]
    pub is_init: bool,
    #[serde(default, deserialize_with = "lenient")]
    auth_methods: Vec<String>,
}

impl Status {
    /// It may leave the listeners to another service, which has its own pages.
    pub fn takes_passwords(&self) -> bool {
        self.auth_methods.is_empty() || self.auth_methods.iter().any(|it| it == "local")
    }
}

#[derive(Deserialize)]
pub struct Signed {
    pub user: User,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    access_token: String,
    refresh_token: String,
}

impl From<Signed> for Tokens {
    fn from(signed: Signed) -> Self {
        Self {
            access: signed.user.access_token,
            refresh: signed.user.refresh_token,
        }
    }
}

#[derive(Deserialize)]
pub struct Libraries {
    #[serde(default, deserialize_with = "whole")]
    libraries: Vec<Library>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Library {
    id: String,
    media_type: String,
}

impl Libraries {
    pub fn of_books(self) -> Vec<String> {
        let libraries = self.libraries.into_iter();
        let of_books = libraries.filter(|it| it.media_type == "book");
        of_books.map(|it| it.id).collect()
    }
}

#[derive(Deserialize)]
pub struct Page {
    pub results: Vec<Summary>,
}

/// As much of a book as a list needs.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    #[serde(default, deserialize_with = "lenient")]
    pub added_at: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Items {
    #[serde(default, deserialize_with = "whole")]
    library_items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    #[serde(default, deserialize_with = "lenient")]
    updated_at: i64,
    #[serde(default, deserialize_with = "lenient")]
    added_at: Option<i64>,
    /// Its files are gone.
    #[serde(default, deserialize_with = "lenient")]
    is_missing: bool,
    media: Media,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    metadata: Metadata,
    #[serde(default, deserialize_with = "lenient")]
    cover_path: Option<String>,
    #[serde(default, deserialize_with = "whole")]
    chapters: Vec<Chapter>,
    /// None for a book that is only to be read.
    #[serde(default, deserialize_with = "whole")]
    tracks: Vec<File>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    title: String,
    #[serde(default, deserialize_with = "whole")]
    authors: Vec<Author>,
    #[serde(default, deserialize_with = "lenient")]
    published_year: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    genres: Vec<String>,
}

#[derive(Deserialize)]
struct Author {
    name: String,
}

/// In seconds in the book, whatever its files are.
#[derive(Deserialize)]
struct Chapter {
    start: f64,
    #[serde(default, deserialize_with = "lenient")]
    title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    /// What the server calls it.
    ino: String,
    /// Its name on the disk.
    title: String,
    duration: f64,
    start_offset: f64,
}

fn seconds(time: f64) -> Duration {
    Duration::try_from_secs_f64(time).unwrap_or_default()
}

impl From<Chapter> for Mark {
    fn from(chapter: Chapter) -> Self {
        Self {
            start: seconds(chapter.start),
            title: Some(chapter.title).filter(|it| !it.trim().is_empty()),
        }
    }
}

/// The marks of a file that is there in its book, from those of the book, which are in
/// order. The chapter that is already under way goes on from its beginning.
fn marks_in(book: &[Mark], start: Duration, length: Duration) -> Vec<Mark> {
    let first = book.partition_point(|it| it.start <= start + TOGETHER);
    let under_way = first.checked_sub(1).map(|it| Mark {
        start: Duration::ZERO,
        ..book[it].clone()
    });
    let end = (start + length).saturating_sub(TOGETHER);
    let within = book[first..].iter().take_while(|it| it.start < end);
    let within = within.map(|it| Mark {
        start: it.start - start,
        ..it.clone()
    });
    under_way.into_iter().chain(within).collect()
}

impl From<Items> for Vec<Song> {
    fn from(items: Items) -> Self {
        let there = items.library_items.into_iter().filter(|it| !it.is_missing);
        there.flat_map(songs_of).collect()
    }
}

fn songs_of(book: Item) -> impl Iterator<Item = Song> {
    let Item { id, media, .. } = book;
    let Metadata {
        title,
        authors,
        published_year,
        genres,
    } = media.metadata;
    let authors: Vec<_> = authors.into_iter().map(|it| it.name).collect();
    let authors = Some(authors.join(", ")).filter(|it| !it.is_empty());
    let mut marks: Vec<Mark> = media.chapters.into_iter().map(Into::into).collect();
    marks.sort_by_key(|it| it.start);
    let whole = Song {
        kind: Kind::Book,
        artist: authors.clone(),
        album: Some(title),
        album_artist: authors,
        genre: genres.into_iter().next(),
        year: published_year.and_then(|it| it.get(..4)?.parse().ok()),
        added: book
            .added_at
            .and_then(|it| Timestamp::from_millisecond(it).ok()),
        // Its name changes with it.
        cover: media
            .cover_path
            .map(|_| format!("{id}/{}", book.updated_at)),
        shelf: id,
        ..Song::default()
    };
    let ends = media.tracks.iter().map(|it| it.start_offset + it.duration);
    let whole_length = seconds(ends.fold(0.0, f64::max));
    media.tracks.into_iter().zip(1..).map(move |(file, track)| {
        let (start, length) = (seconds(file.start_offset), seconds(file.duration));
        let marks = marks_in(&marks, start, length);
        let name = || {
            let stem = Path::new(&file.title).file_stem();
            stem.map_or_else(String::new, |it| it.to_string_lossy().into_owned())
        };
        let title = match &*marks {
            [
                Mark {
                    title: Some(title), ..
                },
            ] => title.clone(),
            _ => name(),
        };
        Song {
            id: format!("{}/{}", whole.shelf, file.ino),
            title,
            track: Some(track),
            length,
            in_book: Some(InBook {
                marks,
                start,
                length: whole_length,
            }),
            ..whole.clone()
        }
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stops {
    #[serde(default, deserialize_with = "whole")]
    media_progress: Vec<Progress>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    library_item_id: String,
    /// It is of a podcast then.
    #[serde(default, deserialize_with = "lenient")]
    episode_id: Option<String>,
    /// In seconds in the book.
    #[serde(default, deserialize_with = "lenient")]
    current_time: f64,
    #[serde(default, deserialize_with = "lenient")]
    is_finished: bool,
    /// In milliseconds.
    pub last_update: i64,
}

impl From<Stops> for Vec<Stop> {
    fn from(stops: Stops) -> Self {
        let of_books = stops.media_progress.into_iter();
        let of_books = of_books.filter(|it| it.episode_id.is_none());
        of_books.filter_map(Option::from).collect()
    }
}

impl From<Progress> for Option<Stop> {
    fn from(progress: Progress) -> Self {
        Some(Stop {
            shelf: progress.library_item_id,
            at: seconds(progress.current_time),
            length: Duration::ZERO,
            is_finished: progress.is_finished,
            heard: Timestamp::from_millisecond(progress.last_update).ok()?,
        })
    }
}

/// Where the listener stopped, as the server is told.
pub fn told(stop: &Stop) -> Value {
    let mut told = json!({
        "duration": stop.length.as_secs_f64(),
        "lastUpdate": stop.heard.as_millisecond(),
    });
    // Told that a finished book is not, the server goes back to its beginning.
    if stop.is_finished || stop.at.is_zero() {
        told["isFinished"] = stop.is_finished.into();
    }
    if !stop.is_finished {
        told["currentTime"] = stop.at.as_secs_f64().into();
    }
    told
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn the_chapters_of_a_book_are_shared_out_between_its_files() {
        let mark = |title: &str, start| Mark {
            title: Some(title.to_owned()),
            start,
        };
        let book = [
            mark("One", at(0)),
            mark("Two", at(100)),
            mark("Three", at(150)),
        ];
        assert_eq!(
            marks_in(&book, at(0), at(120)),
            [mark("One", at(0)), mark("Two", at(100))]
        );
        let last = [mark("Two", at(0)), mark("Three", at(30))];
        assert_eq!(marks_in(&book, at(120), at(80)), last);
        // One file for each chapter, or nearly.
        let near = at(100) + Duration::from_millis(40);
        assert_eq!(marks_in(&book, at(0), near), [mark("One", at(0))]);
        assert_eq!(marks_in(&book, near, at(50)), [mark("Two", at(0))]);
        assert_eq!(marks_in(&[], at(0), at(120)), []);
    }
}
