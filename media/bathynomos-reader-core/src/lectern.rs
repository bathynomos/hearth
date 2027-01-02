//! The book that is read, whatever shows it, and the threads that work for it.

use std::io;
use std::sync::Arc;

use bathynomos_design::navigation::Direction;
use bathynomos_design::text_entry::Arrangement;
use bathynomos_kit::activity::{ItemDetails, Journal};
use jiff::tz::TimeZone;
use tracing::warn;

use crate::attention::{Attention, Now, Read};
use crate::gallery::{Gallery, Limits};
use crate::library::Library;
use crate::novel::Novels;
use crate::novel::reading::Novel;
use crate::novel::text::{Frame, Sheets};
use crate::reading::{Beside, Paged, Reading, Wish};
use crate::server;
use crate::session;
use crate::shelf::{self, Book, Details, Inside, Key};
use crate::state::{News, Opened, Order, Preferences, Request, Unreadable};
use crate::worker::{Kept, Tell, Workers};

/// How many spreads next to the one that is seen, the way the reader goes, are read
/// before they are asked for.
const AHEAD: usize = 3;

/// What the view is told beside what it draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// There is nothing this way.
    Nudge(Direction),
    /// Bring this page to the top of the strip.
    Place(usize),
    /// Move the strip by most of a screen; down when true.
    Leap(bool),
    Unreadable(Unreadable),
    /// Where the reader is in the last book is written, or its server knows it.
    Kept,
}

enum Open {
    Pictures(Box<Reading>),
    Text(Box<Novel>),
}

impl Open {
    fn paged(&self) -> &dyn Paged {
        match self {
            Self::Pictures(reading) => &**reading,
            Self::Text(novel) => &**novel,
        }
    }

    fn paged_mut(&mut self) -> &mut dyn Paged {
        match self {
            Self::Pictures(reading) => &mut **reading,
            Self::Text(novel) => &mut **novel,
        }
    }
}

/// What the reader waits for.
enum Awaited {
    /// The series that holds the book, or the one that comes next without.
    Series {
        series: Key,
        book: Option<Key>,
    },
    Pages(Box<Book>),
}

pub struct Lectern {
    library: Arc<Library>,
    workers: Workers,
    gallery: Arc<Gallery>,
    preferences: Preferences,
    journal: Journal,
    attention: Attention,
    /// The series of the book that is read, which tells those beside it.
    series: Option<Details>,
    open: Option<Open>,
    awaited: Option<(Request, Awaited)>,
    last_request: Request,
    screen: (f64, f64),
    /// How many pixels of the screen there are in each of the view.
    density: f64,
    frame: Frame,
    /// What the gallery was told to prepare last.
    prepared: Option<(Key, Vec<(usize, u32)>)>,
    signs: Vec<Sign>,
}

impl Lectern {
    /// Starts the threads, which end with this. The preferences are those of a reader
    /// who chose nothing yet. What `tell` gets goes to [`learn`](Self::learn).
    pub fn new(
        library: Arc<Library>,
        kept: Kept,
        preferences: Preferences,
        limits: Limits,
        tell: Tell,
    ) -> io::Result<Self> {
        let preferences = kept
            .preferences()
            .unwrap_or_else(|error| {
                warn!(%error, "the settings have to be chosen again");
                None
            })
            .unwrap_or(preferences);
        let novels = Arc::new(Novels::new(Arc::clone(library.shelves()), kept.counts()));
        let journal = Journal::open(kept.activity())?;
        let learn = Arc::clone(&tell);
        let gallery = Arc::new(Gallery::open(
            Arc::clone(library.shelves()),
            Arc::clone(&novels),
            limits,
            Box::new(move |book, page, size| {
                learn(News::Size(book, page, size));
            }),
        )?);
        let (servers, habits) = (kept.servers(), kept.habits()?);
        let workers = Workers::start(Arc::clone(&library), novels, kept, servers, habits, tell)?;
        Ok(Self {
            library,
            workers,
            gallery,
            preferences,
            journal,
            attention: Attention::default(),
            series: None,
            open: None,
            awaited: None,
            last_request: 0,
            screen: (1.0, 1.0),
            density: 1.0,
            frame: Frame::default(),
            prepared: None,
            signs: Vec::new(),
        })
    }

    pub fn gallery(&self) -> &Arc<Gallery> {
        &self.gallery
    }

