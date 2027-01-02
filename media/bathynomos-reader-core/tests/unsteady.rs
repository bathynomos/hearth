//! What becomes of the reader when a server moves, fails or lies. The servers
//! here only answer what a test tells them to.

use std::cell::{Cell, OnceCell};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_design::text_entry::Arrangement;
use bathynomos_kit::downloads::{Progress as Going, Underway};
use bathynomos_kit::notes::Notes;
use bathynomos_kit::servers::Account as _;
use bathynomos_reader_core::copier::{Copier, Step};
use bathynomos_reader_core::copies::{Copies, Copy, Store};
use bathynomos_reader_core::drive::Drives;
use bathynomos_reader_core::gallery::{Asked as Picture, Gallery, Limits, Reply, Subject};
use bathynomos_reader_core::lectern::{Lectern, Sign};
use bathynomos_reader_core::library::Library;
use bathynomos_reader_core::marks::{Choice, Marks, Owed};
use bathynomos_reader_core::naming::Name;
use bathynomos_reader_core::novel::Novels;
use bathynomos_reader_core::novel::text::Text;
use bathynomos_reader_core::server::{
    self, Account, Found, Guest, Hold, Passage, Places, Side, Tunnel,
};
use bathynomos_reader_core::session::Session;
use bathynomos_reader_core::shelf::{
    self, Book, Category, CategoryKind, Cover, Key, Kind, Progress, Shelf, ShelfId, Size,
};
use bathynomos_reader_core::shelves::Shelves;
use bathynomos_reader_core::state::{DRIVES, News, Preferences, State};
use bathynomos_reader_core::worker::Kept;

use serde_json::{Value, json};
use ureq::Agent;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// What a server was asked: its first line, and then its headers.
type Asked = Vec<String>;

/// A status, a header and a body.
type Answer = (u16, String, Vec<u8>);

fn read(stream: &TcpStream) -> io::Result<Asked> {
    let mut reader = BufReader::new(stream);
    let mut asked = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let line = line.trim().to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        asked.push(line);
    }
    let length = asked
        .iter()
        .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok());
    io::copy(&mut reader.take(length.unwrap_or(0)), &mut io::sink())?;
    Ok(asked)
}

/// The status of a server that does not answer.
const AWAY: u16 = 0;

/// Starts a server that lasts as long as the tests, and tells what it is asked.
fn serve(
    answer: impl Fn(&str) -> Answer + Send + 'static,
) -> io::Result<(SocketAddr, Receiver<Asked>)> {
    serve_asked(move |asked| answer(asked.first().map_or("", String::as_str)))
}

/// The same, from all that it is asked.
fn serve_asked(
    answer: impl Fn(&Asked) -> Answer + Send + 'static,
) -> io::Result<(SocketAddr, Receiver<Asked>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let (asks, asked) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let Ok(request) = read(&stream) else { continue };
            let (status, header, body) = answer(&request);
            let _ = asks.send(request);
            if status == AWAY {
                continue;
            }
            let length = body.len();
            let _ = write!(
                stream,
                "HTTP/1.1 {status} Any\r\n{header}\r\nContent-Length: {length}\r\n\
                 Connection: close\r\n\r\n"
            );
            let _ = stream.write_all(&body);
        }
    });
    Ok((address, asked))
}

/// What starts as a picture, and holds this.
fn picture(name: &str) -> Vec<u8> {
    format!("GIF89a{name}").into_bytes()
}

fn plain(status: u16, body: &str) -> Answer {
    (status, "X-Any: any".to_owned(), body.into())
}

