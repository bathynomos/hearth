//! Music, and the books that are listened to, on the drives and on the servers of the player.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;
use std::time::Duration;

use bathynomos_audio_core::book::{Book, Bookmark, Place};
use bathynomos_audio_core::drive::{self, Found};
use bathynomos_audio_core::library::{Album, Kind, Library, Song, sort_key};
use bathynomos_audio_core::listening::Listening;
use bathynomos_audio_core::server::keys::Keyring;
use bathynomos_audio_core::server::scoped::scope_of;
use bathynomos_audio_core::server::{self, Stop, Trouble};
use bathynomos_audio_core::track::Track;
use bathynomos_kit::covers::{AccountCovers, Covers};
use bathynomos_kit::servers::Account as _;
use jiff::{SignedDuration, Timestamp};
use tracing::warn;

use crate::bookmarks::Bookmarks;
use crate::page::Section;
use crate::places::{self, Met, Next};
use crate::servers::{Account, Served};
use crate::source::Source;
use crate::space::{Collection, Told};
use crate::title::{Id, Picture, Title};

/// As wide as a cover is ever drawn, in pixels.
const WIDEST: u32 = 800;
/// How long a book waits for its server to tell where it was left: it then goes on from what
/// is known here.
const PATIENCE: Duration = Duration::from_secs(3);
/// Servers round the places that they are told.
const NEAR: Duration = Duration::from_secs(1);

pub struct Songs {
    directories: Vec<PathBuf>,
    read: Mutex<Arc<Read>>,
    /// What each server has, by its account.
    served: Mutex<BTreeMap<String, Server>>,
    keys: Keyring,
    /// Where the covers of the servers are kept, if they are.
    covers: Option<Arc<Covers>>,
    bookmarks: Arc<Bookmarks>,
    /// The books that are read to the player, until their last place is kept: it only
    /// changes here.
    followed: Mutex<HashSet<String>>,
}

/// What a title has to play.
pub enum Heard {
    /// The songs of an album, from the one in this place.
    Album(Vec<Track>, usize),
    /// A book goes on from where it was left.
    Book(Box<Listening>, Vec<Track>),
}

/// What the files told.
#[derive(Default)]
struct Read {
    /// By the identifiers of the songs; those that are none of one are known too.
    files: HashMap<String, (Found, Option<Song>)>,
    albums: Vec<Album>,
}

impl Read {
    fn new(files: HashMap<String, (Found, Option<Song>)>) -> Self {
        let songs = files.values().filter_map(|(_, song)| song.as_ref());
        Self {
            albums: albums(songs),
            files,
        }
    }
}

/// Another one each time that it is linked.
#[derive(Clone)]
struct Server {
    connection: Arc<dyn server::Server>,
    covers: Option<Arc<AccountCovers>>,
    albums: Arc<[Album]>,
    places: Arc<Places>,
}

/// Where the listener is in the books of a server.
#[derive(Default)]
struct Places {
    /// Held while the server is asked about them, or told: each waits for the one before.
    turn: Mutex<()>,
    /// The books whose place is about to be told, which is then the last one.
    waiting: Mutex<HashSet<String>>,
}

/// An album, and what has its songs.
struct Kept<'a> {
    album: &'a Album,
    server: Option<&'a Server>,
}

/// The music, then the books.
fn albums<'a>(songs: impl Iterator<Item = &'a Song> + Clone) -> Vec<Album> {
    let of = |kind| {
        let songs = songs.clone().filter(move |song| song.kind == kind);
        Library::new(songs.cloned()).albums
    };
    [of(Kind::Music), of(Kind::Book)].concat()
}

impl Songs {
    /// The keys that the servers change are kept in the directory `keys`.
    pub fn new(
        directories: Vec<PathBuf>,
        bookmarks: Arc<Bookmarks>,
        keys: PathBuf,
        covers: Option<Arc<Covers>>,
    ) -> Self {
        Self {
            directories,
            read: Mutex::default(),
            served: Mutex::default(),
            keys: Keyring::new(keys),
            covers,
            bookmarks,
            followed: Mutex::default(),
        }
    }