    /// The pictures that are read, if the book is made of them.
    pub fn reading(&self) -> Option<&Reading> {
        match &self.open {
            Some(Open::Pictures(reading)) => Some(reading),
            _ => None,
        }
    }

    /// The text that is read, if the book is made of it.
    pub fn novel(&self) -> Option<&Novel> {
        match &self.open {
            Some(Open::Text(novel)) => Some(novel),
            _ => None,
        }
    }

    /// Whether a book is on its way.
    pub fn is_opening(&self) -> bool {
        self.awaited.is_some()
    }

    /// Whether a book is read, or about to be.
    pub fn is_busy(&self) -> bool {
        self.open.is_some() || self.is_opening()
    }

    /// The next book of the series, or the one before.
    pub fn beside(&self, beside: Beside) -> Option<&Book> {
        let books = &self.series.as_ref()?.books;
        let key = &self.open.as_ref()?.paged().book().key;
        let index = books.iter().position(|book| book.key == *key)?;
        let index = match beside {
            Beside::Previous => index.checked_sub(1),
            Beside::Next => index.checked_add(1),
        };
        books.get(index?)
    }

    pub fn take_signs(&mut self) -> Vec<Sign> {
        std::mem::take(&mut self.signs)
    }

    // What the reader does.

    /// Opens a book of this series, or the one to go on with.
    pub fn open(&mut self, series: Key, book: Option<Key>) {
        self.give_up();
        let request = self.expect(Awaited::Series {
            series: series.clone(),
            book,
        });
        self.workers.send(Order::Details(request, series));
    }

    /// The reader does not wait any more for the book that is on its way.
    pub fn give_up(&mut self) {
        if let Some((_, Awaited::Pages(book))) = self.awaited.take() {
            self.workers.send(Order::Close(book.key));
        }
    }

    /// Does something with the pages, if a book is read and no other is on its way.
    pub fn with_pages(&mut self, act: impl FnOnce(&mut dyn Paged)) {
        if self.awaited.is_none()
            && let Some(open) = &mut self.open
        {
            act(open.paged_mut());
            self.obey();
        }
    }

    /// The same, if they are pictures.
    pub fn with_pictures(&mut self, act: impl FnOnce(&mut Reading)) {
        if self.awaited.is_none()
            && let Some(Open::Pictures(reading)) = &mut self.open
        {
            act(reading);
            self.obey();
        }
    }

    /// The same, if they are those of a novel.
    pub fn with_novel(&mut self, act: impl FnOnce(&mut Novel)) {
        if self.awaited.is_none()
            && let Some(Open::Text(novel)) = &mut self.open
        {
            act(novel);
            self.obey();
        }
    }

    pub fn resize(&mut self, screen: (f64, f64), density: f64) {
        (self.screen, self.density) = (screen, density);
        // Even while another book opens.
        if let Some(open) = &mut self.open {
            open.paged_mut().resize(screen, density);
            self.obey();
        }
    }

    /// Gives the novels that are opened from now on what suits the screen.
    pub fn frame_novels(&mut self, frame: Frame) {
        self.frame = frame;
    }

    /// Writes down the reading so far: the program may be ended, or the device turned
    /// off, before the book is closed. Time stops counting.
    pub fn set_down(&mut self) {
        let read = self.attention.set_down(Now::get());
        self.note(read);
    }

    /// The reader is back.
    pub fn pick_up(&mut self) {
        self.attention.pick_up(Now::get());
    }

    // What arrives.

    pub fn learn(&mut self, news: News) {
        match news {
            News::Details(request, inside) => self.learn_series(request, inside),
            News::Pages(request, key, opened) => self.learn_pages(request, &key, opened),
            News::Laid(layout, told) => {
                if let Some(Open::Text(novel)) = &mut self.open {
                    novel.learn(layout, told);
                }
            }
            News::Size(book, page, size) => {
                if let Some(Open::Pictures(reading)) = &mut self.open
                    && reading.book.key == book
                {
                    reading.learn(page, size);
                }
            }
            News::Settled(_) => self.signs.push(Sign::Kept),
            // While a book is read, the next place would be told at once.
            News::Heard(_) if self.open.is_none() => self.signs.push(Sign::Kept),
            _ => return,
        }
        self.obey();
    }

    fn expect(&mut self, awaited: Awaited) -> Request {
        self.last_request += 1;
        self.awaited = Some((self.last_request, awaited));
        self.last_request
    }