/// A Komga that lets anyone in.
fn komga(first: &str) -> Answer {
    if first.starts_with("get /api/v1/claim") {
        plain(200, r#"{"isClaimed":true}"#)
    } else if first.starts_with("post /api/v2/users/me/api-keys") {
        plain(200, r#"{"key":"the key"}"#)
    } else if first.starts_with("get /api/v1/libraries") {
        plain(200, "[]")
    } else if first.starts_with("get /api/v1/books/") {
        left_at(0, 0)
    } else {
        plain(204, "")
    }
}

/// A book of a Komga that was read up to a page at some minute, or not yet.
fn left_at(page: u8, minute: u8) -> Answer {
    let read = json!({
        "page": page,
        "completed": false,
        "readDate": format!("2026-01-01T00:{minute:02}:00Z"),
    });
    let book = json!({
        "id": "book",
        "seriesId": "blake",
        "seriesTitle": "Blake",
        "media": { "status": "READY", "mediaProfile": "DIVINA", "pagesCount": 60 },
        "metadata": { "title": "Blake", "number": "1" },
        "readProgress": (minute > 0).then_some(read),
    });
    plain(200, &book.to_string())
}

/// Whether anyone gave a password or a key.
fn is_told_a_secret(asked: &Receiver<Asked>) -> bool {
    asked
        .try_iter()
        .flatten()
        .any(|line| line.starts_with("authorization") || line.starts_with("x-api-key"))
}

/// Leads to the same path at another address.
fn redirect(to: SocketAddr) -> impl Fn(&str) -> Answer {
    move |first| {
        let path = first.split(' ').nth(1).unwrap_or_default();
        (302, format!("Location: http://{to}{path}"), Vec::new())
    }
}

fn sign_in(address: SocketAddr) -> server::Result<Account> {
    server::sign_in(
        &server::find(&address.to_string(), None, None)?,
        "reader",
        "password",
        None,
        None,
    )
}

const PLACE: Progress = Progress {
    page: 41,
    finished: false,
    at: None,
    spot: None,
};

#[test]
fn the_password_only_goes_where_the_server_is() -> TestResult {
    let (server, asked) = serve(komga)?;
    let (old, asked_before) = serve(redirect(server))?;
    let account = sign_in(old)?;
    assert_eq!(account.address, format!("http://{server}"));
    assert!(is_told_a_secret(&asked) && !is_told_a_secret(&asked_before));
    Ok(())
}

#[test]
fn a_server_that_leads_elsewhere_does_not_give_the_key_away() -> TestResult {
    let (other, asked) = serve(komga)?;
    let is_moved = Arc::new(AtomicBool::new(false));
    let moved = Arc::clone(&is_moved);
    let elsewhere = redirect(other);
    let (server, _asked) = serve(move |first| {
        if moved.load(Ordering::Relaxed) {
            elsewhere(first)
        } else {
            komga(first)
        }
    })?;
    let shelf = server::open(
        &sign_in(server)?,
        1,
        &Places::open("read.json".into())?,
        None,
        None,
    )?;
    shelf.mark("book", PLACE)?;
    is_moved.store(true, Ordering::Relaxed);
    assert!(shelf.mark("book", PLACE).is_err());
    assert!(shelf.libraries().is_err());
    assert!(asked.try_recv().is_err());
    Ok(())
}

/// What leads to a server, and tells whether anything goes through it.
struct Proxied {
    proxy: String,
    is_open: Arc<AtomicBool>,
}

struct Through {
    proxy: String,
    is_open: Arc<AtomicBool>,
}

impl Tunnel for Proxied {
    fn open(&self, _: &str) -> io::Result<Option<Arc<dyn Passage>>> {
        self.is_open.store(true, Ordering::Relaxed);
        Ok(Some(Arc::new(Through {
            proxy: self.proxy.clone(),
            is_open: Arc::clone(&self.is_open),
        })))
    }
}

impl Passage for Through {
    fn proxy(&self) -> &str {
        &self.proxy
    }

    fn hold(&self) -> Option<Hold> {
        Some(Box::new(()))
    }
}

impl Drop for Through {
    fn drop(&mut self) {
        self.is_open.store(false, Ordering::Relaxed);
    }
}

/// A Komga that only answers while the reader is where it is.
fn komga_near(is_near: &Arc<AtomicBool>) -> io::Result<(SocketAddr, Receiver<Asked>)> {
    let is_near = Arc::clone(is_near);
    serve(move |first| {
        if is_near.load(Ordering::Relaxed) {
            komga(first)
        } else {
            (AWAY, String::new(), Vec::new())
        }
    })
}

fn shelves(state: &Path, tunnel: Option<Arc<dyn Tunnel>>) -> io::Result<Shelves> {
    let places = Notes::open(state.join("places.json"))?;
    let drives = Arc::new(Drives::new(DRIVES, places));
    let read = Places::open(state.join("read.json"))?;
    Ok(Shelves::new(drives, Store::new(state.join("books")), read).through(tunnel))
}

#[test]
fn a_server_is_found_at_its_second_address_away_from_home() -> TestResult {
    let is_home = Arc::new(AtomicBool::new(true));
    let (home, _asked) = komga_near(&is_home)?;
    // Only the tunnel knows this name.
    let away = "http://comics.away:25600";
    let is_away = Arc::new(AtomicBool::new(true));
    let is_there = Arc::clone(&is_away);
    let (proxy, asked_away) = serve(move |first| {
        if is_there.load(Ordering::Relaxed) {
            komga(&first.replacen(away, "", 1))
        } else {
            (AWAY, String::new(), Vec::new())
        }
    })?;
    let is_open = Arc::new(AtomicBool::new(false));
    let tunnel = Proxied {
        proxy: format!("http://{proxy}"),
        is_open: Arc::clone(&is_open),
    };
    let state = tempfile::tempdir()?;
    let shelves = shelves(state.path(), Some(Arc::new(tunnel)))?;

    let account = shelves.find_other(&sign_in(home)?, away)?;
    assert_eq!(account.other.as_deref(), Some(away));
    assert!(is_told_a_secret(&asked_away));
    assert!(!is_open.load(Ordering::Relaxed));

    let server = shelves.link(&account)?;
    let shelf = shelves.of(server)?;
    assert_eq!(shelves.side(server), None);
    shelf.libraries()?;
    assert_eq!(shelves.side(server), Some(Side::Home));
    assert!(!is_open.load(Ordering::Relaxed) && asked_away.try_recv().is_err());

    // Whoever asks as the reader leaves asks in vain, and only once.
    is_home.store(false, Ordering::Relaxed);
    assert!(shelf.libraries().is_err());
    shelf.libraries()?;
    shelf.mark("book", PLACE)?;
    assert_eq!(shelves.side(server), Some(Side::Away));
    assert!(is_open.load(Ordering::Relaxed) && is_told_a_secret(&asked_away));
    // Who signs in again does it from there.
    let again = shelves.sign_in(&Found::from(&account), "reader", "password")?;
    assert!(again == account);

    // Whoever asks as they come back asks in vain too.
    is_home.store(true, Ordering::Relaxed);
    is_away.store(false, Ordering::Relaxed);
    assert!(shelf.libraries().is_err());
    shelf.libraries()?;
    assert_eq!(shelves.side(server), Some(Side::Home));
    assert!(!is_open.load(Ordering::Relaxed));

    // What is kept is that of the same server.
    assert_eq!(shelves.owner(server), Some(account.owner()));
    Ok(())
}

#[test]
fn a_server_is_first_met_away_from_home() -> TestResult {
    let is_home = Arc::new(AtomicBool::new(false));
    let (home, asked_home) = komga_near(&is_home)?;
    let away = "http://comics.away:25600";
    let is_away = Arc::new(AtomicBool::new(true));
    let is_there = Arc::clone(&is_away);
    let (proxy, asked_away) = serve(move |first| {
        if is_there.load(Ordering::Relaxed) {
            komga(&first.replacen(away, "", 1))
        } else {
            (AWAY, String::new(), Vec::new())
        }
    })?;
    let is_open = Arc::new(AtomicBool::new(false));
    let tunnel = Proxied {
        proxy: format!("http://{proxy}"),
        is_open: Arc::clone(&is_open),
    };
    let state = tempfile::tempdir()?;
    let shelves = shelves(state.path(), Some(Arc::new(tunnel)))?;

    let found = shelves.find(away)?;
    assert_eq!((&*found.address, found.side), (away, Side::Away));
    let account = shelves.sign_in(&found, "reader", "password")?;
    assert!(is_told_a_secret(&asked_away));
    let server = shelves.link(&account)?;
    shelves.of(server)?.libraries()?;
    assert_eq!(shelves.side(server), Some(Side::Away));
    assert!(is_open.load(Ordering::Relaxed));

    // At home, it is asked there from now on, and all that is kept of it stays.
    is_home.store(true, Ordering::Relaxed);
    let owner = account.owner();
    let account = shelves.find_other(&account, &home.to_string())?;
    assert_eq!(account.at(Side::Home), Some(&*format!("http://{home}")));
    assert_eq!(account.at(Side::Away), Some(away));
    assert_eq!(account.owner(), owner);
    let server = shelves.link(&account)?;
    is_away.store(false, Ordering::Relaxed);
    let shelf = shelves.of(server)?;
    shelf.libraries()?;
    assert_eq!(shelves.side(server), Some(Side::Home));
    assert!(is_told_a_secret(&asked_home) && !is_open.load(Ordering::Relaxed));
    assert_eq!(shelves.servers(), [server]);

    // And elsewhere again.
    is_home.store(false, Ordering::Relaxed);
    is_away.store(true, Ordering::Relaxed);
    assert!(shelf.libraries().is_err());
    shelf.libraries()?;
    assert_eq!(shelves.side(server), Some(Side::Away));
    Ok(())
}

#[test]
fn the_address_of_home_is_not_asked_behind_another_router() -> TestResult {
    let (home, asked) = serve(komga)?;
    let away = "http://comics.away:25600";
    let (proxy, _asked) = serve(move |first| komga(&first.replacen(away, "", 1)))?;
    let tunnel = Proxied {
        proxy: format!("http://{proxy}"),
        is_open: Arc::default(),
    };
    let state = tempfile::tempdir()?;
    let shelves = shelves(state.path(), Some(Arc::new(tunnel)))?;
    let mut account = shelves.find_other(&sign_in(home)?, away)?;
    account.router = Some("02:00:00:00:00:01".to_owned());
    asked.try_iter().for_each(drop);
    let server = shelves.link(&account)?;
    shelves.of(server)?.libraries()?;
    assert_eq!(shelves.side(server), Some(Side::Away));
    shelves.sign_in(&Found::from(&account), "reader", "password")?;
    assert!(asked.try_recv().is_err());
    Ok(())
}

#[test]
fn a_second_address_leads_to_the_same_server() -> TestResult {
    let (home, _asked) = serve(komga)?;
    let (other, _asked) = serve(|first| {
        if first.starts_with("get /api/v1/libraries") {
            plain(401, "")
        } else {
            komga(first)
        }
    })?;
    let (page, asked) = serve(|_| plain(200, "a page"))?;
    let state = tempfile::tempdir()?;
    let shelves = shelves(state.path(), None)?;
    let account = sign_in(home)?;
    let to_other = shelves.find_other(&account, &other.to_string());
    assert!(matches!(to_other, Err(server::Error::Another)));
    let to_page = shelves.find_other(&account, &page.to_string());
    assert!(matches!(to_page, Err(server::Error::Unknown)));
    assert!(!is_told_a_secret(&asked));
    Ok(())
}

/// The marks that a reader owes to a server, in a directory of theirs.
struct Owing {
    state: tempfile::TempDir,
    shelves: Arc<Shelves>,
}

impl Owing {
    fn new() -> io::Result<Self> {
        Self::on(tempfile::tempdir()?)
    }

    /// As when the application starts, with what it left there.
    fn on(state: tempfile::TempDir) -> io::Result<Self> {
        let places = Notes::open(state.path().join("places.json"))?;
        let drives = Arc::new(Drives::new(DRIVES, places));
        Ok(Self {
            shelves: Arc::new(Shelves::new(
                drives,
                Store::new(state.path().join("books")),
                Places::open(state.path().join("read.json"))?,
            )),
            state,
        })
    }

    fn owed(&self) -> io::Result<Arc<Owed>> {
        let file = |name: &str| self.state.path().join(name);
        let marks = Notes::open(file("marks.json"))?;
        Ok(Arc::new(Owed::new(
            marks,
            Notes::open(file("novels.json"))?,
        )))
    }

    /// Runs the application until it has told all that it can.
    fn run(&self, account: &Account, books: &[&str]) -> TestResult {
        self.run_as(account, |marks, name| {
            for book in books {
                marks.keep(&name(book)?, PLACE, None)?;
            }
            Ok(())
        })
    }

    /// The same, where the reader does this; the names of the books are lasting.
    fn run_as(
        &self,
        account: &Account,
        read: impl FnOnce(&Marks, &dyn Fn(&str) -> io::Result<String>) -> io::Result<()>,
    ) -> TestResult {
        let shelf = self.shelves.link(account)?;
        let (done, ended) = mpsc::channel();
        let shelves = Arc::clone(&self.shelves);
        let marks = Marks::open(self.owed()?, shelves, shelf, Box::new(|| ()), done)?;
        read(&marks, &|book| {
            let id = book.to_owned();
            let name = self.shelves.lasting_name(&Key { shelf, id });
            name.ok_or_else(|| io::Error::other("no server"))
        })?;
        drop(marks);
        let end = ended.recv_timeout(Duration::from_secs(20));
        assert_eq!(end, Err(RecvTimeoutError::Disconnected));
        Ok(())
    }

    /// The book of [`left_at`], as the reader sees it.
    fn book(&self, account: &Account) -> Result<Book, Box<dyn std::error::Error>> {
        let shelf = self.shelves.link(account)?;
        let told = self.shelves.of(shelf)?.told("book")?;
        let key = |id: &str| Key {
            shelf,
            id: id.to_owned(),
        };
        let mut books = [Book {
            key: key("book"),
            series: key("blake"),
            series_title: String::new(),
            name: Name::default(),
            is_novel: false,
            pages: 60,
            progress: told,
            mark: told.mark(),
            left_here: None,
            series_read: None,
        }];
        self.owed()?.recall(&self.shelves, &mut books);
        let [book] = books;
        Ok(book)
    }
}

/// The books whose marks a server was told, in their order.
fn marked(asked: &Receiver<Asked>) -> Vec<String> {
    let first = asked
        .try_iter()
        .filter_map(|asked| asked.into_iter().next());
    let book = |line: String| {
        let path = line.strip_prefix("patch /api/v1/books/")?;
        Some(path.split('/').next()?.to_owned())
    };
    first.filter_map(book).collect()
}

#[test]
fn the_pages_of_the_book_that_is_read_come_ahead() -> TestResult {
    let page_of = |first: &str| Some(first.split("/pages/").nth(1)?.split(' ').next()?.to_owned());
    let (server, asked) = serve(move |first| match page_of(first) {
        Some(page) => (200, "X-Any: any".to_owned(), picture(&page)),
        None => komga(first),
    })?;
    let mut came = asked.iter().filter_map(|asked| page_of(asked.first()?));
    let state = tempfile::tempdir()?;
    let shelves = shelves(state.path(), None)?;
    let server_id = shelves.link(&sign_in(server)?)?;
    let shelf = shelves.of(server_id)?;
    let is_wanted = || true;

    shelf.hold("book");
    shelf.follow("book", 2..6);
    let mut ahead: Vec<_> = came.by_ref().take(4).collect();
    ahead.sort();
    assert_eq!(ahead, ["3", "4", "5", "6"]);
    // They are here, or on their way: the server is not asked again.
    for page in 2..6 {
        let expected = picture(&(page + 1).to_string());
        assert_eq!(shelf.page("book", page, &is_wanted)?, expected);
    }
    // One that is not among them comes all the same, and stays too.
    for _ in 0..2 {
        assert_eq!(shelf.page("book", 8, &is_wanted)?, picture("9"));
    }
    // Nor for a copy of it.
    let (_, copies) = shelves.copied(server_id).ok_or("no copies")?;
    let copied = copies.page_that_is_read("book", 3);
    assert_eq!(copied, Some(picture("4")));
    shelf.close("book");
    assert!(copies.page_that_is_read("book", 3).is_none());
    shelf.page("book", 2, &is_wanted)?;
    assert_eq!(came.by_ref().take(2).collect::<Vec<_>>(), ["9", "3"]);
    Ok(())
}

#[test]
fn a_place_waits_for_the_server_to_hear_it() -> TestResult {
    let is_down = Arc::new(AtomicBool::new(true));
    let down = Arc::clone(&is_down);
    let (server, asked) = serve(move |first| {
        if first.starts_with("patch") && down.load(Ordering::Relaxed) {
            plain(502, "")
        } else {
            komga(first)
        }
    })?;
    let (reader, owing) = (sign_in(server)?, Owing::new()?);
    owing.run(&reader, &["book"])?;
    assert!(marked(&asked).iter().any(|book| book == "book"));

    // It is not told as the place of someone else.
    let someone = server::sign_in(
        &server::find(&server.to_string(), None, None)?,
        "someone",
        "password",
        None,
        None,
    )?;
    is_down.store(false, Ordering::Relaxed);
    owing.run(&someone, &[])?;
    assert!(marked(&asked).is_empty());

    owing.run(&reader, &[])?;
    assert_eq!(marked(&asked), ["book"]);
    owing.run(&reader, &[])?;
    assert!(marked(&asked).is_empty());
    Ok(())
}

/// The clocks do not count: this place was left long before the others, as on a
/// device whose clock was set back.
#[test]
fn a_place_left_here_and_elsewhere_is_for_the_reader_to_choose() -> TestResult {
    // The page and the minute of the server, which is told of page 42.
    let server_at = Arc::new((AtomicU8::new(10), AtomicU8::new(1)));
    let known = Arc::clone(&server_at);
    let (server, asked) = serve(move |first| {
        let (page, minute) = &*known;
        if first.starts_with("patch /api/v1/books/book/") {
            page.store(42, Ordering::Relaxed);
            minute.fetch_add(1, Ordering::Relaxed);
        } else if first.starts_with("get /api/v1/books/book ") {
            let page = page.load(Ordering::Relaxed);
            return left_at(page, minute.load(Ordering::Relaxed));
        }
        komga(first)
    })?;
    let (reader, owing) = (sign_in(server)?, Owing::new()?);
    let here = Progress {
        at: Some("2020-01-01T00:00:00Z".parse()?),
        ..PLACE
    };
    let seen = owing.book(&reader)?.mark;
    owing.run_as(&reader, |marks, name| {
        marks.keep(&name("book")?, here, seen)
    })?;
    assert_eq!(marked(&asked), ["book"]);
    assert_eq!(owing.book(&reader)?.progress.page, 41);

    // Another run goes on from there, although the page that it saw is older.
    let next = Progress { page: 43, ..here };
    owing.run_as(&reader, |marks, name| {
        marks.keep(&name("book")?, next, seen)
    })?;
    assert_eq!(marked(&asked), ["book"]);

    // Page 30 was read elsewhere, after what this device saw.
    let (page, minute) = &*server_at;
    page.store(30, Ordering::Relaxed);
    minute.fetch_add(1, Ordering::Relaxed);
    owing.run_as(&reader, |marks, name| {
        marks.keep(&name("book")?, here, seen)
    })?;
    assert!(marked(&asked).is_empty());
    let book = owing.book(&reader)?;
    assert_eq!(book.progress.page, 29);
    assert_eq!(book.left_here, Some(here));

    let choice = Choice::Here(here);
    owing.run_as(&reader, |marks, name| {
        marks.choose(&name("book")?, choice, book.mark)
    })?;
    assert_eq!(marked(&asked), ["book"]);
    let book = owing.book(&reader)?;
    assert_eq!((book.progress.page, book.left_here), (41, None));
    Ok(())
}

/// Servers do not all give the last page of a book that was finished.
#[test]
fn a_book_finished_here_and_elsewhere_leaves_nothing_to_choose() -> TestResult {
    let (server, asked) = serve(|first| {
        if first.starts_with("get /api/v1/books/book ") {
            let (status, headers, body) = left_at(1, 1);
            let body = String::from_utf8_lossy(&body);
            let body = body.replace(r#""completed":false"#, r#""completed":true"#);
            return (status, headers, body.into());
        }
        komga(first)
    })?;
    let (reader, owing) = (sign_in(server)?, Owing::new()?);
    let here = Progress {
        page: 59,
        finished: true,
        ..PLACE
    };
    owing.run_as(&reader, |marks, name| {
        marks.keep(&name("book")?, here, None)
    })?;
    assert!(marked(&asked).is_empty());
    assert_eq!(owing.book(&reader)?.left_here, None);
    Ok(())
}

#[test]
fn a_book_that_the_server_refuses_does_not_hold_the_others() -> TestResult {
    let (server, asked) = serve(|first| {
        if first.starts_with("patch /api/v1/books/a/") {
            plain(403, "")
        } else if first.starts_with("patch /api/v1/books/b/") {
            plain(500, "")
        } else {
            komga(first)
        }
    })?;
    let (reader, owing) = (sign_in(server)?, Owing::new()?);
    owing.run(&reader, &["a", "b", "c"])?;
    assert!(marked(&asked).iter().any(|book| book == "c"));
    owing.run(&reader, &[])?;
    assert_eq!(marked(&asked), ["a", "b"]);
    Ok(())
}

/// The only series of a Komga, of two books of three pages.
fn blake(first: &str) -> Answer {
    let book = |number: u8| {
        json!({
            "id": format!("book-{number}"),
            "seriesId": "blake",
            "seriesTitle": "Blake",
            "media": { "status": "READY", "mediaProfile": "DIVINA", "pagesCount": 3 },
            "metadata": { "title": format!("Blake T{number}"), "number": number.to_string() },
            "readProgress": null,
        })
    };
    let path = first.split(' ').nth(1).unwrap_or_default();
    let path = path.split('?').next().unwrap_or_default();
    let body = match path {
        "/api/v1/series/blake" => json!({
            "id": "blake",
            "libraryId": "comics",
            "booksCount": 2,
            "booksReadCount": 0,
            "metadata": { "title": "Blake", "summary": "", "readingDirection": "", "genres": [] },
            "booksMetadata": { "authors": [], "summary": "" },
        }),
        "/api/v1/books/list" => json!({ "content": [book(1), book(2)], "last": true }),
        path if path.ends_with("/pages") => {
            let page = json!({ "width": 100, "height": 150 });
            json!([page, page, page])
        }
        path if path.contains("/pages/") || path.ends_with("/thumbnail") => {
            return (200, "X-Any: any".to_owned(), picture(path));
        }
        _ => return komga(first),
    };
    plain(200, &body.to_string())
}

#[test]
fn a_copied_book_is_read_without_its_server() -> TestResult {
    let is_away = Arc::new(AtomicBool::new(false));
    // Until then, the server goes away in the middle of a book.
    let is_steady = Arc::new(AtomicBool::new(false));
    let (away, steady) = (Arc::clone(&is_away), Arc::clone(&is_steady));
    let (server, asked) = serve(move |first| {
        let is_cut = first.contains("/book-1/pages/2") && !steady.load(Ordering::Relaxed);
        if is_cut || away.load(Ordering::Relaxed) {
            plain(AWAY, "")
        } else {
            blake(first)
        }
    })?;
    let owing = Owing::new()?;
    let shelves = &owing.shelves;
    let id = shelves.link(&sign_in(server)?)?;
    let (shelf, copies) = (shelves.of(id)?, shelves.copies(id).ok_or("no copies")?);
    let details = shelf.details("blake")?;
    let book = details.books[0].key.clone();
    copies.want(&details, std::slice::from_ref(&book))?;
    assert_eq!(copies.states()[&book], Copy::Waiting);

    let (tells, told) = mpsc::channel();
    let (from, kept) = shelves.copied(id).ok_or("no server")?;
    let copier = Copier::start(
        from,
        kept,
        Box::new(move |_, step| {
            if step == Step::Book {
                let _ = tells.send(());
            }
        }),
    )?;
    let within = Duration::from_secs(10);
    let is_cut = |asked: Asked| asked[0].contains("/book-1/pages/2");
    while !is_cut(asked.recv_timeout(within)?) {}
    is_steady.store(true, Ordering::Relaxed);
    copier.wake();
    while copies.states()[&book] != Copy::Whole {
        told.recv_timeout(within)?;
    }
    // What was there already was not asked for again.
    let again = asked.try_iter().any(|asked| asked[0].contains("/pages/1 "));
    assert!(!again);

    is_away.store(true, Ordering::Relaxed);
    copies.mark(&book.id, PLACE)?;
    let here = shelf.details("blake")?;
    assert_eq!(here.books.len(), 1);
    assert_eq!(here.books[0].progress, PLACE);
    assert_eq!(shelf.pages(&book.id)?.sizes.len(), 3);
    assert_eq!(
        shelf.page(&book.id, 1, &|| true)?,
        picture("/api/v1/books/book-1/pages/2")
    );
    let cover = shelf.cover(&Cover::Series("blake".to_owned()))?;
    assert_eq!(cover, picture("/api/v1/series/blake/thumbnail"));
    let (found, failure) = shelves.search(id, "bla");
    assert!(found.len() == 1 && failure.is_some());
    assert!(shelf.page("book-2", 0, &|| true).is_err());

    copies.drop_books("blake", &[book])?;
    assert!(shelf.details("blake").is_err());
    let own = fs::read_dir(owing.state.path().join("books"))?.next();
    let left = fs::read_dir(own.ok_or("no copies")??.path())?;
    let left: io::Result<Vec<_>> = left.map(|entry| Ok(entry?.file_name())).collect();
    assert_eq!(left?, ["series.json"]);
    Ok(())
}

/// A catalogue whose books are only there as files, behind a password.
fn catalogue(first: &str, password: &str) -> Result<Answer, Box<dyn std::error::Error>> {
    let path = first.split(' ').nth(1).unwrap_or_default();
    if password != "authorization: basic cmvhzgvyonbhc3n3b3jk" {
        let asks = "WWW-Authenticate: Basic realm=\"comics\"".to_owned();
        return Ok((401, asks, Vec::new()));
    }
    Ok(match path {
        "/opds" => plain(
            200,
            r#"<feed><title>Home</title><entry><id>all</id><title>All</title>
               <link type="application/atom+xml" href="/opds/all"/></entry></feed>"#,
        ),
        "/opds/all" => plain(
            200,
            r#"<feed><title>All</title><entry><id>1</id><title>Blake</title>
               <link rel="http://opds-spec.org/acquisition" type="application/x-cbz" href="/1"/>
               </entry></feed>"#,
        ),
        "/1" => {
            let mut book = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
            for page in ["1.png", "2.png"] {
                book.start_file(page, zip::write::SimpleFileOptions::default())?;
                book.write_all(&picture(page))?;
            }
            let book = book.finish()?.into_inner();
            (200, "X-Any: any".to_owned(), book)
        }
        _ => plain(404, ""),
    })
}

#[test]
fn a_catalogue_is_read_from_its_files() -> TestResult {
    let (server, asked) = serve_asked(closed_catalogue)?;
    let account = sign_in(server)?;
    assert_eq!(account.address, format!("http://{server}/opds"));
    assert_eq!(account.kind, server::Kind::Opds);

    let state = tempfile::tempdir()?;
    let places = || Places::open(state.path().join("read.json"));
    let shelf = server::open(&account, 1, &places()?, None, None)?;
    let libraries = shelf.libraries()?;
    assert_eq!(libraries[0].name, "All");
    let series = shelf.latest(Some(&libraries[0]))?.series;
    let details = shelf.details(&series[0].key.id)?;
    let book = &details.books[0].key.id;
    assert!(shelf.pages(book).is_err());
    shelf.hold(book);
    assert_eq!(shelf.pages(book)?.sizes, [None, None]);
    // The file is there now.
    for _ in asked.try_iter() {}
    assert_eq!(shelf.page(book, 1, &|| true)?, picture("2.png"));
    assert!(asked.try_recv().is_err());
    assert!(shelf.started()?.is_empty());

    // Where the reader is stays here, for when the application starts again.
    let place = Progress { page: 1, ..PLACE };
    shelf.mark(book, place)?;
    let shelf = server::open(&account, 1, &places()?, None, None)?;
    let started = shelf.started()?;
    assert_eq!((&started[0].key.id, started[0].progress), (book, place));
    assert_eq!(started[0].pages, 2);
    shelf.hold(book);
    assert_eq!(shelf.page(book, 0, &|| true)?, picture("1.png"));

    // Nothing is fetched for a reader who has signed out.
    for _ in asked.try_iter() {}
    shelf.retire();
    shelf.hold(book);
    assert!(shelf.pages(book).is_err());
    assert!(asked.try_recv().is_err());
    Ok(())
}

/// The catalogue behind its password, from all that it is asked.
fn closed_catalogue(asked: &Asked) -> Answer {
    let is_password = |line: &&String| line.starts_with("authorization");
    let password = asked.iter().find(is_password).map_or("", String::as_str);
    catalogue(&asked[0], password).unwrap_or_else(|_| plain(500, ""))
}

#[test]
fn the_password_of_a_catalogue_only_goes_where_it_is() -> TestResult {
    let (server, _asked) = serve_asked(closed_catalogue)?;
    let (old, asked_before) = serve(redirect(server))?;
    let account = sign_in(old)?;
    assert_eq!(account.address, format!("http://{server}/opds"));
    assert!(!is_told_a_secret(&asked_before));
    Ok(())
}

/// Copies until nothing is left to tell for a while, or `is_done`.
fn copy_until(shelves: &Shelves, copies: &Copies, is_done: impl Fn(&Copies) -> bool) -> TestResult {
    let (tells, told) = mpsc::channel();
    let (from, kept) = shelves.copied(copies.shelf()).ok_or("no server")?;
    let _copier = Copier::start(
        from,
        kept,
        Box::new(move |_, _| tells.send(()).unwrap_or_default()),
    )?;
    while !is_done(copies) {
        told.recv_timeout(Duration::from_secs(10))?;
    }
    Ok(())
}

#[test]
fn a_book_without_a_cover_is_copied_from_a_catalogue() -> TestResult {
    let (server, _asked) = serve_asked(closed_catalogue)?;
    let owing = Owing::new()?;
    let id = owing.shelves.link(&sign_in(server)?)?;
    let (shelf, copies) = (owing.shelves.of(id)?, owing.shelves.copies(id));
    let copies = copies.ok_or("no copies")?;
    let library = shelf.libraries()?.remove(0);
    let series = shelf.latest(Some(&library))?.series.remove(0);
    let details = shelf.details(&series.key.id)?;
    let book = details.books[0].key.clone();
    copies.want(&details, std::slice::from_ref(&book))?;
    copy_until(&owing.shelves, &copies, |it| {
        it.states()[&book] == Copy::Whole
    })
}

#[test]
fn what_answers_in_place_of_the_server_is_not_believed() -> TestResult {
    let portals: [Answer; 2] = [
        plain(404, "not here"),
        (200, "Content-Type: text/html".to_owned(), b"<html>".into()),
    ];
    for portal in portals {
        let is_portal = Arc::new(AtomicBool::new(false));
        let is_there = Arc::clone(&is_portal);
        let (server, asked) = serve(move |first| {
            if is_there.load(Ordering::Relaxed) {
                portal.clone()
            } else {
                blake(first)
            }
        })?;
        let owing = Owing::new()?;
        let account = sign_in(server)?;
        let id = owing.shelves.link(&account)?;
        let (shelf, copies) = (owing.shelves.of(id)?, owing.shelves.copies(id));
        let copies = copies.ok_or("no copies")?;
        let details = shelf.details("blake")?;
        let book = details.books[0].key.clone();

        is_portal.store(true, Ordering::Relaxed);
        for _ in asked.try_iter() {}
        copies.want(&details, std::slice::from_ref(&book))?;
        let has_asked = Cell::new(false);
        copy_until(&owing.shelves, &copies, |it| {
            has_asked.set(has_asked.get() || asked.try_iter().count() > 0);
            has_asked.get() && !matches!(it.states()[&book], Copy::Part(..))
        })?;
        assert_eq!(copies.states()[&book], Copy::Waiting);
        owing.run(&account, &["book-1"])?;
        for _ in asked.try_iter() {}

        // Both are done once the server itself is back.
        is_portal.store(false, Ordering::Relaxed);
        owing.run(&account, &[])?;
        assert_eq!(marked(&asked), ["book-1"]);
    }
    Ok(())
}

#[test]
fn a_copy_goes_on_after_a_portal() -> TestResult {
    let is_portal = Arc::new(AtomicBool::new(false));
    let portal = Arc::clone(&is_portal);
    let (server, _asked) = serve(move |first| {
        if first.contains("/pages/2") {
            portal.store(true, Ordering::Relaxed);
        }
        if portal.load(Ordering::Relaxed) {
            return (200, "Content-Type: text/html".to_owned(), b"<html>".into());
        }
        blake(first)
    })?;
    let owing = Owing::new()?;
    let id = owing.shelves.link(&sign_in(server)?)?;
    let (shelf, copies) = (owing.shelves.of(id)?, owing.shelves.copies(id));
    let copies = copies.ok_or("no copies")?;
    let details = shelf.details("blake")?;
    let book = details.books[0].key.clone();
    copies.want(&details, std::slice::from_ref(&book))?;
    copy_until(&owing.shelves, &copies, |it| {
        is_portal.load(Ordering::Relaxed) && !matches!(it.states()[&book], Copy::Part(..))
    })?;
    assert_eq!(copies.states()[&book], Copy::Waiting);
    Ok(())
}

#[test]
fn books_are_copied_in_the_order_of_the_reader() -> TestResult {
    let (server, _asked) = serve(blake)?;
    let owing = Owing::new()?;
    let id = owing.shelves.link(&sign_in(server)?)?;
    let (shelf, copies) = (owing.shelves.of(id)?, owing.shelves.copies(id));
    let copies = copies.ok_or("no copies")?;
    let details = shelf.details("blake")?;
    let keys: Vec<_> = details.books.iter().map(|book| book.key.clone()).collect();
    let next = || copies.next().map(|next| next.book);

    // The one that was asked for first, whatever its place in the series.
    copies.want(&details, &keys[1..])?;
    copies.want(&details, &keys[..1])?;
    assert_eq!(copies.copied().queue, [keys[1].clone(), keys[0].clone()]);
    assert!(copies.reach("book-2", 2));

    // Another that comes before it has it stop.
    copies.arrange(&keys)?;
    assert_eq!(next().as_deref(), Some("book-1"));
    assert!(!copies.may_copy("book-2") && !copies.reach("book-2", 3));

    // One that the server did not give, once it is tried again, does not stop for one
    // that comes after it.
    copies.pause(&keys[1..], true)?;
    copies.put_off("book-1");
    assert!(copies.reach("book-1", 0));
    copies.pause(&keys[1..], false)?;
    assert!(copies.may_copy("book-1"));

    copies.put_page("book-1", 0, &picture("page"))?;
    copies.stop_for_room();
    copies.pause(&keys[..1], true)?;
    assert!(!copies.lacks_room() && !copies.awaits("book-1"));
    assert_eq!(next().as_deref(), Some("book-2"));
    assert_eq!(copies.states()[&keys[0]], Copy::Paused(1, 3));
    assert_eq!(copies.underway().ok_or("nothing is left")?.left, 1);
    copies.pause(&keys, true)?;
    assert!(next().is_none() && copies.underway().is_none());
    // What the reader chose stays when they ask for more.
    let mut unread = shelf.details("blake")?;
    for book in &mut unread.books {
        book.pages = 0;
    }
    copies.want(&unread, &keys)?;
    assert_eq!(next(), None);
    // Nor is how many pages there are forgotten, by a server that does not tell any more.
    assert_eq!(copies.states()[&keys[0]], Copy::Paused(1, 3));

    copies.pause(&keys[1..], false)?;
    copy_until(&owing.shelves, &copies, |it| {
        it.states()[&keys[1]] == Copy::Whole
    })?;
    assert_eq!(copies.copied().queue, keys[..1]);
    assert_eq!(copies.states()[&keys[0]], Copy::Paused(1, 3));
    Ok(())
}

#[test]
fn a_copy_gives_way_to_the_page_that_is_read() -> TestResult {
    let (server, asked) = serve(blake)?;
    let owing = Owing::new()?;
    let id = owing.shelves.link(&sign_in(server)?)?;
    let (shelf, copies) = (owing.shelves.of(id)?, owing.shelves.copies(id));
    let copies = copies.ok_or("no copies")?;
    let details = shelf.details("blake")?;
    let book = details.books[0].key.clone();
    copies.want(&details, std::slice::from_ref(&book))?;
    let (from, kept) = owing.shelves.copied(id).ok_or("no server")?;
    let copier = OnceCell::new();
    // Told while the page is on its way.
    let is_wanted = || {
        copier.get_or_init(|| {
            let copier = Copier::start(from.clone(), kept.clone(), Box::new(|_, _| {}));
            thread::sleep(Duration::from_millis(300));
            copier
        });
        true
    };
    shelf.page("book-2", 0, &is_wanted)?;
    let before: Asked = asked.try_iter().map(|mut it| it.remove(0)).collect();
    let is_listed = |it: &String| it.contains("/book-1/pages ");
    let is_copied = |it: &String| it.contains("/book-1/pages/");
    assert!(before.iter().any(is_listed) && !before.iter().any(is_copied));

    let within = Duration::from_secs(10);
    while !is_copied(&asked.recv_timeout(within)?[0]) {}
    Ok(())
}

#[test]
fn a_page_that_nobody_waits_for_is_not_fetched_to_its_end() -> TestResult {
    let (server, _asked) = serve(|first| {
        if first.contains("/pages/1") {
            return (200, "X-Any: any".to_owned(), vec![0; 64 << 20]);
        }
        blake(first)
    })?;
    let owing = Owing::new()?;
    let id = owing.shelves.link(&sign_in(server)?)?;
    let count = Cell::new(0);
    let is_wanted = || {
        count.set(count.get() + 1);
        count.get() < 5
    };
    let page = owing.shelves.of(id)?.page("book-1", 0, &is_wanted);
    assert!(matches!(page, Err(shelf::Error::Unwanted)) && count.get() == 5);
    Ok(())
}

/// The first and the last byte that are asked for.
fn bounds(asked: &Asked) -> Option<(usize, usize)> {
    let mut lines = asked.iter();
    let (start, end) = lines
        .find_map(|it| it.strip_prefix("range: bytes="))?
        .split_once('-')?;
    Some((start.parse().ok()?, end.parse().ok()?))
}

/// These bytes of a file, as far as it goes, after the line of its version.
fn part(file: &[u8], start: usize, end: usize, tag: &str) -> Answer {
    let end = (end + 1).min(file.len());
    let header = format!(
        "{tag}Content-Range: bytes {start}-{}/{}",
        end - 1,
        file.len()
    );
    (206, header, file[start..end].to_vec())
}

#[test]
fn a_file_that_is_replaced_is_copied_from_its_start() -> TestResult {
    copy_while_replaced(false, ["ETag: \"old\"\r\n", "ETag: \"new\"\r\n"])?;
    copy_while_replaced(true, ["ETag: \"old\"\r\n", "ETag: \"new\"\r\n"])?;
    // Only their lengths tell them apart.
    copy_while_replaced(true, [""; 2])
}

/// The copy may end in the meantime, and only go on once the file is another.
fn copy_while_replaced(is_cut: bool, tags: [&'static str; 2]) -> TestResult {
    let long = |name: &str| picture(&name.repeat(3 << 19));
    let book = |names: [&str; 3]| -> io::Result<Vec<u8>> {
        let mut pictures = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (page, name) in names.iter().enumerate() {
            pictures.start_file(format!("{page}.png"), stored)?;
            pictures.write_all(&long(name))?;
        }
        Ok(pictures.finish()?.into_inner())
    };
    let (old, new) = (book(["1", "2", "3"])?, book(["a", "b", "cc"])?);
    let is_replaced = Arc::new(AtomicBool::new(false));
    let is_new = Arc::clone(&is_replaced);
    let (server, _asked) = serve_asked(move |asked| {
        if !asked[0].starts_with("get /1 ") {
            return closed_catalogue(asked);
        }
        let Some((start, end)) = bounds(asked) else {
            return (200, "X-Any: any".to_owned(), new.clone());
        };
        // The server gives less at once than it is asked for.
        let end = end.min(start + (1 << 19) - 1);
        // By then, the first page is there.
        if (2 << 20..3 << 20).contains(&start) && !is_new.swap(true, Ordering::Relaxed) && is_cut {
            return plain(AWAY, "");
        }
        if is_new.load(Ordering::Relaxed) {
            part(&new, start, end, tags[1])
        } else {
            part(&old, start, end, tags[0])
        }
    })?;
    let owing = Owing::new()?;
    let account = sign_in(server)?;
    let id = owing.shelves.link(&account)?;
    let (shelf, copies) = (owing.shelves.of(id)?, owing.shelves.copies(id));
    let copies = copies.ok_or("no copies")?;
    let library = shelf.libraries()?.remove(0);
    let series = shelf.latest(Some(&library))?.series.remove(0);
    let details = shelf.details(&series.key.id)?;
    let book = details.books[0].key.clone();
    copies.want(&details, std::slice::from_ref(&book))?;
    copy_until(&owing.shelves, &copies, |it| {
        is_replaced.load(Ordering::Relaxed) && it.states()[&book] == Copy::Waiting
    })?;
    assert!(copies.has_page(&book.id, 0));
    assert_eq!(copies.page(&book.id, 0), None);
    // It does not wait to go on when it starts again.
    let owing = Owing::on(owing.state)?;
    let id = owing.shelves.link(&account)?;
    let copies = owing.shelves.copies(id).ok_or("no copies")?;
    let book = Key { shelf: id, ..book };
    copy_until(&owing.shelves, &copies, |it| {
        it.states()[&book] == Copy::Whole
    })?;
    for (index, name) in ["a", "b", "cc"].iter().enumerate() {
        assert_eq!(copies.page(&book.id, index), Some(long(name)));
    }
    Ok(())
}

#[test]
fn a_file_is_read_whatever_the_server_says_of_its_version() -> TestResult {
    let pages = |tags: fn(usize) -> String| -> TestResult {
        let count = Cell::new(0);
        let (server, _asked) = serve_asked(move |asked| {
            let (status, header, file) = closed_catalogue(asked);
            count.set(count.get() + 1);
            match bounds(asked) {
                // By a few bytes at once.
                Some((start, _)) if start < file.len() => {
                    part(&file, start, start + 99, &tags(count.get()))
                }
                _ => (status, header, file),
            }
        })?;
        let state = tempfile::tempdir()?;
        let shelf = server::open(
            &sign_in(server)?,
            1,
            &Places::open(state.path().join("read.json"))?,
            None,
            None,
        )?;
        let library = shelf.libraries()?.remove(0);
        let book = shelf.latest(Some(&library))?.series.remove(0).key.id;
        shelf.hold(&book);
        if shelf.pages(&book).is_err() {
            assert_eq!(shelf.pages(&book)?.sizes.len(), 2);
        }
        assert_eq!(shelf.page(&book, 1, &|| true)?, picture("2.png"));
        Ok(())
    };
    pages(|_| String::new())?;
    pages(|_| "ETag: \"same\"\r\n".to_owned())?;
    pages(|count| format!("ETag: \"{count}\"\r\n"))
}

#[test]
fn what_answers_in_place_of_a_file_is_not_kept() -> TestResult {
    let is_portal = Arc::new(AtomicBool::new(true));
    let portal = Arc::clone(&is_portal);
    let (server, _asked) = serve_asked(move |asked| {
        if asked[0].starts_with("get /1 ") && portal.load(Ordering::Relaxed) {
            return plain(200, "<html>");
        }
        closed_catalogue(asked)
    })?;
    let state = tempfile::tempdir()?;
    let shelf = server::open(
        &sign_in(server)?,
        1,
        &Places::open(state.path().join("read.json"))?,
        None,
        None,
    )?;
    let library = shelf.libraries()?.remove(0);
    let book = shelf.latest(Some(&library))?.series.remove(0).key.id;
    shelf.hold(&book);
    assert!(shelf.pages(&book).is_err());
    is_portal.store(false, Ordering::Relaxed);
    assert_eq!(shelf.pages(&book)?.sizes.len(), 2);
    Ok(())
}

#[test]
fn a_file_is_only_fetched_where_it_is_read() -> TestResult {
    let mut pictures = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    let plain_file =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let long = |name: &str| picture(&name.repeat(5 << 19));
    for name in ["1", "2", "3"] {
        pictures.start_file(format!("{name}.png"), plain_file)?;
        pictures.write_all(&long(name))?;
    }
    let file = pictures.finish()?.into_inner();
    let count = file.len().div_ceil(1 << 20);
    let has_left = AtomicBool::new(false);
    let (server, asked) = serve_asked(move |asked| {
        if !asked[0].starts_with("get /1 ") {
            return closed_catalogue(asked);
        }
        let Some((start, end)) = bounds(asked) else {
            return plain(500, "");
        };
        // Once, before the end.
        if start > 0 && !has_left.swap(true, Ordering::Relaxed) {
            return plain(AWAY, "");
        }
        part(&file, start, end, "")
    })?;
    let state = tempfile::tempdir()?;
    let shelf = server::open(
        &sign_in(server)?,
        1,
        &Places::open(state.path().join("read.json"))?,
        None,
        None,
    )?;
    let library = shelf.libraries()?.remove(0);
    let book = shelf.latest(Some(&library))?.series.remove(0).key.id;
    shelf.hold(&book);
    assert!(shelf.pages(&book).is_err());
    // The first piece, and twice the last.
    assert_eq!(shelf.pages(&book)?.sizes, [None; 3]);
    let ranges = || {
        let is_range = |it: &Asked| it.iter().any(|line| line.starts_with("range: "));
        asked.try_iter().filter(is_range).count()
    };
    assert_eq!(ranges(), 3);
    assert_eq!(shelf.page(&book, 2, &|| true)?, long("3"));
    assert!((1..=3).contains(&ranges()));
    assert_eq!(shelf.page(&book, 2, &|| true)?, long("3"));
    assert_eq!(ranges(), 0);
    assert_eq!(shelf.page(&book, 0, &|| true)?, long("1"));
    assert_eq!(shelf.page(&book, 1, &|| true)?, long("2"));
    assert!(ranges() <= count - 3);
    Ok(())
}

#[test]
fn a_pdf_is_read_from_a_drive_and_from_a_server() -> TestResult {
    // The library looks for the program that draws it beside its own. Cargo builds it in a
    // directory above.
    let test = std::env::current_exe()?;
    let program = test
        .ancestors()
        .skip(2)
        .map(|directory| directory.join(bathynomos_reader_pdf::PROGRAM))
        .find(|program| program.is_file())
        .ok_or("bathynomos-reader-pdf is not built")?;
    let beside = test.with_file_name(bathynomos_reader_pdf::PROGRAM);
    match std::os::unix::fs::symlink(program, beside) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error.into()),
        _ => {}
    }

    // Longer than what is fetched at once.
    let (objects, places) = include_str!("pdf/pages.pdf")
        .split_once("xref\n")
        .ok_or("no table")?;
    let start = objects.len();
    let objects = format!("{objects}%{}\n", "-".repeat(3 << 19));
    let places = places.replace(&format!("\n{start}\n"), &format!("\n{}\n", objects.len()));
    let file = format!("{objects}xref\n{places}").into_bytes();
    let check = |shelf: &dyn Shelf, book: &str| -> TestResult {
        shelf.hold(book);
        let sizes = [Size::new(1920, 3840), Size::new(3840, 1920)];
        assert_eq!(shelf.pages(book)?.sizes, sizes);
        let second = image::load_from_memory(&shelf.page(book, 1, &|| true)?)?;
        assert_eq!((second.width(), second.height()), (3840, 1920));
        assert!(shelf.page(book, 2, &|| true).is_err());
        Ok(shelf.mark(book, PLACE)?)
    };

    let state = tempfile::tempdir()?;
    let drive = tempfile::tempdir()?;
    fs::write(drive.path().join("Blake.pdf"), &file)?;
    let drives = Drives::new(DRIVES, Notes::open(state.path().join("places.json"))?);
    drives.show(&[drive.path().to_owned()]);
    let series = drives.latest(None)?.series.remove(0).key.id;
    let details = drives.details(&series)?;
    check(&drives, &details.books[0].key.id)?;

    let (server, _asked) = serve_asked(move |asked| match bounds(asked) {
        Some((start, end)) if asked[0].starts_with("get /1 ") => part(&file, start, end, ""),
        _ => closed_catalogue(asked),
    })?;
    let shelf = server::open(
        &sign_in(server)?,
        1,
        &Places::open(state.path().join("read.json"))?,
        None,
        None,
    )?;
    let library = shelf.libraries()?.remove(0);
    let series = shelf.latest(Some(&library))?.series.remove(0);
    check(&*shelf, &series.key.id)
}

/// The directory that has such a file, somewhere below another.
fn holder(directory: &Path, name: &str) -> io::Result<Option<PathBuf>> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.ends_with(name) {
            return Ok(Some(directory.to_owned()));
        }
        if path.is_dir()
            && let Some(found) = holder(&path, name)?
        {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

#[test]
fn a_book_that_the_server_does_not_give_lets_the_others_pass() -> TestResult {
    let is_portal = Arc::new(AtomicBool::new(false));
    let portal = Arc::clone(&is_portal);
    let (server, _asked) = serve(move |first| {
        if portal.load(Ordering::Relaxed) {
            plain(502, "<html>")
        } else if first.contains("/book-1/pages/2") {
            plain(AWAY, "")
        } else {
            blake(first)
        }
    })?;
    let owing = Owing::new()?;
    // Something else may have left it.
    fs::create_dir(owing.state.path().join("books"))?;
    fs::write(owing.state.path().join("books/.directory"), "")?;
    let account = sign_in(server)?;
    let id = owing.shelves.link(&account)?;
    let (shelf, copies) = (owing.shelves.of(id)?, owing.shelves.copies(id));
    let copies = copies.ok_or("no copies")?;
    let details = shelf.details("blake")?;
    let books: Vec<Key> = details.books.iter().map(|book| book.key.clone()).collect();
    copies.want(&details, &books)?;
    copy_until(&owing.shelves, &copies, |it| {
        it.states()[&books[1]] == Copy::Whole
    })?;
    assert_ne!(copies.states()[&books[0]], Copy::Failed);

    // A copy that did not end leaves nothing beside the next one.
    let mut novel = tempfile::tempfile()?;
    novel.write_all(b"novel")?;
    copies.put_novel(&books[1].id, &mut novel)?;
    let books_kept = owing.state.path().join("books");
    let place = holder(&books_kept, "novel.epub")?.ok_or("no novel")?;
    fs::write(place.join("unended"), "")?;
    copies.put_novel(&books[1].id, &mut novel)?;
    assert!(place.join("novel.epub").is_file());
    assert!(!place.join("unended").exists());

    // What answers is not the server.
    is_portal.store(true, Ordering::Relaxed);
    let here = shelf.details("blake")?;
    assert_eq!(here.books.len(), 1);

    // Nothing comes back once the reader has signed out.
    owing.shelves.unlink(id)?;
    owing.shelves.forget_others()?;
    assert!(copies.want(&details, &books).is_err());
    copies.put_page(&books[1].id, 0, &picture("late"))?;
    copies.put_novel(&books[1].id, &mut novel)?;
    assert!(!place.parent().ok_or("no reader")?.exists());
    assert!(!books_kept.join(".directory").exists());
    // The disk is freed on a thread of its own.
    let limit = Instant::now() + Duration::from_secs(10);
    while fs::read_dir(&books_kept)?.next().is_some() {
        assert!(Instant::now() < limit, "something is left");
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// A Jellyfin with a library of books, where one is by itself, and another of
/// films.
fn jellyfin(asked: &Asked) -> Answer {
    let folder = |id: &str, parent: &str| {
        json!({ "Id": id, "Name": id, "Type": "Folder", "ParentId": parent,
                "UserData": { "UnplayedItemCount": 2 } })
    };
    let book = |file: &str, parent: &str, number: u32| {
        json!({ "Id": file.split('.').next(), "Name": "Night", "Type": "Book",
                "ParentId": parent, "Path": format!("/{parent}/{file}"),
                "IndexNumber": number, "RunTimeTicks": 30_000,
                "UserData": { "PlaybackPositionTicks": 10_000 * number, "Played": false } })
    };
    let first = asked.first().map_or("", String::as_str);
    let path = first.split(' ').nth(1).unwrap_or_default();
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let has = |part: &str| query.contains(part);
    let items = match path {
        "/system/info/public" => {
            let info = json!({ "ProductName": "Jellyfin Server", "StartupWizardCompleted": true });
            return plain(200, &info.to_string());
        }
        "/users/authenticatebyname" => {
            let signed_in = json!({ "AccessToken": "key", "User": { "Id": "reader" } });
            return plain(200, &signed_in.to_string());
        }
        "/userviews" => json!([
            { "Id": "books", "Name": "BD", "Type": "CollectionFolder", "CollectionType": "books" },
            { "Id": "films", "Name": "Films", "Type": "CollectionFolder", "CollectionType": "movies" },
        ]),
        "/items" if has("&ids=") || query.starts_with("ids=") => {
            let asked = query.split('&').find_map(|it| it.strip_prefix("ids="));
            let asked: Vec<&str> = asked.unwrap_or_default().split("%2c").collect();
            if asked.len() > 100 {
                return plain(414, "");
            }
            let mut all = vec![
                folder("harbour", "bd"),
                folder("bd", "root"),
                json!({ "Id": "root", "Type": "AggregateFolder" }),
            ];
            all.retain(|it| asked.contains(&it["Id"].as_str().unwrap_or_default()));
            let many = asked.iter().filter(|id| id.starts_with("many"));
            all.extend(many.map(|id| folder(id, "bd")));
            json!(all)
        }
        "/items" if has("parentid=harbour") => json!([
            book("two.cbz", "harbour", 2),
            book("one.cbz", "harbour", 1),
            book("three.epub", "harbour", 3),
            book("other.mobi", "harbour", 4),
        ]),
        "/items" if has("genreids=night") => {
            let start = if has("startindex=0") { 0 } else { 200 };
            let books = (start..250).take(200);
            let books = books.map(|it| book(&format!("{it}.cbz"), &format!("many{it}"), 1));
            let books: Vec<_> = books.collect();
            return plain(
                200,
                &json!({ "Items": books, "TotalRecordCount": 250 }).to_string(),
            );
        }
        // The folder of the library has this name too.
        "/items" if has("includeitemtypes=folder") => {
            json!([folder("bd", "root"), folder("harbour", "bd")])
        }
        // Books that cannot be read came last.
        "/items" if has("startindex=0") && has("sortby=datecreated") => {
            let others = json!([book("other.mobi", "bd", 3)]);
            return plain(
                200,
                &json!({ "Items": others, "TotalRecordCount": 201 }).to_string(),
            );
        }
        "/items" => json!([
            book("two.cbz", "harbour", 2),
            book("alone.cbz", "bd", 0),
            book("other.mobi", "bd", 3),
            book("one.cbz", "harbour", 1),
        ]),
        _ => return plain(404, ""),
    };
    plain(200, &json!({ "Items": items }).to_string())
}

#[test]
fn the_folders_of_a_jellyfin_are_series() -> TestResult {
    let (server, _asked) = serve_asked(jellyfin)?;
    let account = sign_in(server)?;
    assert_eq!(account.kind, server::Kind::Jellyfin);
    // As it is kept from one run to the next.
    let account = serde_json::from_str(&serde_json::to_string(&account)?)?;
    let shelf = server::open(&account, 1, &Places::open("read.json".into())?, None, None)?;
    let libraries = shelf.libraries()?;
    assert_eq!(libraries.len(), 1);

    let latest = shelf.latest(libraries.first())?;
    let ids = latest.series.iter().map(|it| it.key.id.as_str());
    assert_eq!(ids.collect::<Vec<_>>(), ["harbour", "alone"]);
    assert_eq!(latest.series[0].unread, Some(2));

    let found = shelf.search("night")?;
    let ids = found.iter().map(|it| it.key.id.as_str());
    assert_eq!(ids.collect::<Vec<_>>(), ["harbour", "alone"]);

    let genre = Category {
        kind: CategoryKind::Genre,
        id: "night".to_owned(),
        name: "Night".to_owned(),
    };
    assert_eq!(shelf.all(Some(&genre), 0)?.series.len(), 250);

    let details = shelf.details("harbour")?;
    let books = details.books.iter();
    let books = books.map(|it| {
        (
            it.key.id.as_str(),
            it.name.number.as_str(),
            it.progress.page,
            it.is_novel,
        )
    });
    assert_eq!(
        books.collect::<Vec<_>>(),
        [
            ("one", "1", 1, false),
            ("three", "3", 3, true),
            ("two", "2", 2, false)
        ]
    );
    Ok(())
}

/// Tells whose picture it waited for.
struct Waiting(ShelfId, Sender<ShelfId>);

impl Reply for Waiting {
    fn is_wanted(&self) -> bool {
        true
    }

    fn finish(self: Box<Self>, _: u32, _: u32, _: &[u8]) {
        let _ = self.1.send(self.0);
    }
}

/// Tells whether the picture that is missing may come later.
struct Missed(Sender<bool>);

impl Reply for Missed {
    fn is_wanted(&self) -> bool {
        true
    }

    fn finish(self: Box<Self>, _: u32, _: u32, _: &[u8]) {}

    fn miss(self: Box<Self>, is_passing: bool) {
        let _ = self.0.send(is_passing);
    }
}

#[test]
fn a_page_may_come_later_unless_the_server_answered() -> TestResult {
    let (server, _asked) = serve(|first| match first {
        first if first.contains("/pages/1") => plain(AWAY, ""),
        first if first.contains("/pages/2") => plain(404, ""),
        // It starts as a picture, and is none.
        first => blake(first),
    })?;
    let owing = Owing::new()?;
    let counts = tempfile::tempdir()?;
    let shelf = owing.shelves.link(&sign_in(server)?)?;
    let novels = Arc::new(Novels::new(
        Arc::clone(&owing.shelves),
        counts.path().to_owned(),
    ));
    let shelves = Arc::clone(&owing.shelves);
    let gallery = Gallery::open(shelves, novels, Limits::default(), Box::new(|_, _, _| {}))?;
    let id = "book-1".to_owned();
    for (page, is_passing) in [(0, true), (1, false), (2, false)] {
        let (tells, told) = mpsc::channel();
        let asked = Picture {
            subject: Subject::Page(
                Key {
                    shelf,
                    id: id.clone(),
                },
                page,
            ),
            width: 100,
            rows: None,
            ink: [0; 3],
        };
        gallery.show(asked, Box::new(Missed(tells)));
        assert_eq!(told.recv_timeout(Duration::from_secs(10))?, is_passing);
    }
    Ok(())
}

/// The session of a reader whose choices and servers are in this directory.
fn session_in(state: &Path) -> Result<Session, Box<dyn std::error::Error>> {
    let kept = Kept::new(state.to_owned());
    let drives = Arc::new(Drives::new(DRIVES, kept.places()?));
    let preferences = Preferences {
        pairs: true,
        arrangement: Arrangement::Qwerty,
        text: Text::default(),
    };
    let store = Store::new(state.join("books"));
    let library = Library::open(&kept, store, None, None, None, drives)?;
    Ok(Session::open(kept, library, preferences)?)
}

#[test]
fn a_joined_library_does_not_ask_for_what_home_leaves_out() -> TestResult {
    let (server, asked) = serve(blake)?;
    let state = tempfile::tempdir()?;
    let mut servers = Kept::new(state.path().to_owned()).servers();
    servers.link(sign_in(server)?, None)?;
    let mut session = session_in(state.path())?;
    session.act(State::join_shelves);
    while asked.try_recv().is_ok() {}
    let (tells, told) = mpsc::channel();
    let empty = tempfile::tempdir()?;
    session.start(
        vec![empty.path().to_owned()],
        Limits::default(),
        Arc::new(move |news| tells.send(news).is_ok()),
    )?;
    let is_there = |news: &News| matches!(news, News::Home(_, shelf, _) if *shelf != DRIVES);
    while !is_there(&told.recv_timeout(Duration::from_secs(10))?) {}
    let asked: Vec<String> = asked.try_iter().map(|it| it[0].clone()).collect();
    assert!(
        !asked.is_empty() && asked.iter().all(|it| it.contains("/books/")),
        "{asked:?}"
    );
    Ok(())
}

/// One that never answers keeps nobody waiting.
#[test]
fn a_server_that_says_nothing_does_not_hold_the_others() -> TestResult {
    let silent = TcpListener::bind("127.0.0.1:0")?;
    let (server, _asked) = serve(blake)?;
    let state = tempfile::tempdir()?;
    let mut account = serde_json::to_value(sign_in(server)?)?;
    let file = |name: &str| state.path().join(name);
    let answers = account.clone();
    account["address"] = json!(format!("http://{}", silent.local_addr()?));
    let servers = [account, answers].map(|it| json!({ "name": null, "account": it }));
    fs::write(file("servers.json"), serde_json::to_vec(&servers)?)?;
    let mut session = session_in(state.path())?;
    let [silent_one, answers] = [0, 1].map(|at| session.state.servers()[at].0);
    let (tells, told) = mpsc::channel();
    // More than what works for one server.
    let empty = tempfile::tempdir()?;
    let gallery = session.start(
        vec![empty.path().to_owned()],
        Limits::default(),
        Arc::new(move |news| tells.send(news).is_ok()),
    )?;
    for _ in 0..8 {
        session.act(|state| state.reconnect());
    }
    let is_there = |news: &News| matches!(news, News::Home(_, shelf, _) if *shelf == answers);
    while !is_there(&told.recv_timeout(Duration::from_secs(10))?) {}

    // Nor for its covers.
    let (tells, told) = mpsc::channel();
    let show = |shelf, id: usize| {
        let asked = Picture {
            subject: Subject::Cover(shelf, Cover::Series(id.to_string())),
            width: 100,
            rows: None,
            ink: [0; 3],
        };
        gallery.show(asked, Box::new(Waiting(shelf, tells.clone())));
    };
    (0..8).for_each(|id| show(silent_one, id));
    show(answers, 0);
    assert_eq!(told.recv_timeout(Duration::from_secs(10))?, answers);
    drop(session);

    // Nobody could see what was copied once the list of the servers is damaged. It stays
    // when the list cannot be read this time: to read a directory fails, whoever runs this.
    let copy = file("books").join("copy");
    fs::create_dir_all(&copy)?;
    fs::remove_file(file("servers.json"))?;
    fs::create_dir(file("servers.json"))?;
    assert!(session_in(state.path())?.state.servers().is_empty());
    assert!(copy.exists());
    fs::remove_dir(file("servers.json"))?;
    fs::write(file("servers.json"), "[")?;
    assert!(session_in(state.path())?.state.servers().is_empty());
    assert!(!copy.exists());
    Ok(())
}

/// Nothing is copied over a network that is billed, unless the reader allows it, nor
/// what was given up.
#[test]
fn the_copies_leave_a_billed_network_alone() -> TestResult {
    let (server, asked) = serve(blake)?;
    let state = tempfile::tempdir()?;
    let kept = Kept::new(state.path().to_owned());
    kept.servers().link(sign_in(server)?, None)?;
    let open = || -> Result<Arc<Library>, Box<dyn std::error::Error>> {
        let drives = Arc::new(Drives::new(DRIVES, kept.places()?));
        let store = Store::new(state.path().join("books"));
        Ok(Library::open(&kept, store, None, None, None, drives)?)
    };
    let library = open()?;
    library.meet_network(true);
    let id = library.shelves().servers()[0];
    let shelf = library.shelves().of(id)?;
    let copies = library.shelves().copies(id).ok_or("no copies")?;
    let details = shelf.details("blake")?;
    let books: Vec<Key> = details.books.iter().map(|book| book.key.clone()).collect();
    let (tells, told) = mpsc::channel();
    library.watch(move |_, _| tells.send(()).unwrap_or_default());
    copies.want(&details, &books)?;
    for _ in asked.try_iter() {}
    library.wake(id);
    let waiting = Underway {
        name: Some("Blake".to_owned()),
        progress: Going::WaitingForWifi,
        left: 2,
    };
    assert_eq!(library.underway(), Some(waiting));
    assert_eq!(copies.states()[&books[0]], Copy::WaitingForWifi);
    assert!(asked.recv_timeout(Duration::from_millis(200)).is_err());

    copies.drop_books("blake", &books[1..])?;
    library.allow_mobile_data(true);
    let within = Duration::from_secs(10);
    while copies.states()[&books[0]] != Copy::Whole {
        told.recv_timeout(within)?;
    }
    assert_eq!(library.underway(), None);

    library.allow_mobile_data(false);
    copies.want(&details, &books)?;
    library.cancel();
    assert_eq!(library.underway(), None);
    assert_eq!(copies.states().len(), 1);
    assert!(copies.states().contains_key(&books[0]));
    Ok(())
}

#[test]
fn a_library_that_has_only_novels_is_one_of_novels() -> TestResult {
    let has_others = AtomicBool::new(false);
    let (address, asked) = serve(move |first| {
        let series = |id: &str, library: &str| {
            json!({
                "id": id,
                "libraryId": library,
                "booksCount": 1,
                "booksReadCount": 0,
                "metadata": { "title": id, "readingDirection": "", "genres": [], "summary": "" },
                "booksMetadata": { "authors": [], "summary": "" },
            })
        };
        if first.starts_with("get /api/v1/libraries") {
            let libraries = json!([
                { "id": "words", "name": "Romans SF" },
                { "id": "both", "name": "Shelf" },
                { "id": "named", "name": "Mangas" },
            ]);
            plain(200, &libraries.to_string())
        } else if first.starts_with("post /api/v1/series/list") {
            let all = [("a", "words"), ("b", "both"), ("c", "named")];
            let content: Vec<_> = all.map(|(id, library)| series(id, library)).into();
            plain(
                200,
                &json!({ "content": content, "last": true }).to_string(),
            )
        } else if first.starts_with("post /api/v1/books/list") {
            // The first library that is asked has nothing but EPUB, and not the second.
            let others = vec![0; has_others.swap(true, Ordering::Relaxed).into()];
            plain(200, &json!({ "content": others, "last": true }).to_string())
        } else {
            komga(first)
        }
    })?;
    let state = tempfile::tempdir()?;
    let shelves = shelves(state.path(), None)?;
    let server = shelves.link(&sign_in(address)?)?;
    let kinds = || -> shelf::Result<Vec<Option<Kind>>> {
        let listed = shelves.of(server)?.all(None, 0)?.series;
        Ok(listed.iter().map(|it| it.kind).collect())
    };
    let expected = [Kind::Novel, Kind::Comic, Kind::Manga].map(Some);
    assert_eq!(kinds()?, expected);
    while asked.try_recv().is_ok() {}
    // What the libraries hold is only asked once.
    assert_eq!(kinds()?, expected);
    assert_eq!(asked.try_iter().count(), 1);
    Ok(())
}

#[test]
fn libraries_named_after_a_kind_go_first_in_the_order_of_the_kinds() -> TestResult {
    let (address, _) = serve(|first| {
        if first.starts_with("get /api/v1/libraries") {
            let names = ["Albums", "Comics", "Mangas", "Novels", "Zines"];
            let libraries = names.map(|name| json!({ "id": name, "name": name }));
            plain(200, &json!(libraries).to_string())
        } else {
            komga(first)
        }
    })?;
    let state = tempfile::tempdir()?;
    let shelves = shelves(state.path(), None)?;
    let server = shelves.link(&sign_in(address)?)?;
    let libraries = shelves.of(server)?.libraries()?;
    let names: Vec<&str> = libraries.iter().map(|it| &*it.name).collect();
    assert_eq!(names, ["Novels", "Comics", "Mangas", "Albums", "Zines"]);
    Ok(())
}

/// Speaks to a server that has something else than books.
struct Listener;

impl Guest for Listener {
    fn answers(&self, address: &str, agent: &Agent) -> server::Result<Option<String>> {
        let answer = agent.get(format!("{address}/status")).call()?;
        let is_it = answer.headers().contains_key("x-sounds");
        Ok(is_it.then(|| address.to_owned()))
    }

    fn sign_in(&self, address: &str, name: &str, _: &str, _: &Agent) -> server::Result<Value> {
        Ok(json!({ "door": format!("{address}/{name}") }))
    }

    fn greet(&self, key: &Value, agent: &Agent) -> server::Result<()> {
        agent.get(key["door"].as_str().unwrap_or_default()).call()?;
        Ok(())
    }
}

#[test]
fn a_server_without_books_is_linked_by_who_speaks_to_it() -> TestResult {
    let (server, asked) = serve(|first| match first.split(' ').nth(1) {
        Some("/status") => (200, "X-Sounds: yes".to_owned(), Vec::new()),
        Some("/reader") => plain(200, "{}"),
        _ => plain(404, ""),
    })?;
    let address = format!("http://{server}");
    let state = tempfile::tempdir()?;
    let unknown = shelves(state.path(), None)?.find(&address);
    assert!(
        matches!(unknown, Err(server::Error::Unknown)),
        "{unknown:?}"
    );

    let shelves = shelves(state.path(), None)?.with(Some(Arc::new(Listener)));
    let found = shelves.find(&address)?;
    assert_eq!(found.kind, server::Kind::Audiobookshelf);
    let account = shelves.sign_in(&found, "reader", "password")?;
    // As it is kept from one run to the next.
    let account: Account = serde_json::from_value(serde_json::to_value(account)?)?;
    assert_eq!(
        account.key_of_guest(),
        Some(&json!({ "door": format!("{address}/reader") }))
    );
    let shelf = shelves.of(shelves.link(&account)?)?;
    asked.try_iter().for_each(drop);
    assert_eq!(shelf.libraries()?, []);
    let asked = asked.try_iter().flatten().next();
    assert!(asked.is_some_and(|it| it.starts_with("get /reader")));
    Ok(())
}

/// The servers that are linked while the program runs are worked for like the others, and
/// those that the reader signs in to again.
#[test]
fn a_place_is_kept_for_a_server_that_has_just_been_linked() -> TestResult {
    // It takes no place for now.
    let (server, asked) = serve(|first| match first {
        _ if first.contains("/read-progress") => plain(AWAY, ""),
        _ if first.contains("/ondeck") => plain(200, r#"{"content":[],"last":true}"#),
        _ => blake(first),
    })?;
    let account = sign_in(server)?;
    let state = tempfile::tempdir()?;
    let kept = || Kept::new(state.path().to_owned());
    let drives = Arc::new(Drives::new(DRIVES, kept().places()?));
    let store = Store::new(state.path().join("books"));
    let library = Library::new(&kept(), store, None, None, None, drives)?;
    let preferences = Preferences {
        pairs: false,
        arrangement: Arrangement::Qwerty,
        text: Text::default(),
    };
    let (tells, told) = mpsc::channel();
    let tell = Arc::new(move |news| tells.send(news).is_ok());
    let reader = Arc::clone(&library);
    let mut lectern = Lectern::new(reader, kept(), preferences, Limits::default(), tell)?;
    let within = Duration::from_secs(10);
    for (page, goes_on) in [(1, true), (0, false)] {
        let shelf = library.link(&account)?;
        let series = Key {
            shelf,
            id: "blake".to_owned(),
        };
        let first = library.details(&series)?.books.swap_remove(0).key;
        lectern.open(series.clone(), Some(first));
        while lectern.is_opening() {
            lectern.learn(told.recv_timeout(within)?);
        }
        lectern.with_pages(|pages| pages.turn(goes_on));
        lectern.with_pages(|pages| {
            pages.toggle_controls();
            pages.leave();
        });
        lectern.take_signs();
        while !lectern.take_signs().contains(&Sign::Kept) {
            lectern.learn(told.recv_timeout(within)?);
        }
        assert_eq!(library.started(shelf)?[0].progress.page, page);
        assert_eq!(library.details(&series)?.books[0].progress.page, page);
        let is_told = |asked: Asked| asked[0].contains("book-1/read-progress");
        while !is_told(asked.recv_timeout(within)?) {}
    }
    Ok(())
}