    fn read(&self) -> Arc<Read> {
        Arc::clone(&lock(&self.read))
    }

    /// Looks for the album or the book that starts with this song.
    fn with_album<T>(&self, first: &str, look: impl FnOnce(Kept<'_>) -> T) -> Option<T> {
        let is_it = |album: &&Album| album.id == first;
        if let Some(server) = self.server_of(first) {
            let album = server.albums.iter().find(is_it)?;
            let server = Some(&server);
            return Some(look(Kept { album, server }));
        }
        let read = self.read();
        let album = read.albums.iter().find(is_it)?;
        Some(look(Kept {
            album,
            server: None,
        }))
    }

    /// The server that has this song.
    fn server_of(&self, song: &str) -> Option<Server> {
        lock(&self.served).get(scope_of(song)?).cloned()
    }

    fn tracks(&self, kept: &Kept<'_>) -> Vec<Track> {
        let songs = kept.album.songs.iter().cloned();
        if let Some(server) = kept.server {
            let connection = &server.connection;
            let tracks = songs.map(|song| Track::of_server(song, Arc::clone(connection)));
            return tracks.collect();
        }
        let read = self.read();
        let tracks = songs.filter_map(|song| {
            let (found, _) = read.files.get(&song.id)?;
            Some(Track::new(song, found.clone()))
        });
        tracks.collect()
    }

    /// `None` when the title is not one of its own, or is gone.
    pub fn heard(&self, title: &Title) -> Option<Heard> {
        let first = match title.page() {
            Id::Album(first) => first,
            Id::Audiobook(book) => return self.book(book),
            _ => return None,
        };
        self.with_album(first, |kept| {
            let tracks = self.tracks(&kept);
            let chosen = |track: &Track| title.id == Id::Song(track.song().id.clone());
            let first = tracks.iter().position(chosen).unwrap_or(0);
            Heard::Album(tracks, first)
        })
    }

    /// The same for the book of this name, which is [followed](Self::follow_only) then.
    pub fn book(&self, book: &str) -> Option<Heard> {
        self.with_album(book, |kept| {
            let tracks = self.tracks(&kept);
            let mut followed = lock(&self.followed);
            followed.insert(book.to_owned());
            let listening = self.bookmarks.listening(book, Book::from(kept.album));
            Heard::Book(Box::new(listening), tracks)
        })
    }

    /// This book goes on here from now on.
    pub fn follow(&self, book: &str) {
        lock(&self.followed).insert(book.to_owned());
    }

    /// The same, unless it was left elsewhere than at `left` since. Whether it does.
    pub fn follow_from(&self, book: &str, left: &Place) -> bool {
        let mut followed = lock(&self.followed);
        let place = self.bookmarks.of(book).map(|it| it.place);
        let is_there = place.as_ref() == Some(left);
        if is_there {
            followed.insert(book.to_owned());
        }
        is_there
    }

    /// Keeps where the listener is in a book. One of a server that is not followed any more
    /// may have another place by now, which stays.
    pub fn keep_place(&self, book: &str, bookmark: Bookmark) -> io::Result<()> {
        let followed = lock(&self.followed);
        if self.has_server(book) && !followed.contains(book) {
            return Ok(());
        }
        self.bookmarks.keep(book.to_owned(), bookmark)
    }

    /// The last places of all the books but this one are kept: they may go on elsewhere.
    pub fn follow_only(&self, book: Option<&str>) {
        lock(&self.followed).retain(|followed| Some(&**followed) == book);
    }

    /// Whether this book is on a server.
    pub fn has_server(&self, book: &str) -> bool {
        self.server_of(book).is_some()
    }

    /// The server of a book, and its files.
    fn book_of(&self, book: &str) -> Option<(Server, Album)> {
        let found = self.with_album(book, |kept| {
            Some((kept.server?.clone(), kept.album.clone()))
        });
        found?
    }

    /// Tells the server of a book, if it has one, where it was left. It blocks.
    pub fn tell_place(&self, book: &str) {
        let Some((server, album)) = self.book_of(book) else {
            return;
        };
        if !lock(&server.places.waiting).insert(book.to_owned()) {
            return;
        }
        let _turn = lock(&server.places.turn);
        lock(&server.places.waiting).remove(book);
        if let Err(error) = self.ask_place(&server, &album, &Mutex::new(false)) {
            // It is told again when the server is next asked for what it has.
            warn!(%error, "a server does not know where a book was left");
        }
    }

    /// Learns from the server of a book, if it has one, whether the listener went on with it
    /// elsewhere. It blocks, and not for long.
    pub fn catch_up(self: &Arc<Self>, book: &str) {
        let Some((server, album)) = self.book_of(book) else {
            return;
        };
        lock(&self.followed).remove(book);
        let is_late = Arc::new(Mutex::new(false));
        let (done, caught) = mpsc::channel::<()>();
        let (songs, late) = (Arc::clone(self), Arc::clone(&is_late));
        let asking = thread::Builder::new().name("catching-up".into());
        let asking = asking.spawn(move || {
            let _done = done;
            let _turn = lock(&server.places.turn);
            if *lock(&late) {
                return;
            }
            if let Err(error) = songs.ask_place(&server, &album, &late) {
                warn!(%error, "a server does not tell where a book was left");
            }
        });
        if let Err(error) = asking {
            return warn!(%error, "a server is not asked where a book was left");
        }
        // Either it ended, or it is late.
        let _ = caught.recv_timeout(PATIENCE);
        *lock(&is_late) = true;
    }

    fn ask_place(
        &self,
        server: &Server,
        album: &Album,
        is_late: &Mutex<bool>,
    ) -> server::Result<()> {
        let Some(song) = album.songs.first() else {
            return Ok(());
        };
        let there = server.connection.stop_of(&song.shelf)?;
        self.meet(server, album, there.as_ref(), is_late).map(drop)
    }

    /// Where the listener is in this book, as its server takes it.
    fn stop(&self, album: &Album) -> Option<Stop> {
        let place = self.bookmarks.of(&album.id)?.place;
        let book = Book::from(album);
        Some(Stop {
            shelf: album.songs.first()?.shelf.clone(),
            at: book.heard(&place)?,
            length: book.length(),
            is_finished: place.is_finished,
            heard: place.heard,
        })
    }

    /// Has this device and the server know the same place in a book. Whether that is another
    /// one here than before, which it never is once `is_late`.
    fn meet(
        &self,
        server: &Server,
        album: &Album,
        there: Option<&Stop>,
        is_late: &Mutex<bool>,
    ) -> server::Result<bool> {
        let here = self.stop(album);
        let met = self.bookmarks.met(&album.id);
        match (places::next(here.as_ref(), there, met), &here, there) {
            (Next::There, _, Some(there)) => Ok(self.take(album, there, is_late)),
            (Next::Here, Some(here), _) => {
                self.tell(&*server.connection, album, here, there)?;
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    /// Goes on from where the server says. Whether it may.
    fn take(&self, album: &Album, there: &Stop, is_late: &Mutex<bool>) -> bool {
        let Some(place) = Book::from(album).place_at(there.at, there.heard) else {
            return false;
        };
        let place = Place {
            is_finished: there.is_finished,
            ..place
        };
        let followed = lock(&self.followed);
        let is_late = lock(is_late);
        if *is_late || followed.contains(&album.id) {
            return false;
        }
        let speed = self.bookmarks.of(&album.id).map_or(1.0, |it| it.speed);
        let met = Met {
            here: there.heard,
            there: there.heard,
        };
        let bookmark = Bookmark { place, speed };
        if let Err(error) = self.bookmarks.meet(&album.id, Some(bookmark), met) {
            warn!(%error, "the place in a book is not kept");
        }
        true
    }

    fn tell(
        &self,
        connection: &dyn server::Server,
        album: &Album,
        here: &Stop,
        there: Option<&Stop>,
    ) -> server::Result<()> {
        // The clock of this device may be behind, and the server refuses what is older.
        let next = there.map(|there| there.heard + SignedDuration::from_millis(1));
        let told = Stop {
            heard: next.map_or(here.heard, |next| next.max(here.heard)),
            ..here.clone()
        };
        connection.stop_at(&told)?;
        let known = connection.stop_of(&told.shelf)?;
        let has_heard = |it: &Stop| {
            it.is_finished == told.is_finished
                && (told.is_finished || it.at.abs_diff(told.at) <= NEAR)
        };
        if let Some(known) = known.filter(has_heard) {
            let met = Met {
                here: here.heard,
                there: known.heard,
            };
            if let Err(error) = self.bookmarks.meet(&album.id, None, met) {
                warn!(%error, "the server will be told again where a book was left");
            }
        }
        Ok(())
    }

    /// Has the places in all the books of a server known on both sides. Whether one is
    /// another here than before. One that fails keeps none of the others waiting.
    fn meet_all(&self, server: &Server, albums: &[Album]) -> bool {
        let _turn = lock(&server.places.turn);
        let stops = match server.connection.stops() {
            Ok(stops) => stops,
            Err(error) => {
                warn!(%error, "a server does not tell where its books were left");
                return false;
            }
        };
        let mut has_moved = false;
        let is_book = |album: &&Album| album.songs.iter().any(|song| song.kind == Kind::Book);
        for album in albums.iter().filter(is_book) {
            let is_its = |stop: &&Stop| album.songs.iter().any(|song| song.shelf == stop.shelf);
            let there = stops.iter().find(is_its);
            match self.meet(server, album, there, &Mutex::new(false)) {
                Ok(is_new) => has_moved |= is_new,
                Err(error) => warn!(%error, "a server does not know where a book was left"),
            }
        }
        has_moved
    }

    /// The same title, with where the listener left it.
    fn left(&self, album: &Album) -> Title {
        let title = Title::from(album);
        match self.bookmarks.of(&album.id) {
            Some(bookmark) => title.left_at(&Book::from(album), &bookmark.place),
            None => title,
        }
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `None` when the drive does not let it be read: it may another time.
fn open(found: &Found) -> Option<Option<Song>> {
    let song = found
        .read()
        .inspect_err(|error| warn!(%error, "a song is not read"))
        .ok()?;
    let written = found.written.and_then(|it| Timestamp::try_from(it).ok());
    Some(song.map(|song| Song {
        added: written,
        ..song
    }))
}

impl Source for Songs {
    fn collection(&self) -> Collection {
        let read = self.read();
        let served = lock(&self.served).clone();
        let sources = std::iter::once(&read.albums[..])
            .chain(served.values().map(|server| &*server.albums))
            .enumerate();
        let all = sources.flat_map(|(source, albums)| {
            albums.iter().map(move |album| {
                let title = self.left(album);
                let name = (title.medium, sort_key(&title.name), sort_key(&title.by));
                (source, name, album.songs.len(), title)
            })
        });
        let all: Vec<_> = all.collect();
        // What several have is told once: where it was left last, or else whole.
        let mut best = HashMap::new();
        for (source, name, count, title) in &all {
            let worth = (title.reached.as_ref().map(|it| it.at), *count);
            let best = best.entry(name).or_insert((worth, *source));
            if worth > best.0 {
                *best = (worth, *source);
            }
        }
        let held = all
            .iter()
            .filter(|(source, name, ..)| best[name].1 == *source);
        let held: Vec<_> = held.map(|(.., title)| title.clone()).collect();
        let started = held.iter().filter(|it| it.reached.is_some());
        Collection {
            started: started.cloned().collect(),
            held,
        }
    }

    fn read_inside(&self) -> bool {
        let before = self.read();
        let found = self.directories.iter().flat_map(|root| drive::find(root));
        let files: HashMap<_, _> = found
            .filter_map(|found| {
                let song = match before.files.get(&found.id) {
                    Some((_, song)) => song.clone(),
                    None => open(&found)?,
                };
                Some((found.id.clone(), (found, song)))
            })
            .collect();
        let is_same = files.len() == before.files.len()
            && files.keys().all(|id| before.files.contains_key(id));
        *lock(&self.read) = Arc::new(Read::new(files));
        !is_same
    }

    fn told(&self, id: &Id) -> Option<Told> {
        let (Id::Album(first) | Id::Audiobook(first)) = id else {
            return None;
        };
        self.with_album(first, |Kept { album, .. }| {
            let year = album.year.map(|year| year.to_string());
            let genre = album.songs.iter().find_map(|song| song.genre.clone());
            let facts = album.artist.clone().into_iter().chain(year).chain(genre);
            Told {
                facts: facts.collect(),
                is_under_way: self.left(album).reached.is_some(),
                // One that is alone is the title itself.
                sections: match album.songs.len() {
                    1 => Vec::new(),
                    _ => vec![Section::from(album)],
                },
                ..Told::default()
            }
        })
    }

    fn picture(&self, id: &Id, picture: Picture) -> Option<Vec<u8>> {
        let (Id::Album(song) | Id::Audiobook(song) | Id::Song(song)) = id else {
            return None;
        };
        if picture != Picture::Cover {
            return None;
        }
        if let Some(server) = self.server_of(song) {
            return server.cover(song);
        }
        let read = self.read();
        let (found, _) = read.files.get(song)?;
        found
            .cover()
            .inspect_err(|error| warn!(%error, "a cover is not read"))
            .ok()?
    }
}

impl Server {
    fn cover(&self, song: &str) -> Option<Vec<u8>> {
        let mut songs = self.albums.iter().flat_map(|album| &album.songs);
        let name = songs.find(|it| it.id == song)?.cover.clone()?;
        let (connection, asked) = (Arc::clone(&self.connection), name.clone());
        let fetch = move || connection.cover(&asked, WIDEST);
        let cover = match &self.covers {
            Some(covers) => covers.get(&name, fetch),
            None => fetch(),
        };
        cover
            .inspect_err(|error| warn!(%error, "a cover is not read"))
            .ok()?
    }
}

impl Served for Songs {
    fn link(&self, account: &Account) -> io::Result<()> {
        let Some(account) = account.sound() else {
            return Ok(());
        };
        let owner = account.owner();
        if lock(&self.served).contains_key(&owner) {
            account.adopt(&self.keys);
        }
        let server = Server {
            connection: account.open(&self.keys),
            covers: self.covers.as_ref().map(|covers| covers.of(&owner)),
            albums: Arc::default(),
            places: Arc::default(),
        };
        lock(&self.served).insert(owner, server);
        Ok(())
    }

    fn unlink(&self, account: &Account) -> io::Result<()> {
        let Some(account) = account.sound() else {
            return Ok(());
        };
        let owner = account.owner();
        lock(&self.served).remove(&owner);
        let tell = account.sign_out(&self.keys);
        // The player does not wait for the server.
        let told = thread::Builder::new()
            .name("signing-out".into())
            .spawn(move || {
                if let Err(error) = tell() {
                    warn!(%error, "a server does not know that the player has left");
                }
            });
        let covers = self.covers.as_ref().map(|covers| covers.remove(&owner));
        covers.unwrap_or(Ok(())).and(told.map(drop))
    }

    fn forget_others(&self) {
        let owners: Vec<_> = lock(&self.served).keys().cloned().collect();
        let owners: Vec<_> = owners.iter().map(String::as_str).collect();
        let covers = self.covers.as_ref();
        if let Some(Err(error)) = covers.map(|covers| covers.remove_others(&owners)) {
            warn!(%error, "covers that nobody can see are left on this device");
        }
    }

    fn ask(&self, account: &Account) -> Result<bool, Trouble> {
        let owner = account.sound().map(|account| account.owner());
        let server = owner.and_then(|owner| Some((lock(&self.served).get(&owner)?.clone(), owner)));
        let Some((server, owner)) = server else {
            return Ok(false);
        };
        let connection = &*server.connection;
        let songs = connection.songs().map_err(|error| Trouble::from(&error))?;
        let albums: Arc<[Album]> = albums(songs.iter()).into();
        let has_changed = {
            let mut served = lock(&self.served);
            // The player may have left it meanwhile, or signed in again.
            let now = served.get_mut(&owner);
            let Some(now) = now.filter(|it| Arc::ptr_eq(&it.connection, &server.connection)) else {
                return Ok(false);
            };
            let has_changed = now.albums != albums;
            now.albums = Arc::clone(&albums);
            has_changed
        };
        let has_moved = self.meet_all(&server, &albums);
        Ok(has_changed || has_moved)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::path::Path;
    use std::time::Duration;

    use bathynomos_audio_core::book::{Bookmark, Place};

    use super::*;
    use crate::title::Medium;

    /// Two seconds of silence, which tell nothing of themselves.
    fn sound(path: &Path) -> std::io::Result<()> {
        const RATE: u32 = 8000;
        let length = 2 * RATE;
        let mut file = b"RIFF".to_vec();
        file.extend((36 + length).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16_u32.to_le_bytes());
        file.extend([1_u16, 1].map(u16::to_le_bytes).concat());
        file.extend([RATE, RATE].map(u32::to_le_bytes).concat());
        file.extend([1_u16, 8].map(u16::to_le_bytes).concat());
        file.extend(b"data");
        file.extend(length.to_le_bytes());
        file.resize(file.len() + length as usize, 128);
        fs::write(path, file)
    }

    #[test]
    fn a_directory_of_songs_is_told_as_titles() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let album = directory.path().join("Ada Morel/Tides");
        let book = directory.path().join("Audiobooks/Jules Verne/Reef");
        for directory in [&album, &book] {
            fs::create_dir_all(directory)?;
        }
        sound(&album.join("01 Low Water.wav"))?;
        sound(&album.join("02 Harbour.wav"))?;
        sound(&book.join("01.wav"))?;
        fs::write(album.join("cover.png"), "blue")?;
        let kept = directory.path().join("state/places.json");
        let open = |bookmarks: &Arc<_>| {
            let directories = vec![directory.path().to_owned()];
            let keys = directory.path().join("state/keys");
            Songs::new(directories, Arc::clone(bookmarks), keys, None)
        };
        let bookmarks = Arc::new(Bookmarks::open(&kept)?);
        let songs = open(&bookmarks);
        assert!(songs.collection().held.is_empty());
        assert!(songs.read_inside() && !songs.read_inside());

        let held = songs.collection().held;
        let [tides, reef] = &held[..] else {
            panic!("{held:?}");
        };
        assert_eq!((&tides.name[..], &tides.by[..]), ("Tides", "Ada Morel"));
        assert_eq!(
            (&reef.name[..], reef.medium, reef.length),
            ("Reef", Medium::Books, Some(Duration::from_secs(2)))
        );
        assert_eq!(
            songs.picture(&tides.id, Picture::Cover),
            Some(b"blue".to_vec())
        );
        let told = songs.told(&tides.id);
        let parts = told.iter().flat_map(|told| &told.sections[0].entries);
        let parts: Vec<_> = parts.filter_map(|entry| entry.title()).collect();
        assert_eq!(parts.len(), 2);
        assert_eq!(
            (&parts[1].name[..], parts[1].length),
            ("Harbour", Some(Duration::from_secs(2)))
        );

        let Some(Heard::Album(tracks, 1)) = songs.heard(parts[1]) else {
            panic!("the second song is not the one that plays");
        };
        assert_eq!(tracks.len(), 2);
        let Some(Heard::Book(listening, _)) = songs.heard(reef) else {
            panic!("the book is not heard");
        };
        assert_eq!(listening.heard(), (0, Duration::ZERO));
        let place = Place {
            file: listening.id().to_owned(),
            at: Duration::from_secs(1),
            is_finished: false,
            heard: Timestamp::UNIX_EPOCH,
        };
        bookmarks.keep(listening.id().to_owned(), Bookmark { place, speed: 1.5 })?;
        let bookmarks = Arc::new(Bookmarks::open(&kept)?);
        let songs = open(&bookmarks);
        songs.read_inside();
        let started = songs.collection().started;
        assert_eq!(
            started.iter().map(|it| &it.id).collect::<Vec<_>>(),
            [&reef.id]
        );
        let held = songs.collection().held;

        fs::remove_dir_all(&album)?;
        assert!(songs.read_inside());
        assert_eq!(songs.collection().held, held[1..]);
        Ok(())
    }
}