    fn learn_series(&mut self, request: Request, inside: shelf::Result<Inside>) {
        let awaited = self.awaited.take_if(|(of, _)| *of == request);
        let Some((_, Awaited::Series { series, book })) = awaited else {
            return;
        };
        let details = match inside {
            Ok(Inside::Books(details)) => *details,
            Ok(Inside::Series(_)) => {
                warn!(?series, "what should hold books holds series");
                return self.signs.push(Sign::Unreadable(Unreadable::Failed));
            }
            Err(error) => return self.refuse(&error),
        };
        let place = match &book {
            Some(key) => details.books.iter().position(|book| book.key == *key),
            None => details.next(),
        };
        let Some(book) = place.and_then(|place| details.books.get(place)).cloned() else {
            return self.refuse(&shelf::Error::Gone);
        };
        self.series = Some(details);
        self.open_book(book);
    }

    fn refuse(&mut self, error: &shelf::Error) {
        warn!(%error, "a book cannot be read");
        self.signs.push(Sign::Unreadable(match error {
            shelf::Error::Damaged(_) => Unreadable::Damaged,
            shelf::Error::Unsupported(_) => Unreadable::Unsupported,
            shelf::Error::Server(server::Error::Refused) => Unreadable::Refused,
            shelf::Error::Server(server::Error::Unreachable(_)) => Unreadable::Unreachable,
            _ => Unreadable::Failed,
        }));
    }

    fn open_book(&mut self, book: Book) {
        let request = self.expect(Awaited::Pages(Box::new(book.clone())));
        self.workers.send(Order::Pages { request, book });
    }

    fn learn_pages(&mut self, request: Request, key: &Key, opened: shelf::Result<Opened>) {
        let awaited = self.awaited.take_if(|(of, _)| *of == request);
        let Some((_, Awaited::Pages(mut book))) = awaited else {
            let read = self.open.as_ref().map(|open| open.paged().book());
            let coming = match &self.awaited {
                Some((_, Awaited::Pages(book))) => Some(&**book),
                _ => None,
            };
            // The reader gave it up, and may have opened it again since.
            if read.into_iter().chain(coming).all(|book| book.key != *key) {
                self.workers.send(Order::Close(key.clone()));
            }
            return;
        };
        let opened = match opened {
            Ok(Opened::Pictures(pages, _)) if pages.sizes.is_empty() => None,
            Ok(Opened::Novel(outline, _)) if outline.parts.is_empty() => None,
            Ok(opened) => Some(opened),
            Err(error) => {
                self.workers.send(Order::Close(book.key));
                return self.refuse(&error);
            }
        };
        let Some(opened) = opened else {
            self.workers.send(Order::Close(book.key));
            return self.signs.push(Sign::Unreadable(Unreadable::Damaged));
        };
        let before = self.open.take();
        if let Some(before) = before
            && before.paged().book().key != book.key
        {
            let key = before.paged().book().key.clone();
            self.workers.send(Order::Close(key));
        }
        let Preferences { pairs, text, .. } = self.preferences;
        let flow = self.series.as_ref().and_then(|series| series.flow);
        self.open = Some(match opened {
            Opened::Pictures(pages, habit) => {
                let reading = Reading::new(*book, pages, flow, habit, pairs, self.screen);
                Open::Pictures(Box::new(reading))
            }
            Opened::Novel(outline, spot) => {
                book.progress.spot = book.progress.spot.or(spot);
                let (frame, view) = ((pairs, self.frame), (self.screen, self.density));
                Open::Text(Box::new(Novel::new(*book, outline, text, frame, view)))
            }
        });
        let has_previous = self.beside(Beside::Previous).is_some();
        let has_next = self.beside(Beside::Next).is_some();
        if let Some(open) = &mut self.open {
            open.paged_mut().link(has_previous, has_next);
        }
    }

    /// Does what the pages ask for, and has those read that come next.
    fn obey(&mut self) {
        if let Some(open) = &mut self.open {
            let pages = open.paged_mut();
            let book = pages.book().clone();
            for wish in pages.take_wishes() {
                self.grant(&book, wish);
            }
        }
        self.prepare();
        self.attend();
    }

    fn grant(&mut self, book: &Book, wish: Wish) {
        match wish {
            Wish::Mark(progress) => {
                let series = self.series.as_mut();
                let mut books = series.into_iter().flat_map(|series| &mut series.books);
                if let Some(book) = books.find(|it| it.key == book.key) {
                    book.progress = progress;
                }
                self.workers.send(Order::Mark {
                    book: book.key.clone(),
                    progress,
                    seen: book.mark,
                });
            }
            Wish::Keep(habit) => self.workers.send(Order::Habit(book.series.clone(), habit)),
            Wish::Open(beside) => {
                if let Some(book) = self.beside(beside).cloned() {
                    self.open_book(book);
                }
            }
            Wish::Leave => self.close(),
            Wish::Nudge(direction) => self.signs.push(Sign::Nudge(direction)),
            Wish::Place(page) => self.signs.push(Sign::Place(page)),
            Wish::Leap(down) => self.signs.push(Sign::Leap(down)),
            Wish::Lay(sheets, parts) => {
                self.last_request += 1;
                if let Some(Open::Text(novel)) = &mut self.open {
                    novel.expect(self.last_request);
                }
                self.lay(sheets, parts);
            }
            Wish::LayRest(sheets, parts) => self.lay(sheets, parts),
            Wish::KeepText(text) => {
                self.preferences.text = text;
                self.workers.send(Order::Keep(self.preferences));
            }
        }
    }

    /// Where the letters of the on-screen keyboard stand, for the whole application.
    pub fn arrangement(&self) -> Arrangement {
        self.preferences.arrangement
    }

    pub fn arrange(&mut self, arrangement: Arrangement) {
        self.preferences.arrangement = arrangement;
        self.workers.send(Order::Keep(self.preferences));
    }

    fn lay(&self, sheets: Sheets, parts: Vec<usize>) {
        if let Some(novel) = self.novel() {
            self.workers.send(Order::Lay {
                request: novel.layout(),
                book: novel.book.key.clone(),
                sheets,
                parts,
            });
        }
    }

    fn close(&mut self) {
        if let Some(open) = self.open.take() {
            let book = open.paged().book().key.clone();
            let shelf = book.shelf;
            self.workers.send(Order::Close(book));
            self.workers.send(Order::Settle(shelf));
        }
    }

    /// Has the pages read that are seen and those that come next, before the view asks
    /// for them.
    fn prepare(&mut self) {
        let ahead = self.reading().map(|reading| {
            let pages = reading.ahead(AHEAD).into_iter();
            let pages = pages.map(|(page, width)| (page, (width * self.density).round() as u32));
            (reading.book.key.clone(), pages.collect::<Vec<_>>())
        });
        if self.prepared == ahead {
            return;
        }
        if let Some(reading) = self.reading()
            && let Some((book, pages)) = &ahead
        {
            let first = pages.iter().map(|(page, _)| *page).min();
            let first = first.filter(|_| reading.goes_back());
            let first = first.unwrap_or(reading.page());
            self.gallery.follow(book, first..reading.page_count());
        }
        self.gallery.prepare(ahead.clone());
        self.prepared = ahead;
    }

    fn attend(&mut self) {
        let (open, series) = (self.open.as_ref(), self.series.as_ref());
        let shelves = self.library.shelves();
        let item = |book: &Book| {
            let about = ItemDetails {
                makers: makers(open, series),
                genres: series.map_or_else(Vec::new, |it| it.genres.clone()),
                year: series.and_then(|it| it.series.year).map(i32::from),
                ..ItemDetails::default()
            };
            session::item(book, shelves.owner(book.key.shelf), about)
        };
        let book = open.map(|open| open.paged().book());
        let read = self.attention.follow(book, item, Now::get());
        self.note(read);
    }

    fn note(&self, read: Option<Read>) {
        if let Some(read) = read {
            let zone = TimeZone::system();
            self.journal
                .record(read.item, read.spent, &zone, read.details);
        }
    }
}

/// Who made the book that is read, as it says itself if it does.
fn makers(open: Option<&Open>, series: Option<&Details>) -> Vec<String> {
    let of_novel = match open {
        Some(Open::Text(novel)) => Some(novel.authors()),
        _ => None,
    };
    let of_novel = of_novel.filter(|authors| !authors.is_empty());
    let makers = of_novel.or(series.map(|it| &it.authors[..]));
    makers.unwrap_or_default().to_vec()
}

/// However the window closes.
impl Drop for Lectern {
    fn drop(&mut self) {
        self.set_down();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Write as _;
    use std::path::Path;
    use std::sync::mpsc::{self, Receiver};
    use std::time::Duration;

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;
    use crate::copies::Store;
    use crate::drive::Drives;
    use crate::novel::text::Text;
    use crate::state::DRIVES;

    type Tested = Result<(), Box<dyn std::error::Error>>;

    fn comic(file: &Path, pages: u8) -> Tested {
        let mut comic = ZipWriter::new(fs::File::create(file)?);
        for page in 0..pages {
            comic.start_file(format!("{page}.png"), SimpleFileOptions::default())?;
            let mut png = Vec::new();
            image::DynamicImage::new_luma8(2, 3)
                .write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png)?;
            comic.write_all(&png)?;
        }
        comic.finish()?;
        Ok(())
    }

    fn lectern(directory: &Path) -> Result<(Lectern, Receiver<News>), Box<dyn std::error::Error>> {
        let kept = || Kept::new(directory.join("state"));
        let drives = Arc::new(Drives::new(DRIVES, kept().places()?));
        drives.show(&[directory.join("comics")]);
        let store = Store::new(directory.join("copies"));
        let library = Library::open(&kept(), store, None, None, None, drives)?;
        let (tell, news) = mpsc::channel();
        let preferences = Preferences {
            pairs: false,
            arrangement: Arrangement::Qwerty,
            text: Text::default(),
        };
        let tell = Arc::new(move |it| tell.send(it).is_ok());
        let lectern = Lectern::new(library, kept(), preferences, Limits::default(), tell)?;
        Ok((lectern, news))
    }

    /// Hears what arrives until this is so.
    fn wait(
        lectern: &mut Lectern,
        news: &Receiver<News>,
        until: impl Fn(&mut Lectern) -> bool,
    ) -> Tested {
        while !until(lectern) {
            lectern.learn(news.recv_timeout(Duration::from_secs(20))?);
        }
        Ok(())
    }

    #[test]
    fn a_series_is_read_from_one_book_to_the_next() -> Tested {
        let directory = tempfile::tempdir()?;
        let series = directory.path().join("comics/Blake");
        fs::create_dir_all(&series)?;
        comic(&series.join("Blake 01.cbz"), 2)?;
        comic(&series.join("Blake 02.cbz"), 3)?;
        fs::write(series.join("Blake 03.cbz"), "not a comic")?;
        let (mut lectern, news) = lectern(directory.path())?;
        let all = lectern.library.shelves().of(DRIVES)?.all(None, 0)?;
        let blake = all.series[0].key.clone();

        lectern.open(blake.clone(), None);
        assert!(lectern.is_opening() && lectern.reading().is_none());
        wait(&mut lectern, &news, |it| !it.is_opening())?;
        let pages = |lectern: &Lectern| lectern.reading().map(Reading::page_count);
        assert_eq!(pages(&lectern), Some(2));
        lectern.with_pages(|pages| {
            pages.turn(true);
            pages.turn(true);
            pages.go_on();
        });
        // The one that is read stays until the next is there.
        assert_eq!(pages(&lectern), Some(2));
        wait(&mut lectern, &news, |it| !it.is_opening())?;
        assert_eq!(pages(&lectern), Some(3));
        lectern.with_pages(|pages| pages.turn(true));

        lectern.with_pages(|pages| {
            pages.toggle_controls();
            pages.leave();
        });
        assert!(!lectern.is_busy());
        wait(&mut lectern, &news, |it| {
            it.take_signs().contains(&Sign::Kept)
        })?;
        // It is the one to go on with, from the same page.
        lectern.open(blake, None);
        wait(&mut lectern, &news, |it| !it.is_opening())?;
        let reading = lectern.reading().ok_or("nothing is read")?;
        assert_eq!((reading.page_count(), reading.page()), (3, 1));

        // The third cannot be read, and the reader stays where they were.
        lectern.with_pages(|pages| {
            pages.turn(true);
            pages.turn(true);
            pages.go_on();
        });
        lectern.take_signs();
        wait(&mut lectern, &news, |it| !it.is_opening())?;
        let signs = lectern.take_signs();
        assert!(matches!(signs[..], [Sign::Unreadable(_)]), "{signs:?}");
        assert_eq!(pages(&lectern), Some(3));
        Ok(())
    }
}
